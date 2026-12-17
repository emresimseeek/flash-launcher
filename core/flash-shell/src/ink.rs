//! Drawing helpers the island, the top bar, its cards and the HUD share: DirectWrite labels (with
//! tabular figures for anything that counts, trimmed with an ellipsis when they run out of room)
//! and Flash's own small glyphs drawn from Direct2D shapes, so nothing depends on an icon font.

#![expect(
    clippy::many_single_char_names,
    reason = "drawing code names its corners and sizes"
)]

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Brush, ID2D1DeviceContext, ID2D1PathGeometry1,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::core::{Result, w};
use windows_numerics::Vector2;

pub use crate::dock::paint::{Label, of, rounded};
use crate::gfx::Gfx;
use crate::theme;

/// Regular text.
pub const REGULAR: DWRITE_FONT_WEIGHT =
    windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_NORMAL;
/// Emphasised text.
pub const SEMIBOLD: DWRITE_FONT_WEIGHT =
    windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_SEMI_BOLD;
/// Large figures.
pub const BOLD: DWRITE_FONT_WEIGHT = windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_BOLD;

/// How a label is set.
#[derive(Debug, Clone, Copy)]
pub struct Font {
    /// Size in pixels.
    pub size: f32,
    /// Weight.
    pub weight: DWRITE_FONT_WEIGHT,
    /// Tabular (fixed-width) figures, so counting digits do not shift.
    pub tabular: bool,
}

/// Lays out `text` in `font`, at most `max` pixels wide (longer text ends in an ellipsis).
pub fn label(gfx: &Gfx, text: &str, font: Font, max: f32) -> Result<Label> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: plain DirectWrite creation; the text outlives the call.
    unsafe {
        let format = gfx.dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            font.weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            font.size.max(1.0),
            w!(""),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let sign = gfx.dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        format.SetTrimming(&raw const trimming, &sign)?;
        let layout = gfx
            .dwrite
            .CreateTextLayout(&wide, &format, max.max(1.0), font.size * 2.0)?;
        if font.tabular {
            let typography = gfx.dwrite.CreateTypography()?;
            typography.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            layout.SetTypography(
                &typography,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: u32::try_from(wide.len()).unwrap_or(u32::MAX),
                },
            )?;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&raw mut m)?;
        Ok(Label {
            layout,
            width: m.widthIncludingTrailingWhitespace.min(max.max(1.0)).ceil(),
            height: m.height.ceil(),
        })
    }
}

/// A solid brush.
pub fn brush(dc: &ID2D1DeviceContext, c: D2D1_COLOR_F) -> Result<ID2D1Brush> {
    crate::dock::paint::solid(dc, c)
}

/// `c` with its alpha multiplied by `a`.
#[must_use]
pub fn fade(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a *= a.clamp(0.0, 1.0);
    c
}

/// Draws `l` with its top-left corner at `(x, y)`.
pub fn text(dc: &ID2D1DeviceContext, l: &Label, x: f32, y: f32, c: D2D1_COLOR_F) -> Result<()> {
    let b = brush(dc, c)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.DrawTextLayout(
            Vector2::new(x.round(), y.round()),
            &l.layout,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }
    Ok(())
}

/// Fills a rounded rectangle.
pub fn fill(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) -> Result<()> {
    let b = brush(dc, c)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(&rounded(r.left, r.top, r.right, r.bottom, radius), &b);
    }
    Ok(())
}

/// Fills a circle.
pub fn dot(dc: &ID2D1DeviceContext, x: f32, y: f32, r: f32, c: D2D1_COLOR_F) -> Result<()> {
    let b = brush(dc, c)?;
    let e = D2D1_ELLIPSE {
        point: Vector2::new(x, y),
        radiusX: r,
        radiusY: r,
    };
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe { dc.FillEllipse(&raw const e, &b) };
    Ok(())
}

/// A line.
pub fn line(
    dc: &ID2D1DeviceContext,
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
    c: D2D1_COLOR_F,
) -> Result<()> {
    let br = brush(dc, c)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.DrawLine(
            Vector2::new(a.0, a.1),
            Vector2::new(b.0, b.1),
            &br,
            width,
            None,
        );
    }
    Ok(())
}

/// A rectangle from its edges.
#[must_use]
pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

/// A closed, filled polygon through `points`.
fn polygon(gfx: &Gfx, points: &[(f32, f32)]) -> Result<ID2D1PathGeometry1> {
    // SAFETY: a geometry built and closed on this thread before it is drawn.
    unsafe {
        let g = gfx.d2d_factory.CreatePathGeometry()?;
        let sink = g.Open()?;
        if let Some(&(x, y)) = points.first() {
            sink.BeginFigure(Vector2::new(x, y), D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in &points[1..] {
                sink.AddLine(Vector2::new(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        sink.Close()?;
        Ok(g)
    }
}

fn fill_polygon(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    points: &[(f32, f32)],
    c: D2D1_COLOR_F,
) -> Result<()> {
    let g = polygon(gfx, points)?;
    let b = brush(dc, c)?;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe { dc.FillGeometry(&g, &b, None) };
    Ok(())
}

/// An open arc of radius `r` around `(cx, cy)` from `from` to `to` degrees (0 = right, clockwise).
fn arc(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (cx, cy): (f32, f32),
    r: f32,
    (from, to): (f32, f32),
    width: f32,
    c: D2D1_COLOR_F,
) -> Result<()> {
    let at = |deg: f32| {
        let (s, co) = deg.to_radians().sin_cos();
        Vector2::new(cx + r * co, cy + r * s)
    };
    // SAFETY: a geometry built and closed on this thread, then drawn inside BeginDraw/EndDraw.
    unsafe {
        let g = gfx.d2d_factory.CreatePathGeometry()?;
        let sink = g.Open()?;
        sink.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
        let segment = D2D1_ARC_SEGMENT {
            point: at(to),
            size: D2D_SIZE_F {
                width: r,
                height: r,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        sink.AddArc(&raw const segment);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        let b = brush(dc, c)?;
        dc.DrawGeometry(&g, &b, width, None);
    }
    Ok(())
}

/// A progress ring of radius `r` around `(cx, cy)`: a faint full track, then `progress` (0..1)
/// of it drawn clockwise from the top in `c`.
pub fn ring(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    (cx, cy): (f32, f32),
    r: f32,
    progress: f32,
    width: f32,
    (track, c): (D2D1_COLOR_F, D2D1_COLOR_F),
) -> Result<()> {
    let at = |deg: f32| {
        let (s, co) = deg.to_radians().sin_cos();
        Vector2::new(cx + r * co, cy + r * s)
    };
    let sweep = 360.0
        * if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
    // SAFETY: drawing on a context inside BeginDraw/EndDraw; the geometry is built and closed on
    // this thread before it is drawn.
    unsafe {
        let t = brush(dc, track)?;
        let e = D2D1_ELLIPSE {
            point: Vector2::new(cx, cy),
            radiusX: r,
            radiusY: r,
        };
        dc.DrawEllipse(&raw const e, &t, width, None);
        if sweep < 0.5 {
            return Ok(());
        }
        let g = gfx.d2d_factory.CreatePathGeometry()?;
        let sink = g.Open()?;
        sink.BeginFigure(at(-90.0), D2D1_FIGURE_BEGIN_HOLLOW);
        // Arcs of at most 120 degrees each, so every segment is a small arc.
        let mut from = -90.0;
        let end = -90.0 + sweep.min(359.9);
        while from < end {
            let to = (from + 120.0).min(end);
            let segment = D2D1_ARC_SEGMENT {
                point: at(to),
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            };
            sink.AddArc(&raw const segment);
            from = to;
        }
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        let b = brush(dc, c)?;
        dc.DrawGeometry(&g, &b, width, None);
    }
    Ok(())
}

/// The glyphs Flash draws itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// Flash's mark: a lightning bolt.
    Bolt,
    /// Play.
    Play,
    /// Pause.
    Pause,
    /// Previous track.
    Previous,
    /// Next track.
    Next,
    /// Stop / cancel.
    Close,
    /// A speaker, muted or not, with `0..=3` waves.
    Speaker(bool, u8),
    /// A sun (brightness).
    Sun,
    /// Wi-Fi.
    Wifi,
    /// A wired network.
    Ethernet,
    /// No network.
    Offline,
    /// A load meter (three bars).
    Meter,
    /// A bell.
    Bell,
    /// A calendar page.
    Calendar,
    /// A cloud (weather).
    Cloud,
    /// A battery at this percentage, charging or not.
    Battery(u8, bool),
    /// A pair of beamed notes (music without a cover).
    Note,
    /// A cup (keep awake).
    Cup,
    /// Headphones (a wireless device).
    Headphones,
    /// A four-point sparkle with a small companion (Flash AI).
    Sparkle,
    /// A stopwatch: a ring, its crown and one hand (the timer).
    Timer,
    /// The privacy dots: microphone (caution colour) and camera (success colour) in use. Drawn in
    /// their status colours whatever colour is asked for.
    Dots(bool, bool),
    /// An upward chevron for the system tray popover.
    Tray,
}

/// Draws `g` inside the square at `(x, y)` of side `s`.
#[expect(clippy::too_many_lines, reason = "every glyph in one place")]
pub fn glyph(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    g: Glyph,
    (x, y, s): (f32, f32, f32),
    c: D2D1_COLOR_F,
) -> Result<()> {
    let p = |fx: f32, fy: f32| (x + fx * s, y + fy * s);
    let stroke = (s * 0.11).max(1.2);
    match g {
        Glyph::Bolt => fill_polygon(
            gfx,
            dc,
            &[
                p(0.58, 0.02),
                p(0.16, 0.56),
                p(0.46, 0.56),
                p(0.38, 0.98),
                p(0.84, 0.40),
                p(0.54, 0.40),
            ],
            c,
        ),
        Glyph::Play => fill_polygon(gfx, dc, &[p(0.24, 0.12), p(0.88, 0.5), p(0.24, 0.88)], c),
        Glyph::Pause => {
            fill(
                dc,
                rect(x + s * 0.2, y + s * 0.14, x + s * 0.4, y + s * 0.86),
                s * 0.06,
                c,
            )?;
            fill(
                dc,
                rect(x + s * 0.6, y + s * 0.14, x + s * 0.8, y + s * 0.86),
                s * 0.06,
                c,
            )
        }
        Glyph::Previous => {
            fill(
                dc,
                rect(x + s * 0.12, y + s * 0.18, x + s * 0.24, y + s * 0.82),
                s * 0.04,
                c,
            )?;
            fill_polygon(gfx, dc, &[p(0.88, 0.18), p(0.88, 0.82), p(0.28, 0.5)], c)
        }
        Glyph::Next => {
            fill(
                dc,
                rect(x + s * 0.76, y + s * 0.18, x + s * 0.88, y + s * 0.82),
                s * 0.04,
                c,
            )?;
            fill_polygon(gfx, dc, &[p(0.12, 0.18), p(0.12, 0.82), p(0.72, 0.5)], c)
        }
        Glyph::Close => {
            line(dc, p(0.22, 0.22), p(0.78, 0.78), stroke * 1.2, c)?;
            line(dc, p(0.78, 0.22), p(0.22, 0.78), stroke * 1.2, c)
        }
        Glyph::Speaker(muted, waves) => {
            fill_polygon(
                gfx,
                dc,
                &[
                    p(0.06, 0.36),
                    p(0.24, 0.36),
                    p(0.48, 0.14),
                    p(0.48, 0.86),
                    p(0.24, 0.64),
                    p(0.06, 0.64),
                ],
                c,
            )?;
            if muted {
                line(dc, p(0.62, 0.36), p(0.9, 0.64), stroke, c)?;
                return line(dc, p(0.9, 0.36), p(0.62, 0.64), stroke, c);
            }
            for i in 0..waves.min(3) {
                let r = s * (0.16 + 0.15 * f32::from(i));
                arc(gfx, dc, p(0.5, 0.5), r, (-45.0, 45.0), stroke, c)?;
            }
            Ok(())
        }
        Glyph::Sun => {
            dot(dc, x + s * 0.5, y + s * 0.5, s * 0.2, c)?;
            for i in 0..8 {
                let a = (crate::units::f(i) * 45.0).to_radians();
                let (sn, cs) = a.sin_cos();
                line(
                    dc,
                    p(0.5 + 0.32 * cs, 0.5 + 0.32 * sn),
                    p(0.5 + 0.46 * cs, 0.5 + 0.46 * sn),
                    stroke,
                    c,
                )?;
            }
            Ok(())
        }
        Glyph::Wifi => {
            dot(dc, x + s * 0.5, y + s * 0.82, s * 0.08, c)?;
            for r in [0.26, 0.48] {
                arc(gfx, dc, p(0.5, 0.86), s * r, (-135.0, -45.0), stroke, c)?;
            }
            Ok(())
        }
        Glyph::Ethernet => {
            fill(
                dc,
                rect(x + s * 0.38, y + s * 0.1, x + s * 0.62, y + s * 0.34),
                s * 0.04,
                c,
            )?;
            line(dc, p(0.5, 0.34), p(0.5, 0.6), stroke, c)?;
            line(dc, p(0.18, 0.6), p(0.82, 0.6), stroke, c)?;
            for fx in [0.18, 0.82] {
                fill(
                    dc,
                    rect(
                        x + s * (fx - 0.12),
                        y + s * 0.66,
                        x + s * (fx + 0.12),
                        y + s * 0.9,
                    ),
                    s * 0.04,
                    c,
                )?;
            }
            Ok(())
        }
        Glyph::Offline => {
            arc(
                gfx,
                dc,
                p(0.5, 0.86),
                s * 0.48,
                (-135.0, -45.0),
                stroke,
                fade(c, 0.4),
            )?;
            line(dc, p(0.16, 0.16), p(0.84, 0.84), stroke, c)
        }
        Glyph::Meter => {
            for (i, h) in [0.4_f32, 0.7, 0.55].iter().enumerate() {
                let l = x + s * (0.12 + 0.28 * crate::units::fz(i));
                fill(
                    dc,
                    rect(l, y + s * (0.9 - h), l + s * 0.2, y + s * 0.9),
                    s * 0.05,
                    c,
                )?;
            }
            Ok(())
        }
        Glyph::Bell => {
            fill_polygon(
                gfx,
                dc,
                &[
                    p(0.5, 0.1),
                    p(0.72, 0.28),
                    p(0.76, 0.62),
                    p(0.88, 0.74),
                    p(0.12, 0.74),
                    p(0.24, 0.62),
                    p(0.28, 0.28),
                ],
                c,
            )?;
            dot(dc, x + s * 0.5, y + s * 0.84, s * 0.09, c)
        }
        Glyph::Calendar => {
            let b = brush(dc, c)?;
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                dc.DrawRoundedRectangle(
                    &rounded(
                        x + s * 0.12,
                        y + s * 0.18,
                        x + s * 0.88,
                        y + s * 0.88,
                        s * 0.1,
                    ),
                    &b,
                    stroke,
                    None,
                );
            }
            fill(
                dc,
                rect(x + s * 0.12, y + s * 0.18, x + s * 0.88, y + s * 0.38),
                s * 0.06,
                c,
            )?;
            dot(dc, x + s * 0.36, y + s * 0.6, s * 0.06, c)?;
            dot(dc, x + s * 0.64, y + s * 0.6, s * 0.06, c)
        }
        Glyph::Battery(percent, charging) => {
            let b = brush(dc, c)?;
            let (l, t, r, bt) = (x + s * 0.04, y + s * 0.28, x + s * 0.86, y + s * 0.72);
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                dc.DrawRoundedRectangle(&rounded(l, t, r, bt, s * 0.1), &b, stroke * 0.8, None);
            }
            fill(
                dc,
                rect(r + s * 0.02, y + s * 0.42, r + s * 0.1, y + s * 0.58),
                s * 0.03,
                c,
            )?;
            let inset = s * 0.09;
            let f = f32::from(percent.min(100)) / 100.0;
            let fc = if percent <= 15 && !charging {
                of(theme::DANGER, 1.0)
            } else {
                c
            };
            fill(
                dc,
                rect(
                    l + inset,
                    t + inset,
                    l + inset + (r - l - inset * 2.0) * f,
                    bt - inset,
                ),
                s * 0.04,
                fc,
            )?;
            if charging {
                let g = s * 0.5;
                return glyph(
                    gfx,
                    dc,
                    Glyph::Bolt,
                    (x + s * 0.2, y + s * 0.25, g),
                    of(theme::SUCCESS, 1.0),
                );
            }
            Ok(())
        }
        Glyph::Note
        | Glyph::Cup
        | Glyph::Headphones
        | Glyph::Dots(..)
        | Glyph::Sparkle
        | Glyph::Timer
        | Glyph::Tray => extra(gfx, dc, g, (x, y, s), c),
        Glyph::Cloud => {
            dot(dc, x + s * 0.36, y + s * 0.56, s * 0.2, c)?;
            dot(dc, x + s * 0.58, y + s * 0.46, s * 0.26, c)?;
            fill(
                dc,
                rect(x + s * 0.16, y + s * 0.56, x + s * 0.86, y + s * 0.78),
                s * 0.11,
                c,
            )
        }
    }
}

/// The glyphs of the newer chips and the island's empty cover, drawn like the rest: strokes of
/// one weight and plain fills, in the colour asked for.
#[expect(clippy::too_many_lines, reason = "every newer glyph in one place")]
fn extra(
    gfx: &Gfx,
    dc: &ID2D1DeviceContext,
    g: Glyph,
    (x, y, s): (f32, f32, f32),
    c: D2D1_COLOR_F,
) -> Result<()> {
    let p = |fx: f32, fy: f32| (x + fx * s, y + fy * s);
    let stroke = (s * 0.1).max(1.2);
    match g {
        Glyph::Note => {
            dot(dc, x + s * 0.3, y + s * 0.76, s * 0.13, c)?;
            dot(dc, x + s * 0.72, y + s * 0.66, s * 0.13, c)?;
            line(dc, p(0.41, 0.78), p(0.41, 0.2), stroke, c)?;
            line(dc, p(0.83, 0.68), p(0.83, 0.1), stroke, c)?;
            fill_polygon(
                gfx,
                dc,
                &[p(0.36, 0.16), p(0.88, 0.04), p(0.88, 0.2), p(0.36, 0.32)],
                c,
            )
        }
        Glyph::Sparkle => {
            let star = |cx: f32, cy: f32, r: f32, w: f32| {
                [
                    p(cx, cy - r),
                    p(cx + w, cy - w),
                    p(cx + r, cy),
                    p(cx + w, cy + w),
                    p(cx, cy + r),
                    p(cx - w, cy + w),
                    p(cx - r, cy),
                    p(cx - w, cy - w),
                ]
            };
            fill_polygon(gfx, dc, &star(0.42, 0.56, 0.42, 0.1), c)?;
            fill_polygon(gfx, dc, &star(0.8, 0.2, 0.18, 0.05), c)
        }
        Glyph::Timer => {
            let (cx, cy, r) = (x + s * 0.5, y + s * 0.56, s * 0.36);
            let b = brush(dc, c)?;
            let e = D2D1_ELLIPSE {
                point: Vector2::new(cx, cy),
                radiusX: r,
                radiusY: r,
            };
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe { dc.DrawEllipse(&raw const e, &b, stroke, None) };
            line(dc, p(0.38, 0.06), p(0.62, 0.06), stroke, c)?;
            line(dc, p(0.5, 0.06), p(0.5, 0.2), stroke, c)?;
            line(dc, (cx, cy), (cx + r * 0.42, cy - r * 0.5), stroke, c)
        }
        Glyph::Cup => {
            let b = brush(dc, c)?;
            // SAFETY: drawing on a context inside BeginDraw/EndDraw.
            unsafe {
                dc.DrawRoundedRectangle(
                    &rounded(
                        x + s * 0.14,
                        y + s * 0.36,
                        x + s * 0.7,
                        y + s * 0.84,
                        s * 0.1,
                    ),
                    &b,
                    stroke,
                    None,
                );
                dc.DrawRoundedRectangle(
                    &rounded(
                        x + s * 0.7,
                        y + s * 0.46,
                        x + s * 0.88,
                        y + s * 0.66,
                        s * 0.08,
                    ),
                    &b,
                    stroke,
                    None,
                );
            }
            line(dc, p(0.32, 0.12), p(0.32, 0.26), stroke, c)?;
            line(dc, p(0.52, 0.12), p(0.52, 0.26), stroke, c)
        }
        Glyph::Headphones => {
            arc(
                gfx,
                dc,
                (x + s * 0.5, y + s * 0.58),
                s * 0.36,
                (180.0 + 1.0, 360.0 - 1.0),
                stroke,
                c,
            )?;
            fill(
                dc,
                rect(x + s * 0.1, y + s * 0.54, x + s * 0.3, y + s * 0.88),
                s * 0.06,
                c,
            )?;
            fill(
                dc,
                rect(x + s * 0.7, y + s * 0.54, x + s * 0.9, y + s * 0.88),
                s * 0.06,
                c,
            )
        }
        Glyph::Dots(mic, camera) => {
            let r = s * 0.17;
            let mid = y + s * 0.5;
            let lit: Vec<theme::Rgb> = [(mic, theme::WARNING), (camera, theme::SUCCESS)]
                .into_iter()
                .filter_map(|(on, rgb)| on.then_some(rgb))
                .collect();
            let gap = s * 0.42;
            let first = x + s * 0.5 - gap * (crate::units::fz(lit.len().max(1)) - 1.0) / 2.0;
            for (i, rgb) in lit.into_iter().enumerate() {
                dot(dc, first + gap * crate::units::fz(i), mid, r, of(rgb, 1.0))?;
            }
            Ok(())
        }
        Glyph::Tray => {
            let w = (s * 0.13).max(1.3);
            line(dc, p(0.20, 0.64), p(0.50, 0.34), w, c)?;
            line(dc, p(0.50, 0.34), p(0.80, 0.64), w, c)
        }
        _ => Ok(()),
    }
}
