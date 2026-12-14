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
        assert!((s.extent - 52.0).abs() < 1e-4);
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
    let base = m.icon + m.spacing;
    assert!((full.rest_length - half.rest_length - base / 2.0).abs() < 1e-3);
    let gone = lay_out_weighted(&kinds, &[1.0, 0.0, f32::NAN], &m, 0.0, None, 0.0);
    assert!(gone.slots[1].extent.abs() < 1e-6);
    assert!(
        (gone.slots[2].extent - base).abs() < 1e-3,
        "a bad weight counts as whole"
    );
}
