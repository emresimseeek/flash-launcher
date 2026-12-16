use super::*;

fn chips(widths: &[(f32, u8)]) -> Vec<Want> {
    widths
        .iter()
        .map(|&(width, keep)| Want { width, keep })
        .collect()
}

fn input(width: f32, gap: Option<(f32, f32)>, c: &[(f32, u8)]) -> Input {
    Input {
        width,
        mark: 24.0,
        name: 120.0,
        spacing: 8.0,
        gap,
        chips: chips(c),
    }
}

#[test]
fn everything_fits_on_a_wide_bar() {
    let p = plan(&input(
        1800.0,
        Some((700.0, 1100.0)),
        &[(60.0, 1), (80.0, 8)],
    ));
    assert_eq!(p.name, 120.0);
    assert_eq!(
        p.chips,
        vec![Some(1800.0 - 80.0 - 8.0 - 60.0), Some(1720.0)]
    );
}

#[test]
fn chips_never_reach_into_the_island_gap() {
    let p = plan(&input(
        1000.0,
        Some((400.0, 700.0)),
        &[(100.0, 0), (100.0, 5), (100.0, 8)],
    ));
    for x in p.chips.iter().flatten() {
        assert!(*x >= 708.0, "{x}");
    }
    assert_eq!(p.chips[0], None, "the lowest priority goes first");
    assert!(p.chips[2].is_some(), "the clock stays");
}

#[test]
fn drops_follow_priority_not_position() {
    let p = plan(&input(300.0, None, &[(100.0, 8), (100.0, 0), (100.0, 5)]));
    assert!(p.chips[0].is_some());
    assert_eq!(p.chips[1], None);
}

#[test]
fn the_name_trims_then_hides() {
    let mut i = input(600.0, Some((200.0, 400.0)), &[(60.0, 8)]);
    i.name = 400.0;
    let p = plan(&i);
    assert!(p.name > 0.0 && p.name <= 200.0 - 8.0 - 24.0 - 8.0);
    let tight = plan(&input(600.0, Some((60.0, 400.0)), &[(60.0, 8)]));
    assert_eq!(tight.name, 0.0);
}

#[test]
fn chips_keep_bar_order_left_to_right() {
    let p = plan(&input(2000.0, None, &[(50.0, 3), (60.0, 1), (70.0, 8)]));
    let xs: Vec<f32> = p.chips.iter().flatten().copied().collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn centered_island_gap_gives_symmetric_clearance_and_flush_right_edge() {
    let width = 1900.0_f32;
    let gap_w = 240.0_f32;
    let gap_l = (width - gap_w) / 2.0;
    let gap_r = gap_l + gap_w;
    let p = plan(&input(
        width,
        Some((gap_l, gap_r)),
        &[(64.0, 2), (72.0, 5), (96.0, 8)],
    ));
    // Rightmost chip ends flush at `width` (matching the mark starting at 0 inside inner padding).
    let last_x = p.chips[2].expect("clock fits");
    assert!(((last_x + 96.0) - width).abs() < 1e-4);
    // Symmetric island gap inside inner bar.
    assert!(((width - gap_r) - gap_l).abs() < 1e-4);
}
