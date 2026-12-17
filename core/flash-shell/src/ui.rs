//! The helper's UI thread: one Win32 message loop that owns every shell window, the dispatcher
//! queue `Windows.UI.Composition` needs, and the GPU devices. Window procedures only queue
//! [`Event`]s (so nothing re-enters the dock while it is busy); the loop hands them to the dock,
//! then either renders frames paced by the compositor clock while something moves or sleeps in
//! `MsgWaitForMultipleObjectsEx` until the next message (no timer runs at rest).
//!
//! The protocol thread talks to it through [`UiHandle`]: commands in, protocol messages out.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA,
    GetWindowLongPtrW, HWND_MESSAGE, IDC_ARROW, KillTimer, LoadCursorW, MA_NOACTIVATE, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW,
    QS_ALLINPUT, RegisterClassExW, RegisterShellHookWindow, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW, SetTimer, SetWindowLongPtrW,
    TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NULL, WM_PAINT, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use crate::dock::config::ShellConfig;
use crate::ipc::HelperMessage;

/// `WM_MOUSELEAVE` (winuser.h), sent after `TrackMouseEvent(TME_LEAVE)`.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// The message other threads post to wake the loop.
pub const WM_WAKE: u32 = WM_APP + 1;
/// The app bar callback message of dock windows.
pub const WM_APPBAR: u32 = WM_APP + 2;

/// `HSHELL_FLASH` (`HSHELL_REDRAW | HSHELL_HIGHBIT`, winuser.h): a window flashes for attention.
const HSHELL_FLASH: usize = 0x8006;

/// The registered `SHELLHOOK` message, once a window asked for shell notifications (0: none).
static SHELL_HOOK: AtomicU32 = AtomicU32::new(0);

/// Arms a repeating Win32 timer on a UI-thread window.
pub fn set_timer(hwnd: HWND, id: usize, ms: u32) {
    // SAFETY: timer on a window owned by this UI thread.
    let _ = unsafe { SetTimer(Some(hwnd), id, ms, None) };
}

/// Stops a Win32 timer on a UI-thread window.
pub fn kill_timer(hwnd: HWND, id: usize) {
    // SAFETY: stopping a timer on a window owned by this UI thread (no-op if not armed).
    let _ = unsafe { KillTimer(Some(hwnd), id) };
}

/// Asks the shell to tell `hwnd` about windows that flash for attention (`RegisterShellHookWindow`).
pub fn hear_shell(hwnd: HWND) -> bool {
    // SAFETY: registering a message name and our own top-level window with the shell.
    unsafe {
        let message = RegisterWindowMessageW(w!("SHELLHOOK"));
        if message == 0 {
            return false;
        }
        SHELL_HOOK.store(message, Ordering::Release);
        RegisterShellHookWindow(hwnd).as_bool()
    }
}

/// What the protocol thread asks of the UI thread.
#[derive(Debug, Clone)]
pub enum Command {
    /// A new settings snapshot.
    Config(Box<ShellConfig>),
    /// Game mode on or off.
    GameMode(bool),
    /// An island activity update (see `island::activity`).
    Activity(serde_json::Value),
    /// Tear everything down and end the thread.
    Quit,
}

/// What the UI thread tells the protocol thread.
#[derive(Debug, Clone)]
pub enum Report {
    /// A protocol message to send to Flash.exe.
    Send(HelperMessage),
    /// The work-area strip the dock reserves now, in pixels (0: none).
    AppBar(u32),
    /// Whether the dock is on screen (the taskbar is only hidden while it is).
    DockShown(bool),
    /// The top surfaces on screen and how far below the top of the primary monitor they reach.
    Top(Vec<String>, u32),
    /// Starts (`true`) or ends (`false`) crash-safe native taskbar peek.
    TrayPeek(bool),
}

/// How the protocol thread reaches the UI thread.
#[derive(Clone)]
pub struct UiHandle {
    commands: Sender<Command>,
    wake: Arc<AtomicIsize>,
}

impl UiHandle {
    /// Queues `command` and wakes the loop.
    pub fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            wake(self.wake.load(Ordering::Acquire));
        }
    }

    /// Whether the UI thread answers a message within two seconds (true before it has a window).
    #[must_use]
    pub fn responsive(&self) -> bool {
        let raw = self.wake.load(Ordering::Acquire);
        if raw == 0 {
            return true;
        }
        let mut result = 0usize;
        // SAFETY: a synchronous no-op message with a timeout; a hung thread makes it return 0.
        let answered = unsafe {
            SendMessageTimeoutW(
                HWND(raw as *mut _),
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                2000,
                Some(&raw mut result),
            )
        };
        answered.0 != 0
    }
}

fn wake(raw: isize) {
    if raw != 0 {
        // SAFETY: posting to a window handle is safe even if the window is gone (the call fails).
        let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }
}

/// One input the loop hands to the dock.
#[derive(Debug, Clone)]
pub enum Event {
    /// A pointer event in client pixels.
    Mouse {
        /// The window.
        hwnd: HWND,
        /// What happened.
        kind: Mouse,
        /// Client x.
        x: i32,
        /// Client y.
        y: i32,
    },
    /// The pointer left the window.
    Leave(HWND),
    /// The window lost the pointer capture it held.
    CaptureLost(HWND),
    /// Files were dropped on the window.
    Drop(HWND, Vec<String>),
    /// The window's monitor DPI changed (new DPI, suggested rectangle).
    Dpi(HWND, u32, RECT),
    /// Monitors, the work area or a system setting changed.
    Display,
    /// A window timer fired.
    Timer(HWND, usize),
    /// The window was activated or deactivated.
    Activate(HWND, bool),
    /// A key went down.
    Key(HWND, u32),
    /// The system asked the window to close.
    Close(HWND),
    /// The shell's app bar notification.
    AppBar(HWND, u32),
    /// Top-level windows changed (from the tracker's `WinEvent` hooks).
    Shell(crate::dock::tracker::Change),
}

/// A pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    /// Moved.
    Move,
    /// Left button down.
    LeftDown,
    /// Left button up.
    LeftUp,
    /// Right button up.
    RightUp,
    /// Middle button up.
    MiddleUp,
    /// Wheel turned (delta).
    Wheel(i16),
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

/// Queues an event from this thread (window procedures and `WinEvent` hooks).
pub fn push(event: Event) {
    QUEUE.with(|q| {
        if let Ok(mut q) = q.try_borrow_mut() {
            // A dragged window reports a move per mouse report; one waiting move says it all.
            if coalesces(&event) && q.iter().any(|e| same_kind(e, &event)) {
                return;
            }
            q.push_back(event);
        }
    });
}

/// Whether a waiting copy of `event` makes it redundant.
fn coalesces(event: &Event) -> bool {
    matches!(
        event,
        Event::Shell(crate::dock::tracker::Change::Moved | crate::dock::tracker::Change::Windows)
    )
}

fn same_kind(a: &Event, b: &Event) -> bool {
    matches!((a, b), (Event::Shell(x), Event::Shell(y)) if x == y)
}

fn pop() -> Option<Event> {
    QUEUE.with(|q| q.try_borrow_mut().ok().and_then(|mut q| q.pop_front()))
}

/// The behaviour bits kept in each window's user data.
pub const ACTIVATES: isize = 1;

/// The window class every shell surface uses.
pub const CLASS: PCWSTR = w!("Flash.Shell.Surface");

/// What the dock (or any surface owner) must do for the loop.
pub trait Surfaces {
    /// Handles one command from the host; returns false to end the thread.
    fn command(&mut self, ui: &Ui, command: Command) -> bool;
    /// Handles one window event.
    fn event(&mut self, ui: &Ui, event: Event);
    /// Takes a result a worker thread delivered.
    fn deliver(&mut self, ui: &Ui, delivery: Delivery);
    /// Advances animations to `now`; returns whether another frame is needed.
    fn frame(&mut self, ui: &Ui, now: Instant) -> bool;
}

/// A result a worker thread hands back to the UI thread.
pub enum Delivery {
    /// A decoded icon.
    Icon(crate::icons::Loaded),
    /// Whether the Recycle Bin holds anything (`None`: unknown).
    Recycle(Option<bool>),
    /// A jump list read for an app id.
    Jump(String, Vec<crate::dock::jump::Entry>),
    /// A slow chip reading (brightness, notifications, the track's timeline).
    Chips(crate::chips::worker::Answer),
    /// A system tray update captured by the `Shell_TrayWnd` proxy.
    Tray(crate::tray::model::TrayUpdate),
    /// Asynchronous UIA invocation of Windows 11's native overflow chevron failed for this seq.
    OverflowFailed(u64),
}

/// A worker's way back to the UI thread.
#[derive(Clone)]
pub struct Courier {
    tx: Sender<Delivery>,
    wake: isize,
}

impl Courier {
    /// Hands `delivery` to the UI thread and wakes it.
    pub fn deliver(&self, delivery: Delivery) {
        if self.tx.send(delivery).is_ok() {
            wake(self.wake);
        }
    }
}

/// What the loop lends the surfaces.
pub struct Ui {
    /// Where reports for the protocol thread go.
    pub reports: Sender<Report>,
    /// The thread's message-only control window.
    pub control: HWND,
    /// How workers hand results back.
    pub courier: Courier,
    inbox: Receiver<Delivery>,
}

impl Ui {
    /// Sends a protocol message to Flash.exe.
    pub fn send(&self, message: HelperMessage) {
        let _ = self.reports.send(Report::Send(message));
    }
}

/// Starts the UI thread with surfaces made by `make` on that thread.
pub fn spawn<S, F>(reports: Sender<Report>, make: F) -> Option<UiHandle>
where
    S: Surfaces + 'static,
    F: FnOnce(&Ui) -> S + Send + 'static,
{
    let (commands, rx) = mpsc::channel::<Command>();
    let wake = Arc::new(AtomicIsize::new(0));
    let ready = Arc::clone(&wake);
    thread::Builder::new()
        .name("flash-shell-ui".to_owned())
        .spawn(move || run(&reports, &rx, &ready, make))
        .ok()?;
    Some(UiHandle { commands, wake })
}

fn run<S, F>(reports: &Sender<Report>, commands: &Receiver<Command>, wake: &AtomicIsize, make: F)
where
    S: Surfaces,
    F: FnOnce(&Ui) -> S,
{
    // SAFETY: called once at the start of this thread, before any COM or window use.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // The compositor needs a dispatcher queue on its thread; this thread pumps its messages.
    // SAFETY: plain creation; COM is already initialized on this thread.
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: u32::try_from(size_of::<DispatcherQueueOptions>()).unwrap_or(12),
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
    };
    if !register_class() {
        return;
    }
    let Some(control) = create_window(WINDOW_EX_STYLE(0), WINDOW_STYLE(0), Some(HWND_MESSAGE), 0)
    else {
        return;
    };
    wake.store(control.0 as isize, Ordering::Release);
    let (tx, inbox) = mpsc::channel();
    let ui = Ui {
        reports: reports.clone(),
        control,
        courier: Courier {
            tx,
            wake: control.0 as isize,
        },
        inbox,
    };
    let mut surfaces = make(&ui);
    let mut animating = false;
    loop {
        if !pump() {
            return;
        }
        while let Ok(command) = commands.try_recv() {
            if !surfaces.command(&ui, command) {
                return;
            }
            animating = true;
        }
        while let Ok(delivery) = ui.inbox.try_recv() {
            surfaces.deliver(&ui, delivery);
            animating = true;
        }
        while let Some(event) = pop() {
            // A window move only arms a timer; it never needs a frame of its own.
            let quiet = matches!(event, Event::Shell(crate::dock::tracker::Change::Moved));
            surfaces.event(&ui, event);
            animating |= !quiet;
        }
        if animating {
            animating = surfaces.frame(&ui, Instant::now());
        }
        if animating {
            // SAFETY: no handles; returns at the next compositor frame (or after 20 ms).
            let _ = unsafe { DCompositionWaitForCompositorClock(None, 20) };
        } else {
            // SAFETY: waits for any input or posted message; no handles are passed.
            let _ = unsafe {
                MsgWaitForMultipleObjectsEx(None, u32::MAX, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };
        }
    }
}

/// Dispatches every waiting message; false on `WM_QUIT`.
fn pump() -> bool {
    let mut msg = MSG::default();
    // SAFETY: `msg` outlives each call; messages are dispatched on the thread that owns them.
    unsafe {
        while PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
    true
}

fn register_class() -> bool {
    // SAFETY: the class structure is complete and its strings are static.
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return false;
        };
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(80),
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..WNDCLASSEXW::default()
        };
        RegisterClassExW(&raw const class) != 0
    }
}

#[must_use]
/// Creates a shell surface window of [`CLASS`] with `bits` (see [`ACTIVATES`]) in its user data.
pub fn create_window(
    ex: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
    parent: Option<HWND>,
    bits: isize,
) -> Option<HWND> {
    // SAFETY: the class is registered on this thread; the window belongs to it.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let hwnd = CreateWindowExW(
            ex,
            CLASS,
            w!(""),
            style,
            0,
            0,
            0,
            0,
            parent,
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, bits);
        Some(hwnd)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "LOWORD/HIWORD of a message parameter are signed 16-bit coordinates by definition"
)]
fn split(lp: LPARAM) -> (i32, i32) {
    let v = lp.0;
    (
        i32::from((v & 0xFFFF) as u16 as i16),
        i32::from(((v >> 16) & 0xFFFF) as u16 as i16),
    )
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "HIWORD of wParam is the 16-bit wheel delta and the DPI"
)]
fn high(wp: WPARAM) -> u16 {
    ((wp.0 >> 16) & 0xFFFF) as u16
}

extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mouse = |kind| {
        let (x, y) = split(lp);
        push(Event::Mouse { hwnd, kind, x, y });
        LRESULT(0)
    };
    match msg {
        WM_MOUSEACTIVATE => {
            // SAFETY: reading this window's own user data.
            let bits = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
            if bits & ACTIVATES == 0 {
                return LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or(3));
            }
            // SAFETY: default handling for this window's own message.
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or(24),
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `track` is complete and outlives the call.
            let _ = unsafe { TrackMouseEvent(&raw mut track) };
            mouse(Mouse::Move)
        }
        WM_MOUSELEAVE => {
            push(Event::Leave(hwnd));
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            push(Event::CaptureLost(hwnd));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => mouse(Mouse::LeftDown),
        WM_LBUTTONUP => mouse(Mouse::LeftUp),
        WM_RBUTTONUP => mouse(Mouse::RightUp),
        WM_MBUTTONUP => mouse(Mouse::MiddleUp),
        WM_MOUSEWHEEL => {
            // Wheel positions are in screen coordinates.
            let (x, y) = split(lp);
            let mut p = POINT { x, y };
            // SAFETY: converting a point for this window.
            let _ = unsafe { ScreenToClient(hwnd, &raw mut p) };
            push(Event::Mouse {
                hwnd,
                kind: Mouse::Wheel(high(wp).cast_signed()),
                x: p.x,
                y: p.y,
            });
            LRESULT(0)
        }
        WM_DROPFILES => {
            push(Event::Drop(hwnd, dropped(HDROP(wp.0 as *mut _))));
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // SAFETY: for WM_DPICHANGED, lParam points at the suggested RECT for this message.
            let rect = unsafe { *(lp.0 as *const RECT) };
            push(Event::Dpi(hwnd, u32::from(high(wp)), rect));
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            push(Event::Display);
            // SAFETY: default handling for this window's own message.
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_TIMER => {
            push(Event::Timer(hwnd, wp.0));
            LRESULT(0)
        }
        WM_ACTIVATE => {
            push(Event::Activate(hwnd, (wp.0 & 0xFFFF) != 0));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            push(Event::Key(hwnd, u32::try_from(wp.0).unwrap_or(0)));
            LRESULT(0)
        }
        WM_CLOSE => {
            push(Event::Close(hwnd));
            LRESULT(0)
        }
        WM_APPBAR => {
            push(Event::AppBar(hwnd, u32::try_from(wp.0).unwrap_or(0)));
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            // SAFETY: validating this window's own update region (composition draws it).
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_WAKE => LRESULT(0),
        m if m != 0 && m == SHELL_HOOK.load(Ordering::Acquire) => {
            if wp.0 == HSHELL_FLASH {
                push(Event::Shell(crate::dock::tracker::Change::Attention(lp.0)));
            }
            LRESULT(0)
        }
        // SAFETY: default handling for this window's own message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// The paths of a drop, read before the handle is released (they are used, never logged).
fn dropped(drop: HDROP) -> Vec<String> {
    let mut out = Vec::new();
    // SAFETY: `drop` comes from WM_DROPFILES and is released exactly once, at the end.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..count.min(64) {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            if got > 0 {
                out.push(String::from_utf16_lossy(&buf[..got]));
            }
        }
        DragFinish(drop);
    }
    out
}
