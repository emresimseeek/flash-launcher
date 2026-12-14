// Read-only: no test here hides, shows or changes the state of the real taskbar.

use super::*;

#[test]
fn rects_convert_both_ways() {
    let rc = Rect {
        left: -10,
        top: 20,
        right: 30,
        bottom: 40,
    };
    assert_eq!(from_win(to_win(rc)), rc);
}

#[test]
fn the_identity_and_the_visibility_agree_on_whether_a_taskbar_is_there() {
    let identity = tray_identity();
    assert_eq!(identity.is_some(), Win32Taskbar.all_visible().is_some());
    if let Some(id) = identity {
        assert_ne!(id.hwnd, 0);
        assert_ne!(id.pid, 0);
        assert_ne!(id.pid, std::process::id());
    }
}

#[test]
fn the_state_reads_only_known_bits_when_explorer_answers() {
    if tray_identity().is_none() {
        return;
    }
    if let Some(state) = Win32Taskbar.read_state() {
        assert_eq!(state & !crate::journal::STATE_MASK, 0);
    }
}

#[test]
fn a_lease_on_a_window_that_is_gone_does_not_hold() {
    let gone = Tray {
        hwnd: std::ptr::dangling_mut::<c_void>(),
        pid: 1,
    };
    assert!(!gone.holds());
    assert!(!gone.visible());
    assert_eq!(owner_pid(null_mut()), None);
}
