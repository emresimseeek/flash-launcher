//! The island's shape: the compact pill and the expanded card of each activity in DIPs, the morph
//! between them, its place at the top centre of a monitor and the pointer test. Pure numbers,
//! tested on every OS.

use super::activity::Live;

/// A width and height in DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

/// The compact pill's height; it matches the top bar so the two read as one strip.
pub const COMPACT_H: f32 = 32.0;
/// The gap between the top of the screen and the island.
pub const TOP_GAP: f32 = 4.0;
/// The corner radius of the expanded card.
pub const CARD_RADIUS: f32 = 24.0;
/// How far the ambient glow and the shadows reach past the island.
pub const HALO: f32 = 18.0;
/// The widest the island ever gets (the window is this wide plus the halo).
pub const MAX: Size = Size { w: 400.0, h: 156.0 };

/// The compact pill of `live`.
#[must_use]
pub fn compact(live: Live) -> Size {
    let w = match live {
        Live::Idle => 112.0,
        Live::Media => 236.0,
        Live::Timer => 184.0,
        Live::Sparks => 228.0,
        Live::Dictation => 200.0,
    };
    Size { w, h: COMPACT_H }
}

/// The expanded card of `live`.
#[must_use]
pub fn expanded(live: Live) -> Size {
    match live {
        Live::Idle => Size { w: 216.0, h: 48.0 },
        Live::Media => MAX,
        Live::Timer => Size { w: 300.0, h: 112.0 },
        Live::Sparks => Size { w: 324.0, h: 112.0 },
        Live::Dictation => Size { w: 312.0, h: 96.0 },
    }
}

/// The size `t` (0 compact .. 1 expanded) of the way between `a` and `b`; overshoot of a spring is
/// kept (it reads as a bounce) but never below zero.
#[must_use]
pub fn morph(a: Size, b: Size, t: f32) -> Size {
    Size {
        w: (a.w + (b.w - a.w) * t).max(0.0),
        h: (a.h + (b.h - a.h) * t).max(0.0),
    }
}

/// The corner radius of an island `size` tall at morph `t`: a full capsule when compact, the card
/// radius when open.
#[must_use]
pub fn radius(size: Size, t: f32) -> f32 {
    let capsule = size.h / 2.0;
    let card = CARD_RADIUS.min(capsule);
    capsule + (card - capsule) * t.clamp(0.0, 1.0)
}

/// The window's size in DIPs: the widest island plus its halo on the sides and below.
#[must_use]
pub fn window() -> Size {
    Size {
        w: MAX.w + HALO * 2.0,
        h: TOP_GAP + MAX.h + HALO,
    }
}

/// Where an island of `size` sits inside the window: `(left, top)` in DIPs, centred, `TOP_GAP`
/// below the top edge.
#[must_use]
pub fn place(size: Size) -> (f32, f32) {
    let win = window();
    ((win.w - size.w) / 2.0, TOP_GAP)
}

/// The horizontal offset placing an item of `item` pixels inside a monitor span of `span` pixels,
/// rounded consistently so `|left_margin - right_margin| <= 1.0`.
#[must_use]
pub fn center_in_span(span: f32, item: f32) -> f32 {
    ((span - item) / 2.0).round()
}

/// Whether the window point `(x, y)` (DIPs) is on an island of `size`, with `slack` DIPs around it.
#[must_use]
pub fn hit(size: Size, x: f32, y: f32, slack: f32) -> bool {
    let (l, t) = place(size);
    x >= l - slack && x <= l + size.w + slack && y >= t - slack - TOP_GAP && y <= t + size.h + slack
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod tests;
