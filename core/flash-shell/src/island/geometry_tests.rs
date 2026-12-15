use super::*;

const ALL: [Live; 4] = [Live::Idle, Live::Media, Live::Timer, Live::Dictation];

#[test]
fn every_shape_fits_the_window() {
    let win = window();
    for live in ALL {
        for s in [compact(live), expanded(live)] {
            assert!(s.w <= MAX.w && s.h <= MAX.h, "{live:?} {s:?}");
            let (l, t) = place(s);
            assert!(l >= HALO - 0.01 && l + s.w <= win.w - HALO + 0.01);
            assert!(t + s.h + HALO <= win.h + 0.01);
        }
    }
}

#[test]
fn expanded_is_never_smaller_than_compact() {
    for live in ALL {
        let (c, e) = (compact(live), expanded(live));
        assert!(e.w >= c.w && e.h >= c.h, "{live:?}");
    }
}

#[test]
fn morph_runs_from_one_end_to_the_other() {
    let (a, b) = (compact(Live::Media), expanded(Live::Media));
    assert_eq!(morph(a, b, 0.0), a);
    assert_eq!(morph(a, b, 1.0), b);
    let mid = morph(a, b, 0.5);
    assert!(mid.w > a.w && mid.w < b.w);
    assert!(morph(a, b, -50.0).w >= 0.0);
}

#[test]
fn radius_is_a_capsule_when_compact_and_the_card_radius_when_open() {
    let c = compact(Live::Timer);
    assert!((radius(c, 0.0) - c.h / 2.0).abs() < 1e-4);
    let e = expanded(Live::Timer);
    assert!((radius(e, 1.0) - CARD_RADIUS).abs() < 1e-4);
}

#[test]
fn the_hit_test_is_tight_around_the_island() {
    let s = compact(Live::Idle);
    let (l, t) = place(s);
    assert!(hit(s, l + 1.0, t + 1.0, 0.0));
    assert!(
        hit(s, l + s.w / 2.0, 0.0, 0.0),
        "the strip above the pill counts"
    );
    assert!(!hit(s, l - 10.0, t + 1.0, 4.0));
    assert!(!hit(s, l + 1.0, t + s.h + 10.0, 4.0));
}
