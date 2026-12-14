//! Live window previews for an app with several windows: a glass popup above the dock with one
//! card per window, each a DWM thumbnail with the window's title under it (shown on screen,
//! never logged) and a close button. Clamped inside the monitor's work area; it takes the
//! foreground so a click elsewhere closes it, like the menu.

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
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize,
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowTextW, HWND_TOPMOST, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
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
use crate::units::{f, fu, px, size};

/// What a preview input did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do.
    Stay,
    /// Bring this window forward (and close the preview).
    Activate(isize),
    /// Close this window (the preview stays, minus that card).
    Close(isize),
}

struct Card {
    window: isize,
    thumb: isize,
    rect: (f32, f32, f32, f32),
    close: (f32, f32, f32, f32),
}

/// An open preview.
pub struct Preview {
    /// Its window.
    pub hwnd: HWND,
    /// The dock item it belongs to.
    pub key: String,
    cards: Vec<Card>,
    hover: Option<usize>,
    _layer: Layer,
    _pane: Pane,
    _target: IDCompositionTarget,
    _content: IDCompositionVisual2,
    highlight: IDCompositionVisual3,
}

/// Up to this many cards show.
pub const MAX_CARDS: usize = 6;

fn title(window: isize) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer outlives the call; a stale handle returns 0.
    let n = unsafe { GetWindowTextW(HWND(window as *mut _), &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0)])
}

impl Preview {
    /// Opens previews of `windows` for item `key`, centred on `anchor` (screen) above the dock.
    pub fn open(
        gfx: &Gfx,
        host: &Host,
        key: &str,
        windows: &[isize],
        anchor: POINT,
        work: RECT,
        scale: f32,
        dark: bool,
        fill: Fill,
    ) -> Result<Self> {
        let windows: Vec<isize> = windows.iter().copied().take(MAX_CARDS).collect();
        let card_w = (212.0 * scale).round();
        let thumb_h = (124.0 * scale).round();
        let text_h = (30.0 * scale).round();
        let pad = (10.0 * scale).round();
        let gap = (8.0 * scale).round();
        let count = windows.len().max(1);
        let width =
            pad * 2.0 + card_w * crate::units::fz(count) + gap * crate::units::fz(count - 1);
        let height = pad * 2.0 + thumb_h + text_h;
        let (w, h) = (px(width), px(height));
        let x = (anchor.x - w / 2).clamp(work.left + 6, (work.right - w - 6).max(work.left + 6));
        let y = (anchor.y - h).clamp(work.top + 6, (work.bottom - h - 6).max(work.top + 6));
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
        let radius = (14.0 * scale).round();
        pane.set_style(host, fill, scale, radius)?;
        pane.set_rect(0.0, 0.0, width, height)?;
        let mut cards = Vec::new();
        let mut labels = Vec::new();
        for (i, &window) in windows.iter().enumerate() {
            let left = pad + crate::units::fz(i) * (card_w + gap);
            let rect = (left, pad, left + card_w, pad + thumb_h + text_h);
            let close_side = (18.0 * scale).round();
            let close = (
                rect.2 - close_side - 4.0 * scale,
                rect.1 + 4.0 * scale,
                rect.2 - 4.0 * scale,
                rect.1 + 4.0 * scale + close_side,
            );
            // SAFETY: registering a thumbnail of another window into our own; unregistered in Drop.
            let thumb = unsafe { DwmRegisterThumbnail(hwnd, HWND(window as *mut _)) }.unwrap_or(0);
            if thumb != 0 {
                place_thumb(
                    thumb,
                    (
                        left + 6.0 * scale,
                        pad + 6.0 * scale,
                        left + card_w - 6.0 * scale,
                        pad + thumb_h - 2.0 * scale,
                    ),
                );
            }
            let mut text = title(window);
            if text.chars().count() > 34 {
                text = text.chars().take(33).collect::<String>() + "\u{2026}";
            }
            labels.push(paint::label(&gfx.dwrite, &text, scale * 0.94)?);
            cards.push(Card {
                window,
                thumb,
                rect,
                close,
            });
        }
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
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                let ink = dc.CreateSolidColorBrush(
                    &(if dark {
                        color(240, 242, 246, 1.0)
                    } else {
                        color(24, 26, 32, 1.0)
                    }),
                    None,
                )?;
                let rim = dc.CreateSolidColorBrush(
                    &(if dark {
                        color(255, 255, 255, 0.18)
                    } else {
                        color(255, 255, 255, 0.8)
                    }),
                    None,
                )?;
                let edge = dc
                    .CreateSolidColorBrush(&color(0, 0, 0, if dark { 0.35 } else { 0.14 }), None)?;
                let well = dc
                    .CreateSolidColorBrush(&color(0, 0, 0, if dark { 0.22 } else { 0.06 }), None)?;
                let mark = dc.CreateSolidColorBrush(
                    &(if dark {
                        color(255, 255, 255, 0.7)
                    } else {
                        color(0, 0, 0, 0.6)
                    }),
                    None,
                )?;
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
                for (card, label) in cards.iter().zip(&labels) {
                    let (l, t, r, _) = card.rect;
                    dc.FillRoundedRectangle(
                        &rounded(
                            l + 4.0 * scale,
                            t + 4.0 * scale,
                            r - 4.0 * scale,
                            t + thumb_h,
                            8.0 * scale,
                        ),
                        &well,
                    );
                    let tx = (l + (card_w - label.width.min(card_w - 16.0 * scale)) / 2.0).round();
                    dc.DrawTextLayout(
                        Vector2::new(tx, (t + thumb_h + (text_h - label.height) / 2.0).round()),
                        &label.layout,
                        &ink,
                        windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                    let (cl, ct, cr, cb) = card.close;
                    let inset = 5.0 * scale;
                    dc.DrawLine(
                        Vector2::new(cl + inset, ct + inset),
                        Vector2::new(cr - inset, cb - inset),
                        &mark,
                        1.5 * scale,
                        None,
                    );
                    dc.DrawLine(
                        Vector2::new(cr - inset, ct + inset),
                        Vector2::new(cl + inset, cb - inset),
                        &mark,
                        1.5 * scale,
                        None,
                    );
                }
            }
            Ok(())
        })?;
        let hl_surface = gfx.surface(size(card_w), size(thumb_h + text_h))?;
        gfx::draw(&hl_surface, size(card_w), size(thumb_h + text_h), |dc| {
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                let b = dc.CreateSolidColorBrush(
                    &(if dark {
                        color(255, 255, 255, 0.12)
                    } else {
                        color(0, 0, 0, 0.07)
                    }),
                    None,
                )?;
                dc.FillRoundedRectangle(
                    &rounded(0.0, 0.0, card_w, thumb_h + text_h, 10.0 * scale),
                    &b,
                );
            }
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
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(Self {
            hwnd,
            key: key.to_owned(),
            cards,
            hover: None,
            _layer: layer,
            _pane: pane,
            _target: target,
            _content: content,
            highlight,
        })
    }

    fn card_at(&self, x: f32, y: f32) -> Option<usize> {
        self.cards
            .iter()
            .position(|c| x >= c.rect.0 && x < c.rect.2 && y >= c.rect.1 && y < c.rect.3)
    }

    /// A pointer event in client pixels.
    pub fn on_mouse(&mut self, gfx: &Gfx, kind: Mouse, x: i32, y: i32) -> Outcome {
        let (fx, fy) = (f(x), f(y));
        let at = self.card_at(fx, fy);
        match kind {
            Mouse::Move => {
                if at != self.hover {
                    self.hover = at;
                    // SAFETY: setting properties of a live visual, then committing.
                    unsafe {
                        match at.map(|i| self.cards[i].rect) {
                            Some((l, t, _, _)) => {
                                let _ = self.highlight.SetTransform2(
                                    &windows_numerics::Matrix4x4::translation(l, t, 0.0),
                                );
                                let _ = self.highlight.SetVisible(true);
                            }
                            None => {
                                let _ = self.highlight.SetVisible(false);
                            }
                        }
                        let _ = gfx.dcomp.Commit();
                    }
                }
                Outcome::Stay
            }
            Mouse::LeftUp => at.map_or(Outcome::Stay, |i| {
                let c = &self.cards[i];
                let (cl, ct, cr, cb) = c.close;
                if fx >= cl && fx < cr && fy >= ct && fy < cb {
                    Outcome::Close(c.window)
                } else {
                    Outcome::Activate(c.window)
                }
            }),
            Mouse::MiddleUp => at.map_or(Outcome::Stay, |i| Outcome::Close(self.cards[i].window)),
            _ => Outcome::Stay,
        }
    }
}

fn place_thumb(thumb: isize, (l, t, r, b): (f32, f32, f32, f32)) {
    // SAFETY: a registered thumbnail; the query only reads its size.
    let source = unsafe { DwmQueryThumbnailSourceSize(thumb) }.unwrap_or_default();
    let (sw, sh) = (
        fu(u32::try_from(source.cx.max(1)).unwrap_or(1)),
        fu(u32::try_from(source.cy.max(1)).unwrap_or(1)),
    );
    let (bw, bh) = (r - l, b - t);
    let k = (bw / sw).min(bh / sh).min(1.0);
    let (w, h) = (sw * k, sh * k);
    let (x, y) = (l + (bw - w) / 2.0, t + (bh - h) / 2.0);
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_VISIBLE
            | DWM_TNP_OPACITY
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: RECT {
            left: px(x),
            top: px(y),
            right: px(x + w),
            bottom: px(y + h),
        },
        rcSource: RECT::default(),
        opacity: 255,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
    };
    // SAFETY: `props` is complete and outlives the call.
    let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &raw const props) };
}

impl Drop for Preview {
    fn drop(&mut self) {
        for c in &self.cards {
            if c.thumb != 0 {
                // SAFETY: each thumbnail was registered by this preview and is released once.
                let _ = unsafe { DwmUnregisterThumbnail(c.thumb) };
            }
        }
        // SAFETY: destroying our own window once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
