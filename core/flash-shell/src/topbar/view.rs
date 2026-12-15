//! The top bar's window: a never-activated topmost strip across the top of the primary monitor
//! holding one floating glass bar, with its drawn foreground. The window region is the bar plus
//! its soft shadow, so the corners of the screen stay clickable.

use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::Result;

use crate::dock::system::Monitor;
use crate::dock::view::prepare;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::Fill;
use crate::ui;
use crate::units::{self, px, size};

/// The bar's height in DIPs.
pub const BAR_H: f32 = 32.0;
/// The gap above the bar.
pub const TOP: f32 = 4.0;
/// The gap at each side.
pub const SIDE: f32 = 8.0;
/// The window's height: the bar, its gap and room for its shadow.
pub const WINDOW_H: f32 = TOP + BAR_H + 8.0;
/// The strip a reserving bar keeps out of the work area.
pub const RESERVE_H: f32 = TOP + BAR_H + 4.0;
/// The bar's corner radius.
pub const RADIUS: f32 = 11.0;

/// The bar's window and visuals.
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
    pane: Pane,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    surface: IDCompositionSurface,
    shown: bool,
}

impl View {
    /// A hidden bar across the top of `monitor`.
    #[expect(
        clippy::many_single_char_names,
        reason = "drawing code names its corners"
    )]
    pub fn new(gfx: &Gfx, host: &Host, monitor: Monitor) -> Result<Self> {
        let scale = units::scale(monitor.dpi);
        let b = monitor.bounds;
        let w = u32::try_from(b.right - b.left).unwrap_or(1).max(1);
        let h = size(WINDOW_H * scale);
        let hwnd = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            WS_POPUP,
            None,
            0,
        )
        .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        prepare(hwnd);
        let layer = host.layer(hwnd)?;
        let mut pane = Pane::new(host, &layer)?;
        let (x, y, bw, bh) = bar_rect(units::fu(w), scale);
        pane.set_rect(x, y, bw, bh)?;
        // SAFETY: the topmost DirectComposition target of our own window.
        let (target, root, surface) = unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = gfx.dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            let surface = gfx.surface(w, h)?;
            root.SetContent(&surface)?;
            (target, root, surface)
        };
        let reach = 6.0 * scale;
        // SAFETY: placing our own (hidden) window and handing it its region (the system owns it on
        // success; otherwise it is deleted).
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                b.left,
                b.top,
                i32::try_from(w).unwrap_or(0),
                i32::try_from(h).unwrap_or(0),
                SWP_NOACTIVATE,
            );
            let r = px(RADIUS * scale * 2.0);
            let rgn = CreateRoundRectRgn(
                px(x - reach),
                0,
                px(x + bw + reach),
                px(y + bh + reach),
                r,
                r,
            );
            if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(rgn.0));
            }
        }
        Ok(Self {
            hwnd,
            monitor,
            scale,
            size: (w, h),
            _layer: layer,
            pane,
            _target: target,
            _root: root,
            surface,
            shown: false,
        })
    }

    /// The bar inside the window, `(x, y, w, h)` in pixels.
    #[must_use]
    pub fn bar(&self) -> (f32, f32, f32, f32) {
        bar_rect(units::fu(self.size.0), self.scale)
    }

    /// Applies the glass fill.
    pub fn set_style(&mut self, host: &Host, fill: Fill) -> Result<()> {
        self.pane
            .set_style(host, fill, self.scale, RADIUS * self.scale)
    }

    /// Moves the rim glint to the pointer (window pixels) at `strength`.
    pub fn set_glint(&self, x: f32, y: f32, strength: f32) {
        let (bx, by, _, _) = self.bar();
        let _ = self.pane.set_glint(x - bx, y - by, strength);
    }

    /// Redraws the foreground with `paint` and commits.
    pub fn paint<F>(&self, gfx: &Gfx, paint: F) -> Result<()>
    where
        F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
    {
        gfx::draw(&self.surface, self.size.0, self.size.1, paint)?;
        // SAFETY: committing the device's pending changes.
        unsafe { gfx.dcomp.Commit() }
    }

    /// Shows or hides the bar without activating it.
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
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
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
}

fn bar_rect(width: f32, scale: f32) -> (f32, f32, f32, f32) {
    let side = (SIDE * scale).round();
    (
        side,
        (TOP * scale).round(),
        (width - side * 2.0).max(1.0),
        (BAR_H * scale).round(),
    )
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
