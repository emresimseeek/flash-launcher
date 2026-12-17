use super::*;
use crate::topbar::tray_popup::popover_origin;

#[test]
fn chevron_glyph_matches_windows_11_segoe_fluent_icons_only() {
    assert!(is_chevron_glyph("\u{E971}"));
    assert!(is_chevron_glyph("\u{E972}"));
    assert!(is_chevron_glyph("\u{E70E}"));
    assert!(is_chevron_glyph("\u{E70D}"));
    assert!(!is_chevron_glyph(""));
    assert!(!is_chevron_glyph("\u{E839}")); // Network glyph
    assert!(!is_chevron_glyph("\u{E995}")); // Volume glyph
    assert!(!is_chevron_glyph("Show Hidden Icons"));
}

#[test]
fn ease_out_cubic_is_bounded_and_monotonic() {
    assert!(ease_out_cubic(-1.0).abs() < 1e-6);
    assert!(ease_out_cubic(0.0).abs() < 1e-6);
    assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
    assert!((ease_out_cubic(2.0) - 1.0).abs() < 1e-6);
    assert!(ease_out_cubic(f32::NAN).abs() < 1e-6);

    let mut prev = 0.0_f32;
    for step in 1..=100 {
        let cur = ease_out_cubic(crate::units::share(step, 100));
        assert!(cur >= prev, "step {step}: {cur} < {prev}");
        prev = cur;
    }
    // Ease-out starts fast: at t=0.5 it must already be past 0.85.
    assert!(ease_out_cubic(0.5) > 0.85);
}

#[test]
fn top_bar_slide_moves_strictly_downward_and_never_overlaps_top_bar() {
    let work = (0, 0, 1920, 1080);
    let anchor = (1672, 42); // Top Bar bottom at y=36, anchor 6px below.
    let size = (234, 114);
    let plan = SlidePlan::compute(anchor, size, work, 1.0, false);

    assert!(!plan.above);
    assert_eq!(plan.clip_edge_y, 36);
    assert_eq!(plan.target_y, 42);
    assert_eq!(plan.start_y, 36 - 114);
    assert!(
        plan.start_y < plan.target_y,
        "Top Bar must animate strictly top-to-bottom: start={} target={}",
        plan.start_y,
        plan.target_y
    );

    // During the reveal delay, the window stays hidden above the bar bottom.
    for t in [0, 30, 80, TOP_BAR_REVEAL_DELAY_MS - 1] {
        let f = plan.sample(t);
        assert_eq!(f.clip, ClipRegion::Hidden, "t={t}");
        assert_eq!(f.y, plan.start_y, "t={t}");
        assert!(!f.done);
    }

    // During the active slide, y increases monotonically and nothing ever paints above bar_bottom.
    let mut prev_y = plan.start_y;
    let total = plan.total_duration_ms();
    for t in TOP_BAR_REVEAL_DELAY_MS..=total {
        let f = plan.sample(t);
        assert!(
            f.y >= prev_y,
            "non-monotonic downward y at t={t}: {} < {prev_y}",
            f.y
        );
        prev_y = f.y;
        match f.clip {
            ClipRegion::Hidden => {}
            ClipRegion::Rect {
                left,
                top,
                right,
                bottom,
            } => {
                assert_eq!(left, 0);
                assert_eq!(right, size.0);
                assert_eq!(bottom, size.1);
                assert!(
                    f.y + top >= plan.clip_edge_y,
                    "Top Bar overlap at t={t}: y={} clip_top={} bar_bottom={}",
                    f.y,
                    top,
                    plan.clip_edge_y
                );
            }
            ClipRegion::None => {
                assert!(
                    f.y >= plan.clip_edge_y,
                    "unclipped overlap above Top Bar at t={t}: y={} < bar_bottom={}",
                    f.y,
                    plan.clip_edge_y
                );
            }
        }
    }

    // Final frame lands at exact popover_origin with native region restored.
    let end = plan.sample(total);
    assert_eq!(
        (end.x, end.y),
        popover_origin(anchor, size, work, 1.0, false)
    );
    assert_eq!(end.clip, ClipRegion::None);
    assert!(end.done);
}

#[test]
fn dock_slide_moves_strictly_upward_and_respects_dock_bounds() {
    let work = (0, 0, 1920, 1080);
    let anchor = (960, 1002); // Above bottom Dock
    let size = (234, 114);
    let plan = SlidePlan::compute(anchor, size, work, 1.0, true);

    assert!(plan.above);
    assert_eq!(plan.reveal_delay_ms, 0);
    let expected_end = popover_origin(anchor, size, work, 1.0, true);
    assert_eq!((plan.x, plan.target_y), expected_end);
    assert!(
        plan.start_y > plan.target_y,
        "Dock must animate strictly bottom-to-top: start={} target={}",
        plan.start_y,
        plan.target_y
    );

    // Monotonic upward travel, never painting below the dock anchor edge.
    let mut prev_y = plan.start_y;
    let total = plan.total_duration_ms();
    for t in 0..=total {
        let f = plan.sample(t);
        assert!(
            f.y <= prev_y,
            "non-monotonic upward y at t={t}: {} > {prev_y}",
            f.y
        );
        prev_y = f.y;
        match f.clip {
            ClipRegion::Hidden => {}
            ClipRegion::Rect {
                left,
                top,
                right,
                bottom,
            } => {
                assert_eq!(left, 0);
                assert_eq!(top, 0);
                assert_eq!(right, size.0);
                assert!(
                    f.y + bottom <= plan.clip_edge_y,
                    "Dock overlap at t={t}: y={} clip_bottom={} dock_edge={}",
                    f.y,
                    bottom,
                    plan.clip_edge_y
                );
            }
            ClipRegion::None => {
                assert!(
                    f.y + size.1 <= plan.clip_edge_y,
                    "unclipped overlap below Dock edge at t={t}: bottom={} > dock_edge={}",
                    f.y + size.1,
                    plan.clip_edge_y
                );
            }
        }
    }

    let end = plan.sample(total);
    assert_eq!((end.x, end.y), expected_end);
    assert_eq!(end.clip, ClipRegion::None);
    assert!(end.done);
}

#[test]
fn slide_plan_scales_with_dpi_and_clamps_to_monitor_work_area() {
    // Secondary offset monitor at 150% DPI.
    let work = (-1920, 0, 0, 1080);
    let top_plan = SlidePlan::compute((-40, 63), (351, 171), work, 1.5, false);
    assert!(top_plan.x >= work.0 + 6);
    assert!(top_plan.x + top_plan.width <= work.2 - 6);
    assert_eq!(top_plan.clip_edge_y, 63 - 9); // 6 DIP * 1.5 = 9 px
    assert!(top_plan.start_y < top_plan.target_y);

    let dock_plan = SlidePlan::compute((-960, 990), (351, 171), work, 1.5, true);
    assert_eq!(dock_plan.start_y - dock_plan.target_y, 27); // 18 DIP * 1.5 = 27 px
    assert!(dock_plan.start_y > dock_plan.target_y);
}

#[test]
fn open_animates_settles_and_disarms_cleanly() {
    let mut s = OverflowState::default();
    assert!(!s.is_busy());
    assert!(!s.is_animating());

    // Clicking while hidden starts opening.
    assert_eq!(s.on_toggle(1_000, false), ToggleDecision::Open(1));
    assert!(s.is_busy());
    assert!(!s.is_animating());

    // Still hidden within timeout -> keep waiting.
    assert_eq!(s.on_tick(1_100, false), TickDecision::KeepWaiting);

    // Window appears -> enters Animating.
    assert_eq!(s.on_tick(1_120, true), TickDecision::BeginAnimation);
    assert!(s.is_animating());
    assert_eq!(s.anim_elapsed_ms(1_170), Some(50));
    assert_eq!(s.on_tick(1_170, true), TickDecision::Animating);

    // Slide completes -> enters Settling and stops requesting compositor frames.
    s.on_animation_done(1_415);
    assert!(!s.is_animating());
    assert_eq!(
        s.on_tick(1_415 + ANCHOR_SETTLE_MS - 1, true),
        TickDecision::EnsureAnchored
    );

    // Settle expires -> disarm cleanly.
    assert_eq!(
        s.on_tick(1_415 + ANCHOR_SETTLE_MS, true),
        TickDecision::Disarm
    );
    assert!(!s.is_busy());
}

#[test]
fn hook_shown_transitions_opening_directly_into_animating() {
    let mut s = OverflowState::default();
    assert_eq!(s.on_toggle(500, false), ToggleDecision::Open(1));
    s.on_hook_shown(520);
    assert!(s.is_animating());
    assert_eq!(s.anim_elapsed_ms(550), Some(30));
    assert_eq!(s.on_tick(550, true), TickDecision::Animating);
    // If user dismisses early during animation, disarm right away.
    assert_eq!(s.on_tick(600, false), TickDecision::Disarm);
    assert!(!s.is_busy());
    assert!(!s.is_animating());
}

#[test]
fn falls_back_to_glass_on_timeout_or_matching_invoke_failure() {
    let mut s = OverflowState::default();
    assert_eq!(s.on_toggle(1_000, false), ToggleDecision::Open(1));
    // Stale sequence failure is ignored.
    assert!(!s.on_invoke_failed(99));
    assert!(s.is_busy());
    // Matching sequence failure triggers immediate fallback.
    assert!(s.on_invoke_failed(1));
    assert!(!s.is_busy());

    // Timeout without window showing also triggers fallback.
    assert_eq!(s.on_toggle(2_000, false), ToggleDecision::Open(2));
    assert_eq!(
        s.on_tick(2_000 + OPEN_TIMEOUT_MS - 1, false),
        TickDecision::KeepWaiting
    );
    assert_eq!(
        s.on_tick(2_000 + OPEN_TIMEOUT_MS, false),
        TickDecision::FallbackToGlass
    );
    assert!(!s.is_busy());
}

#[test]
fn toggle_while_visible_closes_and_debounces_fade_out() {
    let mut s = OverflowState::default();
    assert_eq!(s.on_toggle(5_000, true), ToggleDecision::Close);
    // Rapid click during fade-out while still visible is ignored.
    assert_eq!(
        s.on_toggle(5_000 + CLOSE_DEBOUNCE_MS - 1, true),
        ToggleDecision::Ignore
    );
    // Once window finishes hiding, timer disarms and next click opens again.
    assert_eq!(s.on_tick(5_180, false), TickDecision::Disarm);
    assert!(!s.is_busy());
    assert_eq!(s.on_toggle(5_200, false), ToggleDecision::Open(1));
}
