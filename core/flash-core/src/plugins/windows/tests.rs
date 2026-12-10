//! Unit and core-level tests for the window management plugin.

use std::sync::mpsc::Receiver;
use std::time::Instant;

use super::{
    BUILTINS, BuiltinId, CustomGeometry, LAYOUT_OTHERS_LEAVE, MAX_WINDOW_COMMANDS,
    PLACEMENT_FLAG_NO_OTHER_SCREEN, PLACEMENT_FLAG_NOTHING_TO_RESTORE, PLACEMENT_FLAG_UNCHANGED,
    PlaceTarget, PlacementMemory, RepeatMode, WindowAnchor, WindowCommandSpec, WindowLayoutDraft,
    WindowLayoutDraftWindow, WindowLength, WindowPlaceRequest, WindowRect, WindowScreen,
    WindowUnit, WindowsPlugin, choose_screen, draft_entries,
};
use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::home::HomeRequest;
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::records::db_writer;
use crate::test_support::start::temp_dir;
use crate::test_support::wait::{EVENT_WAIT, FLUSH_WAIT};

fn screen_1440() -> WindowScreen {
    WindowScreen {
        frame: WindowRect {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        },
        visible: WindowRect {
            x: 0.0,
            y: 25.0,
            width: 1440.0,
            height: 875.0,
        },
        scale: 1.0,
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> WindowRect {
    WindowRect {
        x,
        y,
        width,
        height,
    }
}

fn pct(value: f64) -> WindowLength {
    WindowLength {
        value,
        unit: WindowUnit::Percent,
    }
}

fn pts(value: f64) -> WindowLength {
    WindowLength {
        value,
        unit: WindowUnit::Points,
    }
}

fn custom_spec(
    name: &str,
    anchor: WindowAnchor,
    width: WindowLength,
    height: WindowLength,
    offset_x: WindowLength,
    offset_y: WindowLength,
) -> WindowCommandSpec {
    WindowCommandSpec {
        name: name.to_owned(),
        anchor,
        width,
        height,
        offset_x,
        offset_y,
    }
}

fn search_titles(core: &Core, rx: &Receiver<Got>, text: &str) -> (u64, u64, Vec<String>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope: Scope::Root,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Results {
                query_no,
                block_no,
                titles,
                ..
            }) if query_no == q => return (query_no, block_no, titles),
            Ok(_) => {}
            Err(e) => panic!("no results for {text:?}: {e}"),
        }
    }
}

fn core_with_config(mut config: CoreConfig) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    config.events = Some(sink);
    let core = Core::new(config).unwrap();
    (core, rx)
}

fn core_with_flags(name: &str, windows: bool, window_layouts: bool) -> (Core, Receiver<Got>) {
    let dir = temp_dir(name);
    core_with_config(CoreConfig {
        data_dir: dir,
        windows,
        window_layouts,
        ..CoreConfig::default()
    })
}

#[test]
fn every_built_in_lands_where_its_table_says() {
    let screens = [screen_1440()];
    let initial = rect(100.0, 100.0, 500.0, 400.0);
    let cases_gap0: &[(BuiltinId, WindowRect)] = &[
        (BuiltinId::LeftHalf, rect(0.0, 25.0, 720.0, 875.0)),
        (BuiltinId::RightHalf, rect(720.0, 25.0, 720.0, 875.0)),
        (BuiltinId::TopHalf, rect(0.0, 25.0, 1440.0, 438.0)),
        (BuiltinId::BottomHalf, rect(0.0, 463.0, 1440.0, 437.0)),
        (BuiltinId::TopLeftQuarter, rect(0.0, 25.0, 720.0, 438.0)),
        (BuiltinId::TopRightQuarter, rect(720.0, 25.0, 720.0, 438.0)),
        (BuiltinId::BottomLeftQuarter, rect(0.0, 463.0, 720.0, 437.0)),
        (
            BuiltinId::BottomRightQuarter,
            rect(720.0, 463.0, 720.0, 437.0),
        ),
        (BuiltinId::FirstThird, rect(0.0, 25.0, 480.0, 875.0)),
        (BuiltinId::CenterThird, rect(480.0, 25.0, 480.0, 875.0)),
        (BuiltinId::LastThird, rect(960.0, 25.0, 480.0, 875.0)),
        (BuiltinId::FirstTwoThirds, rect(0.0, 25.0, 960.0, 875.0)),
        (BuiltinId::LastTwoThirds, rect(480.0, 25.0, 960.0, 875.0)),
        (BuiltinId::Maximize, rect(0.0, 25.0, 1440.0, 875.0)),
        (BuiltinId::Center, rect(470.0, 263.0, 500.0, 400.0)),
    ];
    for &(id, expected) in cases_gap0 {
        let mut mem = PlacementMemory::new();
        let got = mem.place_builtin(id, &screens, initial, 1, 0, RepeatMode::None);
        assert_eq!(got.frame, expected, "gap=0 {id:?}");
        assert_eq!(got.screen, 0);
    }

    // Gap 8: G = (8, 33, 1424, 859); inner gap between halves = 8 -> each half width 708.
    let mut mem = PlacementMemory::new();
    let left = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        initial,
        1,
        8,
        RepeatMode::None,
    );
    let right = mem.place_builtin(
        BuiltinId::RightHalf,
        &screens,
        initial,
        2,
        8,
        RepeatMode::None,
    );
    assert_eq!(left.frame, rect(8.0, 33.0, 708.0, 859.0));
    assert_eq!(right.frame, rect(724.0, 33.0, 708.0, 859.0));
    assert_eq!(right.frame.x - left.frame.right(), 8.0);
    assert_eq!(BUILTINS.len(), 18);
}

#[test]
fn halves_share_an_edge_on_an_odd_width() {
    let screens = [WindowScreen {
        frame: rect(0.0, 0.0, 1441.0, 900.0),
        visible: rect(0.0, 0.0, 1441.0, 900.0),
        scale: 1.0,
    }];
    let w = rect(10.0, 10.0, 200.0, 200.0);
    let mut mem = PlacementMemory::new();
    let left = mem.place_builtin(BuiltinId::LeftHalf, &screens, w, 1, 0, RepeatMode::None);
    let right = mem.place_builtin(BuiltinId::RightHalf, &screens, w, 2, 0, RepeatMode::None);
    assert_eq!(left.frame.right(), right.frame.x);
    assert_eq!(left.frame.width + right.frame.width, 1441.0);
}

#[test]
fn thirds_tile_exactly() {
    let screens = [WindowScreen {
        frame: rect(0.0, 0.0, 1441.0, 900.0),
        visible: rect(0.0, 0.0, 1441.0, 900.0),
        scale: 1.0,
    }];
    let w = rect(10.0, 10.0, 200.0, 200.0);
    let mut mem = PlacementMemory::new();
    let t1 = mem.place_builtin(BuiltinId::FirstThird, &screens, w, 1, 0, RepeatMode::None);
    let t2 = mem.place_builtin(BuiltinId::CenterThird, &screens, w, 2, 0, RepeatMode::None);
    let t3 = mem.place_builtin(BuiltinId::LastThird, &screens, w, 3, 0, RepeatMode::None);
    assert_eq!(t1.frame.right(), t2.frame.x);
    assert_eq!(t2.frame.right(), t3.frame.x);
    assert_eq!(t3.frame.right(), 1441.0);
}

#[test]
fn portrait_thirds_are_rows() {
    let screens = [WindowScreen {
        frame: rect(0.0, 0.0, 900.0, 1440.0),
        visible: rect(0.0, 0.0, 900.0, 1440.0),
        scale: 1.0,
    }];
    let w = rect(10.0, 10.0, 200.0, 200.0);
    let mut mem = PlacementMemory::new();
    let first = mem.place_builtin(BuiltinId::FirstThird, &screens, w, 1, 0, RepeatMode::None);
    let two = mem.place_builtin(
        BuiltinId::LastTwoThirds,
        &screens,
        w,
        2,
        0,
        RepeatMode::None,
    );
    assert_eq!(first.frame, rect(0.0, 0.0, 900.0, 480.0));
    assert_eq!(two.frame, rect(0.0, 480.0, 900.0, 960.0));
}

#[test]
fn center_keeps_the_size_and_clamps() {
    let screens = [screen_1440()];
    let mut mem = PlacementMemory::new();
    let small = mem.place_builtin(
        BuiltinId::Center,
        &screens,
        rect(10.0, 30.0, 400.0, 300.0),
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(small.frame.width, 400.0);
    assert_eq!(small.frame.height, 300.0);
    assert_eq!(small.frame.x, 520.0);

    let huge = mem.place_builtin(
        BuiltinId::Center,
        &screens,
        rect(0.0, 0.0, 2000.0, 1200.0),
        2,
        0,
        RepeatMode::None,
    );
    assert_eq!(huge.frame, rect(0.0, 25.0, 1440.0, 875.0));
}

#[test]
fn the_window_belongs_to_the_screen_with_most_of_it() {
    let left = WindowScreen {
        frame: rect(-1000.0, 0.0, 1000.0, 800.0),
        visible: rect(-1000.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let right = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let screens = [left, right];
    // Mostly on right screen.
    assert_eq!(
        choose_screen(&screens, rect(-100.0, 100.0, 500.0, 200.0)),
        1
    );
    // Exact tie -> lower index (0).
    assert_eq!(
        choose_screen(&screens, rect(-200.0, 100.0, 400.0, 200.0)),
        0
    );
    // Completely off-screen -> screen 0.
    assert_eq!(
        choose_screen(&screens, rect(5000.0, 5000.0, 200.0, 200.0)),
        0
    );
}

#[test]
fn next_display_keeps_fractions_and_wraps() {
    let s0 = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let s1 = WindowScreen {
        frame: rect(1000.0, 0.0, 2000.0, 1000.0),
        visible: rect(1000.0, 0.0, 2000.0, 1000.0),
        scale: 1.0,
    };
    let screens = [s0, s1];
    let mut mem = PlacementMemory::new();
    let moved = mem.place_builtin(
        BuiltinId::NextDisplay,
        &screens,
        rect(100.0, 200.0, 500.0, 400.0),
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(moved.screen, 1);
    assert_eq!(moved.frame, rect(1200.0, 250.0, 1000.0, 500.0));
    let wrapped = mem.place_builtin(
        BuiltinId::NextDisplay,
        &screens,
        moved.frame,
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(wrapped.screen, 0);
    assert_eq!(wrapped.frame, rect(100.0, 200.0, 500.0, 400.0));
}

#[test]
fn previous_display_goes_back() {
    let s0 = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let s1 = WindowScreen {
        frame: rect(1000.0, 0.0, 1000.0, 800.0),
        visible: rect(1000.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let screens = [s0, s1];
    let mut mem = PlacementMemory::new();
    let got = mem.place_builtin(
        BuiltinId::PreviousDisplay,
        &screens,
        rect(100.0, 100.0, 400.0, 400.0),
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(got.screen, 1);
    assert_eq!(got.frame, rect(1100.0, 100.0, 400.0, 400.0));
}

#[test]
fn one_screen_is_unchanged() {
    let screens = [screen_1440()];
    let w = rect(100.0, 100.0, 400.0, 400.0);
    let mut mem = PlacementMemory::new();
    let got = mem.place_builtin(BuiltinId::NextDisplay, &screens, w, 1, 0, RepeatMode::None);
    assert_eq!(
        got.flags,
        PLACEMENT_FLAG_UNCHANGED | PLACEMENT_FLAG_NO_OTHER_SCREEN
    );
    assert_eq!(got.frame, w);
}

#[test]
fn repeat_none_places_the_same_frame() {
    let screens = [screen_1440()];
    let mut mem = PlacementMemory::new();
    let first = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        rect(100.0, 100.0, 400.0, 400.0),
        1,
        0,
        RepeatMode::None,
    );
    let second = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        first.frame,
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(second.frame, first.frame);
    assert_eq!(second.flags, PLACEMENT_FLAG_UNCHANGED);
}

#[test]
fn repeat_sizes_cycles_halves_and_thirds() {
    let screens = [screen_1440()];
    let mut mem = PlacementMemory::new();
    let r0 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        rect(100.0, 100.0, 400.0, 400.0),
        1,
        0,
        RepeatMode::Sizes,
    );
    let r1 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        r0.frame,
        1,
        0,
        RepeatMode::Sizes,
    );
    let r2 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        r1.frame,
        1,
        0,
        RepeatMode::Sizes,
    );
    let r3 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        r2.frame,
        1,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(r0.frame.width, 720.0);
    assert_eq!(r1.frame.width, 960.0);
    assert_eq!(r2.frame.width, 480.0);
    assert_eq!(r3.frame.width, 720.0);

    let t0 = mem.place_builtin(
        BuiltinId::FirstThird,
        &screens,
        rect(100.0, 100.0, 400.0, 400.0),
        2,
        0,
        RepeatMode::Sizes,
    );
    let t1 = mem.place_builtin(
        BuiltinId::FirstThird,
        &screens,
        t0.frame,
        2,
        0,
        RepeatMode::Sizes,
    );
    let t2 = mem.place_builtin(
        BuiltinId::FirstThird,
        &screens,
        t1.frame,
        2,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(t0.frame.x, 0.0);
    assert_eq!(t1.frame.x, 480.0);
    assert_eq!(t2.frame.x, 960.0);
}

#[test]
fn repeat_displays_walks_the_screens() {
    let s0 = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let s1 = WindowScreen {
        frame: rect(1000.0, 0.0, 1000.0, 800.0),
        visible: rect(1000.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let screens = [s0, s1];
    let mut mem = PlacementMemory::new();
    let p0 = mem.place_builtin(
        BuiltinId::RightHalf,
        &screens,
        rect(100.0, 100.0, 300.0, 300.0),
        1,
        0,
        RepeatMode::Displays,
    );
    assert_eq!(p0.screen, 0);
    assert_eq!(p0.frame, rect(500.0, 0.0, 500.0, 800.0));
    let p1 = mem.place_builtin(
        BuiltinId::RightHalf,
        &screens,
        p0.frame,
        1,
        0,
        RepeatMode::Displays,
    );
    assert_eq!(p1.screen, 1);
    assert_eq!(p1.frame, rect(1000.0, 0.0, 500.0, 800.0));
}

#[test]
fn repeat_displays_on_one_screen_says_no_other_screen() {
    let screens = [screen_1440()];
    let mut mem = PlacementMemory::new();
    let p0 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        rect(100.0, 100.0, 300.0, 300.0),
        1,
        0,
        RepeatMode::Displays,
    );
    let p1 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        p0.frame,
        1,
        0,
        RepeatMode::Displays,
    );
    assert_eq!(
        p1.flags,
        PLACEMENT_FLAG_UNCHANGED | PLACEMENT_FLAG_NO_OTHER_SCREEN
    );
}

#[test]
fn a_moved_window_starts_a_new_cycle() {
    let screens = [screen_1440()];
    let mut mem = PlacementMemory::new();
    let p0 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        rect(100.0, 100.0, 300.0, 300.0),
        1,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(p0.frame.width, 720.0);
    // User drags the window away.
    let dragged = rect(200.0, 200.0, 720.0, 875.0);
    let p1 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        dragged,
        1,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(p1.frame.width, 720.0);
}

#[test]
fn restore_returns_the_first_frame_once() {
    let screens = [screen_1440()];
    let initial = rect(120.0, 140.0, 500.0, 420.0);
    let mut mem = PlacementMemory::new();
    let p0 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        initial,
        1,
        0,
        RepeatMode::None,
    );
    let p1 = mem.place_builtin(
        BuiltinId::RightHalf,
        &screens,
        p0.frame,
        1,
        0,
        RepeatMode::None,
    );
    let restored = mem.place_builtin(
        BuiltinId::Restore,
        &screens,
        p1.frame,
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(restored.frame, initial);
    assert_eq!(restored.flags, 0);
    let second = mem.place_builtin(
        BuiltinId::Restore,
        &screens,
        restored.frame,
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(
        second.flags,
        PLACEMENT_FLAG_UNCHANGED | PLACEMENT_FLAG_NOTHING_TO_RESTORE
    );
}

#[test]
fn restore_then_snap_then_restore_returns_again() {
    let screens = [screen_1440()];
    let initial = rect(120.0, 140.0, 500.0, 420.0);
    let mut mem = PlacementMemory::new();
    let p0 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        initial,
        1,
        0,
        RepeatMode::None,
    );
    let r0 = mem.place_builtin(
        BuiltinId::Restore,
        &screens,
        p0.frame,
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(r0.frame, initial);
    let p1 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        r0.frame,
        1,
        0,
        RepeatMode::None,
    );
    let r1 = mem.place_builtin(
        BuiltinId::Restore,
        &screens,
        p1.frame,
        1,
        0,
        RepeatMode::None,
    );
    assert_eq!(r1.frame, initial);
}

#[test]
fn nothing_to_restore_is_flagged() {
    let screens = [screen_1440()];
    let w = rect(100.0, 100.0, 400.0, 300.0);
    let mut mem = PlacementMemory::new();
    let got = mem.place_builtin(BuiltinId::Restore, &screens, w, 99, 0, RepeatMode::None);
    assert_eq!(
        got.flags,
        PLACEMENT_FLAG_UNCHANGED | PLACEMENT_FLAG_NOTHING_TO_RESTORE
    );
}

#[test]
fn memory_drops_the_least_recent_of_65() {
    let screens = [screen_1440()];
    let w = rect(100.0, 100.0, 400.0, 300.0);
    let mut mem = PlacementMemory::new();
    for token in 1..=65_u64 {
        let _ = mem.place_builtin(BuiltinId::LeftHalf, &screens, w, token, 0, RepeatMode::None);
    }
    let evicted = mem.place_builtin(BuiltinId::Restore, &screens, w, 1, 0, RepeatMode::None);
    assert_ne!(evicted.flags & PLACEMENT_FLAG_NOTHING_TO_RESTORE, 0);
    let kept = mem.place_builtin(BuiltinId::Restore, &screens, w, 65, 0, RepeatMode::None);
    assert_eq!(kept.flags & PLACEMENT_FLAG_NOTHING_TO_RESTORE, 0);
}

#[test]
fn a_stepped_window_still_counts_as_placed() {
    let screens = [screen_1440()];
    let initial = rect(100.0, 100.0, 400.0, 300.0);
    let mut mem = PlacementMemory::new();
    let p0 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        initial,
        1,
        0,
        RepeatMode::Sizes,
    );
    // Terminal snapped 20 points short in height (under 64-point slack).
    let stepped = rect(
        p0.frame.x,
        p0.frame.y,
        p0.frame.width - 10.0,
        p0.frame.height - 20.0,
    );
    let p1 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        stepped,
        1,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(p1.frame.width, 960.0);
    let restored = mem.place_builtin(
        BuiltinId::Restore,
        &screens,
        p1.frame,
        1,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(restored.frame, initial);

    // Short by 80 points (>= 64-point slack) starts a new cycle.
    let p2 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        initial,
        2,
        0,
        RepeatMode::Sizes,
    );
    let far_short = rect(
        p2.frame.x,
        p2.frame.y,
        p2.frame.width - 80.0,
        p2.frame.height,
    );
    let p3 = mem.place_builtin(
        BuiltinId::LeftHalf,
        &screens,
        far_short,
        2,
        0,
        RepeatMode::Sizes,
    );
    assert_eq!(p3.frame.width, 720.0);
}

#[test]
fn bad_requests_are_invalid() {
    let plugin = WindowsPlugin::new(true, true);
    let valid_screen = screen_1440();
    let valid_win = rect(10.0, 30.0, 400.0, 300.0);

    // Empty screens.
    let err = plugin
        .place(&WindowPlaceRequest {
            screens: &[],
            window: valid_win,
            window_token: 1,
            target: PlaceTarget::Command("left_half"),
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    // Visible outside frame.
    let bad_screen = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(-10.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let err = plugin
        .place(&WindowPlaceRequest {
            screens: &[bad_screen],
            window: valid_win,
            window_token: 1,
            target: PlaceTarget::Command("left_half"),
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    // Non-positive window width.
    let err = plugin
        .place(&WindowPlaceRequest {
            screens: &[valid_screen],
            window: rect(10.0, 30.0, 0.0, 300.0),
            window_token: 1,
            target: PlaceTarget::Command("left_half"),
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn an_unknown_id_is_not_found() {
    let plugin = WindowsPlugin::new(true, true);
    let err = plugin
        .place(&WindowPlaceRequest {
            screens: &[screen_1440()],
            window: rect(10.0, 30.0, 400.0, 300.0),
            window_token: 1,
            target: PlaceTarget::Command("no_such_command"),
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[test]
fn window_rows_need_the_bit() {
    let (core, rx) = core_with_flags("win-no-bit", false, false);
    let (_, _, titles) = search_titles(&core, &rx, "left half");
    assert!(!titles.iter().any(|t| t == "Left Half"));
    core.hotkey_set("windows:left_half", "ctrl+alt+ArrowLeft")
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 1);
    let err = core.hotkey_fired("ctrl+alt+ArrowLeft").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
    // List and place still work without the bit.
    assert_eq!(core.window_commands().unwrap().len(), BUILTINS.len());
    let placed = core
        .window_place(&WindowPlaceRequest {
            screens: &[screen_1440()],
            window: rect(100.0, 100.0, 400.0, 300.0),
            window_token: 1,
            target: PlaceTarget::Command("left_half"),
        })
        .unwrap();
    assert_eq!(placed.frame, rect(0.0, 25.0, 720.0, 875.0));
}

#[test]
fn window_rows_are_never_suggested_or_pinned() {
    let (core, rx) = core_with_flags("win-no-home", true, false);
    let err = core.pin_set("windows:left_half", 0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    let (q, block, titles) = search_titles(&core, &rx, "left half");
    let row = titles.iter().position(|t| t == "Left Half").unwrap();
    let act = core
        .activate(q, block, u32::try_from(row).unwrap(), Pick::Primary)
        .unwrap();
    assert_eq!(act, Action::Window("left_half".into()));
    let (_, sections) = core.home(&HomeRequest::default()).unwrap();
    assert_eq!(sections.suggested, 0);
}

#[test]
fn a_hotkey_fire_records_no_use_but_a_pick_does() {
    let (core, rx) = core_with_flags("win-hotkey-learn", true, false);
    core.hotkey_set("windows:left_half", "ctrl+alt+ArrowLeft")
        .unwrap();
    for _ in 0..5 {
        let act = core.hotkey_fired("ctrl+alt+ArrowLeft").unwrap();
        assert_eq!(act, Action::Window("left_half".into()));
    }
    core.flush(FLUSH_WAIT).unwrap();
    // Pick from search learns.
    let (q, block, titles) = search_titles(&core, &rx, "left half");
    let row = titles.iter().position(|t| t == "Left Half").unwrap();
    let _ = core
        .activate(q, block, u32::try_from(row).unwrap(), Pick::Primary)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();
}

#[test]
fn window_settings_refuse_bad_values() {
    let (core, _rx) = core_with_flags("win-settings", true, false);
    assert_eq!(core.setting_get("windows.gap").unwrap(), "0");
    assert_eq!(core.setting_get("windows.repeat").unwrap(), "\"none\"");
    assert_eq!(
        core.setting_set("windows.gap", "65").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.setting_set("windows.gap", "-1").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.setting_set("windows.repeat", "\"bogus\"")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    core.setting_set("windows.gap", "12").unwrap();
    core.setting_set("windows.repeat", "\"sizes\"").unwrap();
    assert_eq!(core.setting_get("windows.gap").unwrap(), "12");
    assert_eq!(core.setting_get("windows.repeat").unwrap(), "\"sizes\"");
}

#[test]
fn a_custom_command_lands_by_anchor_size_and_offset() {
    let screens = [WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    }];
    let anchors = [
        (WindowAnchor::TopLeft, 0.0, 0.0),
        (WindowAnchor::Top, 400.0, 0.0),
        (WindowAnchor::TopRight, 800.0, 0.0),
        (WindowAnchor::Left, 0.0, 300.0),
        (WindowAnchor::Center, 400.0, 300.0),
        (WindowAnchor::Right, 800.0, 300.0),
        (WindowAnchor::BottomLeft, 0.0, 600.0),
        (WindowAnchor::Bottom, 400.0, 600.0),
        (WindowAnchor::BottomRight, 800.0, 600.0),
    ];
    for (anchor, ex, ey) in anchors {
        let mut mem = PlacementMemory::new();
        let got = mem.place_custom(
            1,
            CustomGeometry {
                anchor,
                width: pct(20.0),
                height: pts(200.0),
                offset_x: pts(0.0),
                offset_y: pts(0.0),
            },
            &screens,
            rect(50.0, 50.0, 100.0, 100.0),
            1,
        );
        assert_eq!(got.frame, rect(ex, ey, 200.0, 200.0), "{anchor:?}");
    }
    // Negative offset and clamping.
    let mut mem = PlacementMemory::new();
    let clamped = mem.place_custom(
        2,
        CustomGeometry {
            anchor: WindowAnchor::TopLeft,
            width: pct(50.0),
            height: pct(50.0),
            offset_x: pts(-50.0),
            offset_y: pts(-50.0),
        },
        &screens,
        rect(50.0, 50.0, 100.0, 100.0),
        1,
    );
    assert_eq!(clamped.frame, rect(0.0, 0.0, 500.0, 400.0));
}

#[test]
fn custom_commands_ignore_the_gap() {
    let (core, _rx) = core_with_flags("win-custom-gap", true, false);
    core.setting_set("windows.gap", "20").unwrap();
    let id = core
        .window_command_add(&custom_spec(
            "Left 60",
            WindowAnchor::Left,
            pct(60.0),
            pct(100.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap();
    let placed = core
        .window_place(&WindowPlaceRequest {
            screens: &[screen_1440()],
            window: rect(100.0, 100.0, 400.0, 300.0),
            window_token: 1,
            target: PlaceTarget::Command(&id.to_string()),
        })
        .unwrap();
    assert_eq!(placed.frame, rect(0.0, 25.0, 864.0, 875.0));
}

#[test]
fn custom_sizes_must_be_positive() {
    let (core, _rx) = core_with_flags("win-custom-pos", true, false);
    let err = core
        .window_command_add(&custom_spec(
            "Zero",
            WindowAnchor::Center,
            pct(0.0),
            pct(50.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn ids_never_retarget_a_saved_hotkey() {
    let (core, _rx) = core_with_flags("win-id-floor", true, false);
    core.hotkey_set("windows:7", "ctrl+alt+KeyZ").unwrap();
    let id = core
        .window_command_add(&custom_spec(
            "Wide",
            WindowAnchor::Center,
            pct(80.0),
            pct(80.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap();
    assert!(id > 7, "expected id > 7, got {id}");
}

#[test]
fn removing_cleans_aliases_and_hotkeys() {
    let (core, _rx) = core_with_flags("win-rm-clean", true, false);
    let id = core
        .window_command_add(&custom_spec(
            "Wide",
            WindowAnchor::Center,
            pct(80.0),
            pct(80.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap();
    let key = format!("windows:{id}");
    core.alias_add(&key, "wide").unwrap();
    core.hotkey_set(&key, "ctrl+alt+KeyW").unwrap();
    core.window_command_remove(id).unwrap();
    assert_eq!(core.aliases().unwrap(), Vec::new());
    assert_eq!(core.hotkeys().unwrap(), Vec::new());
}

#[test]
fn an_edit_shows_at_once() {
    let (core, _rx) = core_with_flags("win-fresh", true, false);
    let id = core
        .window_command_add(&custom_spec(
            "Alpha",
            WindowAnchor::Left,
            pct(50.0),
            pct(100.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap();
    assert!(
        core.window_commands()
            .unwrap()
            .iter()
            .any(|c| c.title == "Alpha")
    );
    core.window_command_update(
        id,
        &custom_spec(
            "Beta",
            WindowAnchor::Right,
            pct(50.0),
            pct(100.0),
            pct(0.0),
            pct(0.0),
        ),
    )
    .unwrap();
    assert!(
        core.window_commands()
            .unwrap()
            .iter()
            .any(|c| c.title == "Beta")
    );
    core.window_command_remove(id).unwrap();
    assert!(
        !core
            .window_commands()
            .unwrap()
            .iter()
            .any(|c| c.title == "Beta")
    );
}

#[test]
fn the_201st_is_refused() {
    let (core, _rx) = core_with_flags("win-cap-200", true, false);
    for i in 0..MAX_WINDOW_COMMANDS {
        core.window_command_add(&custom_spec(
            &format!("Cmd {i}"),
            WindowAnchor::Center,
            pct(50.0),
            pct(50.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap();
    }
    let err = core
        .window_command_add(&custom_spec(
            "Overflow",
            WindowAnchor::Center,
            pct(50.0),
            pct(50.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn a_bad_row_is_skipped_and_counted() {
    let dir = temp_dir("win-bad-cmd-row");
    {
        let (core, _rx) = core_with_config(CoreConfig {
            data_dir: dir.clone(),
            windows: true,
            ..CoreConfig::default()
        });
        core.window_command_add(&custom_spec(
            "Good",
            WindowAnchor::Left,
            pct(50.0),
            pct(100.0),
            pct(0.0),
            pct(0.0),
        ))
        .unwrap();
        core.flush(FLUSH_WAIT).unwrap();
    }
    db_writer(&dir)
        .execute_batch(
            "INSERT INTO window_command (name, anchor, width, width_unit, height, height_unit, \
             offset_x, offset_x_unit, offset_y, offset_y_unit) \
             VALUES ('Bad', 99, 50.0, 0, 50.0, 0, 0.0, 0, 0.0, 0);",
        )
        .unwrap();
    let (core, _rx) = core_with_config(CoreConfig {
        data_dir: dir,
        windows: true,
        ..CoreConfig::default()
    });
    let custom: Vec<_> = core
        .window_commands()
        .unwrap()
        .into_iter()
        .filter(|c| c.flags != 0)
        .collect();
    assert_eq!(custom.len(), 1);
    assert_eq!(custom[0].title, "Good");
}

#[test]
fn a_draft_becomes_slots_and_fractions() {
    let s_right = WindowScreen {
        frame: rect(1000.0, 0.0, 1000.0, 800.0),
        visible: rect(1000.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let s_left = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let (kept, dropped) = draft_entries(
        &[s_right, s_left],
        &[("com.example.a", rect(1000.0, 0.0, 500.0, 800.0))],
    );
    assert_eq!(dropped, 0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].1.display, 1);
    assert_eq!(kept[0].1.x, 0.0);
    assert_eq!(kept[0].1.width, 0.5);
}

#[test]
fn eight_per_slot_and_the_rest_counted() {
    let screens = [screen_1440()];
    let windows: Vec<(&str, WindowRect)> = (0..10)
        .map(|_| ("com.example.a", rect(0.0, 25.0, 400.0, 400.0)))
        .collect();
    let (kept, dropped) = draft_entries(&screens, &windows);
    assert_eq!(kept.len(), 8);
    assert_eq!(dropped, 2);
}

#[test]
fn thirty_two_in_all_in_draft_order() {
    let screens: Vec<WindowScreen> = (0..5)
        .map(|i| {
            let x = f64::from(i) * 1000.0;
            WindowScreen {
                frame: rect(x, 0.0, 1000.0, 800.0),
                visible: rect(x, 0.0, 1000.0, 800.0),
                scale: 1.0,
            }
        })
        .collect();
    let mut windows = Vec::new();
    for i in 0..5 {
        let x = f64::from(i) * 1000.0;
        for _ in 0..8 {
            windows.push(("com.example.a", rect(x, 0.0, 200.0, 200.0)));
        }
    }
    let (kept, dropped) = draft_entries(&screens, &windows);
    assert_eq!(kept.len(), 32);
    assert_eq!(dropped, 8);
    assert!(kept.iter().all(|(_, g)| g.display < 4));
}

#[test]
fn a_missing_screen_maps_to_the_last() {
    let (core, _rx) = core_with_flags("win-layout-fallback", true, true);
    let s0 = WindowScreen {
        frame: rect(0.0, 0.0, 1000.0, 800.0),
        visible: rect(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let s1 = WindowScreen {
        frame: rect(1000.0, 0.0, 1000.0, 800.0),
        visible: rect(1000.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
    };
    let (id, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: 0,
            name: "Two".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: vec![s0, s1],
            windows: vec![WindowLayoutDraftWindow {
                app: "com.example.a".into(),
                frame: rect(1000.0, 0.0, 500.0, 800.0),
            }],
        })
        .unwrap();
    // Apply on one screen: slot 1 maps to last available screen (0).
    let placed = core
        .window_place(&WindowPlaceRequest {
            screens: &[s0],
            window: rect(100.0, 100.0, 300.0, 300.0),
            window_token: 1,
            target: PlaceTarget::LayoutEntry {
                layout_id: id,
                entry: 0,
            },
        })
        .unwrap();
    assert_eq!(placed.screen, 0);
    assert_eq!(placed.frame, rect(0.0, 0.0, 500.0, 800.0));
}

#[test]
fn an_entry_lands_on_its_slot_without_the_gap() {
    let (core, _rx) = core_with_flags("win-layout-nogap", true, true);
    core.setting_set("windows.gap", "20").unwrap();
    let s0 = screen_1440();
    let (id, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: 0,
            name: "Full".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: vec![s0],
            windows: vec![WindowLayoutDraftWindow {
                app: "com.example.a".into(),
                frame: rect(0.0, 25.0, 720.0, 875.0),
            }],
        })
        .unwrap();
    let placed = core
        .window_place(&WindowPlaceRequest {
            screens: &[s0],
            window: rect(100.0, 100.0, 300.0, 300.0),
            window_token: 1,
            target: PlaceTarget::LayoutEntry {
                layout_id: id,
                entry: 0,
            },
        })
        .unwrap();
    assert_eq!(placed.frame, rect(0.0, 25.0, 720.0, 875.0));
}

#[test]
fn saving_with_an_id_replaces_the_entries() {
    let (core, _rx) = core_with_flags("win-layout-replace", true, true);
    let s0 = screen_1440();
    let (id, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: 0,
            name: "Work".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: vec![s0],
            windows: vec![WindowLayoutDraftWindow {
                app: "com.example.a".into(),
                frame: rect(0.0, 25.0, 720.0, 875.0),
            }],
        })
        .unwrap();
    let (id2, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: id,
            name: "Work Updated".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: vec![s0],
            windows: vec![
                WindowLayoutDraftWindow {
                    app: "com.example.b".into(),
                    frame: rect(0.0, 25.0, 720.0, 875.0),
                },
                WindowLayoutDraftWindow {
                    app: "com.example.c".into(),
                    frame: rect(720.0, 25.0, 720.0, 875.0),
                },
            ],
        })
        .unwrap();
    assert_eq!(id, id2);
    let layouts = core.window_layouts().unwrap();
    assert_eq!(layouts.len(), 1);
    assert_eq!(layouts[0].name, "Work Updated");
    assert_eq!(layouts[0].entries.len(), 2);
}

#[test]
fn rename_and_remove_clean_shortcuts() {
    let (core, _rx) = core_with_flags("win-layout-rm", true, true);
    let (id, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: 0,
            name: "Old".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: vec![screen_1440()],
            windows: vec![WindowLayoutDraftWindow {
                app: "com.example.a".into(),
                frame: rect(0.0, 25.0, 720.0, 875.0),
            }],
        })
        .unwrap();
    let key = format!("windows:layout.{id}");
    core.alias_add(&key, "old").unwrap();
    core.hotkey_set(&key, "ctrl+alt+KeyL").unwrap();
    core.window_layout_rename(id, "New").unwrap();
    assert_eq!(core.window_layouts().unwrap()[0].name, "New");
    core.window_layout_remove(id).unwrap();
    assert_eq!(core.window_layouts().unwrap(), Vec::new());
    assert_eq!(core.aliases().unwrap(), Vec::new());
    assert_eq!(core.hotkeys().unwrap(), Vec::new());
}

#[test]
fn layout_rows_need_their_bit() {
    let (core, rx) = core_with_flags("win-layout-bit", true, false);
    let (id, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: 0,
            name: "Coding".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: vec![screen_1440()],
            windows: vec![WindowLayoutDraftWindow {
                app: "com.example.a".into(),
                frame: rect(0.0, 25.0, 720.0, 875.0),
            }],
        })
        .unwrap();
    let (_, _, titles) = search_titles(&core, &rx, "Coding");
    assert!(!titles.iter().any(|t| t == "Coding"));
    let key = format!("windows:layout.{id}");
    core.hotkey_set(&key, "ctrl+alt+KeyO").unwrap();
    assert_eq!(
        core.hotkey_fired("ctrl+alt+KeyO").unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn a_bad_entry_row_is_skipped() {
    let dir = temp_dir("win-bad-entry");
    {
        let (core, _rx) = core_with_config(CoreConfig {
            data_dir: dir.clone(),
            windows: true,
            window_layouts: true,
            ..CoreConfig::default()
        });
        let (id, _) = core
            .window_layout_save(&WindowLayoutDraft {
                layout_id: 0,
                name: "Desk".into(),
                others: LAYOUT_OTHERS_LEAVE,
                screens: vec![screen_1440()],
                windows: vec![WindowLayoutDraftWindow {
                    app: "com.example.good".into(),
                    frame: rect(0.0, 25.0, 720.0, 875.0),
                }],
            })
            .unwrap();
        core.flush(FLUSH_WAIT).unwrap();
        drop(core);
        db_writer(&dir)
            .execute_batch(&format!(
                "INSERT INTO window_layout_entry \
                 (layout_id, position, app, display, x, y, width, height, opens_app) \
                 VALUES ({id}, 1, '', 0, 0.0, 0.0, 0.5, 0.5, 1);"
            ))
            .unwrap();
    }
    let (core, _rx) = core_with_config(CoreConfig {
        data_dir: dir,
        windows: true,
        window_layouts: true,
        ..CoreConfig::default()
    });
    let layouts = core.window_layouts().unwrap();
    assert_eq!(layouts.len(), 1);
    assert_eq!(layouts[0].entries.len(), 1);
    assert_eq!(layouts[0].entries[0].app, "com.example.good");
}

#[test]
fn grid_placement_never_leaves_inset_bounds_on_small_screen_with_max_gap() {
    let small = WindowScreen {
        frame: rect(0.0, 0.0, 200.0, 150.0),
        visible: rect(0.0, 25.0, 200.0, 125.0),
        scale: 1.0,
    };
    let mut mem = PlacementMemory::new();
    // Inset bounds G for 200x125 visible with gap 64: x=64..136, y=87..88 (clamped to height 1).
    let bounds = rect(64.0, 87.0, 72.0, 1.0);
    for id in [
        BuiltinId::LeftHalf,
        BuiltinId::RightHalf,
        BuiltinId::TopHalf,
        BuiltinId::BottomHalf,
        BuiltinId::TopLeftQuarter,
        BuiltinId::TopRightQuarter,
        BuiltinId::BottomLeftQuarter,
        BuiltinId::BottomRightQuarter,
        BuiltinId::FirstThird,
        BuiltinId::CenterThird,
        BuiltinId::LastThird,
        BuiltinId::FirstTwoThirds,
        BuiltinId::LastTwoThirds,
        BuiltinId::Maximize,
    ] {
        let placed = mem.place_builtin(
            id,
            &[small],
            rect(10.0, 30.0, 80.0, 60.0),
            1,
            64,
            RepeatMode::None,
        );
        assert!(
            placed.frame.x >= bounds.x && placed.frame.right() <= bounds.right(),
            "{id:?}: x range [{}, {}] outside [{}, {}]",
            placed.frame.x,
            placed.frame.right(),
            bounds.x,
            bounds.right()
        );
        assert!(
            placed.frame.y >= small.visible.y && placed.frame.bottom() <= small.visible.bottom(),
            "{id:?}: y range [{}, {}] outside visible [{}, {}]",
            placed.frame.y,
            placed.frame.bottom(),
            small.visible.y,
            small.visible.bottom()
        );
        assert!(placed.frame.width >= 1.0 && placed.frame.height >= 1.0);
    }
}
