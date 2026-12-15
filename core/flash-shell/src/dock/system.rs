//! What the dock reads from Windows: monitors with their work areas and DPI, the pointer, the
//! theme and transparency switches, and whether a fullscreen window is in front.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, WS_CAPTION, WS_EX_TOPMOST,
};
use windows::core::{BOOL, w};

/// One monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// Its handle.
    pub handle: isize,
    /// The whole screen rectangle.
    pub bounds: RECT,
    /// The work area (without the taskbar and app bars).
    pub work: RECT,
    /// Its effective DPI.
    pub dpi: u32,
    /// Whether it is the primary monitor.
    pub primary: bool,
}

impl Monitor {
    /// Whether `other` is the same screen at the same size and DPI; its work area may differ (an
    /// app bar such as the dock's own strip came or went), which moves nothing on a top-edge surface.
    #[must_use]
    pub fn same_screen(&self, other: &Self) -> bool {
        self.handle == other.handle && self.bounds == other.bounds && self.dpi == other.dpi
    }
}

/// Every monitor, primary first.
#[must_use]
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only runs during this call and writes to `list` through the pointer.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM((&raw mut list) as isize));
    }
    list.sort_by_key(|m| !m.primary);
    list
}

extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `Vec` passed to EnumDisplayMonitors above, alive for the call.
    let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    if let Some(m) = describe(monitor) {
        list.push(m);
    }
    BOOL(1)
}

fn describe(monitor: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(40),
        ..MONITORINFO::default()
    };
    // SAFETY: `info` is sized and outlives the call.
    if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
        return None;
    }
    let (mut x, mut y) = (96u32, 96u32);
    // SAFETY: plain query for a live monitor handle.
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y) };
    Some(Monitor {
        handle: monitor.0 as isize,
        bounds: info.rcMonitor,
        work: info.rcWork,
        dpi: x.max(48),
        // MONITORINFOF_PRIMARY.
        primary: info.dwFlags & 1 != 0,
    })
}

/// The pointer in screen pixels.
#[must_use]
pub fn cursor() -> POINT {
    let mut p = POINT::default();
    // SAFETY: `p` outlives the call.
    let _ = unsafe { GetCursorPos(&raw mut p) };
    p
}

/// The monitor under `p`.
#[must_use]
pub fn monitor_at(p: POINT) -> isize {
    // SAFETY: plain query.
    unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) }.0 as isize
}

fn dword(path: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: a DWORD read into `value` with its size given.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    status.is_ok().then_some(value)
}

/// Windows' "Transparency effects" switch (on when unreadable).
#[must_use]
pub fn transparency() -> bool {
    dword(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("EnableTransparency"),
    ) != Some(0)
}

/// Whether the system (taskbar) theme is dark.
#[must_use]
pub fn system_dark() -> bool {
    dword(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("SystemUsesLightTheme"),
    ) != Some(1)
}

/// The foreground window's handle (0: none).
#[must_use]
pub fn foreground() -> isize {
    // SAFETY: a plain query.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Whether the foreground window is topmost (the only kind that can cover the dock's window).
#[must_use]
pub fn foreground_topmost() -> bool {
    // SAFETY: plain queries; a stale or null handle reads as zero style bits.
    let ex = unsafe { GetWindowLongPtrW(GetForegroundWindow(), GWL_EXSTYLE) };
    ex & isize::try_from(WS_EX_TOPMOST.0).unwrap_or(0) != 0
}

/// The monitor `window` is on and whether it covers that monitor like a fullscreen app;
/// `None` for a hidden, cloaked, minimized or shell window.
fn covering(window: HWND) -> Option<(isize, bool)> {
    // SAFETY: plain queries on another window; a stale handle just fails.
    unsafe {
        if window.is_invalid()
            || !IsWindowVisible(window).as_bool()
            || IsIconic(window).as_bool()
            || is_shell(window)
            || cloaked(window)
        {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(window, &raw mut r).ok()?;
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let m = describe(monitor)?;
        let b = m.bounds;
        let covers =
            r.left <= b.left && r.top <= b.top && r.right >= b.right && r.bottom >= b.bottom;
        // A maximized window with a title bar covers the whole monitor too once the taskbar is
        // hidden, and its frame reaches past the edges; it is not a fullscreen app.
        let captioned = GetWindowLongPtrW(window, GWL_STYLE)
            & isize::try_from(WS_CAPTION.0).unwrap_or(0)
            == isize::try_from(WS_CAPTION.0).unwrap_or(0);
        let maximized = IsZoomed(window).as_bool() && captioned;
        Some((m.handle, covers && !maximized))
    }
}

/// The monitor handle a fullscreen foreground window covers, if any.
#[must_use]
pub fn fullscreen_monitor() -> Option<isize> {
    // SAFETY: plain query.
    let fg = unsafe { GetForegroundWindow() };
    covering(fg).and_then(|(m, full)| full.then_some(m))
}

/// The monitor the foreground window is on (0 when there is none).
#[must_use]
pub fn foreground_monitor() -> isize {
    // SAFETY: plain queries; a null window maps to the nearest monitor or 0.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return 0;
        }
        MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST).0 as isize
    }
}

/// Every monitor held by a fullscreen window: the foreground's, and each monitor whose frontmost
/// app window (`front_to_back`, in z-order) covers it.
#[must_use]
pub fn fullscreen_monitors(front_to_back: &[isize]) -> Vec<isize> {
    let z: Vec<(isize, bool)> = front_to_back
        .iter()
        .filter_map(|&h| covering(HWND(h as *mut _)))
        .collect();
    let mut full = super::model::fullscreen_monitors(&z);
    if let Some(m) = fullscreen_monitor()
        && !full.contains(&m)
    {
        full.push(m);
    }
    full
}

/// Whether DWM cloaks `hwnd` (other virtual desktop, suspended app).
#[must_use]
pub fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0u32;
    // SAFETY: a DWORD attribute read into `value`.
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut value).cast(), 4) };
    ok.is_ok() && value != 0
}

/// Whether `hwnd` is part of the shell (desktop, taskbar, Start), by class name.
#[must_use]
pub fn is_shell(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer outlives the call; its length is passed.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let class = String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0)]);
    matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "Flash.Shell.Surface"
    )
}

/// The intersection area of two rectangles (0 when apart).
#[must_use]
pub fn overlap(a: RECT, b: RECT) -> i64 {
    let w = i64::from(a.right.min(b.right)) - i64::from(a.left.max(b.left));
    let h = i64::from(a.bottom.min(b.bottom)) - i64::from(a.top.max(b.top));
    if w > 0 && h > 0 { w * h } else { 0 }
}
