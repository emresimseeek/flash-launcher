//! Drawing of the window preview popup: the static layer (card wells, header icons, titles, the
//! thumbnail frames and the "+N" badge) and the hover layer (a card's highlight and its close
//! button). The live thumbnails are composited by DWM on top of both.

#![expect(
    clippy::many_single_char_names,
    reason = "geometry code names its corners and axes"
)]

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, ID2D1DeviceContext};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteTextLayout,
};
use windows::core::{Result, w};
use windows_numerics::Vector2;

use super::layout::{self, CardRects, Rect};
use crate::dock::paint::{self as dock_paint, of, rounded};
use crate::gfx;
use crate::icons::Image;
use crate::theme::{self, Rgb};

/// The close button's fill while the pointer is on it.
const CLOSE_RED: Rgb = [0xE0, 0x3E, 0x44];

/// Colours of the popup's parts for a dark or light theme.
struct Tones {
    ink: D2D1_COLOR_F,
    soft: D2D1_COLOR_F,
    well: D2D1_COLOR_F,
    hover: D2D1_COLOR_F,
    frame: D2D1_COLOR_F,
}

fn tones(dark: bool) -> Tones {
    let p = theme::palette(dark);
    if dark {
        Tones {
            ink: of(p.text, 1.0),
            soft: of(p.text_secondary, 0.9),
            well: of([0xFF, 0xFF, 0xFF], 0.05),
            hover: of([0xFF, 0xFF, 0xFF], 0.11),
            frame: of([0xFF, 0xFF, 0xFF], 0.12),
        }
    } else {
        Tones {
            ink: of(p.text, 1.0),
            soft: of(p.text_secondary, 0.9),
            well: of([0x18, 0x18, 0x1B], 0.04),
            hover: of([0x18, 0x18, 0x1B], 0.08),
            frame: of([0x18, 0x18, 0x1B], 0.12),
        }
    }
}

/// One card's title, laid out to its box and cut with an ellipsis when too long.
pub struct Title {
    layout: IDWriteTextLayout,
}

/// Lays out `text` (12 DIP Segoe UI Variable) for a `width` x `height` box at `scale`.
pub fn title(
    dwrite: &IDWriteFactory,
    text: &str,
    width: f32,
    height: f32,
    scale: f32,
) -> Result<Title> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: plain DirectWrite creation; the text outlives the call.
    unsafe {
        let format = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            12.0 * scale,
            w!(""),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let sign = dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        format.SetTrimming(&raw const trimming, &sign)?;
        let layout = dwrite.CreateTextLayout(&wide, &format, width.max(1.0), height.max(1.0))?;
        Ok(Title { layout })
    }
}

/// What the static layer shows.
pub struct Scene<'a> {
    /// Card geometry, offset into the window.
    pub cards: &'a [CardRects],
    /// Each card's title.
    pub titles: &'a [Title],
    /// Each card's fitted thumbnail rectangle (empty when it has none).
    pub thumbs: &'a [Rect],
    /// The app's icon.
    pub icon: Option<&'a Image>,
    /// The "+N" badge's rectangle and its label.
    pub more: Option<(Rect, &'a dock_paint::Label)>,
    /// Pixels per DIP.
    pub scale: f32,
    /// Dark theme.
    pub dark: bool,
}

/// Paints the static layer.
pub fn base(dc: &ID2D1DeviceContext, s: &Scene) -> Result<()> {
    let t = tones(s.dark);
    let card_r = (layout::CARD_RADIUS * s.scale).round();
    let well = dock_paint::solid(dc, t.well)?;
    let ink = dock_paint::solid(dc, t.ink)?;
    let frame = dock_paint::solid(dc, t.frame)?;
    let soft = dock_paint::solid(dc, t.soft)?;
    let bitmap = match s.icon {
        Some(img) if img.width > 0 && img.height > 0 => Some((
            gfx::bitmap(dc, img.width, img.height, &img.pixels, img.width * 4)?,
            (crate::units::fu(img.width), crate::units::fu(img.height)),
        )),
        _ => None,
    };
    for ((c, title), thumb) in s.cards.iter().zip(s.titles).zip(s.thumbs) {
        let (l, tp, r, b) = c.card;
        // SAFETY: drawing on a context inside BeginDraw/EndDraw.
        unsafe {
            dc.FillRoundedRectangle(&rounded(l, tp, r, b, card_r), &well);
            dc.DrawTextLayout(
                Vector2::new(c.title.0, c.title.1),
                &title.layout,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            if thumb.2 > thumb.0 && thumb.3 > thumb.1 {
                let radius = 4.0 * s.scale;
                dc.DrawRoundedRectangle(
                    &rounded(
                        thumb.0 - 0.5,
                        thumb.1 - 0.5,
                        thumb.2 + 0.5,
                        thumb.3 + 0.5,
                        radius,
                    ),
                    &frame,
                    1.0,
                    None,
                );
            }
        }
        if let Some((bmp, dims)) = &bitmap {
            let (il, it, ir, _) = c.icon;
            dock_paint::icon(dc, bmp, *dims, (il, it, ir - il))?;
        }
    }
    if let Some(((l, tp, r, b), label)) = s.more {
        // SAFETY: drawing on a context inside BeginDraw/EndDraw.
        unsafe {
            dc.FillRoundedRectangle(&rounded(l, tp, r, b, card_r), &well);
            dc.DrawTextLayout(
                Vector2::new(
                    (l + (r - l - label.width) / 2.0).round(),
                    (tp + (b - tp - label.height) / 2.0).round(),
                ),
                &label.layout,
                &soft,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }
    Ok(())
}

/// Paints the hover layer for one card of `w` x `h` whose close button sits at `close` (relative
/// to the card), lit red when `on_close`.
pub fn hover(
    dc: &ID2D1DeviceContext,
    (w, h): (f32, f32),
    close: Rect,
    on_close: bool,
    scale: f32,
    dark: bool,
) -> Result<()> {
    let t = tones(dark);
    let lit = dock_paint::solid(dc, t.hover)?;
    let (cl, ct, cr, cb) = close;
    let glyph = if on_close {
        of([0xFF, 0xFF, 0xFF], 1.0)
    } else {
        t.soft
    };
    let pen = dock_paint::solid(dc, glyph)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(
            &rounded(0.0, 0.0, w, h, (layout::CARD_RADIUS * scale).round()),
            &lit,
        );
        if on_close {
            let red = dock_paint::solid(dc, of(CLOSE_RED, 1.0))?;
            dc.FillRoundedRectangle(
                &rounded(cl, ct, cr, cb, (layout::CLOSE_RADIUS * scale).round()),
                &red,
            );
        }
        // A 10 DIP cross centred in the button.
        let arm = 5.0 * scale;
        let (cx, cy) = (f32::midpoint(cl, cr), f32::midpoint(ct, cb));
        let stroke = (1.4 * scale).max(1.0);
        dc.DrawLine(
            Vector2::new(cx - arm, cy - arm),
            Vector2::new(cx + arm, cy + arm),
            &pen,
            stroke,
            None,
        );
        dc.DrawLine(
            Vector2::new(cx + arm, cy - arm),
            Vector2::new(cx - arm, cy + arm),
            &pen,
            stroke,
            None,
        );
    }
    Ok(())
}

/// Paints the peek's dimming veil.
pub fn veil(dc: &ID2D1DeviceContext, w: f32, h: f32) -> Result<()> {
    let b = dock_paint::solid(dc, of(theme::SHADOW, 0.42))?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRectangle(&dock_paint::rect(0.0, 0.0, w, h), &b);
    }
    Ok(())
}
