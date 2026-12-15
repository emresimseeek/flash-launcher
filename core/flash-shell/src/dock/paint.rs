//! Direct2D and DirectWrite art for the dock's foreground, painted once per size and theme into
//! composition surfaces: the pill's sheen and rim, indicator dots, dividers, name tags, icons with
//! their soft shadow and Flash's own folder-stack and Recycle Bin glyphs.

#![expect(
    clippy::many_single_char_names,
    reason = "drawing code names its corners and colour channels"
)]

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
    D2D1_COLOR_SPACE_SRGB, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1Brush,
    ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
    IDWriteFactory, IDWriteTextLayout,
};
use windows::core::{Interface, Result, w};
use windows_numerics::Vector2;

pub use crate::gfx::of;
use crate::theme;

pub(crate) fn solid(dc: &ID2D1DeviceContext, c: D2D1_COLOR_F) -> Result<ID2D1Brush> {
    // SAFETY: plain brush creation on a live context.
    unsafe { dc.CreateSolidColorBrush(&raw const c, None)?.cast() }
}

pub(crate) fn linear(
    dc: &ID2D1DeviceContext,
    from: (f32, f32),
    to: (f32, f32),
    stops: &[(f32, D2D1_COLOR_F)],
) -> Result<ID2D1Brush> {
    let stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
        .collect();
    // SAFETY: plain resource creation on a live context.
    unsafe {
        let collection = dc.CreateGradientStopCollection(
            &stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        )?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: point(from.0, from.1),
            endPoint: point(to.0, to.1),
        };
        dc.CreateLinearGradientBrush(&raw const props, None, &collection)?
            .cast()
    }
}

fn point(x: f32, y: f32) -> Vector2 {
    Vector2::new(x, y)
}

pub(crate) fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

/// A rounded rectangle.
#[must_use]
pub fn rounded(l: f32, t: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(l, t, r, b),
        radiusX: radius,
        radiusY: radius,
    }
}

/// The dock's crisp marks on its glass: pure white on dark glass, near-black ink on light glass.
#[must_use]
pub fn mark_tone(dark: bool) -> theme::Rgb {
    if dark {
        [0xFF, 0xFF, 0xFF]
    } else {
        [0x18, 0x18, 0x1B]
    }
}

/// The light of a solid pill (glass off or Windows transparency off; live glass draws its own in
/// the composition layer): a slightly lifted top, a specular hairline just inside the top edge that
/// fades out a little past the middle, and a faint rim on dark. Every gradient runs top to bottom,
/// so the art survives being stretched across the pill's length.
pub fn pill(dc: &ID2D1DeviceContext, w: f32, h: f32, r: f32, dark: bool) -> Result<()> {
    let white = [0xFF, 0xFF, 0xFF];
    let lift = linear(
        dc,
        (0.0_f32, 0.0),
        (0.0, h),
        &[
            (0.0, of(white, if dark { 0.045 } else { 0.025 })),
            (0.5, of(white, 0.0)),
        ],
    )?;
    let peak = if dark { 0.14 } else { 0.72 };
    let hairline = linear(
        dc,
        (0.0_f32, 0.0),
        (0.0, h),
        &[
            (0.0, of(white, peak)),
            (0.55, of(white, peak * 0.36)),
            (0.62, of(white, 0.0)),
        ],
    )?;
    let edge = solid(dc, of(white, 0.11))?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(&rounded(0.0, 0.0, w, h, r), &lift);
        dc.DrawRoundedRectangle(
            &rounded(1.5, 1.5, w - 1.5, h - 1.5, (r - 1.5).max(0.0)),
            &hairline,
            1.0,
            None,
        );
        if dark {
            dc.DrawRoundedRectangle(
                &rounded(0.5, 0.5, w - 0.5, h - 0.5, (r - 0.5).max(0.0)),
                &edge,
                1.0,
                None,
            );
        }
    }
    Ok(())
}

/// The running mark's art: a flat bar in the mark tone filling `w` x `h`; a rounded clip on its
/// visual cuts the dot or capsule out of it, so the width morphs without a redraw.
pub fn indicator(dc: &ID2D1DeviceContext, w: f32, h: f32, dark: bool) -> Result<()> {
    let fill = solid(dc, of(mark_tone(dark), 1.0))?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRectangle(&rect(0.0, 0.0, w, h), &fill);
    }
    Ok(())
}

/// A divider: one crisp 1 px line in the mark tone at 14 %, `w` x `h`, along the long side.
pub fn divider(dc: &ID2D1DeviceContext, w: f32, h: f32, dark: bool) -> Result<()> {
    let line = solid(dc, of(mark_tone(dark), 0.14))?;
    let vertical = h >= w;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        if vertical {
            let x = (w / 2.0).floor();
            dc.FillRectangle(&rect(x, 0.0, x + 1.0, h), &line);
        } else {
            let y = (h / 2.0).floor();
            dc.FillRectangle(&rect(0.0, y, w, y + 1.0), &line);
        }
    }
    Ok(())
}

/// A name tag's text, laid out once.
pub struct Label {
    /// The layout.
    pub layout: IDWriteTextLayout,
    /// Text width in pixels.
    pub width: f32,
    /// Text height in pixels.
    pub height: f32,
}

/// Lays out `text` at `scale` (12 DIP Segoe UI Variable Text, medium weight).
pub fn label(dwrite: &IDWriteFactory, text: &str, scale: f32) -> Result<Label> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: plain DirectWrite creation; the text outlives the call.
    unsafe {
        let format = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            12.0 * scale,
            w!(""),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let layout = dwrite.CreateTextLayout(&wide, &format, 600.0 * scale, 100.0 * scale)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&raw mut m)?;
        Ok(Label {
            layout,
            width: m.widthIncludingTrailingWhitespace.ceil(),
            height: m.height.ceil(),
        })
    }
}

/// A floating name tag: a rounded card (8 DIP corners at `scale`) of cool matte glass at 96 %
/// with a white hairline rim on dark (an ink one on light) and the text centred.
pub fn tag(
    dc: &ID2D1DeviceContext,
    text: &Label,
    w: f32,
    h: f32,
    scale: f32,
    dark: bool,
) -> Result<()> {
    let r = 8.0 * scale;
    let (surface, rim, ink) = if dark {
        (
            of([0x1C, 0x1F, 0x26], 0.96),
            of([0xFF, 0xFF, 0xFF], 0.16),
            of([0xF5, 0xF6, 0xF8], 1.0),
        )
    } else {
        (
            of([0xFA, 0xFB, 0xFD], 0.96),
            of([0x18, 0x18, 0x1B], 0.12),
            of([0x18, 0x18, 0x1B], 1.0),
        )
    };
    let body = solid(dc, surface)?;
    let edge = solid(dc, rim)?;
    let pen = solid(dc, ink)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(&rounded(0.0, 0.0, w, h, r), &body);
        dc.DrawRoundedRectangle(
            &rounded(0.5, 0.5, w - 0.5, h - 0.5, (r - 0.5).max(0.0)),
            &edge,
            1.0,
            None,
        );
        dc.DrawTextLayout(
            Vector2::new(
                ((w - text.width) / 2.0).round(),
                ((h - text.height) / 2.0).round(),
            ),
            &text.layout,
            &pen,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }
    Ok(())
}

/// Draws `bitmap` (`bw` x `bh`) fitted into a `size` square at `(x, y)`. Nothing is drawn behind
/// it and no shadow is baked in: the icon's own artwork sits on the glass as its maker drew it.
pub fn icon(
    dc: &ID2D1DeviceContext,
    bitmap: &ID2D1Bitmap1,
    (bw, bh): (f32, f32),
    (x, y, size): (f32, f32, f32),
) -> Result<()> {
    let fit = (size / bw.max(1.0)).min(size / bh.max(1.0));
    let (w, h) = (bw * fit, bh * fit);
    let (l, t) = (x + (size - w) / 2.0, y + (size - h) / 2.0);
    let dest = rect(l, t, l + w, t + h);
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.DrawBitmap(
            bitmap,
            Some(&raw const dest),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
    }
    Ok(())
}

/// Flash's folder stack glyph: a matte obsidian folder with two champagne sheets peeking out.
pub fn stack_glyph(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32) -> Result<()> {
    let s = size;
    let back = linear(
        dc,
        (x, y + s * 0.2),
        (x, y + s * 0.85),
        &[
            (0.0, of(theme::STROKE_OVERLAY, 1.0)),
            (1.0, of(theme::CONTROL, 1.0)),
        ],
    )?;
    let front = linear(
        dc,
        (x, y + s * 0.38),
        (x, y + s * 0.9),
        &[
            (0.0, of(theme::HUD_BORDER, 1.0)),
            (1.0, of(theme::STROKE_CONTROL, 1.0)),
        ],
    )?;
    let paper = solid(dc, of(theme::CHAMPAGNE_TEXT, 1.0))?;
    let paper2 = solid(dc, of(theme::CHAMPAGNE, 1.0))?;
    let shine = solid(dc, of(theme::GLINT, 0.22))?;
    let shade = solid(dc, of(theme::SHADOW, 0.18))?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(
            &rounded(
                x + s * 0.12,
                y + s * 0.88,
                x + s * 0.88,
                y + s * 0.92,
                s * 0.02,
            ),
            &shade,
        );
        dc.FillRoundedRectangle(
            &rounded(
                x + s * 0.08,
                y + s * 0.18,
                x + s * 0.46,
                y + s * 0.32,
                s * 0.05,
            ),
            &back,
        );
        dc.FillRoundedRectangle(
            &rounded(
                x + s * 0.08,
                y + s * 0.24,
                x + s * 0.92,
                y + s * 0.86,
                s * 0.08,
            ),
            &back,
        );
        dc.FillRoundedRectangle(
            &rounded(
                x + s * 0.18,
                y + s * 0.28,
                x + s * 0.80,
                y + s * 0.70,
                s * 0.03,
            ),
            &paper2,
        );
        dc.FillRoundedRectangle(
            &rounded(
                x + s * 0.22,
                y + s * 0.33,
                x + s * 0.84,
                y + s * 0.74,
                s * 0.03,
            ),
            &paper,
        );
        dc.FillRoundedRectangle(
            &rounded(
                x + s * 0.08,
                y + s * 0.42,
                x + s * 0.92,
                y + s * 0.88,
                s * 0.08,
            ),
            &front,
        );
        dc.DrawLine(
            Vector2::new(x + s * 0.14, y + s * 0.445),
            Vector2::new(x + s * 0.86, y + s * 0.445),
            &shine,
            (s * 0.015).max(1.0),
            None,
        );
    }
    Ok(())
}

/// Flash's Recycle Bin glyph: a brushed champagne-silver bin with ribs, crumpled paper on top
/// when `full`.
pub fn recycle_glyph(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32, full: bool) -> Result<()> {
    let s = size;
    let body = linear(
        dc,
        (x + s * 0.2, y),
        (x + s * 0.8, y),
        &[
            (0.0, of(theme::CHAMPAGNE, 0.96)),
            (0.5, of(theme::GLINT, 0.98)),
            (1.0, of(theme::CHAMPAGNE, 0.96)),
        ],
    )?;
    let rib = solid(dc, of(theme::TEXT_DISABLED, 0.55))?;
    let rim = solid(dc, of(theme::TEXT_DISABLED, 1.0))?;
    let lid = linear(
        dc,
        (x, y + s * 0.16),
        (x, y + s * 0.26),
        &[
            (0.0, of(theme::GLINT, 1.0)),
            (1.0, of(theme::CHAMPAGNE, 1.0)),
        ],
    )?;
    let paper = solid(dc, of(theme::GLINT, 1.0))?;
    let paper_edge = solid(dc, of(theme::TEXT_DISABLED, 1.0))?;
    let shade = solid(dc, of(theme::SHADOW, 0.18))?;
    let l = x + s * 0.24;
    let r = x + s * 0.76;
    let top = y + s * 0.24;
    let bottom = y + s * 0.9;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(
            &rounded(
                l + s * 0.02,
                bottom - s * 0.01,
                r - s * 0.02,
                bottom + s * 0.03,
                s * 0.02,
            ),
            &shade,
        );
        if full {
            for (cx, cy, rad) in [
                (0.40_f32, 0.20, 0.10),
                (0.58_f32, 0.17, 0.11),
                (0.50_f32, 0.11, 0.09),
            ] {
                let e = D2D1_ELLIPSE {
                    point: point(x + s * cx, y + s * cy),
                    radiusX: s * rad,
                    radiusY: s * rad * 0.86,
                };
                dc.FillEllipse(&raw const e, &paper);
                dc.DrawEllipse(&raw const e, &paper_edge, (s * 0.012).max(1.0), None);
            }
        }
        dc.FillRoundedRectangle(&rounded(l, top, r, bottom, s * 0.07), &body);
        dc.DrawRoundedRectangle(
            &rounded(l, top, r, bottom, s * 0.07),
            &rim,
            (s * 0.016).max(1.0),
            None,
        );
        for i in 0..4u8 {
            let fx = l + (r - l) * (0.2 + 0.2 * f32::from(i));
            dc.DrawLine(
                Vector2::new(fx, top + s * 0.1),
                Vector2::new(fx, bottom - s * 0.08),
                &rib,
                (s * 0.02).max(1.0),
                None,
            );
        }
        dc.FillRoundedRectangle(
            &rounded(
                l - s * 0.04,
                top - s * 0.04,
                r + s * 0.04,
                top + s * 0.035,
                s * 0.03,
            ),
            &lid,
        );
    }
    Ok(())
}

/// The stand-in for an app whose icon could not be read: a matte obsidian tile with a hairline rim
/// and its initial in champagne.
pub fn app_glyph(
    dwrite: &IDWriteFactory,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    size: f32,
    letter: char,
) -> Result<()> {
    let s = size;
    let tile = linear(
        dc,
        (x, y),
        (x, y + s),
        &[
            (0.0, of(theme::STROKE_CONTROL, 1.0)),
            (1.0, of(theme::CONTROL, 1.0)),
        ],
    )?;
    let rim = solid(dc, of(theme::PEARL, 0.16))?;
    let ink = solid(dc, of(theme::CHAMPAGNE_TEXT, 0.95))?;
    let text = letter.to_uppercase().collect::<String>();
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: drawing on a context inside BeginDraw/EndDraw; the text outlives the calls.
    unsafe {
        let r = rounded(
            x + s * 0.08,
            y + s * 0.08,
            x + s * 0.92,
            y + s * 0.92,
            s * 0.2,
        );
        dc.FillRoundedRectangle(&raw const r, &tile);
        dc.DrawRoundedRectangle(&raw const r, &rim, 1.0, None);
        let format = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Display"),
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            s * 0.46,
            w!(""),
        )?;
        let layout = dwrite.CreateTextLayout(&wide, &format, s, s)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&raw mut m)?;
        dc.DrawTextLayout(
            Vector2::new(
                (x + (s - m.width) / 2.0).round(),
                (y + (s - m.height) / 2.0).round(),
            ),
            &layout,
            &ink,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }
    Ok(())
}
