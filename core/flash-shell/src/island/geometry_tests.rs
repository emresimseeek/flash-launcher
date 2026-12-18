use super::*;

const ALL: [Live; 5] = [
    Live::Idle,
    Live::Media,
    Live::Timer,
    Live::Sparks,
    Live::Dictation,
];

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

#[test]
fn island_is_horizontally_symmetric_inside_window_and_on_every_monitor() {
    let win = window();
    for live in ALL {
        for s in [compact(live), expanded(live)] {
            let (l, _) = place(s);
            let r = win.w - (l + s.w);
            assert!(
                (l - r).abs() < 1e-4,
                "island not centred in window: left={l} right={r} live={live:?} size={s:?}"
            );
            for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
                let win_w_px = (win.w * scale).round();
                let pill_w_px = (s.w * scale).round();
                for monitor_w in [
                    1280.0_f32, 1365.0, 1366.0, 1440.0, 1920.0, 2560.0, 3440.0, 3840.0,
                ] {
                    let win_left = center_in_span(monitor_w, win_w_px);
                    let pill_left = win_left + (win_w_px - pill_w_px) / 2.0;
                    let pill_right_margin = monitor_w - (pill_left + pill_w_px);
                    assert!(
                        (pill_left - pill_right_margin).abs() <= 1.0 + 1e-3,
                        "island monitor asymmetry > 1px: mon={monitor_w} scale={scale} left={pill_left} right={pill_right_margin}"
                    );
                }
            }
        }
    }
}
