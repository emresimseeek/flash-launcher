//! A small glass popup under a chip: its detail card (rows of values, load bars, a slider, a
//! switch) or, without taking the foreground, its tooltip. A card takes the foreground so a click
//! anywhere else, Esc or a lost activation closes it; its slider and switch report back to the bar.

#![expect(
    clippy::many_single_char_names,
    reason = "drawing code names its corners"
)]

use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::Result;

use super::calendar::Month;
use super::card_rows;
use crate::dock::view::prepare;
use crate::gfx::{self, Gfx};
use crate::glass::engine::{Host, Layer, Pane};
use crate::glass::math::Fill;
use crate::ink::{self, Font, Glyph, REGULAR, SEMIBOLD, of, rect};
use crate::theme;
use crate::ui::{self, ACTIVATES, Mouse};
use crate::units::{self, px, size};

/// One row of a card.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// A heading.
    Title(String),
    /// A label and its value.
    Pair(String, String),
    /// A labelled load bar, 0..1.
    Bar(String, f32),
    /// A slider (0..1) with its glyph; `id` comes back in [`Outcome::Slider`].
    Slider(u32, Glyph, f32),
    /// A switch; `id` comes back in [`Outcome::Toggle`].
    Toggle(u32, String, bool),
    /// The live clock in large figures over the full date.
    Hero(String, String),
    /// Pill buttons side by side: (id, label, drawn in the accent); an id comes back in
    /// [`Outcome::Button`].
    Buttons(Vec<(u32, String, bool)>),
    /// A month grid with its paging buttons (their ids are `card_rows::MONTH_*`).
    Month(Month),
    /// A dim line of help text.
    Note(String),
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Self::Title(_) | Self::Bar(..) => 30.0,
            Self::Pair(..) | Self::Toggle(..) => 26.0,
            Self::Slider(..) => 36.0,
            Self::Hero(..) => card_rows::HERO_H,
            Self::Buttons(_) => card_rows::BUTTONS_H,
            Self::Month(_) => card_rows::MONTH_H,
            Self::Note(_) => card_rows::NOTE_H,
        }
    }
}

/// What an input on the card did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Nothing to report.
    Stay,
    /// A slider moved to this value.
    Slider(u32, f32),
    /// A switch was flipped.
    Toggle(u32),
    /// A button was pressed.
    Button(u32),
}

/// An open card or tooltip.
pub struct Card {
    /// Its window.
    pub hwnd: HWND,
    /// Which chip (or caller key) it belongs to.
    pub key: u32,
    rows: Vec<Row>,
    width: f32,
    scale: f32,
    dark: bool,
    dragging: Option<u32>,
    _layer: Layer,
    _pane: Pane,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    surface: IDCompositionSurface,
    size: (u32, u32),
}

const PAD: f32 = 14.0;

impl Card {
    /// Opens `rows` centred under `anchor` (screen pixels), kept inside `work`; a tooltip
    /// (`activate` false) never takes the foreground.
    #[expect(clippy::too_many_arguments, reason = "one popup built in one place")]
    pub fn open(
        gfx: &Gfx,
        host: &Host,
        key: u32,
        rows: Vec<Row>,
        (anchor, work): ((i32, i32), RECT),
        width: f32,
        (scale, dark, fill): (f32, bool, Fill),
        activate: bool,
    ) -> Result<Self> {
        let height = rows.iter().map(Row::height).sum::<f32>() + PAD * 2.0 - 6.0;
        let (w, h) = (size(width * scale), size(height * scale));
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
        let ex = if activate { ex } else { ex | WS_EX_NOACTIVATE };
        let hwnd = ui::create_window(ex, WS_POPUP, None, if activate { ACTIVATES } else { 0 })
            .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        prepare(hwnd);
        let layer = host.layer(hwnd)?;
        let mut pane = Pane::new(host, &layer)?;
        let radius = (12.0 * scale).round();
        pane.set_style(host, fill, scale, radius)?;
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
        let card = Self {
            hwnd,
            key,
            rows,
            width,
            scale,
            dark,
            dragging: None,
            _layer: layer,
            _pane: pane,
            _target: target,
            _root: root,
            surface,
            size: (w, h),
        };
        card.render(gfx)?;
        let (wi, hi) = (i32::try_from(w).unwrap_or(0), i32::try_from(h).unwrap_or(0));
        let x = (anchor.0 - wi / 2).clamp(work.left + 6, (work.right - wi - 6).max(work.left + 6));
        let y = anchor.1.clamp(work.top, (work.bottom - hi).max(work.top));
        // SAFETY: showing our own window; a card takes the foreground the click allowed it.
        unsafe {
            let flags = if activate {
                SWP_SHOWWINDOW
            } else {
                SWP_SHOWWINDOW | SWP_NOACTIVATE
            };
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, wi, hi, flags);
            if activate {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        Ok(card)
    }

    /// Replaces the rows (a fresh reading) and redraws; the size stays, so rows of another total
    /// height wait for the card to open again.
    pub fn update(&mut self, gfx: &Gfx, rows: Vec<Row>) {
        let same_height = (rows.iter().map(Row::height).sum::<f32>()
            - self.rows.iter().map(Row::height).sum::<f32>())
        .abs()
            < 0.5;
        if same_height && rows != self.rows {
            self.rows = rows;
            let _ = self.render(gfx);
        }
    }

    #[expect(clippy::too_many_lines, reason = "every row kind drawn in one place")]
    fn render(&self, gfx: &Gfx) -> Result<()> {
        let k = self.scale;
        let p = theme::palette(self.dark);
        let ink_c = |a: f32| of(p.text, a);
        let accent = of(p.accent, 1.0);
        let track = of(p.stroke, 1.0);
        // On a champagne track the knob is obsidian, so on and off read at a glance.
        let knob_on = of(theme::OBSIDIAN, 1.0);
        let knob_off = of(p.text_secondary, 1.0);
        let (w, h) = self.size;
        gfx::draw(&self.surface, w, h, |dc| {
            let width = units::fu(w);
            let mut y = PAD * k;
            let inner = width - PAD * 2.0 * k;
            let x = PAD * k;
            for row in &self.rows {
                let rh = row.height() * k;
                match row {
                    Row::Title(t) => {
                        let f = Font {
                            size: 14.0 * k,
                            weight: SEMIBOLD,
                            tabular: false,
                        };
                        let l = ink::label(gfx, t, f, inner)?;
                        ink::text(dc, &l, x, y + (rh - l.height) / 2.0 - 3.0 * k, ink_c(1.0))?;
                    }
                    Row::Pair(a, b) => {
                        let f = Font {
                            size: 12.5 * k,
                            weight: REGULAR,
                            tabular: true,
                        };
                        let la = ink::label(gfx, a, f, inner * 0.55)?;
                        ink::text(dc, &la, x, y + (rh - la.height) / 2.0, ink_c(0.66))?;
                        let lb = ink::label(
                            gfx,
                            b,
                            Font {
                                weight: SEMIBOLD,
                                ..f
                            },
                            inner * 0.6,
                        )?;
                        ink::text(
                            dc,
                            &lb,
                            x + inner - lb.width,
                            y + (rh - lb.height) / 2.0,
                            ink_c(0.95),
                        )?;
                    }
                    Row::Bar(a, v) => {
                        let f = Font {
                            size: 12.0 * k,
                            weight: REGULAR,
                            tabular: true,
                        };
                        let la = ink::label(gfx, a, f, inner * 0.6)?;
                        ink::text(dc, &la, x, y, ink_c(0.7))?;
                        let pct =
                            ink::label(gfx, &crate::chips::model::percent(*v), f, inner * 0.4)?;
                        ink::text(dc, &pct, x + inner - pct.width, y, ink_c(0.92))?;
                        let by = y + la.height + 4.0 * k;
                        ink::fill(dc, rect(x, by, x + inner, by + 5.0 * k), 2.5 * k, track)?;
                        let tint = if *v > 0.85 {
                            of(theme::DANGER, 1.0)
                        } else {
                            accent
                        };
                        ink::fill(
                            dc,
                            rect(x, by, x + inner * v.clamp(0.0, 1.0), by + 5.0 * k),
                            2.5 * k,
                            tint,
                        )?;
                    }
                    Row::Slider(_, g, v) => {
                        let gs = 16.0 * k;
                        let mid = y + rh / 2.0;
                        ink::glyph(gfx, dc, *g, (x, mid - gs / 2.0, gs), ink_c(0.9))?;
                        let (sx, sw) = slider_span(x, inner, k);
                        ink::fill(
                            dc,
                            rect(sx, mid - 3.0 * k, sx + sw, mid + 3.0 * k),
                            3.0 * k,
                            track,
                        )?;
                        let end = sx + sw * v.clamp(0.0, 1.0);
                        ink::fill(
                            dc,
                            rect(sx, mid - 3.0 * k, end, mid + 3.0 * k),
                            3.0 * k,
                            accent,
                        )?;
                        ink::dot(dc, end, mid, 8.0 * k, of(theme::GLINT, 1.0))?;
                    }
                    Row::Toggle(_, label, on) => {
                        let f = Font {
                            size: 12.5 * k,
                            weight: REGULAR,
                            tabular: false,
                        };
                        let l = ink::label(gfx, label, f, inner * 0.7)?;
                        ink::text(dc, &l, x, y + (rh - l.height) / 2.0, ink_c(0.9))?;
                        let (tw, th) = (34.0 * k, 18.0 * k);
                        let (tx, ty) = (x + inner - tw, y + (rh - th) / 2.0);
                        let back = if *on { accent } else { track };
                        ink::fill(dc, rect(tx, ty, tx + tw, ty + th), th / 2.0, back)?;
                        let kx = if *on {
                            tx + tw - th / 2.0
                        } else {
                            tx + th / 2.0
                        };
                        let knob = if *on { knob_on } else { knob_off };
                        ink::dot(dc, kx, ty + th / 2.0, th / 2.0 - 2.0 * k, knob)?;
                    }
                    Row::Hero(time, date) => {
                        card_rows::hero(gfx, dc, (x, y, inner, k), (time, date), p)?;
                    }
                    Row::Buttons(items) => card_rows::buttons(gfx, dc, (x, y, inner, k), items, p)?,
                    Row::Month(m) => card_rows::month(gfx, dc, (x, y, inner, k), m, p)?,
                    Row::Note(t) => card_rows::note(gfx, dc, (x, y, inner, k), t, p)?,
                }
                y += rh;
            }
            let rim = if self.dark {
                of(p.overlay, 1.0)
            } else {
                of(p.sheen, 0.7)
            };
            let b = ink::brush(dc, rim)?;
            let r = 12.0 * k;
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                dc.DrawRoundedRectangle(
                    &ink::rounded(0.5, 0.5, width - 0.5, units::fu(h) - 0.5, r - 0.5),
                    &b,
                    1.0,
                    None,
                );
            }
            Ok(())
        })?;
        // SAFETY: committing the device's pending changes.
        unsafe { gfx.dcomp.Commit() }
    }

    fn row_at(&self, y: f32) -> Option<(usize, f32)> {
        let mut top = PAD * self.scale;
        for (i, r) in self.rows.iter().enumerate() {
            let h = r.height() * self.scale;
            if y >= top && y < top + h {
                return Some((i, top));
            }
            top += h;
        }
        None
    }

    fn inner(&self) -> (f32, f32) {
        let k = self.scale;
        (PAD * k, self.width * k - PAD * 2.0 * k)
    }

    fn slider_value(&self, x: f32) -> f32 {
        let k = self.scale;
        let inner = self.width * k - PAD * 2.0 * k;
        let (sx, sw) = slider_span(PAD * k, inner, k);
        ((x - sx) / sw.max(1.0)).clamp(0.0, 1.0)
    }

    /// A pointer event in the card's pixels.
    pub fn on_mouse(&mut self, kind: Mouse, x: i32, y: i32) -> Outcome {
        let (fx, fy) = (units::f(x), units::f(y));
        match kind {
            Mouse::LeftDown => match self.row_at(fy) {
                Some((i, _)) => match self.rows[i] {
                    Row::Slider(id, ..) => {
                        self.dragging = Some(id);
                        // SAFETY: capturing pointer moves on our own popup window while dragging.
                        let _ = unsafe { SetCapture(self.hwnd) };
                        Outcome::Slider(id, self.slider_value(fx))
                    }
                    Row::Toggle(id, ..) => Outcome::Toggle(id),
                    Row::Buttons(ref items) => {
                        let ids: Vec<u32> = items.iter().map(|b| b.0).collect();
                        let (x, inner) = self.inner();
                        card_rows::button_hit(&ids, x, inner, fx, self.scale)
                            .map_or(Outcome::Stay, Outcome::Button)
                    }
                    Row::Month(_) => {
                        let (x, inner) = self.inner();
                        let top = self.row_at(fy).map_or(0.0, |r| r.1);
                        card_rows::month_hit(x, inner, fx, fy - top, self.scale)
                            .map_or(Outcome::Stay, Outcome::Button)
                    }
                    _ => Outcome::Stay,
                },
                None => Outcome::Stay,
            },
            Mouse::Move => self.dragging.map_or(Outcome::Stay, |id| {
                Outcome::Slider(id, self.slider_value(fx))
            }),
            Mouse::LeftUp => {
                if self.dragging.take().is_some() {
                    // SAFETY: releasing pointer capture acquired on LeftDown.
                    let _ = unsafe { ReleaseCapture() };
                }
                Outcome::Stay
            }
            Mouse::Wheel(delta) => {
                let slider = self.rows.iter().find_map(|r| match r {
                    Row::Slider(id, _, v) => Some((*id, *v)),
                    _ => None,
                });
                slider.map_or(Outcome::Stay, |(id, v)| {
                    Outcome::Slider(id, crate::chips::model::wheel(v, delta))
                })
            }
            _ => Outcome::Stay,
        }
    }

    /// Clears active slider drag state if another window takes pointer capture.
    pub fn on_capture_lost(&mut self) {
        self.dragging = None;
    }
}

fn slider_span(x: f32, inner: f32, k: f32) -> (f32, f32) {
    let start = x + 28.0 * k;
    (start, (inner - 36.0 * k).max(10.0))
}

impl Drop for Card {
    fn drop(&mut self) {
        if self.dragging.take().is_some() {
            // SAFETY: releasing pointer capture before destroying our own window.
            let _ = unsafe { ReleaseCapture() };
        }
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Where a card under the chip spanning `(left, right)` at `bottom` (screen pixels) anchors.
#[must_use]
pub fn anchor(left: i32, right: i32, bottom: i32) -> (i32, i32) {
    (i32::midpoint(left, right), bottom + px(6.0))
}
