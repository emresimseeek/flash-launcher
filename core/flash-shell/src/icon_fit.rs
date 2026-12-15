//! Optical sizing for dock icons. Apps ship icons with very different transparent margins, so
//! the same pixel size reads as a large icon next to a small one. Each icon is cropped to the
//! pixels it actually draws and scaled into the slot: a shaped icon (a circle, a glyph) fills it,
//! a full square tile fills a little less, so both carry the same visual weight. Pixels are
//! premultiplied BGRA throughout.

#![expect(
    clippy::many_single_char_names,
    reason = "image code names its axes and channels"
)]

/// An alpha at or above this counts as drawn when finding an icon's bounds.
const DRAWN: u8 = 8;
/// An alpha at or above this counts as solid when measuring how much of the bounds is filled.
const SOLID: u8 = 128;
/// A share of solid pixels inside the bounds above this makes the icon a square tile.
const TILE_COVERAGE: f32 = 0.9;
/// How much of the slot a square tile fills (a shaped icon fills all of it).
pub const TILE_FILL: f32 = 0.86;
/// An icon whose drawn part spans at least this percentage of its own size is not resized.
const KEEP_PERCENT: u32 = 88;

/// The drawn part of an image: `x0..x1` by `y0..y1` (end exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// Left column.
    pub x0: u32,
    /// Top row.
    pub y0: u32,
    /// One past the right column.
    pub x1: u32,
    /// One past the bottom row.
    pub y1: u32,
}

impl Bounds {
    fn w(self) -> u32 {
        self.x1 - self.x0
    }

    fn h(self) -> u32 {
        self.y1 - self.y0
    }
}

/// The smallest rectangle holding every drawn pixel of a `w` x `h` image, `None` when it is empty.
#[must_use]
pub fn bounds(pixels: &[u8], w: u32, h: u32) -> Option<Bounds> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if alpha(pixels, w, x, y) >= DRAWN {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x1 > x0 && y1 > y0).then_some(Bounds { x0, y0, x1, y1 })
}

/// The share of solid pixels inside `b`.
#[must_use]
pub fn coverage(pixels: &[u8], w: u32, b: Bounds) -> f32 {
    let mut solid = 0u64;
    for y in b.y0..b.y1 {
        for x in b.x0..b.x1 {
            if alpha(pixels, w, x, y) >= SOLID {
                solid += 1;
            }
        }
    }
    let area = u64::from(b.w()) * u64::from(b.h());
    crate::units::share(solid, area)
}

/// How much of the slot an icon with these bounds and coverage should fill.
#[must_use]
pub fn fill_for(b: Bounds, coverage: f32) -> f32 {
    let (w, h) = (b.w().max(1), b.h().max(1));
    let square = w.max(h) * 10 <= w.min(h) * 11;
    if square && coverage > TILE_COVERAGE {
        TILE_FILL
    } else {
        1.0
    }
}

/// The share of the outermost ring of pixels that is drawn. The shell, asked for an icon larger
/// than any the app has, frames its small icon on a jumbo tile whose border runs all round; an
/// app's own icon keeps some of its edge clear.
#[must_use]
pub fn edge_share(pixels: &[u8], w: u32, h: u32) -> f32 {
    if w < 2 || h < 2 {
        return 0.0;
    }
    let mut drawn = 0u64;
    let mut all = 0u64;
    for x in 0..w {
        for y in [0, h - 1] {
            all += 1;
            drawn += u64::from(alpha(pixels, w, x, y) >= DRAWN);
        }
    }
    for y in 1..h - 1 {
        for x in [0, w - 1] {
            all += 1;
            drawn += u64::from(alpha(pixels, w, x, y) >= DRAWN);
        }
    }
    crate::units::share(drawn, all)
}

/// Whether `big` is the shell's framed stand-in rather than the app's own art, judged against the
/// app's standard-size icon `small` (each as pixels, width, height).
#[must_use]
pub fn framed(big: (&[u8], u32, u32), small: (&[u8], u32, u32)) -> bool {
    edge_share(big.0, big.1, big.2) > 0.9 && edge_share(small.0, small.1, small.2) < 0.5
}

/// Crops `pixels` (`w` x `h`) to its drawn part and scales that into a centered `side` x `side`
/// square, `fill` of the side across its longer edge. `None` when nothing is drawn.
#[must_use]
pub fn fit(pixels: &[u8], w: u32, h: u32, side: u32) -> Option<Vec<u8>> {
    let b = bounds(pixels, w, h)?;
    let fill = fill_for(b, coverage(pixels, w, b));
    // An icon drawn at this very size that already nearly fills it is kept pixel for pixel: a
    // resample would only soften it.
    if w == side && h == side && fill >= 1.0 && b.w().max(b.h()) * 100 >= side * KEEP_PERCENT {
        return Some(pixels.to_vec());
    }
    let side_f = crate::units::fu(side);
    let scale = side_f * fill / crate::units::fu(b.w().max(b.h()));
    let (dw, dh) = (
        crate::units::fu(b.w()) * scale,
        crate::units::fu(b.h()) * scale,
    );
    let (ox, oy) = ((side_f - dw) / 2.0, (side_f - dh) / 2.0);
    let mut out = vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        for x in 0..side {
            // The destination pixel's square, in source pixels.
            let sx0 = (crate::units::fu(x) - ox) / scale + crate::units::fu(b.x0);
            let sy0 = (crate::units::fu(y) - oy) / scale + crate::units::fu(b.y0);
            let px = sample(pixels, w, b, (sx0, sy0), 1.0 / scale);
            let at = ((y * side + x) * 4) as usize;
            out[at..at + 4].copy_from_slice(&px);
        }
    }
    Some(out)
}

/// The average of the source over the square `(x, y)`..`(x + span, y + span)`, clipped to `b`
/// (area averaging when shrinking; when enlarging, `span` < 1 and this is a bilinear read).
fn sample(pixels: &[u8], w: u32, b: Bounds, (x, y): (f32, f32), span: f32) -> [u8; 4] {
    if span < 1.0 {
        return bilinear(pixels, w, b, x + span / 2.0 - 0.5, y + span / 2.0 - 0.5);
    }
    let (bx0, by0, bx1, by1) = (
        crate::units::fu(b.x0),
        crate::units::fu(b.y0),
        crate::units::fu(b.x1),
        crate::units::fu(b.y1),
    );
    let (x0, x1) = (x.max(bx0), (x + span).min(bx1));
    let (y0, y1) = (y.max(by0), (y + span).min(by1));
    if x1 <= x0 || y1 <= y0 {
        return [0; 4];
    }
    let mut acc = [0f32; 4];
    let mut row = y0.floor();
    while row < y1 {
        let wy = (row + 1.0).min(y1) - row.max(y0);
        let mut col = x0.floor();
        while col < x1 {
            let wx = (col + 1.0).min(x1) - col.max(x0);
            let p = pixel(pixels, w, col, row);
            for (a, v) in acc.iter_mut().zip(p) {
                *a += f32::from(v) * wx * wy;
            }
            col += 1.0;
        }
        row += 1.0;
    }
    let area = span * span;
    acc.map(|v| crate::units::to_u8(v / area))
}

fn bilinear(pixels: &[u8], w: u32, b: Bounds, x: f32, y: f32) -> [u8; 4] {
    let (lo_x, hi_x) = (crate::units::fu(b.x0), crate::units::fu(b.x1 - 1));
    let (lo_y, hi_y) = (crate::units::fu(b.y0), crate::units::fu(b.y1 - 1));
    if x < lo_x - 0.5 || x > hi_x + 0.5 || y < lo_y - 0.5 || y > hi_y + 0.5 {
        return [0; 4];
    }
    let (x, y) = (x.clamp(lo_x, hi_x), y.clamp(lo_y, hi_y));
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let (nx, ny) = ((fx + 1.0).min(hi_x), (fy + 1.0).min(hi_y));
    let corners = [
        (pixel(pixels, w, fx, fy), (1.0 - tx) * (1.0 - ty)),
        (pixel(pixels, w, nx, fy), tx * (1.0 - ty)),
        (pixel(pixels, w, fx, ny), (1.0 - tx) * ty),
        (pixel(pixels, w, nx, ny), tx * ty),
    ];
    let mut acc = [0f32; 4];
    for (p, k) in corners {
        for (a, v) in acc.iter_mut().zip(p) {
            *a += f32::from(v) * k;
        }
    }
    acc.map(crate::units::to_u8)
}

fn pixel(pixels: &[u8], w: u32, x: f32, y: f32) -> [u8; 4] {
    let at = ((crate::units::to_u32(y) * w + crate::units::to_u32(x)) * 4) as usize;
    pixels
        .get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .unwrap_or([0; 4])
}

fn alpha(pixels: &[u8], w: u32, x: u32, y: u32) -> u8 {
    pixels
        .get(((y * w + x) * 4 + 3) as usize)
        .copied()
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "icon_fit_tests.rs"]
mod tests;
