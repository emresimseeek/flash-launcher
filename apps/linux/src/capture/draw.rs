//! Shared Cairo drawing model for Quick Capture annotations and Screen Draw overlays.
//! All coordinates use GTK4/Cairo top-left origin (`x` right, `y` down).

use std::f64::consts::FRAC_PI_2;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

/// Floating-point 2D point in logical surface coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub const fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Axis-aligned rectangle in logical top-left coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Builds a normalized non-negative rectangle from any two opposite corners.
    pub fn from_points(a: Point, b: Point) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            width: (b.x - a.x).abs(),
            height: (b.y - a.y).abs(),
        }
    }

    pub fn min_x(self) -> f64 {
        self.x
    }

    pub fn min_y(self) -> f64 {
        self.y
    }

    pub fn max_x(self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(self) -> f64 {
        self.y + self.height
    }

    pub fn mid_x(self) -> f64 {
        self.x + self.width * 0.5
    }

    pub fn mid_y(self) -> f64 {
        self.y + self.height * 0.5
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.max_x() && p.y >= self.y && p.y <= self.max_y()
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x0 = self.min_x().max(other.min_x());
        let y0 = self.min_y().max(other.min_y());
        let x1 = self.max_x().min(other.max_x());
        let y1 = self.max_y().min(other.max_y());
        if x1 > x0 && y1 > y0 {
            Some(Self::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }

    pub fn clamp_inside(self, canvas_w: f64, canvas_h: f64) -> Self {
        if canvas_w <= 0.0 || canvas_h <= 0.0 {
            return Self::ZERO;
        }
        let w = self.width.clamp(0.0, canvas_w);
        let h = self.height.clamp(0.0, canvas_h);
        let x = self.x.clamp(0.0, (canvas_w - w).max(0.0));
        let y = self.y.clamp(0.0, (canvas_h - h).max(0.0));
        Self::new(x, y, w, h)
    }

    pub fn rounded(self) -> Self {
        Self::new(
            self.x.round(),
            self.y.round(),
            self.width.round(),
            self.height.round(),
        )
    }
}

/// Linear RGB components in `0.0..=1.0` for Cairo calls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl Rgb {
    pub fn from_u32(rgb: u32) -> Self {
        Self {
            r: f64::from((rgb >> 16) & 0xFF) / 255.0,
            g: f64::from((rgb >> 8) & 0xFF) / 255.0,
            b: f64::from(rgb & 0xFF) / 255.0,
        }
    }
}

/// Arrow tip and symmetrical wing endpoints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrowHeadWings {
    pub tip: Point,
    pub left: Point,
    pub right: Point,
}

/// Computes symmetrical arrowhead wings pointing from `start` to `end`.
/// Returns `None` when the vector is degenerate or non-finite.
pub fn compute_arrow_head(
    start: Point,
    end: Point,
    head_length: f64,
    wing_angle_rad: f64,
    min_vector_len: f64,
) -> Option<ArrowHeadWings> {
    if !start.is_finite() || !end.is_finite() || !head_length.is_finite() {
        return None;
    }
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    if dx.hypot(dy) < min_vector_len {
        return None;
    }
    let angle = dy.atan2(dx);
    let left_angle = angle + std::f64::consts::PI - wing_angle_rad;
    let right_angle = angle + std::f64::consts::PI + wing_angle_rad;
    Some(ArrowHeadWings {
        tip: end,
        left: Point::new(
            end.x + left_angle.cos() * head_length,
            end.y + left_angle.sin() * head_length,
        ),
        right: Point::new(
            end.x + right_angle.cos() * head_length,
            end.y + right_angle.sin() * head_length,
        ),
    })
}

/// Traces a smooth polyline using midpoint quadratic-to-cubic Bezier conversion,
/// matching CoreGraphics `addQuadCurve` parity.
pub fn trace_smooth_path(cr: &cairo::Context, points: &[Point]) {
    let Some(&first) = points.first() else {
        return;
    };
    cr.new_path();
    cr.move_to(first.x, first.y);
    match points.len() {
        1 => cr.line_to(first.x + 0.1, first.y + 0.1),
        2 => cr.line_to(points[1].x, points[1].y),
        _ => {
            let mut cur = first;
            for i in 1..(points.len() - 1) {
                let ctrl = points[i];
                let mid = Point::new(
                    (ctrl.x + points[i + 1].x) * 0.5,
                    (ctrl.y + points[i + 1].y) * 0.5,
                );
                // Exact degree elevation from quadratic (cur, ctrl, mid) to cubic.
                let cp1x = cur.x + (2.0 / 3.0) * (ctrl.x - cur.x);
                let cp1y = cur.y + (2.0 / 3.0) * (ctrl.y - cur.y);
                let cp2x = mid.x + (2.0 / 3.0) * (ctrl.x - mid.x);
                let cp2y = mid.y + (2.0 / 3.0) * (ctrl.y - mid.y);
                cr.curve_to(cp1x, cp1y, cp2x, cp2y, mid.x, mid.y);
                cur = mid;
            }
            let last = points[points.len() - 1];
            cr.line_to(last.x, last.y);
        }
    }
}

/// Draws a line shaft with symmetrical open arrowhead wings.
#[allow(clippy::too_many_arguments)]
pub fn draw_arrow(
    cr: &cairo::Context,
    start: Point,
    end: Point,
    color: Rgb,
    alpha: f64,
    width: f64,
    head_length: f64,
    wing_angle_rad: f64,
    min_vector_len: f64,
) {
    cr.set_source_rgba(color.r, color.g, color.b, alpha);
    cr.set_line_width(width);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.new_path();
    cr.move_to(start.x, start.y);
    cr.line_to(end.x, end.y);
    let _ = cr.stroke();

    if let Some(wings) = compute_arrow_head(start, end, head_length, wing_angle_rad, min_vector_len)
    {
        cr.new_path();
        cr.move_to(wings.left.x, wings.left.y);
        cr.line_to(wings.tip.x, wings.tip.y);
        cr.line_to(wings.right.x, wings.right.y);
        let _ = cr.stroke();
    }
}

/// Traces a rounded rectangle path clamped to half the shorter edge.
pub fn rounded_rect_path(cr: &cairo::Context, rect: Rect, radius: f64) {
    let r = radius.clamp(0.0, (rect.width.min(rect.height) * 0.5).max(0.0));
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.max_x();
    let y1 = rect.max_y();
    cr.new_sub_path();
    cr.arc(x1 - r, y0 + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x1 - r, y1 - r, r, 0.0, FRAC_PI_2);
    cr.arc(x0 + r, y1 - r, r, FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x0 + r, y0 + r, r, std::f64::consts::PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// Draws crisp outlined annotation text directly in Cairo (works identically live and on PNG export).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_with_outline(
    cr: &cairo::Context,
    text: &str,
    origin: Point,
    font_size: f64,
    fill: Rgb,
    outline: Rgb,
    outline_alpha: f64,
    outline_width: f64,
) {
    if text.is_empty() {
        return;
    }
    let _ = cr.save();
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(font_size);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.move_to(origin.x, origin.y + font_size);
    cr.text_path(text);
    cr.set_source_rgba(outline.r, outline.g, outline.b, outline_alpha);
    cr.set_line_width(outline_width);
    let _ = cr.stroke_preserve();
    cr.set_source_rgb(fill.r, fill.g, fill.b);
    let _ = cr.fill();
    let _ = cr.restore();
}

/// Applies deterministic block-averaging pixelation inside `blur_rect` onto a native-endian
/// `cairo::Format::ARgb32` buffer (irreversible redaction matching `QuickCaptureRenderer.swift`).
#[allow(clippy::too_many_arguments)]
pub fn apply_pixelation_argb32(
    data: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    stride: usize,
    selection: Rect,
    blur_rect: Rect,
    scale_x: f64,
    scale_y: f64,
    block_px: usize,
) {
    let Some(clipped) = blur_rect.intersection(selection) else {
        return;
    };
    if clipped.width < 1.0 || clipped.height < 1.0 {
        return;
    }
    let block = block_px.max(1);
    let x0 = ((clipped.min_x() - selection.min_x()) * scale_x)
        .floor()
        .max(0.0) as usize;
    let x1 = ((clipped.max_x() - selection.min_x()) * scale_x)
        .ceil()
        .min(buf_w as f64) as usize;
    let y0 = ((clipped.min_y() - selection.min_y()) * scale_y)
        .floor()
        .max(0.0) as usize;
    let y1 = ((clipped.max_y() - selection.min_y()) * scale_y)
        .ceil()
        .min(buf_h as f64) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let mut by = y0;
    while by < y1 {
        let by_end = (by + block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let bx_end = (bx + block).min(x1);
            let (mut sa, mut sr, mut sg, mut sb, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for py in by..by_end {
                let row = py * stride;
                for px in bx..bx_end {
                    let off = row + px * 4;
                    if off + 4 > data.len() {
                        continue;
                    }
                    let word = u32::from_ne_bytes([
                        data[off],
                        data[off + 1],
                        data[off + 2],
                        data[off + 3],
                    ]);
                    sa += u64::from((word >> 24) & 0xFF);
                    sr += u64::from((word >> 16) & 0xFF);
                    sg += u64::from((word >> 8) & 0xFF);
                    sb += u64::from(word & 0xFF);
                    count += 1;
                }
            }
            if let (Some(aa), Some(ar), Some(ag), Some(ab)) = (
                sa.checked_div(count),
                sr.checked_div(count),
                sg.checked_div(count),
                sb.checked_div(count),
            ) {
                let avg =
                    ((aa as u32) << 24) | ((ar as u32) << 16) | ((ag as u32) << 8) | ab as u32;
                let bytes = avg.to_ne_bytes();
                for py in by..by_end {
                    let row = py * stride;
                    for px in bx..bx_end {
                        let off = row + px * 4;
                        if off + 4 <= data.len() {
                            data[off..off + 4].copy_from_slice(&bytes);
                        }
                    }
                }
            }
            bx += block;
        }
        by += block;
    }
}

/// Decodes raw PNG/image bytes via `gdk::Texture` into a Cairo `ARgb32` surface and a raw
/// straight-alpha RGBA pixel buffer (width, height, surface, rgba).
pub fn decode_png_to_surface(bytes: &[u8]) -> Result<(i32, i32, cairo::ImageSurface), String> {
    let gbytes = glib::Bytes::from(bytes);
    let tex =
        gdk::Texture::from_bytes(&gbytes).map_err(|e| format!("Could not decode image: {e}"))?;
    texture_to_surface(&tex)
}

/// Copies a `gdk::Texture` into a native-endian `cairo::ImageSurface` (`ARgb32`).
pub fn texture_to_surface(tex: &gdk::Texture) -> Result<(i32, i32, cairo::ImageSurface), String> {
    let w = tex.width();
    let h = tex.height();
    if w <= 0 || h <= 0 {
        return Err("Image has empty dimensions.".to_owned());
    }
    let rgba_stride = w as usize * 4;
    let mut rgba = vec![0u8; rgba_stride * h as usize];
    tex.download(&mut rgba, rgba_stride);

    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h)
        .map_err(|e| format!("Could not allocate Cairo surface: {e}"))?;
    let surf_stride = surface.stride() as usize;
    {
        let mut dst = surface
            .data()
            .map_err(|e| format!("Could not map Cairo surface: {e}"))?;
        for y in 0..h as usize {
            let src_row = &rgba[y * rgba_stride..(y + 1) * rgba_stride];
            let dst_off = y * surf_stride;
            for x in 0..w as usize {
                let s = x * 4;
                let a = u32::from(src_row[s + 3]);
                let r = (u32::from(src_row[s]) * a + 127) / 255;
                let g = (u32::from(src_row[s + 1]) * a + 127) / 255;
                let b = (u32::from(src_row[s + 2]) * a + 127) / 255;
                let packed = (a << 24) | (r << 16) | (g << 8) | b;
                dst[dst_off + s..dst_off + s + 4].copy_from_slice(&packed.to_ne_bytes());
            }
        }
    }
    surface.mark_dirty();
    Ok((w, h, surface))
}

/// Encodes a `cairo::ImageSurface` into valid RGBA PNG bytes via the shared pure-Rust encoder.
pub fn encode_surface_png(surface: &cairo::ImageSurface) -> Result<Vec<u8>, String> {
    let w = surface.width();
    let h = surface.height();
    if w <= 0 || h <= 0 {
        return Err("Cannot encode an empty image surface.".to_owned());
    }
    let stride = surface.stride() as usize;
    let mut copy = surface.clone();
    let data = copy
        .data()
        .map_err(|e| format!("Could not read Cairo surface pixels: {e}"))?;
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0); // PNG filter: None
        let row = y * stride;
        for x in 0..w as usize {
            let off = row + x * 4;
            if off + 4 > data.len() {
                raw.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let word = u32::from_ne_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
            let a = (word >> 24) & 0xFF;
            let (r, g, b) = if a == 0 {
                (0, 0, 0)
            } else if a == 255 {
                (
                    ((word >> 16) & 0xFF) as u8,
                    ((word >> 8) & 0xFF) as u8,
                    (word & 0xFF) as u8,
                )
            } else {
                let unpre = |c: u32| ((c * 255 + a / 2) / a).min(255) as u8;
                (
                    unpre((word >> 16) & 0xFF),
                    unpre((word >> 8) & 0xFF),
                    unpre(word & 0xFF),
                )
            };
            raw.extend_from_slice(&[r, g, b, a as u8]);
        }
    }
    Ok(crate::qr_media::encode_rgba_png(w as u32, h as u32, &raw))
}

/// Samples a single pixel from a `cairo::Format::ARgb32` surface as `(r, g, b)` (0..=255).
pub fn sample_surface_rgb(
    surface: &mut cairo::ImageSurface,
    x: i32,
    y: i32,
) -> Option<(u8, u8, u8)> {
    let w = surface.width();
    let h = surface.height();
    if w <= 0 || h <= 0 {
        return None;
    }
    let px = x.clamp(0, w - 1) as usize;
    let py = y.clamp(0, h - 1) as usize;
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?;
    let off = py * stride + px * 4;
    if off + 4 > data.len() {
        return None;
    }
    let word = u32::from_ne_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
    let a = (word >> 24) & 0xFF;
    let (r, g, b) = if a == 0 {
        (0, 0, 0)
    } else if a == 255 {
        (
            ((word >> 16) & 0xFF) as u8,
            ((word >> 8) & 0xFF) as u8,
            (word & 0xFF) as u8,
        )
    } else {
        let unpre = |c: u32| ((c * 255 + a / 2) / a).min(255) as u8;
        (
            unpre((word >> 16) & 0xFF),
            unpre((word >> 8) & 0xFF),
            unpre(word & 0xFF),
        )
    };
    Some((r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_clamps_rectangles() {
        let r = Rect::from_points(Point::new(100.0, 80.0), Point::new(20.0, 10.0));
        assert_eq!(r, Rect::new(20.0, 10.0, 80.0, 70.0));
        assert_eq!(
            Rect::new(-10.0, 90.0, 50.0, 40.0).clamp_inside(100.0, 100.0),
            Rect::new(0.0, 60.0, 50.0, 40.0)
        );
        assert_eq!(
            Rect::new(10.0, 10.0, 40.0, 40.0).intersection(Rect::new(30.0, 20.0, 50.0, 50.0)),
            Some(Rect::new(30.0, 20.0, 20.0, 30.0))
        );
        assert_eq!(
            Rect::new(0.0, 0.0, 10.0, 10.0).intersection(Rect::new(20.0, 20.0, 10.0, 10.0)),
            None
        );
    }

    #[test]
    fn arrow_head_returns_none_for_zero_length_and_is_symmetric() {
        assert!(
            compute_arrow_head(
                Point::new(5.0, 5.0),
                Point::new(5.0, 5.0),
                12.0,
                0.46,
                0.001
            )
            .is_none()
        );
        let wings = compute_arrow_head(
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            14.0,
            0.5,
            0.001,
        )
        .unwrap();
        assert!((wings.left.x - wings.right.x).abs() < 1e-9);
        assert!((wings.left.y + wings.right.y).abs() < 1e-9);
        assert!(wings.left.x < 100.0);
    }

    #[test]
    fn pixelation_averages_block_deterministically() {
        // 4x2 ARgb32 buffer: left 2x2 is red (0xFFFF0000), right 2x2 is blue (0xFF0000FF).
        let mut buf = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 0..4 {
                let word: u32 = if x < 2 { 0xFFFF_0000 } else { 0xFF00_00FF };
                let off = (y * 4 + x) * 4;
                buf[off..off + 4].copy_from_slice(&word.to_ne_bytes());
            }
        }
        apply_pixelation_argb32(
            &mut buf,
            4,
            2,
            16,
            Rect::new(0.0, 0.0, 4.0, 2.0),
            Rect::new(0.0, 0.0, 4.0, 2.0),
            1.0,
            1.0,
            4,
        );
        let first = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]);
        assert_eq!(first, 0xFF7F_007F);
        let last = u32::from_ne_bytes([buf[28], buf[29], buf[30], buf[31]]);
        assert_eq!(last, first);
    }
}
