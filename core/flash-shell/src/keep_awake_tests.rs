use super::*;

#[test]
fn flags_match_the_documented_values() {
    assert_eq!(HOLD, 0x8000_0003);
    assert_eq!(RELEASE, 0x8000_0000);
    assert_eq!(Call::None.flags(), None);
    assert_eq!(Call::Hold.flags(), Some(HOLD));
    assert_eq!(Call::Release.flags(), Some(RELEASE));
}

#[test]
fn toggling_holds_then_releases() {
    let mut a = Awake::default();
    assert!(!a.held());
    assert_eq!(a.toggle(), Call::Hold);
    assert!(a.held());
    assert_eq!(a.toggle(), Call::Release);
    assert!(!a.held());
}

#[test]
fn setting_the_same_state_calls_nothing() {
    let mut a = Awake::default();
    assert_eq!(a.set(false), Call::None);
    assert_eq!(a.set(true), Call::Hold);
    assert_eq!(a.set(true), Call::None);
    assert_eq!(a.set(false), Call::Release);
    assert_eq!(a.set(false), Call::None);
}

#[test]
fn the_live_switch_holds_and_releases_on_this_thread() {
    let mut a = Awake::default();
    assert!(a.toggle_now());
    assert!(!a.toggle_now());
    a.set_now(true);
    assert!(a.held());
    drop(a);
}

#[cfg(windows)]
#[test]
fn windows_reports_the_hold_when_it_is_released() {
    assert!(set_state(HOLD).is_some());
    assert_eq!(set_state(RELEASE), Some(HOLD));
    assert_eq!(set_state(RELEASE), Some(RELEASE));
}

#[cfg(windows)]
#[test]
fn dropping_a_held_switch_gives_the_hold_back() {
    let mut a = Awake::default();
    a.set_now(true);
    assert_eq!(set_state(HOLD), Some(HOLD));
    drop(a);
    assert_eq!(set_state(RELEASE), Some(RELEASE));
}
