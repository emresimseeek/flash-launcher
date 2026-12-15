//! Peek: while the pointer rests on a preview card, that window is shown in place at full size
//! over a dimmed screen. Windows documents no call that starts its own taskbar peek, so this is
//! built from documented parts only: a topmost, never-activated veil window of ours on the
//! window's monitor, with a live DWM thumbnail of the window drawn 1:1 at its real position.
//! Nothing about the peeked window or any other window changes, so dropping the veil (or the
//! process dying) leaves the desktop exactly as it was.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual2};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowRect, HWND_TOPMOST, IsIconic, IsWindowVisible, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::Result;
use windows_numerics::Matrix3x2;

use crate::dock::view::prepare;
use crate::gfx::{self, Gfx};
use crate::ui;
use crate::units::f;

/// The veil is painted this small and stretched over the monitor.
const VEIL_PX: u32 = 8;

/// A peek on screen.
pub struct Peek {
    /// The veil window.
    pub hwnd: HWND,
    /// The peeked window.
    pub window: isize,
    thumb: isize,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
}

impl Peek {
    /// Peeks `window`, or does nothing for a minimized, hidden or vanished window.
    pub fn show(gfx: &Gfx, window: isize) -> Option<Self> {
        let source = HWND(window as *mut _);
        let mut r = RECT::default();
        let mut info = MONITORINFO {
            cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(40),
            ..MONITORINFO::default()
        };
        // SAFETY: plain queries on another window and its monitor; a stale handle fails.
        unsafe {
            if IsIconic(source).as_bool() || !IsWindowVisible(source).as_bool() {
                return None;
            }
            GetWindowRect(source, &raw mut r).ok()?;
            let monitor = MonitorFromWindow(source, MONITOR_DEFAULTTONEAREST);
            if !GetMonitorInfoW(monitor, &raw mut info).as_bool() {
                return None;
            }
        }
        let b = info.rcMonitor;
        let (w, h) = (b.right - b.left, b.bottom - b.top);
        let hwnd = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
            WS_POPUP,
            None,
            0,
        )?;
        prepare(hwnd);
        let built = Self::build(gfx, hwnd, (w, h));
        let Ok((target, root)) = built else {
            // SAFETY: destroying the window created above, once.
            let _ = unsafe { DestroyWindow(hwnd) };
            return None;
        };
        // SAFETY: a thumbnail of another top-level window into our own top-level window; it is
        // unregistered in Drop.
        let thumb = unsafe { DwmRegisterThumbnail(hwnd, source) }.unwrap_or(0);
        let peek = Self {
            hwnd,
            window,
            thumb,
            _target: target,
            _root: root,
        };
        if thumb != 0 {
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                // The whole window, drawn at its own size where it already is.
                rcDestination: RECT {
                    left: r.left - b.left,
                    top: r.top - b.top,
                    right: r.right - b.left,
                    bottom: r.bottom - b.top,
                },
                rcSource: RECT::default(),
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            // SAFETY: `props` is complete and outlives the call.
            let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &raw const props) };
        }
        // SAFETY: showing our own window on top without activating it.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                b.left,
                b.top,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        Some(peek)
    }

    fn build(
        gfx: &Gfx,
        hwnd: HWND,
        (w, h): (i32, i32),
    ) -> Result<(IDCompositionTarget, IDCompositionVisual2)> {
        let surface = gfx.surface(VEIL_PX, VEIL_PX)?;
        let side = f(i32::try_from(VEIL_PX).unwrap_or(8));
        gfx::draw(&surface, VEIL_PX, VEIL_PX, |dc| {
            super::paint::veil(dc, side, side)
        })?;
        // SAFETY: the composition tree of our own window.
        unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = gfx.dcomp.CreateVisual()?;
            root.SetContent(&surface)?;
            root.SetTransform2(&Matrix3x2 {
                M11: f(w) / side,
                M12: 0.0,
                M21: 0.0,
                M22: f(h) / side,
                M31: 0.0,
                M32: 0.0,
            })?;
            target.SetRoot(&root)?;
            gfx.dcomp.Commit()?;
            Ok((target, root))
        }
    }
}

impl Drop for Peek {
    fn drop(&mut self) {
        // SAFETY: the thumbnail was registered by this peek and is released once; then our own
        // window is destroyed once.
        unsafe {
            if self.thumb != 0 {
                let _ = DwmUnregisterThumbnail(self.thumb);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
