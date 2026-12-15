use super::*;

#[test]
fn dark_curve_pulls_highlights_down_and_keeps_black() {
    let c = readability(0.5, true);
    assert!((curve_at(c, 0.0)).abs() < 1e-6);
    assert!((curve_at(c, 1.0) - 0.75).abs() < 1e-6);
    // Monotonic over the whole range, so no colour inverts.
    let mut last = -1.0;
    for i in 0..=100 {
        let y = curve_at(c, f32::from(u8::try_from(i).unwrap()) / 100.0);
        assert!(y >= last);
        last = y;
    }
}

#[test]
fn light_curve_lifts_shadows_and_keeps_white() {
    let c = readability(0.5, false);
    assert!((curve_at(c, 0.0) - 0.25).abs() < 1e-6);
    assert!((curve_at(c, 1.0) - 1.0).abs() < 1e-6);
    let mut last = -1.0;
    for i in 0..=100 {
        let y = curve_at(c, f32::from(u8::try_from(i).unwrap()) / 100.0);
        assert!(y >= last && y <= 1.0 + 1e-6);
        last = y;
    }
}

#[test]
fn curve_strength_is_clamped() {
    assert_eq!(readability(f32::NAN, true), [0.0, 1.0, 0.0, 0.0]);
    assert_eq!(readability(7.0, true), readability(1.0, true));
    assert_eq!(readability(-1.0, false), readability(0.0, false));
}

#[test]
fn tint_weight_is_monotonic_and_bounded() {
    for dark in [true, false] {
        let mut last = 0.0;
        for i in 0..=100 {
            let w = tint_weight(f32::from(u8::try_from(i).unwrap()) / 100.0, dark);
            assert!(w >= last - 1e-6, "{dark} {i}");
            assert!((0.0..=0.9).contains(&w));
            last = w;
        }
    }
    // Smoked obsidian covers more than light glass at the same opacity.
    assert!(tint_weight(0.5, true) > tint_weight(0.5, false));
    assert!(tint_weight(0.5, true) >= 0.7);
    assert_eq!(
        tint_weight(f32::NAN, true),
        tint_weight(DEFAULT_OPACITY, true)
    );
}

#[test]
fn modes_resolve_to_their_fill() {
    let base = Style::default();
    assert!(matches!(resolve(base, 1.0), Fill::Glass(_)));
    assert_eq!(
        resolve(
            Style {
                mode: SurfaceMode::TrueBlack,
                ..base
            },
            1.0
        ),
        Fill::Solid([0, 0, 0])
    );
    assert_eq!(
        resolve(
            Style {
                mode: SurfaceMode::Solid,
                dark: false,
                ..base
            },
            1.0
        ),
        Fill::Solid(LIGHT_SOLID)
    );
    // Windows' transparency off turns glass solid.
    assert_eq!(
        resolve(
            Style {
                transparency: false,
                ..base
            },
            1.0
        ),
        Fill::Solid(DARK_SOLID)
    );
}

#[test]
fn glass_scales_its_blur_with_dpi() {
    let Fill::Glass(one) = resolve(Style::default(), 1.0) else {
        panic!("glass expected");
    };
    let Fill::Glass(two) = resolve(Style::default(), 2.0) else {
        panic!("glass expected");
    };
    assert!((two.blur_sigma - 2.0 * one.blur_sigma).abs() < 1e-4);
    let Fill::Glass(bad) = resolve(Style::default(), f32::NAN) else {
        panic!("glass expected");
    };
    assert_eq!(bad.blur_sigma, one.blur_sigma);
}

#[test]
fn radius_and_rim_have_floors_and_caps() {
    assert_eq!(clamp_radius(40.0, 100.0, 30.0), 15.0);
    assert_eq!(clamp_radius(-3.0, 100.0, 30.0), 0.0);
    assert_eq!(clamp_radius(10.4, 100.0, 30.0), 10.0);
    assert!((rim_width(1.0) - 1.35).abs() < 1e-6);
    assert!((rim_width(0.5) - 1.25).abs() < 1e-6);
    assert!(shadow_reach() > LIFT_SHADOW.blur);
}

#[test]
fn surface_mode_reads_snake_case() {
    let m: SurfaceMode = serde_json::from_str("\"true_black\"").unwrap();
    assert_eq!(m, SurfaceMode::TrueBlack);
}

#[test]
fn body_matrix_keeps_the_curve_end_points_and_forces_alpha() {
    for dark in [true, false] {
        let c = readability(0.5, dark);
        let m = body_matrix(c, 1.32);
        // A grey input stays grey whatever the saturation, so it shows the line alone.
        let grey = |x: f32| (0..3).map(|i| m[i * 4] * x).sum::<f32>() + m[16];
        assert!((grey(0.0) - curve_at(c, 0.0)).abs() < 1e-5);
        assert!((grey(1.0) - curve_at(c, 1.0)).abs() < 1e-5);
        // Alpha ignores the input and ends at 1.
        assert!((0..4).all(|i| m[i * 4 + 3].abs() < 1e-6) && (m[19] - 1.0).abs() < 1e-6);
    }
}

#[test]
fn body_matrix_saturation_spreads_colour_from_grey() {
    let m = body_matrix([0.0, 1.0, 0.0, 0.0], 1.32);
    // Pure red: more red out than in, and green and blue pushed below zero (clamped by the GPU).
    let red_out = m[0];
    let green_out = m[1];
    assert!(red_out > 1.0 && green_out < 0.0);
    let neutral = body_matrix([0.0, 1.0, 0.0, 0.0], 1.0);
    assert!((neutral[0] - 1.0).abs() < 1e-6 && neutral[1].abs() < 1e-6);
}

#[test]
fn the_dock_glass_is_lighter_only_on_a_dark_theme() {
    let style = |dark| Style {
        dark,
        ..Style::default()
    };
    let Fill::Glass(base) = resolve(style(true), 1.0) else {
        panic!("glass expected");
    };
    let Fill::Glass(dock_glass) = dock(resolve(style(true), 1.0), true) else {
        panic!("glass expected");
    };
    assert_eq!(dock_glass.tint, DOCK_DARK_TINT);
    assert!(dock_glass.tint_weight < base.tint_weight && dock_glass.tint_weight >= 0.5);
    assert_eq!(
        dock(resolve(style(false), 1.0), false),
        resolve(style(false), 1.0)
    );
    let solid = Fill::Solid([1, 2, 3]);
    assert_eq!(dock(solid, true), solid);
}
