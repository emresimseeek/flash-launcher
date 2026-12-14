//! The on-screen HUD shown while the volume or brightness changes from the bar: a compact glass
//! capsule near the bottom of the screen with the glyph, a level bar and the percentage. It never
//! takes the foreground and leaves by itself shortly after the last change.

use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, KillTimer, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetTimer,
    SetWindowPos, ShowWindow, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::Result;

use crate::dock::view::prepare;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::Fill;
use crate::ink::{self, Font, Glyph, SEMIBOLD, color, rect};
use crate::ui;
use crate::units::{self, size};

/// Hides the HUD after the last change.
pub const TIMER_HIDE: usize = 0x61;
const SHOW_MS: u32 = 1400;
const W: f32 = 260.0;
const H: f32 = 48.0;

/// The HUD.
pub struct Osd {
    /// Its window.
    pub hwnd: HWND,
    scale: f32,
    _layer: Layer,
    _pane: Pane,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    surface: IDCompositionSurface,
    size: (u32, u32),
}

impl Osd {
    /// A hidden HUD centred above the bottom of `work` (screen pixels).
    pub fn new(gfx: &Gfx, host: &Host, work: RECT, scale: f32, fill: Fill) -> Result<Self> {
        let (w, h) = (size(W * scale), size(H * scale));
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
        pane.set_style(host, fill, scale, units::fu(h) / 2.0)?;
        pane.set_rect(0.0, 0.0, units::fu(w), units::fu(h))?;
        // SAFETY: the topmost DirectComposition target of our own window.
        let (target, root, surface) = unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = gfx.dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            let surface = gfx.surface(w, h)?;
            root.SetContent(&surface)?;
            (target, root, surface)
        };
        let (wi, hi) = (i32::try_from(w).unwrap_or(0), i32::try_from(h).unwrap_or(0));
        let x = work.left + (work.right - work.left - wi) / 2;
        let y = work.bottom - hi - units::px(120.0 * scale);
        // SAFETY: placing our own (hidden) window.
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, wi, hi, SWP_NOACTIVATE);
        }
        Ok(Self {
            hwnd,
            scale,
            _layer: layer,
            _pane: pane,
            _target: target,
            _root: root,
            surface,
            size: (w, h),
        })
    }

    /// Shows `glyph` at `level` (0..1) and restarts the hide timer.
    #[expect(
        clippy::many_single_char_names,
        reason = "drawing code names its corners"
    )]
    pub fn show(&self, gfx: &Gfx, glyph: Glyph, level: f32, dark: bool) {
        let k = self.scale;
        let (w, h) = self.size;
        let ink_c = |a: f32| {
            if dark {
                color(244, 246, 250, a)
            } else {
                color(22, 24, 30, a)
            }
        };
        let _ = gfx::draw(&self.surface, w, h, |dc| {
            let (fw, fh) = (units::fu(w), units::fu(h));
            let mid = fh / 2.0;
            let g = 18.0 * k;
            ink::glyph(gfx, dc, glyph, (16.0 * k, mid - g / 2.0, g), ink_c(0.95))?;
            let f = Font {
                size: 13.0 * k,
                weight: SEMIBOLD,
                tabular: true,
            };
            let pct = ink::label(gfx, &crate::chips::model::percent(level), f, 60.0 * k)?;
            let px_right = fw - 16.0 * k;
            ink::text(
                dc,
                &pct,
                px_right - pct.width,
                mid - pct.height / 2.0,
                ink_c(0.95),
            )?;
            let (bl, br) = (46.0 * k, px_right - 52.0 * k);
            ink::fill(
                dc,
                rect(bl, mid - 3.0 * k, br, mid + 3.0 * k),
                3.0 * k,
                ink_c(0.18),
            )?;
            let end = bl + (br - bl) * level.clamp(0.0, 1.0);
            ink::fill(
                dc,
                rect(bl, mid - 3.0 * k, end, mid + 3.0 * k),
                3.0 * k,
                ink_c(0.95),
            )?;
            Ok(())
        });
        // SAFETY: committing, then showing our own window without activating it and arming the
        // one-shot hide timer.
        unsafe {
            let _ = gfx.dcomp.Commit();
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
            let _ = SetTimer(Some(self.hwnd), TIMER_HIDE, SHOW_MS, None);
        }
    }

    /// Hides the HUD (its timer fired).
    pub fn hide(&self) {
        // SAFETY: stopping our own timer and hiding our own window.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_HIDE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for Osd {
    fn drop(&mut self) {
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
