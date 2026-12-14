//! The genie warp: a window pours into its dock icon (minimize) or flows back out (restore). The
//! window picture is cut into thin bands across the direction of travel; each band is moved and
//! narrowed on its own schedule, the bands nearest the dock first, so the outline bends like a
//! funnel. Pure: the band rectangles for a progress value; drawing them is Windows glue.

#![expect(
    clippy::many_single_char_names,
    reason = "warp math names its rectangles, progress and band coordinates"
)]

use super::config::Edge;

/// A rectangle in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub left: f32,
    /// Top.
    pub top: f32,
    /// Right.
    pub right: f32,
    /// Bottom.
    pub bottom: f32,
}

impl Rect {
    /// Whether it has no area.
    #[must_use]
    pub fn empty(&self) -> bool {
        !(self.right > self.left && self.bottom > self.top)
    }
}

/// One band: which slice of the picture (fractions 0..1 along the travel) goes where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// Where the slice starts in the picture, 0..1.
    pub from: f32,
    /// Where it ends, 0..1.
    pub to: f32,
    /// Where it is drawn.
    pub dst: Rect,
}

/// How many bands the warp uses: enough that the bend reads as a curve.
pub const BANDS: usize = 96;
/// Seconds the effect lasts.
pub const SECONDS: f32 = 0.42;

fn smooth(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// A frame where "down" points at the dock's screen edge, so one set of formulas serves every edge.
fn to_frame(edge: Edge, r: Rect) -> Rect {
    match edge {
        Edge::Bottom => r,
        Edge::Left => Rect {
            left: r.top,
            right: r.bottom,
            top: -r.right,
            bottom: -r.left,
        },
        Edge::Right => Rect {
            left: r.top,
            right: r.bottom,
            top: r.left,
            bottom: r.right,
        },
    }
}

fn from_frame(edge: Edge, r: Rect) -> Rect {
    match edge {
        Edge::Bottom => r,
        Edge::Left => Rect {
            left: -r.bottom,
            right: -r.top,
            top: r.left,
            bottom: r.right,
        },
        Edge::Right => Rect {
            left: r.top,
            right: r.bottom,
            top: r.left,
            bottom: r.right,
        },
    }
}

/// The bands at `progress` (0 = the window where it is, 1 = inside the icon) for a window at
/// `window` going into an icon at `icon` on a dock along `edge`; empty when either rectangle has
/// no area. Restore plays the same bands with the progress running backwards.
#[must_use]
pub fn bands(window: Rect, icon: Rect, edge: Edge, progress: f32, count: usize) -> Vec<Band> {
    if window.empty() || icon.empty() || count == 0 || !progress.is_finite() {
        return Vec::new();
    }
    let p = progress.clamp(0.0, 1.0);
    let w = to_frame(edge, window);
    let t = to_frame(edge, icon);
    let (wc, whw) = (f32::midpoint(w.left, w.right), (w.right - w.left) / 2.0);
    let (tc, thw) = (f32::midpoint(t.left, t.right), (t.right - t.left) / 2.0);
    // Travel: every row slides from its place in the window to its place in the icon; rows nearer
    // the dock (v = 1) start sooner. Narrowing runs ahead of the travel, which makes the funnel.
    let at = |v: f32| {
        let travel = smooth(p * 1.5 - (1.0 - v) * 0.5);
        let narrow = smooth(p * 2.2 - (1.0 - v) * 1.1);
        let y = lerp(lerp(w.top, w.bottom, v), lerp(t.top, t.bottom, v), travel);
        let c = lerp(wc, tc, narrow);
        let hw = lerp(whw, thw, narrow);
        (y, c, hw)
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "a few dozen bands; exact in f32"
    )]
    let n = count as f32;
    let mut out = Vec::with_capacity(count);
    let mut prev = at(0.0);
    for i in 0..count {
        #[expect(clippy::cast_precision_loss, reason = "band index below count")]
        let v1 = (i + 1) as f32 / n;
        let next = at(v1);
        let hw = prev.2.max(next.2);
        let c = f32::midpoint(prev.1, next.1);
        let r = Rect {
            left: c - hw,
            right: c + hw,
            top: prev.0,
            bottom: next.0.max(prev.0),
        };
        #[expect(clippy::cast_precision_loss, reason = "band index below count")]
        let v0 = i as f32 / n;
        out.push(Band {
            from: v0,
            to: v1,
            dst: from_frame(edge, r),
        });
        prev = next;
    }
    out
}

/// The picture's opacity at `progress`: whole until it is nearly inside the icon.
#[must_use]
pub fn opacity(progress: f32) -> f32 {
    1.0 - smooth((progress - 0.82) / 0.18)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: Rect = Rect {
        left: 100.0,
        top: 100.0,
        right: 900.0,
        bottom: 700.0,
    };
    const ICON: Rect = Rect {
        left: 480.0,
        top: 1000.0,
        right: 528.0,
        bottom: 1048.0,
    };

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn at_zero_the_bands_tile_the_window() {
        let b = bands(WIN, ICON, Edge::Bottom, 0.0, 10);
        assert_eq!(b.len(), 10);
        assert!(near(b[0].dst.top, WIN.top) && near(b[9].dst.bottom, WIN.bottom));
        for band in &b {
            assert!(near(band.dst.left, WIN.left) && near(band.dst.right, WIN.right));
        }
        for pair in b.windows(2) {
            assert!(near(pair[0].dst.bottom, pair[1].dst.top));
            assert!(near(pair[0].to, pair[1].from));
        }
    }

    #[test]
    fn at_one_everything_is_inside_the_icon() {
        for band in bands(WIN, ICON, Edge::Bottom, 1.0, BANDS) {
            let d = band.dst;
            assert!(d.left >= ICON.left - 0.01 && d.right <= ICON.right + 0.01);
            assert!(d.top >= ICON.top - 0.01 && d.bottom <= ICON.bottom + 0.01);
        }
        assert!(near(opacity(1.0), 0.0) && near(opacity(0.0), 1.0));
    }

    #[test]
    fn bands_never_cross_and_the_dock_side_leads() {
        for step in 0..=20 {
            #[expect(clippy::cast_precision_loss, reason = "small loop index")]
            let p = step as f32 / 20.0;
            let b = bands(WIN, ICON, Edge::Bottom, p, BANDS);
            for pair in b.windows(2) {
                assert!(
                    pair[0].dst.bottom <= pair[1].dst.top + 0.01,
                    "crossed at {p}"
                );
            }
            if (0.1..0.9).contains(&p) {
                let top = b[0].dst.right - b[0].dst.left;
                let bottom = b[BANDS - 1].dst.right - b[BANDS - 1].dst.left;
                assert!(bottom <= top + 0.01, "the funnel opens upward at {p}");
            }
        }
    }

    #[test]
    fn side_docks_travel_sideways() {
        let icon = Rect {
            left: 0.0,
            top: 380.0,
            right: 48.0,
            bottom: 428.0,
        };
        let done = bands(WIN, icon, Edge::Left, 1.0, 8);
        for band in &done {
            assert!(band.dst.left >= -0.01 && band.dst.right <= 48.01);
            assert!(band.dst.top >= 379.99 && band.dst.bottom <= 428.01);
        }
        let start = bands(WIN, icon, Edge::Left, 0.0, 8);
        let (l, r) = start.iter().fold((f32::MAX, f32::MIN), |(l, r), b| {
            (l.min(b.dst.left), r.max(b.dst.right))
        });
        assert!(near(l, WIN.left) && near(r, WIN.right));
        let right = Rect {
            left: 1800.0,
            top: 380.0,
            right: 1848.0,
            bottom: 428.0,
        };
        for band in bands(WIN, right, Edge::Right, 1.0, 8) {
            assert!(band.dst.left >= 1799.99 && band.dst.right <= 1848.01);
        }
    }

    #[test]
    fn nothing_to_warp() {
        let flat = Rect {
            bottom: WIN.top,
            ..WIN
        };
        assert_eq!(bands(flat, ICON, Edge::Bottom, 0.5, 8), Vec::new());
        assert_eq!(bands(WIN, ICON, Edge::Bottom, f32::NAN, 8), Vec::new());
        assert_eq!(bands(WIN, ICON, Edge::Bottom, 0.5, 0), Vec::new());
    }
}
