//! The native taskbar through documented Win32 calls only: `FindWindowExW` for Explorer's
//! `Shell_TrayWnd` and every `Shell_SecondaryTrayWnd`, `ShowWindowAsync` and `SetWindowPos` to hide
//! and show them, `SHAppBarMessage` for the auto-hide state and the app bar strip, and the registered
//! `TaskbarCreated` message for Explorer restarts.
//!
//! Explorer can hang. Every `SHAppBarMessage` first asks the taskbar window for `WM_NULL` with
//! `SendMessageTimeoutW(SMTO_ABORTIFHUNG)`, so a hung Explorer costs at most the probe's timeout
//! and the call is skipped; shows and hides are posted (`ShowWindowAsync`, `SWP_ASYNCWINDOWPOS`),
//! never sent. A taskbar window is acted on only while its identity lease (the window and the
//! Explorer process that owns it) still holds.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, APPBARDATA,
    SHAppBarMessage,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW, GetMessageW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, MSG, RegisterClassW,
    RegisterWindowMessageW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_HIDE, SW_SHOWNA, SWP_ASYNCWINDOWPOS,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SendMessageTimeoutW, SetTimer, SetWindowPos, ShowWindowAsync, WM_NULL,
    WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::w;

use crate::appbar::{self, Edge, Rect, TrayIdentity};
use crate::recovery::TaskbarOps;
use crate::session::ShellEvent;

/// How long a hang probe waits for Explorer's taskbar to answer.
pub const PROBE_TIMEOUT_MS: u32 = 250;

/// How often the shell watcher checks the taskbar's identity, for an Explorer restart whose
/// `TaskbarCreated` broadcast it did not see.
const LEASE_POLL_MS: u32 = 2_000;

const PRIMARY: *const u16 = w!("Shell_TrayWnd");
const SECONDARY: *const u16 = w!("Shell_SecondaryTrayWnd");

/// One taskbar window and the Explorer process that owned it when it was found.
#[derive(Debug, Clone, Copy)]
struct Tray {
    hwnd: HWND,
    pid: u32,
}

impl Tray {
    fn identity(self) -> TrayIdentity {
        TrayIdentity {
            hwnd: self.hwnd as usize,
            pid: self.pid,
        }
    }

    /// Whether the window still exists and still belongs to the same Explorer.
    fn holds(self) -> bool {
        // SAFETY: IsWindow takes any handle value and only reads the window table.
        let alive = unsafe { IsWindow(self.hwnd) } != 0;
        alive && owner_pid(self.hwnd) == Some(self.pid)
    }

    fn visible(self) -> bool {
        // SAFETY: IsWindowVisible takes any handle value; an invalid one reads as not visible.
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }
}

fn owner_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: `pid` is a live u32 the call writes once; an invalid window returns 0 and leaves it.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    (thread != 0 && pid != 0).then_some(pid)
}

fn find(class: *const u16, after: HWND) -> HWND {
    // SAFETY: `class` is a nul-terminated UTF-16 literal from `w!`; a null parent searches the
    // top-level windows, and `after` is null or a window this loop found before.
    unsafe { FindWindowExW(null_mut(), after, class, null()) }
}

fn primary() -> Option<Tray> {
    let mine = std::process::id();
    let mut after: HWND = null_mut();
    // Skip any `Shell_TrayWnd` owned by this process (our tray proxy) so Explorer's real taskbar
    // is always targeted; bounded so a changing window list can never loop forever.
    for _ in 0..64 {
        let hwnd = find(PRIMARY, after);
        if hwnd.is_null() {
            return None;
        }
        if let Some(pid) = owner_pid(hwnd)
            && pid != mine
        {
            return Some(Tray { hwnd, pid });
        }
        after = hwnd;
    }
    None
}

/// Explorer's real primary taskbar window handle (never our own tray proxy).
#[must_use]
pub fn primary_hwnd() -> Option<HWND> {
    primary().map(|t| t.hwnd)
}

/// The primary taskbar and then every secondary one, each with its lease.
fn trays() -> Vec<Tray> {
    let mut out: Vec<Tray> = primary().into_iter().collect();
    let mut after: HWND = null_mut();
    // A bound, so a window list that keeps changing under the walk can never loop forever.
    for _ in 0..64 {
        let hwnd = find(SECONDARY, after);
        if hwnd.is_null() {
            break;
        }
        if let Some(pid) = owner_pid(hwnd) {
            out.push(Tray { hwnd, pid });
        }
        after = hwnd;
    }
    out
}

/// The primary taskbar's identity, `None` when Explorer's taskbar is not there.
#[must_use]
pub fn tray_identity() -> Option<TrayIdentity> {
    primary().map(Tray::identity)
}

/// Whether Explorer's taskbar thread answers within [`PROBE_TIMEOUT_MS`].
fn responsive(tray: Tray) -> bool {
    let mut result = 0usize;
    // SAFETY: WM_NULL carries no pointers; `result` is a live usize the call may write.
    let ok = unsafe {
        SendMessageTimeoutW(
            tray.hwnd,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            PROBE_TIMEOUT_MS,
            &raw mut result,
        )
    };
    ok != 0
}

fn appbar_data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: u32::try_from(size_of::<APPBARDATA>()).unwrap_or(u32::MAX),
        hWnd: hwnd,
        uCallbackMessage: 0,
        uEdge: 0,
        rc: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        lParam: 0,
    }
}

/// Sends one app bar message after the hang probe; `None` when the taskbar is missing or hung.
fn appbar_message(message: u32, data: &mut APPBARDATA) -> Option<usize> {
    let tray = primary()?;
    if !tray.holds() || !responsive(tray) {
        return None;
    }
    // SAFETY: `data` is a fully initialised APPBARDATA with cbSize set, alive for the call.
    Some(unsafe { SHAppBarMessage(message, data) })
}

/// The native taskbar of this session.
#[derive(Debug, Default)]
pub struct Win32Taskbar;

impl TaskbarOps for Win32Taskbar {
    fn read_state(&mut self) -> Option<u32> {
        let mut data = appbar_data(null_mut());
        appbar_message(ABM_GETSTATE, &mut data).and_then(|state| u32::try_from(state).ok())
    }

    fn write_state(&mut self, state: u32) -> bool {
        let Some(tray) = primary() else {
            return false;
        };
        let mut data = appbar_data(tray.hwnd);
        data.lParam = LPARAM::try_from(state).unwrap_or(0);
        if appbar_message(ABM_SETSTATE, &mut data).is_none() {
            return false;
        }
        // Since Windows 7 ABM_GETSTATE no longer reports ABS_ALWAYSONTOP, so only auto-hide verifies.
        self.read_state().is_some_and(|now| {
            now & crate::recovery::AUTO_HIDE == state & crate::recovery::AUTO_HIDE
        })
    }

    fn hide_all(&mut self) -> usize {
        let mut found = 0;
        for tray in trays() {
            if tray.holds() {
                // SAFETY: the lease holds, so `hwnd` is Explorer's taskbar; the call only posts.
                let _ = unsafe { ShowWindowAsync(tray.hwnd, SW_HIDE) };
                found += 1;
            }
        }
        found
    }

    fn show_all(&mut self) -> usize {
        let mut found = 0;
        for tray in trays() {
            if !tray.holds() {
                continue;
            }
            found += 1;
            // Only a hidden taskbar is touched, so a restore on a normal desktop changes nothing.
            if tray.visible() {
                continue;
            }
            // SAFETY: the lease holds; both calls post to Explorer's thread and never wait on it.
            unsafe {
                let _ = ShowWindowAsync(tray.hwnd, SW_SHOWNA);
                let _ = SetWindowPos(
                    tray.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOZORDER
                        | SWP_NOOWNERZORDER
                        | SWP_NOACTIVATE
                        | SWP_SHOWWINDOW
                        | SWP_FRAMECHANGED
                        | SWP_ASYNCWINDOWPOS,
                );
            }
        }
        found
    }

    fn all_visible(&mut self) -> Option<bool> {
        let all = trays();
        all.first()?;
        Some(all.iter().all(|t| t.visible()))
    }

    fn pause(&mut self, gap: Duration) {
        thread::sleep(gap);
    }
}

/// An app bar registration for one window: reserves a strip of the work area along one edge.
pub struct AppBar {
    hwnd: HWND,
    registered: bool,
}

impl AppBar {
    /// Registers `hwnd` as an app bar that hears from the shell through `callback_message`;
    /// `None` when Explorer refused, is missing or hangs.
    #[must_use]
    pub fn register(hwnd: HWND, callback_message: u32) -> Option<Self> {
        let mut data = appbar_data(hwnd);
        data.uCallbackMessage = callback_message;
        match appbar_message(ABM_NEW, &mut data) {
            Some(ok) if ok != 0 => Some(Self {
                hwnd,
                registered: true,
            }),
            _ => None,
        }
    }

    /// Reserves `thickness` pixels along `edge` of `monitor`: the strip is proposed, moved clear of
    /// other bars by the shell, settled to keep its thickness and committed. Returns the committed
    /// strip, `None` when Explorer is missing or hangs.
    pub fn place(&mut self, edge: Edge, monitor: Rect, thickness: i32) -> Option<Rect> {
        let mut data = appbar_data(self.hwnd);
        data.uEdge = edge.abe();
        data.rc = to_win(appbar::propose(edge, monitor, thickness));
        appbar_message(ABM_QUERYPOS, &mut data)?;
        data.rc = to_win(appbar::settle(edge, monitor, from_win(data.rc), thickness));
        appbar_message(ABM_SETPOS, &mut data)?;
        Some(from_win(data.rc))
    }

    /// Where the shell would put the strip now (`ABM_QUERYPOS`, settled), without committing it;
    /// `None` when Explorer is missing or hangs.
    #[must_use]
    pub fn query(&self, edge: Edge, monitor: Rect, thickness: i32) -> Option<Rect> {
        let mut data = appbar_data(self.hwnd);
        data.uEdge = edge.abe();
        data.rc = to_win(appbar::propose(edge, monitor, thickness));
        appbar_message(ABM_QUERYPOS, &mut data)?;
        Some(appbar::settle(edge, monitor, from_win(data.rc), thickness))
    }

    /// Gives the strip back: a zero-thickness strip first, so the work area grows back at once,
    /// then the registration is removed.
    pub fn release(&mut self, edge: Edge, monitor: Rect) {
        if !self.registered {
            return;
        }
        let _ = self.place(edge, monitor, 0);
        let mut data = appbar_data(self.hwnd);
        let _ = appbar_message(ABM_REMOVE, &mut data);
        self.registered = false;
    }
}

fn to_win(rc: Rect) -> RECT {
    RECT {
        left: rc.left,
        top: rc.top,
        right: rc.right,
        bottom: rc.bottom,
    }
}

fn from_win(rc: RECT) -> Rect {
    Rect {
        left: rc.left,
        top: rc.top,
        right: rc.right,
        bottom: rc.bottom,
    }
}

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static WATCH: std::cell::RefCell<Option<Watcher>> = const { std::cell::RefCell::new(None) };
}

struct Watcher {
    events: Sender<ShellEvent>,
    lease: Option<TrayIdentity>,
    // Whether any taskbar was on screen at the last look, and the hook on Explorer's window shows.
    any_shown: bool,
    shows: Option<(windows::Win32::UI::Accessibility::HWINEVENTHOOK, u32)>,
}

impl Watcher {
    fn notify_if_replaced(&mut self) {
        let now = tray_identity();
        if appbar::lease_change(self.lease, now).needs_reconcile() {
            let _ = self.events.send(ShellEvent::TaskbarCreated);
        }
        self.lease = now;
        self.follow_explorer();
        // The hook is the fast path; this look every poll catches a show it missed.
        self.look_at_trays();
    }

    // Reports a taskbar that came back on screen: Windows shows it again after some display,
    // DPI and Explorer changes even while it should stay hidden for the dock.
    fn look_at_trays(&mut self) {
        let shown = trays().iter().any(|t| t.visible());
        if shown && !self.any_shown {
            let _ = self.events.send(ShellEvent::TrayShown);
        }
        self.any_shown = shown;
    }

    // Hears window shows from Explorer's process only (the process that owns the taskbar).
    fn follow_explorer(&mut self) {
        use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
        use windows::Win32::UI::WindowsAndMessaging::{
            EVENT_OBJECT_SHOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
        };
        let pid = primary().map(|t| t.pid);
        if self.shows.map(|(_, p)| p) == pid {
            return;
        }
        if let Some((hook, _)) = self.shows.take() {
            // SAFETY: the hook was installed on this thread and is removed once.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        let Some(pid) = pid else {
            return;
        };
        // SAFETY: an out-of-context hook on this thread (it pumps messages) with a 'static
        // callback; it lives as long as the thread or until Explorer is replaced.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                Some(on_explorer_show),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if !hook.is_invalid() {
            self.shows = Some((hook, pid));
        }
    }
}

extern "system" fn on_explorer_show(
    _: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    _: u32,
    hwnd: windows::Win32::Foundation::HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != windows::Win32::UI::WindowsAndMessaging::OBJID_WINDOW.0 || child != 0 {
        return;
    }
    if !trays().iter().any(|t| t.hwnd == hwnd.0) {
        return;
    }
    let _ = WATCH.try_with(|w| {
        if let Ok(mut slot) = w.try_borrow_mut()
            && let Some(watcher) = slot.as_mut()
        {
            watcher.any_shown = true;
            let _ = watcher.events.send(ShellEvent::TrayShown);
        }
    });
}

/// Starts the shell watcher: a hidden top-level window on its own thread (broadcasts never reach
/// message-only windows) that reports `TaskbarCreated`, and an Explorer whose taskbar identity
/// changed, as [`ShellEvent::TaskbarCreated`]. Returns false when the window could not be made.
#[must_use]
pub fn spawn_shell_watcher(events: Sender<ShellEvent>) -> bool {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let spawned = thread::Builder::new()
        .name("flash-shell-watch".to_owned())
        .spawn(move || {
            let ok = create_watch_window(events);
            let _ = ready_tx.send(ok);
            if ok {
                pump();
            }
        });
    spawned.is_ok() && ready_rx.recv().unwrap_or(false)
}

fn create_watch_window(events: Sender<ShellEvent>) -> bool {
    // SAFETY: the name is a nul-terminated literal; the id is process-wide and never freed.
    let id = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    if id == 0 {
        return false;
    }
    TASKBAR_CREATED.store(id, Ordering::Relaxed);
    // SAFETY: a null module name asks for this executable's own module handle.
    let instance = unsafe { GetModuleHandleW(null()) };
    let class_name = w!("Flash.Shell.Watcher");
    let class = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(watch_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name,
    };
    // SAFETY: `class` is fully initialised and its strings are static literals.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        return false;
    }
    WATCH.with(|w| {
        *w.borrow_mut() = Some(Watcher {
            events,
            lease: tray_identity(),
            any_shown: true,
            shows: None,
        });
        if let Some(watcher) = w.borrow_mut().as_mut() {
            watcher.follow_explorer();
        }
    });
    // SAFETY: the class was registered above on this thread; the window is never shown (no
    // WS_VISIBLE), has no parent and no menu, and lives as long as this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            class_name,
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null::<c_void>(),
        )
    };
    if hwnd.is_null() {
        return false;
    }
    // SAFETY: `hwnd` was created on this thread; a null callback posts WM_TIMER to its queue.
    unsafe { SetTimer(hwnd, 1, LEASE_POLL_MS, None) != 0 }
}

fn pump() {
    // SAFETY: MSG is plain data; GetMessageW fills it before it is read.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `msg` is live; a null window takes every message of this thread.
        let got = unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) };
        if got == 0 || got == -1 {
            return;
        }
        // SAFETY: `msg` came from GetMessageW on this thread.
        unsafe { DispatchMessageW(&raw const msg) };
    }
}

unsafe extern "system" fn watch_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let created = TASKBAR_CREATED.load(Ordering::Relaxed);
    if (created != 0 && msg == created) || msg == WM_TIMER {
        let _ = WATCH.try_with(|w| {
            if let Ok(mut slot) = w.try_borrow_mut()
                && let Some(watcher) = slot.as_mut()
            {
                if msg == WM_TIMER {
                    watcher.notify_if_replaced();
                } else {
                    watcher.lease = tray_identity();
                    let _ = watcher.events.send(ShellEvent::TaskbarCreated);
                }
            }
        });
        return 0;
    }
    // SAFETY: every other message goes to the default procedure with its own arguments.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
#[path = "taskbar_tests.rs"]
mod tests;
