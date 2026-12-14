use super::*;

const MONITOR: Rect = Rect {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
};

#[test]
fn edges_carry_the_abe_values() {
    assert_eq!(Edge::Left.abe(), 0);
    assert_eq!(Edge::Top.abe(), 1);
    assert_eq!(Edge::Right.abe(), 2);
    assert_eq!(Edge::Bottom.abe(), 3);
}

#[test]
fn proposals_span_the_edge() {
    assert_eq!(
        propose(Edge::Bottom, MONITOR, 64),
        Rect {
            left: 0,
            top: 1016,
            right: 1920,
            bottom: 1080
        }
    );
    assert_eq!(
        propose(Edge::Top, MONITOR, 40),
        Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 40
        }
    );
    assert_eq!(
        propose(Edge::Left, MONITOR, 80),
        Rect {
            left: 0,
            top: 0,
            right: 80,
            bottom: 1080
        }
    );
    assert_eq!(
        propose(Edge::Right, MONITOR, 80),
        Rect {
            left: 1840,
            top: 0,
            right: 1920,
            bottom: 1080
        }
    );
}

#[test]
fn a_second_monitor_s_offsets_are_kept() {
    let second = Rect {
        left: -1280,
        top: 200,
        right: 0,
        bottom: 1224,
    };
    assert_eq!(
        propose(Edge::Bottom, second, 50),
        Rect {
            left: -1280,
            top: 1174,
            right: 0,
            bottom: 1224
        }
    );
}

#[test]
fn settle_keeps_the_system_s_side_and_the_thickness() {
    // Another bar holds the bottom 30 px: the system moved the proposal up by 30.
    let queried = Rect {
        left: 0,
        top: 1016,
        right: 1920,
        bottom: 1050,
    };
    let rc = settle(Edge::Bottom, MONITOR, queried, 64);
    assert_eq!(
        rc,
        Rect {
            left: 0,
            top: 986,
            right: 1920,
            bottom: 1050
        }
    );
    assert_eq!(rc.height(), 64);
    // A top bar below another top bar.
    let queried = Rect {
        left: 0,
        top: 24,
        right: 1920,
        bottom: 40,
    };
    assert_eq!(settle(Edge::Top, MONITOR, queried, 40).bottom, 64);
}

#[test]
fn thickness_is_clamped_to_half_the_monitor_and_never_negative() {
    assert_eq!(clamp_thickness(Edge::Bottom, MONITOR, 5000), 540);
    assert_eq!(clamp_thickness(Edge::Left, MONITOR, 5000), 960);
    assert_eq!(clamp_thickness(Edge::Top, MONITOR, -3), 0);
    assert_eq!(propose(Edge::Bottom, MONITOR, 0).height(), 0);
    assert_eq!(Rect::default().width(), 0);
    assert_eq!(
        Rect {
            left: 5,
            top: 5,
            right: 0,
            bottom: 0
        }
        .height(),
        0
    );
}

#[test]
fn lease_table() {
    let a = TrayIdentity { hwnd: 10, pid: 1 };
    let same_window_new_explorer = TrayIdentity { hwnd: 10, pid: 2 };
    let new_window = TrayIdentity { hwnd: 11, pid: 1 };
    assert_eq!(lease_change(Some(a), Some(a)), LeaseChange::Same);
    assert_eq!(
        lease_change(Some(a), Some(same_window_new_explorer)),
        LeaseChange::Replaced
    );
    assert_eq!(
        lease_change(Some(a), Some(new_window)),
        LeaseChange::Replaced
    );
    assert_eq!(lease_change(None, Some(a)), LeaseChange::Appeared);
    assert_eq!(lease_change(Some(a), None), LeaseChange::Gone);
    assert_eq!(lease_change(None, None), LeaseChange::Absent);
    assert!(LeaseChange::Replaced.needs_reconcile());
    assert!(LeaseChange::Appeared.needs_reconcile());
    assert!(!LeaseChange::Same.needs_reconcile());
    assert!(!LeaseChange::Gone.needs_reconcile());
    assert!(!LeaseChange::Absent.needs_reconcile());
}
