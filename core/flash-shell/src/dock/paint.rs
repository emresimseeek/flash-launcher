//! Direct2D and DirectWrite art for the dock's foreground, painted once per size and theme into
//! composition surfaces: the pill's sheen and rim, indicator dots, dividers, name tags, icons with
//! their soft shadow and Flash's own folder-stack and Recycle Bin glyphs.

#![expect(
    clippy::many_single_char_names,
    reason = "drawing code names its corners and colour channels"
)]

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1Shadow, D2D1_BUFFER_PRECISION_8BPC_UNORM,
    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED, D2D1_COLOR_SPACE_SRGB,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_VECTOR4, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1Brush, ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteTextLayout,
};
use windows::core::{Interface, Result, w};
use windows_numerics::Vector2;

use crate::gfx;

/// Straight-alpha colour.
#[must_use]
pub fn color(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    gfx::rgba(r, g, b, a)
}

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

fn radial(
    dc: &ID2D1DeviceContext,
    center: (f32, f32),
    radius: f32,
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
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: point(center.0, center.1),
            gradientOriginOffset: point(0.0, 0.0),
            radiusX: radius,
            radiusY: radius,
        };
        dc.CreateRadialGradientBrush(&raw const props, None, &collection)?
            .cast()
    }
}

fn point(x: f32, y: f32) -> Vector2 {
    Vector2::new(x, y)
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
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

/// The pill's foreground over the live glass: a soft top-to-bottom sheen, a crisp one-pixel
/// specular line along the top-left, and a one-pixel translucent rim. `w` x `h` pixels with
/// corner radius `r`; light and dark themes differ only in strength.
pub fn pill(dc: &ID2D1DeviceContext, w: f32, h: f32, r: f32, dark: bool) -> Result<()> {
    let sheen_top = if dark { 0.075 } else { 0.30 };
    let sheen_bottom = if dark { 0.0 } else { 0.06 };
    let body = rounded(0.0, 0.0, w, h, r);
    let sheen = linear(
        dc,
        (0.0_f32, 0.0),
        (0.0, h),
        &[
            (0.0, color(255, 255, 255, sheen_top)),
            (0.55, color(255, 255, 255, sheen_bottom)),
            (1.0, color(0, 0, 0, if dark { 0.10 } else { 0.03 })),
        ],
    )?;
    let rim = linear(
        dc,
        (0.0_f32, 0.0),
        (w.min(h * 3.0), h),
        &[
            (0.0, color(255, 255, 255, if dark { 0.34 } else { 0.85 })),
            (0.45, color(255, 255, 255, if dark { 0.12 } else { 0.45 })),
            (1.0, color(255, 255, 255, if dark { 0.06 } else { 0.25 })),
        ],
    )?;
    let outline = solid(
        dc,
        if dark {
            color(0, 0, 0, 0.28)
        } else {
            color(30, 40, 60, 0.12)
        },
    )?;
    let highlight = linear(
        dc,
        (r, 0.0),
        (w - r, 0.0),
        &[
            (0.0, color(255, 255, 255, if dark { 0.42 } else { 0.9 })),
            (0.5, color(255, 255, 255, if dark { 0.16 } else { 0.55 })),
            (1.0, color(255, 255, 255, if dark { 0.05 } else { 0.3 })),
        ],
    )?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(&raw const body, &sheen);
        // A dark hairline just outside the light rim separates glass from bright wallpapers.
        dc.DrawRoundedRectangle(
            &rounded(0.5, 0.5, w - 0.5, h - 0.5, r - 0.5),
            &outline,
            1.0,
            None,
        );
        dc.DrawRoundedRectangle(
            &rounded(1.5, 1.5, w - 1.5, h - 1.5, (r - 1.5).max(0.0)),
            &rim,
            1.0,
            None,
        );
        dc.DrawLine(
            Vector2::new(r * 0.9, 2.0),
            Vector2::new(w - r * 0.9, 2.0),
            &highlight,
            1.0,
            None,
        );
    }
    Ok(())
}

/// A running dot (`active` = the app is in front: a brighter, wider capsule).
pub fn indicator(dc: &ID2D1DeviceContext, w: f32, h: f32, active: bool, dark: bool) -> Result<()> {
    let (r, g, b) = if dark { (240, 244, 250) } else { (40, 44, 52) };
    let fill = solid(dc, color(r, g, b, if active { 0.95 } else { 0.55 }))?;
    let glow = radial(
        dc,
        (w / 2.0, h / 2.0),
        w / 2.0,
        &[
            (0.0, color(r, g, b, if active { 0.35 } else { 0.18 })),
            (1.0, color(r, g, b, 0.0)),
        ],
    )?;
    let core_h = h * 0.4;
    let core_w = if active { w * 0.62 } else { core_h };
    let top = (h - core_h) / 2.0;
    let left = (w - core_w) / 2.0;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        let halo = D2D1_ELLIPSE {
            point: point(w / 2.0, h / 2.0),
            radiusX: w / 2.0,
            radiusY: h / 2.0,
        };
        dc.FillEllipse(&raw const halo, &glow);
        dc.FillRoundedRectangle(
            &rounded(left, top, left + core_w, top + core_h, core_h / 2.0),
            &fill,
        );
    }
    Ok(())
}

/// A divider line, `w` x `h`, drawn along the long side.
pub fn divider(dc: &ID2D1DeviceContext, w: f32, h: f32, dark: bool) -> Result<()> {
    let (r, g, b) = if dark { (255, 255, 255) } else { (20, 24, 32) };
    let vertical = h >= w;
    let (from, to) = if vertical {
        ((0.0, 0.0), (0.0, h))
    } else {
        ((0.0, 0.0), (w, 0.0))
    };
    let line = linear(
        dc,
        from,
        to,
        &[
            (0.0, color(r, g, b, 0.0)),
            (0.5, color(r, g, b, if dark { 0.26 } else { 0.22 })),
            (1.0, color(r, g, b, 0.0)),
        ],
    )?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        if vertical {
            dc.DrawLine(
                Vector2::new(w / 2.0, 0.0),
                Vector2::new(w / 2.0, h),
                &line,
                1.0,
                None,
            );
        } else {
            dc.DrawLine(
                Vector2::new(0.0, h / 2.0),
                Vector2::new(w, h / 2.0),
                &line,
                1.0,
                None,
            );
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

/// Lays out `text` at `scale` (13 DIP semibold system font).
pub fn label(dwrite: &IDWriteFactory, text: &str, scale: f32) -> Result<Label> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: plain DirectWrite creation; the text outlives the call.
    unsafe {
        let format = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            12.5 * scale,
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

/// A floating name tag: a dark glass capsule with a hairline rim and the text centred.
pub fn tag(dc: &ID2D1DeviceContext, text: &Label, w: f32, h: f32, dark: bool) -> Result<()> {
    let r = h / 2.0;
    let inset = 1.0;
    let (fill, ink, rim) = if dark {
        (
            color(28, 30, 38, 0.88),
            color(245, 247, 250, 1.0),
            color(255, 255, 255, 0.16),
        )
    } else {
        (
            color(250, 251, 253, 0.94),
            color(20, 22, 28, 1.0),
            color(0, 0, 0, 0.10),
        )
    };
    let body = solid(dc, fill)?;
    let edge = solid(dc, rim)?;
    let pen = solid(dc, ink)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(
            &rounded(inset, inset, w - inset, h - inset, r - inset),
            &body,
        );
        dc.DrawRoundedRectangle(
            &rounded(
                inset + 0.5,
                inset + 0.5,
                w - inset - 0.5,
                h - inset - 0.5,
                r - inset - 0.5,
            ),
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

/// Draws `bitmap` (`bw` x `bh`) fitted into a `size` square at `(x, y)` with a soft contact
/// shadow, and a light halo first when the icon is a dark glyph on dark glass.
pub fn icon(
    dc: &ID2D1DeviceContext,
    bitmap: &ID2D1Bitmap1,
    (bw, bh): (f32, f32),
    (x, y, size): (f32, f32, f32),
    scale: f32,
    halo: bool,
) -> Result<()> {
    let fit = (size / bw.max(1.0)).min(size / bh.max(1.0));
    let (w, h) = (bw * fit, bh * fit);
    let (l, t) = (x + (size - w) / 2.0, y + (size - h) / 2.0);
    let dest = rect(l, t, l + w, t + h);
    if halo {
        let glow = radial(
            dc,
            (x + size / 2.0, y + size / 2.0),
            size * 0.56,
            &[
                (0.0, color(255, 255, 255, 0.55)),
                (0.7, color(255, 255, 255, 0.22)),
                (1.0, color(255, 255, 255, 0.0)),
            ],
        )?;
        // SAFETY: drawing on a context inside BeginDraw/EndDraw.
        unsafe {
            let halo = D2D1_ELLIPSE {
                point: point(x + size / 2.0, y + size / 2.0),
                radiusX: size * 0.56,
                radiusY: size * 0.56,
            };
            dc.FillEllipse(&raw const halo, &glow);
        }
    }
    // SAFETY: drawing on a context inside BeginDraw/EndDraw; the effect is local.
    unsafe {
        let shadow = dc.CreateEffect(&CLSID_D2D1Shadow)?;
        shadow.SetInput(0, bitmap, true);
        shadow.SetValue(
            0,
            D2D1_PROPERTY_TYPE_FLOAT,
            &(1.6 * scale * fit).max(0.8).to_le_bytes(),
        )?;
        let tint: Vec<u8> = [0.0f32, 0.0, 0.02, 0.32]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        shadow.SetValue(1, D2D1_PROPERTY_TYPE_VECTOR4, &tint)?;
        let saved = {
            let mut m = windows_numerics::Matrix3x2::default();
            dc.GetTransform(&raw mut m);
            m
        };
        let place = windows_numerics::Matrix3x2 {
            M11: fit,
            M12: 0.0,
            M21: 0.0,
            M22: fit,
            M31: l,
            M32: t + 1.4 * scale,
        };
        dc.SetTransform(&(place * saved));
        dc.DrawImage(
            &shadow.GetOutput()?,
            None,
            None,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            D2D1_COMPOSITE_MODE_SOURCE_OVER,
        );
        dc.SetTransform(&raw const saved);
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

/// Flash's folder stack glyph: a soft blue folder with two sheets peeking out.
pub fn stack_glyph(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32) -> Result<()> {
    let s = size;
    let back = linear(
        dc,
        (x, y + s * 0.2),
        (x, y + s * 0.85),
        &[
            (0.0, color(92, 156, 246, 1.0)),
            (1.0, color(48, 104, 214, 1.0)),
        ],
    )?;
    let front = linear(
        dc,
        (x, y + s * 0.38),
        (x, y + s * 0.9),
        &[
            (0.0, color(126, 182, 255, 1.0)),
            (1.0, color(66, 128, 236, 1.0)),
        ],
    )?;
    let paper = solid(dc, color(250, 251, 253, 1.0))?;
    let paper2 = solid(dc, color(226, 232, 242, 1.0))?;
    let shine = solid(dc, color(255, 255, 255, 0.35))?;
    let shade = solid(dc, color(0, 0, 0, 0.18))?;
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

/// Flash's Recycle Bin glyph: a frosted bin with ribs, crumpled paper on top when `full`.
pub fn recycle_glyph(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32, full: bool) -> Result<()> {
    let s = size;
    let body = linear(
        dc,
        (x + s * 0.2, y),
        (x + s * 0.8, y),
        &[
            (0.0, color(214, 222, 234, 0.96)),
            (0.5, color(246, 248, 252, 0.98)),
            (1.0, color(196, 206, 222, 0.96)),
        ],
    )?;
    let rib = solid(dc, color(120, 134, 156, 0.55))?;
    let rim = solid(dc, color(150, 162, 182, 1.0))?;
    let lid = linear(
        dc,
        (x, y + s * 0.16),
        (x, y + s * 0.26),
        &[
            (0.0, color(236, 240, 246, 1.0)),
            (1.0, color(180, 192, 210, 1.0)),
        ],
    )?;
    let paper = solid(dc, color(255, 255, 255, 1.0))?;
    let paper_edge = solid(dc, color(170, 180, 196, 1.0))?;
    let shade = solid(dc, color(0, 0, 0, 0.18))?;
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

/// The stand-in for an app whose icon could not be read: a soft graphite tile with its initial.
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
            (0.0, color(120, 132, 156, 1.0)),
            (1.0, color(70, 80, 102, 1.0)),
        ],
    )?;
    let rim = solid(dc, color(255, 255, 255, 0.22))?;
    let ink = solid(dc, color(255, 255, 255, 0.95))?;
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
