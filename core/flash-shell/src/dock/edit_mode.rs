//! Customize mode: the icons jiggle, each pin wears a remove badge, pins drag to a new place at
//! once and a Done button ends it. Pure: the jiggle, where the badge sits and what a click hits.
//! Everything is in the dock's (main axis, distance from the screen edge) coordinates.

use std::f32::consts::TAU;

/// The jiggle's turn either way, in radians.
pub const JIGGLE: f32 = 0.045;
/// Jiggles per second.
pub const JIGGLE_HZ: f32 = 6.5;
/// The remove badge's diameter as a share of the icon size.
pub const BADGE: f32 = 0.38;

/// The turn of icon `index` at `t` seconds into customize mode: neighbours swing out of step so
/// the row looks alive rather than marching.
#[must_use]
pub fn jiggle(t: f32, index: usize) -> f32 {
    if !t.is_finite() || t < 0.0 {
        return 0.0;
    }
    let phase = if index.is_multiple_of(2) { 0.0 } else { 0.5 };
    // Ease in over the first fifth of a second so entering the mode does not snap.
    let ramp = (t / 0.2).min(1.0);
    JIGGLE * ramp * (TAU * (JIGGLE_HZ * t + phase)).sin()
}

/// The centre of the remove badge of an icon centred at `main` that `icon` pixels tall stands
/// `base` pixels from the screen edge: its far top corner.
#[must_use]
pub fn badge_center(main: f32, base: f32, icon: f32) -> (f32, f32) {
    (main - icon * 0.4, base + icon * 0.92)
}

/// Whether `(main, cross)` hits the badge centred at `badge` for an icon of `icon` pixels; the
/// target is a little larger than the drawing so it is easy to hit.
#[must_use]
pub fn on_badge(badge: (f32, f32), main: f32, cross: f32, icon: f32) -> bool {
    let r = icon * BADGE * 0.5 * 1.35;
    let (dx, dy) = (main - badge.0, cross - badge.1);
    dx * dx + dy * dy <= r * r
}

/// Whether `(main, cross)` hits a Done button centred at `center` that is `w` by `h` pixels.
#[must_use]
pub fn on_done(center: (f32, f32), w: f32, h: f32, main: f32, cross: f32) -> bool {
    (main - center.0).abs() <= w / 2.0 && (cross - center.1).abs() <= h / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jiggle_stays_small_and_neighbours_differ() {
        for i in 0..200 {
            #[expect(clippy::cast_precision_loss, reason = "small loop index")]
            let t = i as f32 * 0.013;
            assert!(jiggle(t, 0).abs() <= JIGGLE + 1e-6);
            assert!(jiggle(t, 1).abs() <= JIGGLE + 1e-6);
        }
        assert!(jiggle(0.0, 0).abs() < 1e-6);
        let t = 0.6;
        assert!(
            (jiggle(t, 0) + jiggle(t, 1)).abs() < 1e-5,
            "half a cycle apart"
        );
        assert!(jiggle(t, 0).abs() > 0.0 || jiggle(t + 0.03, 0).abs() > 0.0);
        assert!(jiggle(f32::NAN, 3).abs() < 1e-6);
    }

    #[test]
    fn badge_sits_at_the_far_top_corner_and_is_easy_to_hit() {
        let (bm, bc) = badge_center(100.0, 10.0, 40.0);
        assert!((bm - 84.0).abs() < 1e-4 && (bc - 46.8).abs() < 1e-4);
        assert!(on_badge((bm, bc), bm, bc, 40.0));
        assert!(on_badge((bm, bc), bm + 9.0, bc, 40.0));
        assert!(!on_badge((bm, bc), bm + 20.0, bc, 40.0));
    }

    #[test]
    fn done_is_a_box() {
        assert!(on_done((50.0, 20.0), 40.0, 20.0, 69.0, 29.0));
        assert!(!on_done((50.0, 20.0), 40.0, 20.0, 71.0, 20.0));
    }
}
