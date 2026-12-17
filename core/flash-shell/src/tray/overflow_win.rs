//! Windows implementation of [`NativeOverflow`]: COM UIA chevron invocation, ephemeral
//! `SetWinEventHook` flash suppression, and compositor-paced `SetWindowPos` + `SetWindowRgn`
//! directional slide on `TopLevelWindowForOverflowXamlIsland`.

use std::cell::RefCell;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, HWINEVENTHOOK, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    SetWinEventHook, TreeScope_Descendants, UIA_ClassNamePropertyId, UIA_InvokePatternId,
    UnhookWinEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, FindWindowExW, GetClassNameW, GetWindowRect,
    GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, OBJID_WINDOW, SMTO_ABORTIFHUNG,
    SMTO_BLOCK, SWP_NOACTIVATE, SWP_NOSIZE, SendMessageTimeoutW, SetWindowPos,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_NULL,
};
use windows::core::{PCWSTR, w};

use super::{
    ClipRegion, OVERFLOW_POLL_MS, OverflowState, SlideFrame, SlidePlan, TickDecision,
    ToggleDecision, is_chevron_glyph,
};
use crate::taskbar;
use crate::topbar::tray_popup::TrayAnchor;
use crate::ui::{self, Courier, Delivery, Event};

const OVERFLOW_CLASS: PCWSTR = w!("TopLevelWindowForOverflowXamlIsland");
const OVERFLOW_CLASS_STR: &str = "TopLevelWindowForOverflowXamlIsland";
const BRIDGE_CLASS: PCWSTR = w!("Windows.UI.Composition.DesktopWindowContentBridge");
const EXPLORER_PROBE_MS: u32 = 250;

/// Immediate result of [`NativeOverflow::toggle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleOutcome {
    /// Native overflow open/close is being handled asynchronously.
    Handled,
    /// Native overflow is unavailable right now; caller should open Glass `TrayPopup` directly.
    FallbackToGlass,
}

#[derive(Clone, Copy)]
struct HookSlot {
    anchor: TrayAnchor,
    control: HWND,
    timer_id: usize,
    anchored: bool,
    shown_at: Option<Instant>,
    desired: Option<(i32, i32)>,
    region_active: bool,
}

thread_local! {
    static HOOK_SLOT: RefCell<Option<HookSlot>> = const { RefCell::new(None) };
}

struct InvokeJob {
    /// `Some(seq)` for an Open attempt (reports failure back to the UI thread), `None` for Close.
    open_seq: Option<u64>,
}

/// UI-thread controller for triggering, anchoring and directionally animating Windows 11's
/// native overflow flyout.
pub struct NativeOverflow {
    state: OverflowState,
    timer_id: usize,
    pending_anchor: Option<TrayAnchor>,
    hook: Option<HWINEVENTHOOK>,
    worker_tx: Option<Sender<InvokeJob>>,
    region_active: bool,
}

impl NativeOverflow {
    /// Starts the background COM/UIA chevron worker and creates an idle controller.
    #[must_use]
    pub fn new(courier: Courier, timer_id: usize) -> Self {
        let worker_tx = spawn_worker(courier);
        Self {
            state: OverflowState::default(),
            timer_id,
            pending_anchor: None,
            hook: None,
            worker_tx,
            region_active: false,
        }
    }

    /// Toggles Windows 11's native overflow flyout, anchoring and directionally sliding it at
    /// `anchor` when opening.
    pub fn toggle(&mut self, control: HWND, now_ms: u64, anchor: TrayAnchor) -> ToggleOutcome {
        if self.worker_tx.is_none() {
            return ToggleOutcome::FallbackToGlass;
        }
        let visible = is_overflow_visible();
        match self.state.on_toggle(now_ms, visible) {
            ToggleDecision::Ignore => ToggleOutcome::Handled,
            ToggleDecision::Close => {
                self.disarm_hook();
                self.clear_region_if_needed();
                self.pending_anchor = None;
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(InvokeJob { open_seq: None });
                }
                ui::set_timer(control, self.timer_id, OVERFLOW_POLL_MS);
                ToggleOutcome::Handled
            }
            ToggleDecision::Open(seq) => {
                let Some(explorer_pid) = explorer_pid() else {
                    self.state.reset();
                    return ToggleOutcome::FallbackToGlass;
                };
                self.pending_anchor = Some(anchor);
                self.pre_hide_existing_overflow();
                self.arm_hook(explorer_pid, control, anchor);
                let sent = self.worker_tx.as_ref().is_some_and(|tx| {
                    tx.send(InvokeJob {
                        open_seq: Some(seq),
                    })
                    .is_ok()
                });
                if !sent {
                    self.disarm(control);
                    return ToggleOutcome::FallbackToGlass;
                }
                ui::set_timer(control, self.timer_id, OVERFLOW_POLL_MS);
                ToggleOutcome::Handled
            }
        }
    }

    /// Closes the native overflow flyout if it is currently visible (e.g. for Game Mode or quit).
    pub fn close_if_open(&mut self, control: HWND, now_ms: u64) {
        self.disarm_hook();
        self.clear_region_if_needed();
        self.pending_anchor = None;
        if is_overflow_visible() {
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(InvokeJob { open_seq: None });
            }
            let _ = self.state.on_toggle(now_ms, true);
            ui::set_timer(control, self.timer_id, OVERFLOW_POLL_MS);
        } else {
            self.state.reset();
            ui::kill_timer(control, self.timer_id);
        }
    }

    /// Handles a worker report that UIA invocation failed for `seq`.
    /// Returns the anchor to open the fallback Glass `TrayPopup` at when relevant.
    pub fn on_invoke_failed(&mut self, control: HWND, seq: u64) -> Option<TrayAnchor> {
        if !self.state.on_invoke_failed(seq) {
            return None;
        }
        let anchor = self.pending_anchor.take();
        self.disarm_hook();
        self.clear_region_if_needed();
        ui::kill_timer(control, self.timer_id);
        anchor
    }

    /// Advances the compositor-paced directional slide animation. Returns `true` only while
    /// another compositor frame is needed.
    pub fn frame(&mut self, control: HWND, now_ms: u64) -> bool {
        self.sync_from_hook(now_ms);
        let Some(elapsed_ms) = self.state.anim_elapsed_ms(now_ms) else {
            return false;
        };
        let Some(anchor) = self.pending_anchor else {
            self.disarm(control);
            return false;
        };
        let Some(hwnd) = visible_overflow_hwnd() else {
            self.disarm(control);
            return false;
        };
        let Some((width, height)) = window_size(hwnd) else {
            return true;
        };
        let plan = plan_for_anchor(anchor, (width, height));
        let frame = plan.sample(elapsed_ms);
        self.apply_frame(hwnd, frame);
        if frame.done {
            self.state.on_animation_done(now_ms);
            false
        } else {
            true
        }
    }

    /// Advances the open/settle/close poll timer. Returns `Some(anchor)` when the native
    /// overflow timed out and the caller should open the fallback Glass `TrayPopup`.
    pub fn on_timer(&mut self, control: HWND, now_ms: u64) -> Option<TrayAnchor> {
        self.sync_from_hook(now_ms);
        let visible = is_overflow_visible();
        match self.state.on_tick(now_ms, visible) {
            TickDecision::KeepWaiting | TickDecision::Animating => None,
            TickDecision::BeginAnimation => {
                if let (Some(anchor), Some(hwnd)) = (self.pending_anchor, visible_overflow_hwnd())
                    && let Some(size) = window_size(hwnd)
                {
                    let frame = plan_for_anchor(anchor, size).sample(0);
                    self.apply_frame(hwnd, frame);
                }
                None
            }
            TickDecision::EnsureAnchored => {
                if let (Some(anchor), Some(hwnd)) = (self.pending_anchor, visible_overflow_hwnd())
                    && let Some(size) = window_size(hwnd)
                {
                    let plan = plan_for_anchor(anchor, size);
                    let frame = plan.sample(plan.total_duration_ms());
                    self.apply_frame(hwnd, frame);
                }
                None
            }
            TickDecision::FallbackToGlass => {
                let anchor = self.pending_anchor.take();
                self.disarm_hook();
                self.clear_region_if_needed();
                ui::kill_timer(control, self.timer_id);
                anchor
            }
            TickDecision::Disarm => {
                self.disarm(control);
                None
            }
        }
    }

    /// Disarms any active hook and timer immediately and restores Explorer's native window
    /// region (safe on shutdown).
    pub fn disarm(&mut self, control: HWND) {
        self.state.reset();
        self.pending_anchor = None;
        self.disarm_hook();
        self.clear_region_if_needed();
        ui::kill_timer(control, self.timer_id);
    }

    fn pre_hide_existing_overflow(&mut self) {
        if let Some(hwnd) = find_overflow_hwnd() {
            // SAFETY: read-only visibility query on Explorer's overflow window.
            let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
            if !visible {
                apply_clip(hwnd, ClipRegion::Hidden, &mut self.region_active);
            }
        }
    }

    fn clear_region_if_needed(&mut self) {
        if self.region_active {
            if let Some(hwnd) = find_overflow_hwnd() {
                apply_clip(hwnd, ClipRegion::None, &mut self.region_active);
            } else {
                self.region_active = false;
            }
        }
    }

    fn sync_from_hook(&mut self, now_ms: u64) {
        let mut hook_shown: Option<u64> = None;
        let mut hook_region = false;
        HOOK_SLOT.with(|slot| {
            if let Ok(guard) = slot.try_borrow()
                && let Some(active) = guard.as_ref()
            {
                hook_region = active.region_active;
                if active.anchored {
                    let age_ms = active
                        .shown_at
                        .map_or(0, |t| u64::try_from(t.elapsed().as_millis()).unwrap_or(0));
                    hook_shown = Some(now_ms.saturating_sub(age_ms));
                }
            }
        });
        self.region_active |= hook_region;
        if let Some(shown_ms) = hook_shown {
            self.state.on_hook_shown(shown_ms);
        }
    }

    fn apply_frame(&mut self, hwnd: HWND, frame: SlideFrame) {
        HOOK_SLOT.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut()
                && let Some(active) = guard.as_mut()
            {
                active.desired = Some((frame.x, frame.y));
            }
        });
        apply_slide_frame(hwnd, frame, &mut self.region_active);
        HOOK_SLOT.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut()
                && let Some(active) = guard.as_mut()
            {
                active.region_active = self.region_active;
            }
        });
    }

    fn arm_hook(&mut self, explorer_pid: u32, control: HWND, anchor: TrayAnchor) {
        self.disarm_hook();
        HOOK_SLOT.with(|slot| {
            *slot.borrow_mut() = Some(HookSlot {
                anchor,
                control,
                timer_id: self.timer_id,
                anchored: false,
                shown_at: None,
                desired: None,
                region_active: self.region_active,
            });
        });
        // SAFETY: out-of-context hook installed on the UI thread (which pumps messages),
        // scoped to Explorer's PID and always unhooked via `disarm_hook` / `Drop`.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(on_overflow_event),
                explorer_pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if !hook.is_invalid() {
            self.hook = Some(hook);
        }
    }

    fn disarm_hook(&mut self) {
        if let Some(hook) = self.hook.take() {
            // SAFETY: `hook` was installed on this UI thread by `arm_hook` and is removed once.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        HOOK_SLOT.with(|slot| {
            if let Ok(mut b) = slot.try_borrow_mut() {
                if let Some(active) = b.as_ref() {
                    self.region_active |= active.region_active;
                }
                *b = None;
            }
        });
    }
}

impl Drop for NativeOverflow {
    fn drop(&mut self) {
        self.disarm_hook();
        self.clear_region_if_needed();
    }
}

extern "system" fn on_overflow_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if (event != EVENT_OBJECT_SHOW && event != EVENT_OBJECT_LOCATIONCHANGE)
        || object != OBJID_WINDOW.0
        || child != 0
        || !is_overflow_class(hwnd)
    {
        return;
    }
    // SAFETY: read-only visibility check on Explorer's overflow window.
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return;
    }
    let Some((width, height)) = window_size(hwnd) else {
        return;
    };
    let _ = HOOK_SLOT.try_with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return;
        };
        let Some(active) = guard.as_mut() else {
            return;
        };
        if !active.anchored {
            let frame = plan_for_anchor(active.anchor, (width, height)).sample(0);
            active.desired = Some((frame.x, frame.y));
            apply_slide_frame(hwnd, frame, &mut active.region_active);
            active.anchored = true;
            active.shown_at = Some(Instant::now());
            ui::push(Event::Timer(active.control, active.timer_id));
        } else if let Some((dx, dy)) = active.desired {
            // Re-assert our active frame position only if Explorer moved the window elsewhere.
            move_if_needed(hwnd, dx, dy);
        }
    });
}

fn plan_for_anchor(anchor: TrayAnchor, size: (i32, i32)) -> SlidePlan {
    let w = anchor.work;
    SlidePlan::compute(
        (anchor.x, anchor.y),
        size,
        (w.left, w.top, w.right, w.bottom),
        anchor.scale,
        anchor.above,
    )
}

fn apply_slide_frame(hwnd: HWND, frame: SlideFrame, region_active: &mut bool) {
    if frame.clip == ClipRegion::Hidden {
        // Apply the empty region BEFORE moving so the window never paints at an intermediate
        // screen position.
        apply_clip(hwnd, ClipRegion::Hidden, region_active);
        move_if_needed(hwnd, frame.x, frame.y);
    } else {
        // Move BEFORE expanding or clearing the clip region so the window never overlaps the
        // Top Bar or Dock between the two calls.
        move_if_needed(hwnd, frame.x, frame.y);
        apply_clip(hwnd, frame.clip, region_active);
    }
}

fn move_if_needed(hwnd: HWND, target_x: i32, target_y: i32) {
    let mut rect = RECT::default();
    // SAFETY: read-only bounds query followed by position-only `SetWindowPos` on Explorer's
    // overflow window without activating or resizing it.
    unsafe {
        if GetWindowRect(hwnd, &raw mut rect).is_err() {
            return;
        }
        if rect.left != target_x || rect.top != target_y {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                target_x,
                target_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

fn apply_clip(hwnd: HWND, clip: ClipRegion, region_active: &mut bool) {
    match clip {
        ClipRegion::None => {
            if *region_active {
                // SAFETY: clears any temporary window region so Explorer's native rounded
                // corners and DWM shadow are restored untouched.
                let _ = unsafe { SetWindowRgn(hwnd, None, true) };
                *region_active = false;
            }
        }
        ClipRegion::Hidden => {
            apply_rect_rgn(hwnd, 0, 0, 0, 0, region_active);
        }
        ClipRegion::Rect {
            left,
            top,
            right,
            bottom,
        } => {
            apply_rect_rgn(hwnd, left, top, right, bottom, region_active);
        }
    }
}

fn apply_rect_rgn(
    hwnd: HWND,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    region_active: &mut bool,
) {
    // SAFETY: creates a GDI rectangle region. Per Win32 contract, a non-zero `SetWindowRgn`
    // transfers ownership of `hrgn` to the system; on failure (`0`) we free `hrgn` explicitly.
    unsafe {
        let hrgn = CreateRectRgn(left, top, right, bottom);
        if hrgn.is_invalid() {
            return;
        }
        if SetWindowRgn(hwnd, Some(hrgn), true) != 0 {
            *region_active = true;
        } else {
            let _ = DeleteObject(hrgn.into());
        }
    }
}

fn window_size(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    // SAFETY: read-only bounds query on a window handle.
    if unsafe { GetWindowRect(hwnd, &raw mut rect) }.is_err() {
        return None;
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    (width > 0 && height > 0).then_some((width, height))
}

fn spawn_worker(courier: Courier) -> Option<Sender<InvokeJob>> {
    let (tx, rx) = mpsc::channel::<InvokeJob>();
    let spawned = thread::Builder::new()
        .name("flash-tray-uia".to_owned())
        .spawn(move || {
            // SAFETY: initializes COM MTA on this dedicated worker thread, paired with
            // `CoUninitialize` before the thread exits.
            let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            // SAFETY: creates the standard documented `CUIAutomation` in-proc COM object.
            let uia: Option<IUIAutomation> =
                unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
            while let Ok(job) = rx.recv() {
                let ok = uia.as_ref().is_some_and(invoke_chevron);
                if !ok && let Some(seq) = job.open_seq {
                    courier.deliver(Delivery::OverflowFailed(seq));
                }
            }
            drop(uia);
            if com_ok {
                // SAFETY: balanced with `CoInitializeEx` on this thread.
                unsafe { CoUninitialize() };
            }
        });
    spawned.ok().map(|_| tx)
}

fn invoke_chevron(uia: &IUIAutomation) -> bool {
    let Some(raw_tray) = taskbar::primary_hwnd() else {
        return false;
    };
    let tray_hwnd = HWND(raw_tray);
    if !is_responsive(tray_hwnd) {
        return false;
    }
    // Prefer Explorer's XAML content bridge child: it keeps the full UIA tree reachable even
    // while `Shell_TrayWnd` itself is hidden via `SW_HIDE`.
    // SAFETY: read-only child lookup with a static nul-terminated class name.
    let bridge = unsafe { FindWindowExW(Some(tray_hwnd), None, BRIDGE_CLASS, PCWSTR::null()) }
        .ok()
        .filter(|h| !h.is_invalid());

    let roots: [Option<HWND>; 2] = [bridge, Some(tray_hwnd)];
    for root_hwnd in roots.into_iter().flatten() {
        if let Some(chevron) = find_chevron(uia, root_hwnd) {
            // SAFETY: standard UIA InvokePattern invocation on Explorer's tray chevron.
            if let Ok(pattern) = unsafe {
                chevron.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            } {
                // SAFETY: `pattern` is a live COM `IUIAutomationInvokePattern` on this thread.
                if unsafe { pattern.Invoke() }.is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

fn find_chevron(uia: &IUIAutomation, root_hwnd: HWND) -> Option<IUIAutomationElement> {
    // SAFETY: documented UIA COM calls on a valid `IUIAutomation` instance.
    unsafe {
        let root = uia.ElementFromHandle(root_hwnd).ok()?;
        let class_val = VARIANT::from("SystemTray.NormalButton");
        let cond = uia
            .CreatePropertyCondition(UIA_ClassNamePropertyId, &class_val)
            .ok()?;
        let buttons = root.FindAll(TreeScope_Descendants, &cond).ok()?;
        let len = buttons.Length().ok()?;
        if len <= 0 {
            return None;
        }
        let walker = uia.RawViewWalker().ok();
        let mut fallback: Option<IUIAutomationElement> = None;
        for i in 0..len {
            let Ok(btn) = buttons.GetElement(i) else {
                continue;
            };
            if let Some(w) = &walker
                && has_chevron_glyph(w, &btn)
            {
                return Some(btn);
            }
            if fallback.is_none()
                && btn
                    .CurrentAutomationId()
                    .is_ok_and(|id| id == "SystemTrayIcon")
            {
                fallback = Some(btn);
            }
        }
        fallback
    }
}

unsafe fn has_chevron_glyph(
    walker: &windows::Win32::UI::Accessibility::IUIAutomationTreeWalker,
    button: &IUIAutomationElement,
) -> bool {
    // SAFETY: caller guarantees valid COM interfaces on this thread.
    let Ok(mut child) = (unsafe { walker.GetFirstChildElement(button) }) else {
        return false;
    };
    for _ in 0..8 {
        // SAFETY: valid UIA child element.
        if let Ok(name) = unsafe { child.CurrentName() }
            && is_chevron_glyph(&name.to_string())
        {
            return true;
        }
        // SAFETY: walking siblings of a live UIA element.
        let Ok(next) = (unsafe { walker.GetNextSiblingElement(&child) }) else {
            break;
        };
        child = next;
    }
    false
}

fn is_responsive(hwnd: HWND) -> bool {
    let mut result = 0usize;
    // SAFETY: WM_NULL carries no pointers; `result` is live for the call.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            EXPLORER_PROBE_MS,
            Some(&raw mut result),
        )
    };
    ok.0 != 0
}

fn explorer_pid() -> Option<u32> {
    let raw_tray = taskbar::primary_hwnd()?;
    let mut pid = 0u32;
    // SAFETY: `pid` is live for the call.
    let tid = unsafe { GetWindowThreadProcessId(HWND(raw_tray), Some(&raw mut pid)) };
    (tid != 0 && pid != 0).then_some(pid)
}

fn find_overflow_hwnd() -> Option<HWND> {
    // SAFETY: read-only top-level lookup with a static nul-terminated class name.
    let hwnd = unsafe { FindWindowExW(None, None, OVERFLOW_CLASS, PCWSTR::null()) }.ok()?;
    (!hwnd.is_invalid()).then_some(hwnd)
}

fn visible_overflow_hwnd() -> Option<HWND> {
    find_overflow_hwnd().filter(|&hwnd| {
        // SAFETY: read-only visibility query on a window handle.
        unsafe { IsWindowVisible(hwnd).as_bool() }
    })
}

fn is_overflow_visible() -> bool {
    visible_overflow_hwnd().is_some()
}

fn is_overflow_class(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut buf = [0u16; 64];
    // SAFETY: `buf` outlives the call and its length is passed.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let len = usize::try_from(n).unwrap_or(0);
    len == OVERFLOW_CLASS_STR.len()
        && buf[..len]
            .iter()
            .zip(OVERFLOW_CLASS_STR.encode_utf16())
            .all(|(&a, b)| a == b)
}
