use super::*;

fn dev(name: &str, percent: u8) -> Device {
    Device {
        name: name.to_owned(),
        percent,
    }
}

#[test]
fn tidy_sorts_lowest_first_and_drops_repeats_and_blanks() {
    let got = tidy(vec![
        dev(" Headset ", 80),
        dev("Mouse", 20),
        dev("Headset", 80),
        dev("   ", 5),
        dev("Keyboard", 250),
    ]);
    assert_eq!(
        got,
        vec![dev("Mouse", 20), dev("Headset", 80), dev("Keyboard", 100)]
    );
}

#[test]
fn the_chip_shows_the_lowest_level() {
    assert_eq!(lowest(&[]), None);
    assert_eq!(lowest(&[dev("A", 64), dev("B", 12)]), Some(12));
}

#[test]
fn chip_text_is_a_plain_percentage() {
    assert_eq!(chip_text(7), "7%");
    assert_eq!(chip_text(100), "100%");
    assert_eq!(chip_text(200), "100%");
}

#[test]
fn low_means_fifteen_or_less() {
    assert!(is_low(15));
    assert!(!is_low(16));
}

#[test]
fn the_level_key_and_cadence_are_fixed() {
    assert_eq!(BATTERY_PID, 2);
    assert_eq!(BATTERY_FMTID >> 96, 0x104e_a319);
    assert_eq!(POLL_SECONDS, 60);
}

#[test]
fn a_node_that_says_it_is_disconnected_is_skipped() {
    assert!(listed(Some(true)));
    assert!(listed(None));
    assert!(!listed(Some(false)));
    assert_eq!(CONNECTED_PID, 15);
}
