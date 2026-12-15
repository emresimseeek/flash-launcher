use super::*;

#[test]
fn idle_has_no_sheen() {
    assert_eq!(ambient(Live::Idle), None);
}

#[test]
fn every_activity_shares_one_warm_pearl_sheen() {
    for live in [Live::Media, Live::Timer, Live::Dictation] {
        assert_eq!(ambient(live), Some(theme::PEARL));
    }
}

#[test]
fn the_sheen_is_neutral_not_a_coloured_glow() {
    let rgb = ambient(Live::Media).unwrap_or([0, 0, 0]);
    assert!(theme::chroma(rgb) <= 30, "{rgb:?}");
    let [r, g, b] = rgb;
    assert!(r >= g && g >= b);
}
