//! The island's window: a borderless, never-activated topmost popup at the top centre of the
//! primary monitor, as wide as the widest island plus its halo. The live glass pane, the ambient
//! glow and the drawn foreground all live in it; the window region follows the island (plus its
//! halo) so the screen around it stays clickable.

use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::Result;

use super::geometry;
use crate::dock::system::Monitor;
use crate::dock::view::prepare;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Glow, Host, Layer, Pane};
use crate::glass::math::Fill;
use crate::ui;
use crate::units::{self, px, size};

/// The island's window and visuals.
pub struct View {
    /// The window.
    pub hwnd: HWND,
    /// Its monitor.
    pub monitor: Monitor,
    /// Pixels per DIP.
    pub scale: f32,
    /// The window's size in pixels.
    pub size: (u32, u32),
    _layer: Layer,
    glow: Glow,
    pane: Pane,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    surface: IDCompositionSurface,
    region: Option<(i32, i32, i32, i32, i32)>,
    shown: bool,
}

impl View {
    /// A hidden island window on `monitor`.
    pub fn new(gfx: &Gfx, host: &Host, monitor: Monitor) -> Result<Self> {
        let scale = units::scale(monitor.dpi);
        let win = geometry::window();
        let (w, h) = (size(win.w * scale), size(win.h * scale));
        let hwnd = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            WS_POPUP,
            None,
            0,
        )
        .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        prepare(hwnd);
        let layer = host.layer(hwnd)?;
        let glow = layer.glow(host)?;
        let pane = Pane::new(host, &layer)?;
        // SAFETY: the topmost DirectComposition target of our own window.
        let (target, root, surface) = unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = gfx.dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            let surface = gfx.surface(w, h)?;
            root.SetContent(&surface)?;
            (target, root, surface)
        };
        let m = monitor.bounds;
        let left = m.left
            + px(geometry::center_in_span(
                units::f(m.right - m.left),
                units::fu(w),
            ));
        // SAFETY: placing our own window (still hidden).
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                left,
                m.top,
                i32::try_from(w).unwrap_or(0),
                i32::try_from(h).unwrap_or(0),
                SWP_NOACTIVATE,
            );
        }
        Ok(Self {
            hwnd,
            monitor,
            scale,
            size: (w, h),
            _layer: layer,
            glow,
            pane,
            _target: target,
            _root: root,
            surface,
            region: None,
            shown: false,
        })
    }

    /// Applies the glass fill.
    pub fn set_style(&mut self, host: &Host, fill: Fill) -> Result<()> {
        let r = geometry::COMPACT_H / 2.0 * self.scale;
        self.pane.set_style(host, fill, self.scale, r)
    }

    /// Places the island at `(x, y, w, h)` window pixels with corner `radius`, and the glow in
    /// `tone` at `strength` around it.
    #[expect(
        clippy::many_single_char_names,
        reason = "drawing code names its corners"
    )]
    pub fn set_shape(
        &mut self,
        (x, y, w, h): (f32, f32, f32, f32),
        radius: f32,
        tone: Option<crate::theme::Rgb>,
        strength: f32,
    ) -> Result<()> {
        self.pane.set_rect(x, y, w, h)?;
        self.pane.set_corner(radius)?;
        let halo = geometry::HALO * self.scale;
        let tone = tone.unwrap_or(crate::theme::PEARL);
        let s = if strength > 0.01 { strength } else { 0.0 };
        self.glow.set(
            (x - halo, y - halo * 0.5, w + halo * 2.0, h + halo * 1.5),
            tone,
            s,
        )?;
        // The region holds the island and, while it glows, the glow and shadow around it.
        let reach = if s > 0.0 { halo } else { halo * 0.6 };
        let key = (
            px(x - reach).max(0),
            0,
            px(x + w + reach),
            px(y + h + reach),
            px(radius * 2.0),
        );
        if self.region != Some(key) {
            self.region = Some(key);
            // SAFETY: the region is handed to the system on success (it then owns it), else deleted.
            unsafe {
                let rgn = CreateRoundRectRgn(key.0, key.1, key.2, key.3, key.4, key.4);
                if SetWindowRgn(self.hwnd, Some(rgn), true) == 0 {
                    let _ = DeleteObject(HGDIOBJ(rgn.0));
                }
            }
        }
        Ok(())
    }

    /// Redraws the foreground with `paint` (window pixels, cleared first) and commits.
    pub fn paint<F>(&self, gfx: &Gfx, paint: F) -> Result<()>
    where
        F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
    {
        gfx::draw(&self.surface, self.size.0, self.size.1, paint)?;
        // SAFETY: committing the device's pending changes.
        unsafe { gfx.dcomp.Commit() }
    }

    /// Shows (above every other topmost window) or hides the island, without activating it.
    pub fn show(&mut self, on: bool) {
        if on == self.shown {
            return;
        }
        self.shown = on;
        // SAFETY: showing or hiding our own window.
        unsafe {
            if on {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE
                        | SWP_SHOWWINDOW
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
                );
            } else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    /// Whether it is on screen.
    #[must_use]
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Puts the island back above other topmost windows (the bar, a newly topmost window).
    pub fn raise(&self) {
        if self.shown {
            // SAFETY: re-asserting our own window's place without moving or activating it.
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
                );
            }
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
