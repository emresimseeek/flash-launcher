use super::*;

fn icons(n: usize) -> Vec<SlotKind> {
    vec![SlotKind::Icon; n]
}

#[test]
fn falloff_is_one_at_the_pointer_and_zero_at_reach() {
    assert!((falloff(0.0, 100.0) - 1.0).abs() < 1e-6);
    assert!((falloff(50.0, 100.0) - 0.5).abs() < 1e-6);
    assert!(falloff(100.0, 100.0).abs() < 1e-6);
    assert!(falloff(-150.0, 100.0).abs() < 1e-6);
    assert!(falloff(f32::NAN, 100.0).abs() < 1e-6);
    assert!(falloff(1.0, 0.0).abs() < 1e-6);
}

#[test]
fn at_rest_every_icon_has_its_base_extent() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let l = lay_out(&icons(5), &m, 0.5, None, 1.0);
    assert!((l.length - l.rest_length).abs() < 1e-4);
    assert!(l.start.abs() < 1e-4);
    for s in &l.slots {
        assert!((s.scale - 1.0).abs() < 1e-6);
        assert!((s.extent - (m.cell + m.gap)).abs() < 1e-4);
    }
}

#[test]
fn magnified_icons_never_overlap() {
    let m = Metrics::new(48.0, 4.0, 1.5);
    let kinds = vec![
        SlotKind::Icon,
        SlotKind::Icon,
        SlotKind::Divider,
        SlotKind::Icon,
        SlotKind::Icon,
        SlotKind::Icon,
    ];
    let rest = rest_centers(&kinds, &m);
    let mut pointer = rest[0] - 60.0;
    while pointer < rest[5] + 60.0 {
        let l = lay_out(&kinds, &m, 0.65, Some(pointer), 1.0);
        for (i, pair) in l.slots.windows(2).enumerate() {
            let gap =
                (pair[1].center - pair[1].extent / 2.0) - (pair[0].center + pair[0].extent / 2.0);
            assert!(gap.abs() < 1e-3, "slots must tile exactly, gap {gap}");
            // The drawn icons themselves never touch (a divider draws no icon).
            let drawn = |k: usize, s: &Placed| {
                if kinds[k] == SlotKind::Icon {
                    m.icon * s.scale / 2.0
                } else {
                    0.0
                }
            };
            let right_of_first = pair[0].center + drawn(i, &pair[0]);
            let left_of_second = pair[1].center - drawn(i + 1, &pair[1]);
            assert!(left_of_second >= right_of_first - 1e-3);
        }
        pointer += 3.0;
    }
}

#[test]
fn the_icon_under_the_pointer_is_the_largest() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let kinds = icons(7);
    let rest = rest_centers(&kinds, &m);
    let l = lay_out(&kinds, &m, 0.5, Some(rest[3]), 1.0);
    let biggest = l
        .slots
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.scale.total_cmp(&b.1.scale))
        .map(|(i, _)| i);
    assert_eq!(biggest, Some(3));
    assert!((l.slots[3].scale - 1.5).abs() < 1e-4);
    // Symmetric neighbours grow equally.
    assert!((l.slots[2].scale - l.slots[4].scale).abs() < 1e-4);
    // The pill grows around its resting centre.
    assert!((l.start + l.length / 2.0 - l.rest_length / 2.0).abs() < 1e-3);
}

#[test]
fn hover_strength_scales_the_growth() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let kinds = icons(3);
    let c = rest_centers(&kinds, &m)[1];
    let half = lay_out(&kinds, &m, 0.4, Some(c), 0.5);
    assert!((half.slots[1].scale - 1.2).abs() < 1e-4);
    let none = lay_out(&kinds, &m, 0.4, Some(c), 0.0);
    assert!((none.slots[1].scale - 1.0).abs() < 1e-6);
}

#[test]
fn dividers_never_magnify() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let kinds = [SlotKind::Icon, SlotKind::Divider, SlotKind::Icon];
    let c = rest_centers(&kinds, &m)[1];
    let l = lay_out(&kinds, &m, 0.6, Some(c), 1.0);
    assert!((l.slots[1].scale - 1.0).abs() < 1e-6);
    assert!((l.slots[1].extent - m.divider).abs() < 1e-6);
}

#[test]
fn hit_and_drop_index() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let kinds = icons(4);
    let l = lay_out(&kinds, &m, 0.0, None, 0.0);
    assert_eq!(hit(&l, l.slots[2].center), Some(2));
    assert_eq!(hit(&l, -100.0), None);
    let centers = rest_centers(&kinds, &m);
    assert_eq!(drop_index(&centers, 0.0), 0);
    assert_eq!(drop_index(&centers, centers[1] + 1.0), 2);
    assert_eq!(drop_index(&centers, 10_000.0), 4);
}

#[test]
fn metrics_scale_with_dpi_and_keep_the_pill_round() {
    let a = Metrics::new(44.0, 8.0, 1.0);
    let b = Metrics::new(44.0, 8.0, 2.0);
    assert!((b.icon - 2.0 * a.icon).abs() < 1e-6);
    assert!(a.radius * 2.0 <= a.thickness);
    let bad = Metrics::new(44.0, 8.0, f32::NAN);
    assert_eq!(bad, a);
}

#[test]
fn weights_open_and_close_a_gap() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let kinds = icons(3);
    let full = lay_out(&kinds, &m, 0.0, None, 0.0);
    let same = lay_out_weighted(&kinds, &[1.0, 1.0, 1.0], &m, 0.0, None, 0.0);
    assert_eq!(full, same);
    let half = lay_out_weighted(&kinds, &[1.0, 0.5, 1.0], &m, 0.0, None, 0.0);
    let base = m.cell + m.gap;
    assert!((full.rest_length - half.rest_length - base / 2.0).abs() < 1e-3);
    let gone = lay_out_weighted(&kinds, &[1.0, 0.0, f32::NAN], &m, 0.0, None, 0.0);
    assert!(gone.slots[1].extent.abs() < 1e-6);
    assert!(
        (gone.slots[2].extent - base).abs() < 1e-3,
        "a bad weight counts as whole"
    );
}

#[test]
fn every_size_keeps_the_icon_near_58_percent_of_the_pill() {
    for p in PROFILES {
        let ratio = p.icon / p.pill;
        assert!((0.57..=0.59).contains(&ratio), "{p:?}");
    }
    // A hand-edited or older size snaps to the nearest one.
    assert!((profile(36.0).icon - 35.0).abs() < 1e-6);
    assert!((profile(64.0).icon - 44.0).abs() < 1e-6);
    assert!((profile(f32::NAN).icon - 28.0).abs() < 1e-6);
}

#[test]
fn extra_large_breathes_with_23_dips_between_icons_and_21_at_the_ends() {
    let m = Metrics::new(44.0, crate::dock::config::SPACING, 1.0);
    let kinds = icons(3);
    let l = lay_out(&kinds, &m, 0.0, None, 0.0);
    let air = (l.slots[1].center - l.slots[0].center) - m.icon;
    assert!((air - 23.0).abs() < 1e-3, "{air}");
    let edge = l.slots[0].center - m.icon / 2.0;
    assert!((edge - 21.0).abs() < 1e-3, "{edge}");
    assert!((m.thickness - 76.0).abs() < 1e-6 && (m.radius - 22.0).abs() < 1e-6);
    // The reach is 2.8 pitches.
    assert!((m.reach - 2.8 * 67.0).abs() < 1e-3);
}

#[test]
fn compact_matches_the_taskbar_and_puts_the_mark_5_dips_up() {
    let m = Metrics::new(28.0, crate::dock::config::SPACING, 1.0);
    assert!((m.thickness - 48.0).abs() < 1e-6);
    // The icon sits 1.5 DIPs above the centre line: 8.5 from the top, 11.5 from the bottom.
    assert!((m.pad - 11.5).abs() < 1e-4);
    // The 3.5 DIP mark spans 5..8.5 DIPs above the pill's bottom edge.
    assert!((m.dot - INDICATOR.2 / 2.0 - 5.0).abs() < 1e-4);
    assert!((m.reach - 131.6).abs() < 1e-3);
    // At the peak the lift is held to what the thin pill leaves.
    let lift = m.lift_at(1.42, 0.42);
    assert!((lift - 3.24).abs() < 0.01, "{lift}");
    assert!(m.lift_at(1.0, 0.42).abs() < 1e-6);
    let big = Metrics::new(44.0, crate::dock::config::SPACING, 1.0);
    assert!((big.lift_at(1.42, 0.42) - 4.0).abs() < 1e-4);
}

#[test]
fn slots_make_room_for_95_percent_of_a_cell_per_unit_of_scale() {
    let m = Metrics::new(44.0, 8.0, 1.0);
    let kinds = icons(3);
    let l = lay_out_scaled(&kinds, &[], &m, &[1.0, 1.42, 1.0], 0.42);
    assert!((l.slots[1].extent - (m.cell + m.gap + 0.42 * m.cell * SLOT_GROWTH)).abs() < 1e-3);
    assert!((l.length - l.rest_length - 0.42 * m.cell * SLOT_GROWTH).abs() < 1e-3);
    assert!((l.slots[1].lift - 4.0).abs() < 1e-4);
}

#[test]
fn dock_endcap_padding_divider_spacing_and_monitor_centering_are_symmetric() {
    let kinds = [
        SlotKind::Icon,
        SlotKind::Icon,
        SlotKind::Divider,
        SlotKind::Icon,
        SlotKind::Divider,
        SlotKind::Icon,
    ];
    for p in PROFILES {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let m = Metrics::new(p.icon, crate::dock::config::SPACING, scale);
            let l = lay_out(&kinds, &m, 0.42, None, 0.0);
            let (pad_left, pad_right) = pad_ends(&l, m.icon).expect("non-empty layout");
            assert!(
                (pad_left - pad_right).abs() < 1e-3,
                "endcap asymmetry: left={pad_left} right={pad_right} profile={p:?} scale={scale}"
            );
            // Every divider sits at the exact midpoint between its adjacent icon edges.
            for idx in [2_usize, 4] {
                let prev_right = l.slots[idx - 1].center + m.icon / 2.0;
                let next_left = l.slots[idx + 1].center - m.icon / 2.0;
                let left_gap = l.slots[idx].center - prev_right;
                let right_gap = next_left - l.slots[idx].center;
                assert!(
                    (left_gap - right_gap).abs() < 1e-3,
                    "divider {idx} asymmetry: left={left_gap} right={right_gap}"
                );
            }
            // Centered monitor placement keeps |left_gap - right_gap| <= 1 px across even and odd widths.
            for span in [1280.0_f32, 1365.0, 1366.0, 1920.0, 2560.0, 3440.0, 3840.0] {
                let left_gap = centered_origin(span, l.rest_length);
                let right_gap = span - (left_gap + l.rest_length);
                assert!(
                    (left_gap - right_gap).abs() <= 1.0 + 1e-3,
                    "dock centering off by >1px: span={span} len={} left={left_gap} right={right_gap}",
                    l.rest_length
                );
            }
        }
    }
}
