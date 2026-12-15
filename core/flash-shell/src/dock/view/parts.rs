//! The view's fixed pieces: the three-piece pill, the name tag, the click region, icon art and
//! the window's place and DWM setup.

#![expect(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "geometry code names its axes and corners"
)]

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetWindowPos,
};
use windows::core::Result;
use windows_numerics::Matrix3x2;

use super::super::config::Edge;
use super::super::glyphs;
use super::super::model::IconSource;
use super::super::paint;
use super::super::system::Monitor;
use super::{Art, Scene, View, art};
use crate::gfx::{self, Gfx};
use crate::glass::math;
use crate::icons::Image;
use crate::units::{fu, px};

impl View {
    pub(super) fn place_pill(&self, left: f32, top: f32, w: f32, h: f32) -> Result<()> {
        let Some((a, cap)) = &self.pill_art else {
            return Ok(());
        };
        let cap = *cap;
        let horizontal = self.edge.horizontal();
        let length = if horizontal { w } else { h };
        let middle = (length - cap * 2.0).max(0.0);
        // The art is painted for a horizontal pill; side docks turn it a quarter.
        let turn = |m: Matrix3x2| -> Matrix3x2 {
            if horizontal {
                m * Matrix3x2::translation(left, top)
            } else {
                m * Matrix3x2 {
                    M11: 0.0,
                    M12: 1.0,
                    M21: -1.0,
                    M22: 0.0,
                    M31: left + w,
                    M32: top,
                }
            }
        };
        let clip = |l: f32, r: f32| D2D_RECT_F {
            left: l,
            top: 0.0,
            right: r,
            bottom: a.h,
        };
        // SAFETY: setting properties of live visuals.
        unsafe {
            self.pill[0].v.SetClip2(&clip(0.0, cap))?;
            self.pill[1].v.SetClip2(&clip(cap, cap + 1.0))?;
            self.pill[2].v.SetClip2(&clip(cap + 1.0, a.w))?;
        }
        self.pill[0].place(&turn(Matrix3x2::identity()))?;
        self.pill[1].place(&turn(Matrix3x2 {
            M11: middle,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: cap - cap * middle,
            M32: 0.0,
        }))?;
        self.pill[2].place(&turn(Matrix3x2::translation(length - a.w, 0.0)))?;
        for p in &self.pill {
            p.show(length >= cap * 2.0)?;
        }
        Ok(())
    }

    pub(super) fn render_tag(&mut self, gfx: &Gfx, scene: &Scene, origin: f32) -> Result<()> {
        let Some((index, opacity)) = scene.tag else {
            return self.tag.show(false);
        };
        let (Some(item), Some(placed)) = (scene.items.get(index), scene.layout.slots.get(index))
        else {
            return self.tag.show(false);
        };
        if item.label.is_empty() || opacity <= 0.01 {
            return self.tag.show(false);
        }
        let dark = self.dark();
        let wanted = format!("{}|{}", item.label, dark);
        if self.tag_art.as_ref().is_none_or(|(k, _)| *k != wanted) {
            let label = paint::label(&gfx.dwrite, &item.label, self.scale)?;
            let h = (label.height + 11.0 * self.scale).round();
            let w = (label.width + 24.0 * self.scale).round().max(h * 1.6);
            let a = art(gfx, w, h, |dc| paint::tag(dc, &label, w, h, dark))?;
            self.tag.content(Some(&a.surface))?;
            self.tag_art = Some((wanted, a));
        }
        let Some((_, a)) = &self.tag_art else {
            return Ok(());
        };
        let m = self.metrics;
        let main = origin + placed.center;
        let hop = scene.poses.get(index).map_or(0.0, |p| p.lift.max(0.0));
        let above = m.margin + m.pad + m.icon * placed.scale + hop * m.icon + 9.0 * self.scale;
        let (tw, th) = (a.w, a.h);
        let (x, y) = match self.edge {
            Edge::Bottom => {
                let (cx, cy) = self.local(main, above);
                (cx - tw / 2.0, cy - th)
            }
            Edge::Left => {
                let (cx, cy) = self.local(main, above);
                (cx, cy - th / 2.0)
            }
            Edge::Right => {
                let (cx, cy) = self.local(main, above);
                (cx - tw, cy - th / 2.0)
            }
        };
        let x = x.clamp(
            4.0,
            (if self.edge.horizontal() {
                self.span
            } else {
                self.band
            } - tw
                - 4.0)
                .max(4.0),
        );
        self.tag
            .place(&Matrix3x2::translation(x.round(), y.round()))?;
        self.tag.opacity(opacity)?;
        self.tag.show(true)
    }

    // The window takes clicks only where the dock is: the pill and its shadow at rest, the whole
    // band while hovered, a thin strip at the edge while hidden.
    pub(super) fn set_region(&mut self, scene: &Scene, left: f32, top: f32, w: f32, h: f32) {
        let reach = (math::shadow_reach() * self.scale).ceil();
        let hidden = scene.slide > 0.98;
        let (l, t, r, b) = if hidden {
            let strip = (2.0 * self.scale).ceil().max(2.0);
            let (ex0, ey0) = self.local(self.origin(scene.layout.rest_length), 0.0);
            let (ex1, ey1) = self.local(
                self.origin(scene.layout.rest_length) + scene.layout.rest_length,
                strip,
            );
            (ex0.min(ex1), ey0.min(ey1), ex0.max(ex1), ey0.max(ey1))
        } else if scene.hovered
            || scene.dragged.is_some()
            || scene.animating
            || scene.badges.is_some()
            || scene.slide > 0.01
        {
            let (x0, y0) = self.local(0.0, 0.0);
            let (x1, y1) = self.local(self.span, self.band);
            (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
        } else {
            let (bx0, by0) = self.local(0.0, 0.0);
            let (bx1, by1) = self.local(self.span, self.band);
            let (minx, miny, maxx, maxy) = (bx0.min(bx1), by0.min(by1), bx0.max(bx1), by0.max(by1));
            (
                (left - reach).max(minx),
                (top - reach * 0.5).max(miny),
                (left + w + reach).min(maxx),
                (top + h + reach).min(maxy),
            )
        };
        let key = (px(l), px(t), px(r), px(b), hidden);
        if self.region == Some(key) {
            return;
        }
        self.region = Some(key);
        // SAFETY: the region is handed to the system on success (it then owns it), else deleted.
        unsafe {
            let rgn = CreateRectRgn(key.0, key.1, key.2, key.3);
            if hidden {
                // Keep a sliver of the pill area too so a drag can still find the dock.
                let extra = CreateRectRgn(key.0, key.1, key.0 + 1, key.1 + 1);
                let _ = CombineRgn(Some(rgn), Some(rgn), Some(extra), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(extra.0));
            }
            if SetWindowRgn(self.hwnd, Some(rgn), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(rgn.0));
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

/// Paints one icon at `size` pixels with room for its shadow; returns the art and that padding.
pub(super) fn icon_art(
    gfx: &Gfx,
    source: &IconSource,
    image: Option<&Image>,
    letter: char,
    size_px: f32,
    scale: f32,
    dark: bool,
) -> Result<(Art, f32)> {
    let pad = (4.0 * scale * (size_px / (44.0 * scale)).max(1.0)).ceil();
    let side = size_px + pad * 2.0;
    let a = art(gfx, side, side, |dc| match (source, image) {
        (IconSource::Stack, _) => paint::stack_glyph(dc, pad, pad, size_px),
        (IconSource::Button(b), _) => glyphs::shell_button(dc, pad, pad, size_px, *b, dark),
        (_, Some(img)) => {
            let bmp = gfx::bitmap(dc, img.width, img.height, &img.pixels, img.width * 4)?;
            paint::icon(
                dc,
                &bmp,
                (fu(img.width), fu(img.height)),
                (pad, pad, size_px),
            )
        }
        // Only until the shell's own Recycle Bin icon arrives, or when it cannot be read.
        (IconSource::RecycleBin(full), None) => paint::recycle_glyph(dc, pad, pad, size_px, *full),
        _ => paint::app_glyph(&gfx.dwrite, dc, pad, pad, size_px, letter),
    })?;
    Ok((a, pad))
}

/// The band's window rectangle (x, y, w, h) along `edge` of `m`'s work area, so a visible
/// taskbar or another app bar is never covered (a hidden taskbar gives its strip back).
pub(super) fn window_rect(m: &Monitor, edge: Edge, band: i32) -> (i32, i32, i32, i32) {
    let b = m.work;
    match edge {
        Edge::Bottom => (b.left, b.bottom - band, b.right - b.left, band),
        Edge::Left => (b.left, b.top, band, b.bottom - b.top),
        Edge::Right => (b.right - band, b.top, band, b.bottom - b.top),
    }
}

/// DWM setup for a composition-only window: host backdrop allowed, no corner rounding, no border.
pub fn prepare(hwnd: HWND) {
    let on: u32 = 1;
    let corner = DWMWCP_DONOTROUND;
    let none: u32 = 0xFFFF_FFFE;
    // SAFETY: each attribute gets a value of its documented size; failures leave the default.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const none).cast(), 4);
    }
}

impl View {
    /// Takes the window off the screen for a game or a fullscreen app, or puts it back. A hidden
    /// window is not composed and takes no part in the z-order, so the fullscreen app keeps the
    /// screen to itself.
    pub fn set_away(&mut self, away: bool) {
        if self.away == away {
            return;
        }
        self.away = away;
        // SetWindowPos rather than ShowWindow: SW_HIDE also activates another window.
        let show = if away { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        // SAFETY: showing or hiding our own window without moving, sizing, ordering or activating it.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                show | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            )
        };
    }

    /// Whether the window is hidden for a game or a fullscreen app.
    #[must_use]
    pub fn away(&self) -> bool {
        self.away
    }
}

impl View {
    /// Takes Flash's accent for the indicator of the app in front (`None`: warm pearl or ink).
    pub fn set_accent(&mut self, accent: Option<crate::theme::Rgb>) {
        if self.accent != accent {
            self.accent = accent;
            self.dots = None;
        }
    }
}
