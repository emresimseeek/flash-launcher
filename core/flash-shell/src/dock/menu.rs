//! The dock's own glass menu: a small popup on the same live glass as the dock, with rows painted
//! once and a highlight that moves on hover (no repaint). It takes the foreground while open so
//! a click anywhere else, Esc or a lost activation closes it; arrows and Enter work too.

#![expect(
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one popup built in one place from its geometry"
)]

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionTarget, IDCompositionVisual2, IDCompositionVisual3,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Interface, Result};
use windows_numerics::Vector2;

use super::paint::{self, color, rounded};
use super::view::prepare;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::Fill;
use crate::ui::{self, ACTIVATES, Mouse};
use crate::units::{px, size};

/// One row of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The text (empty for a separator).
    pub label: String,
    /// What choosing it means to the caller.
    pub id: u32,
    /// A thin line instead of a row.
    pub separator: bool,
}

impl Entry {
    /// A row.
    #[must_use]
    pub fn row(label: &str, id: u32) -> Self {
        Self {
            label: label.to_owned(),
            id,
            separator: false,
        }
    }

    /// A separator.
    #[must_use]
    pub fn line() -> Self {
        Self {
            label: String::new(),
            id: 0,
            separator: true,
        }
    }
}

/// What a menu input did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do.
    Stay,
    /// Close without a choice.
    Dismiss,
    /// The row with this id was chosen.
    Chose(u32),
}

/// An open menu.
pub struct Menu {
    /// Its window.
    pub hwnd: HWND,
    entries: Vec<Entry>,
    rows: Vec<(f32, f32)>,
    hover: Option<usize>,
    _layer: Layer,
    _pane: Pane,
    _target: IDCompositionTarget,
    highlight: IDCompositionVisual3,
    _content: IDCompositionVisual2,
    pad: f32,
}

impl Menu {
    /// Opens `entries` near `anchor` (screen pixels), kept inside `work`, above it when `above`.
    pub fn open(
        gfx: &Gfx,
        host: &Host,
        entries: Vec<Entry>,
        anchor: POINT,
        work: RECT,
        above: bool,
        scale: f32,
        dark: bool,
        fill: Fill,
    ) -> Result<Self> {
        let row_h = (30.0 * scale).round();
        let sep_h = (9.0 * scale).round();
        let pad = (6.0 * scale).round();
        let mut labels = Vec::new();
        let mut width = 196.0 * scale;
        for e in &entries {
            if e.separator {
                labels.push(None);
            } else {
                let l = paint::label(&gfx.dwrite, &e.label, scale)?;
                width = width.max(l.width + 44.0 * scale);
                labels.push(Some(l));
            }
        }
        let width = width.ceil();
        let mut rows = Vec::new();
        let mut y = pad;
        for e in &entries {
            let h = if e.separator { sep_h } else { row_h };
            rows.push((y, y + h));
            y += h;
        }
        let height = (y + pad).ceil();
        let (w, h) = (px(width), px(height));
        let x = (anchor.x - w / 2).clamp(work.left + 4, (work.right - w - 4).max(work.left + 4));
        let top = if above { anchor.y - h } else { anchor.y };
        let top = top.clamp(work.top + 4, (work.bottom - h - 4).max(work.top + 4));
        let hwnd = ui::create_window(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            WS_POPUP,
            None,
            ACTIVATES,
        )
        .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        prepare(hwnd);
        let layer = host.layer(hwnd)?;
        let mut pane = Pane::new(host, &layer)?;
        let radius = (10.0 * scale).round();
        pane.set_style(host, fill, scale, radius)?;
        pane.set_rect(0.0, 0.0, width, height)?;
        // SAFETY: the topmost DirectComposition target of our own window.
        let (target, root) = unsafe {
            let target = gfx.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = gfx.dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            (target, root)
        };
        let (pw, ph) = (size(width), size(height));
        let surface = gfx.surface(pw, ph)?;
        gfx::draw(&surface, pw, ph, |dc| {
            let ink = paint_brush(
                dc,
                if dark {
                    color(242, 244, 248, 1.0)
                } else {
                    color(24, 26, 32, 1.0)
                },
            )?;
            let rule = paint_brush(
                dc,
                if dark {
                    color(255, 255, 255, 0.12)
                } else {
                    color(0, 0, 0, 0.10)
                },
            )?;
            let rim = paint_brush(
                dc,
                if dark {
                    color(255, 255, 255, 0.18)
                } else {
                    color(255, 255, 255, 0.8)
                },
            )?;
            let edge = paint_brush(
                dc,
                if dark {
                    color(0, 0, 0, 0.35)
                } else {
                    color(20, 30, 50, 0.14)
                },
            )?;
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                dc.DrawRoundedRectangle(
                    &rounded(0.5, 0.5, width - 0.5, height - 0.5, radius - 0.5),
                    &edge,
                    1.0,
                    None,
                );
                dc.DrawRoundedRectangle(
                    &rounded(1.5, 1.5, width - 1.5, height - 1.5, radius - 1.5),
                    &rim,
                    1.0,
                    None,
                );
                for ((label, &(t, b)), e) in labels.iter().zip(&rows).zip(&entries) {
                    if e.separator {
                        let mid = f32::midpoint(t, b).round() + 0.5;
                        dc.DrawLine(
                            Vector2::new(pad * 2.0, mid),
                            Vector2::new(width - pad * 2.0, mid),
                            &rule,
                            1.0,
                            None,
                        );
                    } else if let Some(l) = label {
                        dc.DrawTextLayout(
                            Vector2::new((18.0 * scale).round(), (t + (b - t - l.height) / 2.0).round()),
                            &l.layout,
                            &ink,
                            windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                    }
                }
            }
            Ok(())
        })?;
        let hl_w = width - pad * 2.0;
        let hl_surface = gfx.surface(size(hl_w), size(row_h))?;
        gfx::draw(&hl_surface, size(hl_w), size(row_h), |dc| {
            let b = paint_brush(
                dc,
                if dark {
                    color(255, 255, 255, 0.13)
                } else {
                    color(0, 0, 0, 0.07)
                },
            )?;
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe { dc.FillRoundedRectangle(&rounded(0.0, 0.0, hl_w, row_h, 6.0 * scale), &b) };
            Ok(())
        })?;
        // SAFETY: building the visual tree of our own window.
        let (content, highlight) = unsafe {
            let highlight = gfx.dcomp.CreateVisual()?;
            highlight.SetContent(&hl_surface)?;
            root.AddVisual(&highlight, true, None)?;
            let content = gfx.dcomp.CreateVisual()?;
            content.SetContent(&surface)?;
            root.AddVisual(&content, true, None)?;
            let h3: IDCompositionVisual3 = highlight.cast()?;
            h3.SetVisible(false)?;
            gfx.dcomp.Commit()?;
            (content, h3)
        };
        // SAFETY: showing our own window and giving it the foreground (the click allowed it).
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, top, w, h, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(Self {
            hwnd,
            entries,
            rows,
            hover: None,
            _layer: layer,
            _pane: pane,
            _target: target,
            highlight,
            _content: content,
            pad,
        })
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        self.rows
            .iter()
            .position(|&(t, b)| y >= t && y < b)
            .filter(|&i| !self.entries[i].separator)
    }

    fn set_hover(&mut self, gfx: &Gfx, hover: Option<usize>) {
        if self.hover == hover {
            return;
        }
        self.hover = hover;
        // SAFETY: setting properties of a live visual, then committing.
        unsafe {
            match hover.and_then(|i| self.rows.get(i)) {
                Some(&(t, _)) => {
                    let _ = self
                        .highlight
                        .SetTransform2(&windows_numerics::Matrix4x4::translation(self.pad, t, 0.0));
                    let _ = self.highlight.SetVisible(true);
                }
                None => {
                    let _ = self.highlight.SetVisible(false);
                }
            }
            let _ = gfx.dcomp.Commit();
        }
    }

    /// A pointer event in the menu's client pixels.
    pub fn on_mouse(&mut self, gfx: &Gfx, kind: Mouse, y: i32) -> Outcome {
        let row = self.row_at(crate::units::f(y));
        match kind {
            Mouse::Move => {
                self.set_hover(gfx, row);
                Outcome::Stay
            }
            Mouse::LeftUp | Mouse::RightUp => {
                row.map_or(Outcome::Stay, |i| Outcome::Chose(self.entries[i].id))
            }
            _ => Outcome::Stay,
        }
    }

    /// A key press.
    pub fn on_key(&mut self, gfx: &Gfx, vk: u32) -> Outcome {
        let rows: Vec<usize> = (0..self.entries.len())
            .filter(|&i| !self.entries[i].separator)
            .collect();
        let at = self.hover.and_then(|h| rows.iter().position(|&r| r == h));
        match vk {
            v if v == u32::from(VK_ESCAPE.0) => Outcome::Dismiss,
            v if v == u32::from(VK_RETURN.0) => self
                .hover
                .map_or(Outcome::Stay, |i| Outcome::Chose(self.entries[i].id)),
            v if v == u32::from(VK_DOWN.0) => {
                let next = at.map_or(0, |a| (a + 1) % rows.len().max(1));
                self.set_hover(gfx, rows.get(next).copied());
                Outcome::Stay
            }
            v if v == u32::from(VK_UP.0) => {
                let next = at.map_or(rows.len().saturating_sub(1), |a| {
                    (a + rows.len().max(1) - 1) % rows.len().max(1)
                });
                self.set_hover(gfx, rows.get(next).copied());
                Outcome::Stay
            }
            _ => Outcome::Stay,
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn paint_brush(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    c: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
) -> Result<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush> {
    // SAFETY: plain brush creation on a live context.
    unsafe { dc.CreateSolidColorBrush(&raw const c, None) }
}
