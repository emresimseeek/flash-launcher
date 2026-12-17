//! Native Windows 11 system tray overflow (`TopLevelWindowForOverflowXamlIsland`) anchoring
//! controller.
//!
//! The pure state machine ([`OverflowState`]) and chevron glyph matcher ([`is_chevron_glyph`])
//! build and are unit-tested on every OS. On Windows, [`NativeOverflow`] toggles Explorer's real
//! overflow flyout through UI Automation (`IUIAutomation` `InvokePattern` on the `SystemTray`
//! chevron inside `Shell_TrayWnd`'s XAML bridge — which works even while `Shell_TrayWnd` is hidden
//! via `ABS_AUTOHIDE` + `SW_HIDE`, without flashing the native taskbar), and instantaneously
//! anchors `TopLevelWindowForOverflowXamlIsland` beneath Flash's Top Bar `^` chip or above Flash's
//! Dock `^` button via an ephemeral `SetWinEventHook` + timer safety net.
//!
//! If UIA invocation fails or the native overflow window never appears within
//! [`OPEN_TIMEOUT_MS`], the caller cleanly falls back to the Glass System Tray Popover.

/// How long we wait for `TopLevelWindowForOverflowXamlIsland` to become visible after invoking
/// Explorer's chevron before falling back to the Glass System Tray Popover.
pub const OPEN_TIMEOUT_MS: u64 = 450;

/// How long after the native overflow window becomes visible we keep the ephemeral anchor hook
/// armed (catching any trailing layout/DPI location change from Explorer before unhooking cleanly).
pub const ANCHOR_SETTLE_MS: u64 = 350;

/// How long we ignore duplicate toggle-close requests while Windows 11's ~170 ms close fade-out
/// animation completes.
pub const CLOSE_DEBOUNCE_MS: u64 = 260;

/// Polling cadence in milliseconds while an open, settle or close transition is in flight.
/// Stopped immediately once [`OverflowState`] returns to idle.
pub const OVERFLOW_POLL_MS: u32 = 25;

/// Locale-independent Segoe Fluent Icons glyph check for Explorer's "Show Hidden Icons" chevron
/// button (`ChevronUpSmall`, `ChevronDownSmall`, `ChevronUp`, `ChevronDown`).
#[must_use]
pub fn is_chevron_glyph(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|ch| matches!(ch, '\u{E971}' | '\u{E972}' | '\u{E70E}' | '\u{E70D}'))
}

/// Decision returned by [`OverflowState::on_toggle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleDecision {
    /// Open native overflow and anchor it; `seq` correlates any asynchronous invoke failure.
    Open(u64),
    /// Toggle the currently visible native overflow closed.
    Close,
    /// A close fade-out animation is already in flight; ignore the duplicate click.
    Ignore,
}

/// Decision returned by [`OverflowState::on_tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickDecision {
    /// Keep the poll timer running and wait.
    KeepWaiting,
    /// Native overflow just became visible; anchor it now and keep settling briefly.
    AnchorNow,
    /// Native overflow is visible during settle; re-assert its anchored position if Explorer shifted it.
    EnsureAnchored,
    /// Native overflow failed to appear before [`OPEN_TIMEOUT_MS`]; disarm and fall back to Glass.
    FallbackToGlass,
    /// Transition finished; disarm the hook and stop the poll timer.
    Disarm,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Opening {
        seq: u64,
        started_ms: u64,
    },
    Settling {
        shown_ms: u64,
    },
    Closing {
        started_ms: u64,
    },
}

/// Pure transition state machine for anchoring Windows 11's native overflow flyout.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OverflowState {
    next_seq: u64,
    phase: Phase,
}

impl OverflowState {
    /// Whether any open, settle or close transition is currently active.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Computes what clicking the Top Bar or Dock `^` tray button should do.
    pub fn on_toggle(&mut self, now_ms: u64, currently_visible: bool) -> ToggleDecision {
        if let Phase::Closing { started_ms } = self.phase
            && currently_visible
            && now_ms.saturating_sub(started_ms) < CLOSE_DEBOUNCE_MS
        {
            return ToggleDecision::Ignore;
        }
        if currently_visible {
            self.phase = Phase::Closing { started_ms: now_ms };
            return ToggleDecision::Close;
        }
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        let seq = self.next_seq;
        self.phase = Phase::Opening {
            seq,
            started_ms: now_ms,
        };
        ToggleDecision::Open(seq)
    }

    /// Records that the ephemeral `WinEvent` hook already saw and anchored the window.
    pub fn on_hook_anchored(&mut self, now_ms: u64) {
        if matches!(self.phase, Phase::Opening { .. }) {
            self.phase = Phase::Settling { shown_ms: now_ms };
        }
    }

    /// Records that asynchronous UIA chevron invocation failed for `seq`.
    /// Returns `true` when `seq` matches the active `Opening` attempt and the caller should fall
    /// back to the Glass System Tray Popover immediately.
    pub fn on_invoke_failed(&mut self, seq: u64) -> bool {
        if matches!(self.phase, Phase::Opening { seq: active, .. } if active == seq) {
            self.phase = Phase::Idle;
            true
        } else {
            false
        }
    }

    /// Advances the active transition on a timer tick.
    pub fn on_tick(&mut self, now_ms: u64, currently_visible: bool) -> TickDecision {
        match self.phase {
            Phase::Idle => TickDecision::Disarm,
            Phase::Opening { started_ms, .. } => {
                if currently_visible {
                    self.phase = Phase::Settling { shown_ms: now_ms };
                    TickDecision::AnchorNow
                } else if now_ms.saturating_sub(started_ms) >= OPEN_TIMEOUT_MS {
                    self.phase = Phase::Idle;
                    TickDecision::FallbackToGlass
                } else {
                    TickDecision::KeepWaiting
                }
            }
            Phase::Settling { shown_ms } => {
                if !currently_visible || now_ms.saturating_sub(shown_ms) >= ANCHOR_SETTLE_MS {
                    self.phase = Phase::Idle;
                    TickDecision::Disarm
                } else {
                    TickDecision::EnsureAnchored
                }
            }
            Phase::Closing { started_ms } => {
                if !currently_visible || now_ms.saturating_sub(started_ms) >= CLOSE_DEBOUNCE_MS {
                    self.phase = Phase::Idle;
                    TickDecision::Disarm
                } else {
                    TickDecision::KeepWaiting
                }
            }
        }
    }

    /// Immediately resets to idle (for shutdown or explicit cancel).
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }
}

#[cfg(windows)]
pub use win::{NativeOverflow, ToggleOutcome};

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::sync::mpsc::{self, Sender};
    use std::thread;

    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, HWINEVENTHOOK, IUIAutomation, IUIAutomationElement,
        IUIAutomationInvokePattern, SetWinEventHook, TreeScope_Descendants,
        UIA_ClassNamePropertyId, UIA_InvokePatternId, UnhookWinEvent,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, FindWindowExW, GetClassNameW,
        GetWindowRect, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, OBJID_WINDOW,
        SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_NOACTIVATE, SWP_NOSIZE, SendMessageTimeoutW,
        SetWindowPos, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_NULL,
    };
    use windows::core::{PCWSTR, w};

    use super::{OVERFLOW_POLL_MS, OverflowState, TickDecision, ToggleDecision, is_chevron_glyph};
    use crate::taskbar;
    use crate::topbar::tray_popup::{TrayAnchor, popover_origin};
    use crate::ui::{self, Courier, Delivery};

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
        anchored: bool,
    }

    thread_local! {
        static HOOK_SLOT: RefCell<Option<HookSlot>> = const { RefCell::new(None) };
    }

    struct InvokeJob {
        /// `Some(seq)` for an Open attempt (reports failure back to the UI thread), `None` for Close.
        open_seq: Option<u64>,
    }

    /// UI-thread controller for triggering and anchoring Windows 11's native overflow flyout.
    pub struct NativeOverflow {
        state: OverflowState,
        timer_id: usize,
        pending_anchor: Option<TrayAnchor>,
        hook: Option<HWINEVENTHOOK>,
        worker_tx: Option<Sender<InvokeJob>>,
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
            }
        }

        /// Toggles Windows 11's native overflow flyout, anchoring it at `anchor` when opening.
        pub fn toggle(&mut self, control: HWND, now_ms: u64, anchor: TrayAnchor) -> ToggleOutcome {
            if self.worker_tx.is_none() {
                return ToggleOutcome::FallbackToGlass;
            }
            let visible = is_overflow_visible();
            match self.state.on_toggle(now_ms, visible) {
                ToggleDecision::Ignore => ToggleOutcome::Handled,
                ToggleDecision::Close => {
                    self.disarm_hook();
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
                    self.arm_hook(explorer_pid, anchor);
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
            ui::kill_timer(control, self.timer_id);
            anchor
        }

        /// Advances the open/settle/close poll timer. Returns `Some(anchor)` when the native
        /// overflow timed out and the caller should open the fallback Glass `TrayPopup`.
        pub fn on_timer(&mut self, control: HWND, now_ms: u64) -> Option<TrayAnchor> {
            let hook_anchored = HOOK_SLOT.with(|s| {
                s.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|slot| slot.anchored))
                    .unwrap_or(false)
            });
            if hook_anchored {
                self.state.on_hook_anchored(now_ms);
            }
            let visible = is_overflow_visible();
            match self.state.on_tick(now_ms, visible) {
                TickDecision::KeepWaiting => None,
                TickDecision::AnchorNow | TickDecision::EnsureAnchored => {
                    if let Some(anchor) = self.pending_anchor {
                        let _ = anchor_overflow_now(anchor);
                    }
                    None
                }
                TickDecision::FallbackToGlass => {
                    let anchor = self.pending_anchor.take();
                    self.disarm_hook();
                    ui::kill_timer(control, self.timer_id);
                    anchor
                }
                TickDecision::Disarm => {
                    self.disarm(control);
                    None
                }
            }
        }

        /// Disarms any active hook and timer immediately (safe on shutdown).
        pub fn disarm(&mut self, control: HWND) {
            self.state.reset();
            self.pending_anchor = None;
            self.disarm_hook();
            ui::kill_timer(control, self.timer_id);
        }

        fn arm_hook(&mut self, explorer_pid: u32, anchor: TrayAnchor) {
            self.disarm_hook();
            HOOK_SLOT.with(|slot| {
                *slot.borrow_mut() = Some(HookSlot {
                    anchor,
                    anchored: false,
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
                    *b = None;
                }
            });
        }
    }

    impl Drop for NativeOverflow {
        fn drop(&mut self) {
            self.disarm_hook();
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
        let _ = HOOK_SLOT.try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut()
                && let Some(active) = guard.as_mut()
                && position_hwnd(hwnd, active.anchor)
            {
                active.anchored = true;
            }
        });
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

    fn is_overflow_visible() -> bool {
        find_overflow_hwnd().is_some_and(|hwnd| {
            // SAFETY: read-only visibility query on a window handle.
            unsafe { IsWindowVisible(hwnd).as_bool() }
        })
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

    fn anchor_overflow_now(anchor: TrayAnchor) -> bool {
        find_overflow_hwnd().is_some_and(|hwnd| position_hwnd(hwnd, anchor))
    }

    fn position_hwnd(hwnd: HWND, anchor: TrayAnchor) -> bool {
        // SAFETY: read-only visibility and bounds queries on Explorer's overflow window.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return false;
            }
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &raw mut rect).is_err() {
                return false;
            }
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            if width <= 0 || height <= 0 {
                return false;
            }
            let work = anchor.work;
            let (target_x, target_y) = popover_origin(
                (anchor.x, anchor.y),
                (width, height),
                (work.left, work.top, work.right, work.bottom),
                anchor.scale,
                anchor.above,
            );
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
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chevron_glyph_matches_windows_11_segoe_fluent_icons_only() {
        assert!(is_chevron_glyph("\u{E971}"));
        assert!(is_chevron_glyph("\u{E972}"));
        assert!(is_chevron_glyph("\u{E70E}"));
        assert!(is_chevron_glyph("\u{E70D}"));
        assert!(!is_chevron_glyph(""));
        assert!(!is_chevron_glyph("\u{E839}")); // Network glyph
        assert!(!is_chevron_glyph("\u{E995}")); // Volume glyph
        assert!(!is_chevron_glyph("Show Hidden Icons"));
    }

    #[test]
    fn open_anchors_settles_and_disarms_cleanly() {
        let mut s = OverflowState::default();
        assert!(!s.is_busy());

        // Clicking while hidden starts opening.
        assert_eq!(s.on_toggle(1_000, false), ToggleDecision::Open(1));
        assert!(s.is_busy());

        // Still hidden within timeout -> keep waiting.
        assert_eq!(s.on_tick(1_100, false), TickDecision::KeepWaiting);

        // Window appears -> anchor now and enter settle window.
        assert_eq!(s.on_tick(1_120, true), TickDecision::AnchorNow);
        assert_eq!(
            s.on_tick(1_120 + ANCHOR_SETTLE_MS - 1, true),
            TickDecision::EnsureAnchored
        );

        // Settle expires -> disarm cleanly.
        assert_eq!(
            s.on_tick(1_120 + ANCHOR_SETTLE_MS, true),
            TickDecision::Disarm
        );
        assert!(!s.is_busy());
    }

    #[test]
    fn hook_anchor_transitions_opening_directly_into_settling() {
        let mut s = OverflowState::default();
        assert_eq!(s.on_toggle(500, false), ToggleDecision::Open(1));
        s.on_hook_anchored(520);
        assert_eq!(s.on_tick(550, true), TickDecision::EnsureAnchored);
        // If user dismisses early, disarm right away.
        assert_eq!(s.on_tick(600, false), TickDecision::Disarm);
        assert!(!s.is_busy());
    }

    #[test]
    fn falls_back_to_glass_on_timeout_or_matching_invoke_failure() {
        let mut s = OverflowState::default();
        assert_eq!(s.on_toggle(1_000, false), ToggleDecision::Open(1));
        // Stale sequence failure is ignored.
        assert!(!s.on_invoke_failed(99));
        assert!(s.is_busy());
        // Matching sequence failure triggers immediate fallback.
        assert!(s.on_invoke_failed(1));
        assert!(!s.is_busy());

        // Timeout without window showing also triggers fallback.
        assert_eq!(s.on_toggle(2_000, false), ToggleDecision::Open(2));
        assert_eq!(
            s.on_tick(2_000 + OPEN_TIMEOUT_MS - 1, false),
            TickDecision::KeepWaiting
        );
        assert_eq!(
            s.on_tick(2_000 + OPEN_TIMEOUT_MS, false),
            TickDecision::FallbackToGlass
        );
        assert!(!s.is_busy());
    }

    #[test]
    fn toggle_while_visible_closes_and_debounces_fade_out() {
        let mut s = OverflowState::default();
        assert_eq!(s.on_toggle(5_000, true), ToggleDecision::Close);
        // Rapid click during fade-out while still visible is ignored.
        assert_eq!(
            s.on_toggle(5_000 + CLOSE_DEBOUNCE_MS - 1, true),
            ToggleDecision::Ignore
        );
        // Once window finishes hiding, timer disarms and next click opens again.
        assert_eq!(s.on_tick(5_180, false), TickDecision::Disarm);
        assert!(!s.is_busy());
        assert_eq!(s.on_toggle(5_200, false), ToggleDecision::Open(1));
    }
}
