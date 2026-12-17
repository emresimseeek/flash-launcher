//! Win32 tray icon click dispatch: translates left, double and right clicks on tiles in the Glass
//! Tray Popover into the exact `NOTIFYICON_VERSION_4` or legacy callback messages each app expects,
//! right at the physical cursor coordinates.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetWindowThreadProcessId, IsWindow, PostMessageW, WM_CONTEXTMENU,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_USER,
};

use super::model::TrayIconData;

/// `NIN_SELECT` (`WM_USER + 0`, shellapi.h).
const NIN_SELECT: u32 = WM_USER;

/// Click interaction to forward to a tray icon's owning window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickKind {
    /// Single left-click.
    LeftClick,
    /// Double left-click.
    DoubleClick,
    /// Right-click (opens the app's native context menu at the cursor).
    RightClick,
}

/// Packs `(x, y)` screen coordinates into `WPARAM` for `NOTIFYICON_VERSION_4`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Win32 MAKEWPARAM packs signed 16-bit screen coordinates into low/high 16-bit halves"
)]
fn pack_xy(x: i32, y: i32) -> WPARAM {
    let lo = usize::from(x as i16 as u16);
    let hi = usize::from(y as i16 as u16);
    WPARAM((hi << 16) | lo)
}

/// Packs `(event, uid)` into `LPARAM` for `NOTIFYICON_VERSION_4`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Win32 MAKELPARAM packs 16-bit event and icon id into low/high 16-bit halves"
)]
fn make_lparam(event: u32, uid: u32) -> LPARAM {
    let lo = usize::from(event as u16);
    let hi = usize::from(uid as u16);
    LPARAM(((hi << 16) | lo) as isize)
}

/// Returns the live owning process ID of `icon`'s window, or `None` if the window handle is gone.
#[must_use]
pub fn owner_pid(icon: &TrayIconData) -> Option<u32> {
    if icon.key.hwnd == 0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "hwnd was sign-extended from a Win32 handle on this platform"
    )]
    let hwnd = HWND(icon.key.hwnd as usize as *mut _);
    // SAFETY: IsWindow only checks the OS window table; `pid` is live for the query.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
        (tid != 0 && pid != 0).then_some(pid)
    }
}

/// Dispatches `kind` to `icon`'s owning window at `screen_pos`. Returns `false` if the target
/// window is gone or has no callback message.
#[must_use]
pub fn send(icon: &TrayIconData, kind: ClickKind, screen_pos: (i32, i32)) -> bool {
    if icon.key.hwnd == 0 || icon.callback_message == 0 {
        return false;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "hwnd was sign-extended from a Win32 handle on this platform"
    )]
    let hwnd = HWND(icon.key.hwnd as usize as *mut _);
    // SAFETY: IsWindow only checks the OS window table.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return false;
    }

    if let Some(pid) = owner_pid(icon) {
        // SAFETY: AllowSetForegroundWindow permits the target app to raise its window or popup
        // menu in response to the user's click.
        let _ = unsafe { AllowSetForegroundWindow(pid) };
    }

    let cb = icon.callback_message;
    let uid = icon.key.uid;
    if icon.version >= 4 {
        let wp = pack_xy(screen_pos.0, screen_pos.1);
        let events: &[u32] = match kind {
            ClickKind::LeftClick => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
            ClickKind::DoubleClick => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
            ClickKind::RightClick => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        };
        for &ev in events {
            // SAFETY: posting to a validated window handle; non-blocking.
            let _ = unsafe { PostMessageW(Some(hwnd), cb, wp, make_lparam(ev, uid)) };
        }
    } else {
        let wp = WPARAM(uid as usize);
        let events: &[u32] = match kind {
            ClickKind::LeftClick => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
            ClickKind::DoubleClick => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
            ClickKind::RightClick => &[WM_RBUTTONDOWN, WM_RBUTTONUP],
        };
        for &ev in events {
            #[expect(
                clippy::cast_possible_wrap,
                reason = "legacy tray callback passes the message id directly in lParam"
            )]
            let lp = LPARAM(ev as isize);
            // SAFETY: posting to a validated window handle; non-blocking.
            let _ = unsafe { PostMessageW(Some(hwnd), cb, wp, lp) };
        }
    }
    true
}
