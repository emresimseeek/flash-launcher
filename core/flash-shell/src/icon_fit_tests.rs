#![expect(
    clippy::many_single_char_names,
    reason = "image code names its axes and sizes"
)]

use super::*;

/// A `w` x `h` image with an opaque white square at `(x, y)` of side `s` (premultiplied).
fn square(w: u32, h: u32, (x, y, s): (u32, u32, u32)) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    for row in y..y + s {
        for col in x..x + s {
            let at = ((row * w + col) * 4) as usize;
            px[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    px
}

/// A filled circle of diameter `d` centred in a `w` x `w` image.
fn disc(w: u32, d: f32) -> Vec<u8> {
    let mut px = vec![0u8; (w * w * 4) as usize];
    let c = crate::units::fu(w) / 2.0;
    for row in 0..w {
        for col in 0..w {
            let (dx, dy) = (
                crate::units::fu(col) + 0.5 - c,
                crate::units::fu(row) + 0.5 - c,
            );
            if dx * dx + dy * dy <= (d / 2.0) * (d / 2.0) {
                let at = ((row * w + col) * 4) as usize;
                px[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    px
}

#[test]
fn bounds_find_the_drawn_part() {
    let px = square(32, 32, (6, 10, 12));
    assert_eq!(
        bounds(&px, 32, 32),
        Some(Bounds {
            x0: 6,
            y0: 10,
            x1: 18,
            y1: 22
        })
    );
    assert_eq!(bounds(&vec![0u8; 16 * 16 * 4], 16, 16), None);
}

#[test]
fn a_full_tile_fills_less_than_a_shaped_icon() {
    let tile = square(64, 64, (0, 0, 64));
    let b = bounds(&tile, 64, 64).unwrap();
    assert!((fill_for(b, coverage(&tile, 64, b)) - TILE_FILL).abs() < 1e-6);
    let round = disc(64, 60.0);
    let b = bounds(&round, 64, 64).unwrap();
    assert!((fill_for(b, coverage(&round, 64, b)) - 1.0).abs() < 1e-6);
}

#[test]
fn a_small_icon_with_wide_margins_is_brought_to_the_slot() {
    // The same circle drawn small in a big canvas, and large in a small one, end up the same size.
    let small = fit(&disc(128, 40.0), 128, 128, 48).unwrap();
    let large = fit(&disc(64, 50.0), 64, 64, 48).unwrap();
    let wb = |px: &[u8]| bounds(px, 48, 48).map(|b| b.x1 - b.x0);
    assert_eq!(wb(&small), wb(&large));
    assert!(wb(&small).is_some_and(|w| w >= 46));
}

#[test]
fn fitting_keeps_premultiplied_pixels_valid() {
    let out = fit(&disc(100, 90.0), 100, 100, 37).unwrap();
    for p in out.as_chunks::<4>().0 {
        assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    }
}

#[test]
fn an_icon_that_already_fills_its_size_is_kept_exactly() {
    let px = disc(48, 46.0);
    assert_eq!(fit(&px, 48, 48, 48), Some(px));
}

#[test]
fn a_framed_jumbo_tile_is_told_from_the_apps_own_icon() {
    // A border all round on the big one, a clear edge on the standard one: the shell framed it.
    let mut framed_big = square(64, 64, (0, 0, 64));
    for p in framed_big.as_chunks_mut::<4>().0.iter_mut().skip(64 * 2) {
        p[3] = p[3].min(90);
    }
    let small = disc(48, 40.0);
    assert!(framed((&framed_big, 64, 64), (&small, 48, 48)));
    // A real square tile app: both sizes have full edges, so the big one is kept.
    let tile = square(48, 48, (0, 0, 48));
    assert!(!framed((&framed_big, 64, 64), (&tile, 48, 48)));
    assert!(!framed((&disc(64, 60.0), 64, 64), (&small, 48, 48)));
}
