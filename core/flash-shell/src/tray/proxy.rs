//! Lightweight pure-Rust `Shell_TrayWnd` `WM_COPYDATA` proxy on its own Win32 message thread.
//!
//! Creates a hidden `0x0` topmost `Shell_TrayWnd` (with child `TrayNotifyWnd`) so
//! `Shell_NotifyIconW` resolves to it first, **unconditionally forwards** every `WM_COPYDATA` to
//! Explorer's real `Shell_TrayWnd` via `SendMessageTimeoutW` so the native tray stays 100% intact,
//! immediately decodes `HICON` pixels before `WM_COPYDATA` returns, and sends [`TrayUpdate`]s to
//! the UI thread via [`Courier`].

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::Path;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, GetWindowThreadProcessId, HICON, HWND_BROADCAST, HWND_TOPMOST, IsWindow, MSG,
    MSGFLT_ALLOW, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW,
    SendNotifyMessageW, SetWindowPos, TranslateMessage, UnregisterClassW, WM_APP, WM_COPYDATA,
    WM_DESTROY, WNDCLASSEXW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, PWSTR, w};

use super::model::{
    COPYDATA_TRAY_ICON, TrayBitmap, TrayCommand, TrayUpdate, normalize_tray_bitmap,
    parse_shelltraydata,
};
use crate::icon_res;
use crate::taskbar;
use crate::ui::{Courier, Delivery};

const CLASS_TRAY: PCWSTR = w!("Shell_TrayWnd");
const CLASS_NOTIFY: PCWSTR = w!("TrayNotifyWnd");
const WM_PROXY_STOP: u32 = WM_APP + 0x21;
const WM_PROXY_RAISE: u32 = WM_APP + 0x22;
const FORWARD_TIMEOUT_MS: u32 = 250;
/// Preferred resource extraction size when falling back to an executable's PE icon group.
const EXE_FALLBACK_ICON_PX: u32 = 32;

/// Win32 `COPYDATASTRUCT` (`winuser.h`) received via `WM_COPYDATA`.
#[repr(C)]
struct CopyDataStruct {
    kind: usize,
    size: u32,
    ptr: *const c_void,
}

struct ProxyState {
    courier: Courier,
    real_tray: Option<HWND>,
    self_hwnd: HWND,
}

thread_local! {
    static STATE: RefCell<Option<ProxyState>> = const { RefCell::new(None) };
}

/// Handle to the running `Shell_TrayWnd` proxy thread; dropping tears the window and thread down
/// cleanly.
pub struct TrayProxy {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl TrayProxy {
    /// Starts the proxy on its own Win32 message thread; returns `None` if window creation fails.
    #[must_use]
    pub fn start(courier: Courier) -> Option<Self> {
        let (ready_tx, ready_rx) = mpsc::channel::<Option<isize>>();
        let handle = thread::Builder::new()
            .name("flash-shell-tray-proxy".to_owned())
            .spawn(move || run_proxy(courier, &ready_tx))
            .ok()?;
        let hwnd = ready_rx.recv().ok().flatten()?;
        Some(Self {
            hwnd,
            thread: Some(handle),
        })
    }

    /// Re-asserts topmost Z-order so `FindWindowW("Shell_TrayWnd", NULL)` keeps resolving to our
    /// proxy first (e.g. after a native taskbar peek ends).
    pub fn reassert_topmost(&self) {
        if self.hwnd != 0 {
            let hwnd = HWND(self.hwnd as *mut _);
            // SAFETY: posting a private message to our own proxy window is non-blocking and safe.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_PROXY_RAISE, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl Drop for TrayProxy {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            let hwnd = HWND(self.hwnd as *mut _);
            // SAFETY: posting our shutdown message wakes the proxy thread to destroy its windows.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_PROXY_STOP, WPARAM(0), LPARAM(0)) };
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Checks whether a tray icon's owning window still exists.
#[must_use]
pub fn is_window_alive(hwnd: u64) -> bool {
    if hwnd == 0 {
        return false;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "hwnd was sign-extended from a Win32 handle on this platform"
    )]
    let h = HWND(hwnd as usize as *mut _);
    // SAFETY: IsWindow only inspects the OS window table.
    unsafe { IsWindow(Some(h)) }.as_bool()
}

fn run_proxy(courier: Courier, ready: &mpsc::Sender<Option<isize>>) {
    // SAFETY: null module handle asks for this executable's own instance.
    let Ok(instance) = (unsafe { GetModuleHandleW(None) }) else {
        let _ = ready.send(None);
        return;
    };

    let tray_cls = WNDCLASSEXW {
        cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(80),
        lpfnWndProc: Some(proxy_proc),
        hInstance: instance.into(),
        lpszClassName: CLASS_TRAY,
        ..WNDCLASSEXW::default()
    };
    let notify_cls = WNDCLASSEXW {
        cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(80),
        lpfnWndProc: Some(notify_proc),
        hInstance: instance.into(),
        lpszClassName: CLASS_NOTIFY,
        ..WNDCLASSEXW::default()
    };

    // SAFETY: complete class descriptors with static class names; if already registered from a
    // prior toggle, CreateWindowExW still succeeds.
    unsafe {
        let _ = RegisterClassExW(&raw const tray_cls);
        let _ = RegisterClassExW(&raw const notify_cls);
    }

    let real_tray = real_explorer_tray();
    // SAFETY: creating our own hidden 0x0 proxy window and its child on this thread.
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            CLASS_TRAY,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }) else {
        cleanup_classes(instance.into());
        let _ = ready.send(None);
        return;
    };

    // Child `TrayNotifyWnd` so shell helpers that walk `Shell_TrayWnd` -> `TrayNotifyWnd` find a
    // valid child structure.
    // SAFETY: child window of our own `hwnd` on this thread.
    let _ = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            CLASS_NOTIFY,
            w!(""),
            WS_CHILD,
            0,
            0,
            0,
            0,
            Some(hwnd),
            None,
            Some(instance.into()),
            None,
        )
    };

    STATE.with(|s| {
        *s.borrow_mut() = Some(ProxyState {
            courier,
            real_tray,
            self_hwnd: hwnd,
        });
    });

    // Allow `WM_COPYDATA` from any integrity level (including Low-integrity / AppContainer apps)
    // so UIPI never drops tray registrations before our proxy forwards them to Explorer.
    let _ = allow_copydata_through_uipi(hwnd);

    // Place at top of HWND_TOPMOST band so `FindWindowW("Shell_TrayWnd", NULL)` resolves here first.
    // SAFETY: positioning our own hidden 0x0 window without activating or resizing.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };

    // Ask already-running apps to re-register their tray icons asynchronously (never hangs).
    // SAFETY: static nul-terminated literal; SendNotifyMessageW is asynchronous.
    unsafe {
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        if created != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, created, WPARAM(0), LPARAM(0));
        }
    }

    let _ = ready.send(Some(hwnd.0 as isize));

    let mut msg = MSG::default();
    loop {
        // SAFETY: standard message loop on the thread that owns `hwnd`.
        let got = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
        if got.0 <= 0 {
            break;
        }
        // SAFETY: dispatching messages fetched on this thread.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    STATE.with(|s| {
        *s.borrow_mut() = None;
    });
    cleanup_classes(instance.into());
}

fn cleanup_classes(instance: windows::Win32::Foundation::HINSTANCE) {
    // SAFETY: unregistering our own process-local classes after their windows are destroyed.
    unsafe {
        let _ = UnregisterClassW(CLASS_NOTIFY, Some(instance));
        let _ = UnregisterClassW(CLASS_TRAY, Some(instance));
    }
}

fn real_explorer_tray() -> Option<HWND> {
    taskbar::primary_hwnd().map(HWND)
}

extern "system" fn notify_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: default window procedure for our hidden child `TrayNotifyWnd`.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

extern "system" fn proxy_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => handle_copydata(wp, lp),
        WM_PROXY_RAISE => {
            // SAFETY: keeping our own hidden 0x0 proxy window at HWND_TOPMOST without activating.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
            LRESULT(0)
        }
        WM_PROXY_STOP => {
            // SAFETY: destroying our own proxy window on its owning thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop once the proxy window is destroyed.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: default window procedure for all other messages.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn handle_copydata(wp: WPARAM, lp: LPARAM) -> LRESULT {
    // 1. Capture tray icon updates immediately while the caller's HICON is still alive.
    let update = if lp.0 != 0 {
        // SAFETY: for WM_COPYDATA, lParam points to a live COPYDATASTRUCT for the call's duration.
        let cds = unsafe { &*(lp.0 as *const CopyDataStruct) };
        if cds.kind == COPYDATA_TRAY_ICON && !cds.ptr.is_null() && cds.size > 0 {
            let len = usize::try_from(cds.size).unwrap_or(0);
            // SAFETY: `cds.ptr` points to `cds.size` readable bytes for this WM_COPYDATA call.
            let bytes = unsafe { std::slice::from_raw_parts(cds.ptr.cast::<u8>(), len) };
            parse_shelltraydata(bytes).map(capture_update)
        } else {
            None
        }
    } else {
        None
    };

    // 2. Always forward every WM_COPYDATA unchanged to Explorer's real `Shell_TrayWnd`.
    let mut forwarded_res = 0usize;
    let _ = STATE.try_with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut()
            && let Some(state) = guard.as_mut()
        {
            if let Some(upd) = update {
                state.courier.deliver(Delivery::Tray(upd));
            }
            let real = state
                .real_tray
                // SAFETY: IsWindow checks whether the cached Explorer handle is still valid.
                .filter(|&h| h != state.self_hwnd && unsafe { IsWindow(Some(h)) }.as_bool())
                .or_else(|| {
                    let found = real_explorer_tray().filter(|&h| h != state.self_hwnd);
                    state.real_tray = found;
                    found
                });
            if let Some(target) = real {
                // SAFETY: forwarding the live WM_COPYDATA payload to Explorer with a bounded
                // timeout so a hung Explorer can never stall callers or this thread.
                let _ = unsafe {
                    SendMessageTimeoutW(
                        target,
                        WM_COPYDATA,
                        wp,
                        lp,
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        FORWARD_TIMEOUT_MS,
                        Some(&raw mut forwarded_res),
                    )
                };
            }
        }
    });

    #[expect(
        clippy::cast_possible_wrap,
        reason = "LRESULT carries the pointer-sized return value from Explorer's WM_COPYDATA"
    )]
    LRESULT(forwarded_res as isize)
}

fn capture_update(command: TrayCommand) -> TrayUpdate {
    let (bitmap, fallback_name) = match &command {
        TrayCommand::Add(p) | TrayCommand::Modify(p) => {
            let exe = process_exe_path(p.key.hwnd);
            let name = exe.as_deref().and_then(exe_display_name);
            let bmp = match p.hicon {
                Some(h) if h != 0 => {
                    decode_hicon(h).or_else(|| exe.as_deref().and_then(decode_exe_icon))
                }
                _ if matches!(command, TrayCommand::Add(_)) => {
                    exe.as_deref().and_then(decode_exe_icon)
                }
                _ => None,
            };
            (bmp, name)
        }
        _ => (None, None),
    };
    TrayUpdate {
        command,
        bitmap,
        fallback_name,
    }
}

fn decode_hicon(raw: i64) -> Option<TrayBitmap> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "HICON handle was sign-extended from a Win32 handle on this platform"
    )]
    let hicon = HICON(raw as isize as *mut _);
    if hicon.is_invalid() {
        return None;
    }
    // SAFETY: `hicon` is owned by the calling app during this synchronous `WM_COPYDATA` call.
    let img = unsafe { icon_res::icon_pixels(hicon) }?;
    normalize_tray_bitmap(&img.pixels, img.width, img.height)
}

fn decode_exe_icon(exe_path: &str) -> Option<TrayBitmap> {
    let img = icon_res::from_resources(exe_path, 0, EXE_FALLBACK_ICON_PX)?;
    normalize_tray_bitmap(&img.pixels, img.width, img.height)
}

fn process_exe_path(hwnd: u64) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "hwnd was sign-extended from a Win32 handle on this platform"
    )]
    let h = HWND(hwnd as usize as *mut _);
    let mut pid = 0u32;
    // SAFETY: plain read-only query.
    let tid = unsafe { GetWindowThreadProcessId(h, Some(&raw mut pid)) };
    if tid == 0 || pid == 0 {
        return None;
    }
    // SAFETY: opens process with minimal query-only access and closes handle before returning.
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = u32::try_from(buf.len()).unwrap_or(512);
        let ok = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        )
        .is_ok();
        let _ = CloseHandle(proc);
        ok.then(|| String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0)]))
    }
}

fn allow_copydata_through_uipi(hwnd: HWND) -> bool {
    // SAFETY: configuring the UIPI message filter on a window handle returns an error for invalid
    // handles and never dereferences unmanaged memory when `pChangeFilterStruct` is `None`.
    unsafe { ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None) }.is_ok()
}

fn exe_display_name(path: &str) -> Option<String> {
    let stem = Path::new(path).file_stem()?.to_str()?.trim();
    if stem.is_empty() {
        return None;
    }
    Some(stem.to_owned())
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};

    use super::*;

    #[test]
    fn allow_copydata_through_uipi_succeeds_for_owned_window_and_rejects_null() {
        assert!(!allow_copydata_through_uipi(HWND::default()));

        // SAFETY: creating and immediately destroying a private message-only test window.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .expect("message-only test window");

        let allowed = allow_copydata_through_uipi(hwnd);
        // SAFETY: destroying the private test window created above.
        let _ = unsafe { DestroyWindow(hwnd) };
        assert!(allowed);
    }
}
