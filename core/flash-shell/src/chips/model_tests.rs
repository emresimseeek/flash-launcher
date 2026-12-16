use super::*;

#[test]
fn every_chip_has_a_unique_key_and_priority() {
    let mut keys: Vec<&str> = Chip::ORDER.iter().map(|c| c.key()).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), Chip::ORDER.len());
    let mut keep: Vec<u8> = Chip::ORDER.iter().map(|c| c.keep()).collect();
    keep.sort_unstable();
    keep.dedup();
    assert_eq!(keep.len(), Chip::ORDER.len());
    assert_eq!(
        Chip::ORDER.iter().max_by_key(|c| c.keep()),
        Some(&Chip::Clock)
    );
}

#[test]
fn clock_and_date_read_like_a_menu_bar() {
    assert_eq!(clock(9, 5), "09:05");
    assert_eq!(clock(25, 70), "23:59");
    assert_eq!(date(2, 15, 12), "Tue 15 Dec");
    assert_eq!(date(0, 1, 1), "Sun 1 Jan");
}

#[test]
fn percentages_are_whole_and_clamped() {
    assert_eq!(percent(0.424), "42%");
    assert_eq!(percent(1.7), "100%");
    assert_eq!(percent(f32::NAN), "0%");
}

#[test]
fn rates_switch_units() {
    assert_eq!(rate(0), "0 KB/s");
    assert_eq!(rate(820_000), "820 KB/s");
    assert_eq!(rate(1_240_000), "1.2 MB/s");
    assert_eq!(rate(48_000_000), "48 MB/s");
}

#[test]
fn durations_and_event_distances() {
    assert_eq!(duration(35), "35 m");
    assert_eq!(duration(125), "2 h 05 m");
    assert_eq!(until(61_000, 0, 0), "in 2 m");
    assert_eq!(until(0, 10_000, 5_000), "now");
    assert_eq!(until(0, 10_000, 20_000), "ended");
}

#[test]
fn countdowns_and_temperatures() {
    assert_eq!(countdown(65_000), "01:05");
    assert_eq!(countdown(3_725_000), "1:02:05");
    assert_eq!(temperature(12.6), "13°");
    assert_eq!(temperature(-0.4), "0°");
}

#[test]
fn the_wheel_moves_two_points_a_notch_inside_the_range() {
    assert!((wheel(0.5, 120) - 0.52).abs() < 1e-5);
    assert!((wheel(0.5, -240) - 0.46).abs() < 1e-5);
    assert!((wheel(0.99, 120) - 1.0).abs() < 1e-5);
    assert!(wheel(0.01, -120).abs() < 1e-5);
}

#[test]
fn a_new_bar_shows_tray_volume_battery_and_the_clock() {
    let on: Vec<Chip> = Chip::ORDER
        .iter()
        .copied()
        .filter(|c| c.on_by_default())
        .collect();
    assert_eq!(
        on,
        vec![Chip::Tray, Chip::Audio, Chip::Battery, Chip::Clock]
    );
}

#[test]
fn only_keep_awake_is_a_switch() {
    let switches: Vec<Chip> = Chip::ORDER
        .iter()
        .copied()
        .filter(|c| c.is_switch())
        .collect();
    assert_eq!(switches, vec![Chip::KeepAwake]);
}

#[test]
fn the_weather_chip_names_its_city() {
    assert_eq!(weather(13.6, "Istanbul"), "14° Istanbul");
    assert_eq!(weather(-0.4, "  "), "0°");
}

#[test]
fn memory_and_uptime_read_short() {
    assert_eq!(gigabytes(16_750_000_000), "15.6 GB");
    assert_eq!(uptime(35 * 60), "35 m");
    assert_eq!(uptime(4 * 3600 + 5 * 60), "4 h 05 m");
    assert_eq!(uptime(3 * 86_400 + 4 * 3600 + 59), "3 d 4 h");
}

#[test]
fn the_ai_and_timer_chips_are_opt_in_and_have_their_keys() {
    assert_eq!(Chip::Ai.key(), "ai");
    assert_eq!(Chip::Timer.key(), "timer");
    assert!(!Chip::Ai.on_by_default() && !Chip::Timer.on_by_default());
}
