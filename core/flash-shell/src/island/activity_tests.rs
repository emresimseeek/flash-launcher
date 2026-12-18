use serde_json::json;

use super::*;

#[test]
fn an_empty_activity_is_idle() {
    assert_eq!(Activity::default().live(), Live::Idle);
}

#[test]
fn dictation_beats_a_timer_and_a_timer_beats_a_track() {
    let mut a = Activity::default();
    a.merge(&json!({"media": {"title": "Song", "playing": true}}));
    assert_eq!(a.live(), Live::Media);
    a.merge(&json!({"timer": {"running": true, "shown_ms": 60_000, "mode": "focus"}}));
    assert_eq!(a.live(), Live::Timer);
    a.merge(&json!({"dictation": {"phase": "listening", "level": 0.4}}));
    assert_eq!(a.live(), Live::Dictation);
}

#[test]
fn a_paused_track_is_not_live() {
    let mut a = Activity::default();
    a.merge(&json!({"media": {"title": "Song", "playing": false}}));
    assert_eq!(a.live(), Live::Idle);
    assert!(a.media.is_some());
}

#[test]
fn absent_keys_keep_their_part_and_null_clears_it() {
    let mut a = Activity::default();
    a.merge(&json!({"media": {"title": "Song", "playing": true}}));
    a.merge(&json!({"dictation": {"phase": "transcribing"}}));
    assert!(a.media.is_some());
    a.merge(&json!({"media": null, "dictation": null}));
    assert_eq!(a, Activity::default());
}

#[test]
fn levels_are_clamped_and_unknown_phases_drop_dictation() {
    let mut a = Activity::default();
    a.merge(&json!({"dictation": {"phase": "listening", "level": 7.0}}));
    assert!((a.dictation.map_or(0.0, |d| d.level) - 1.0).abs() < f32::EPSILON);
    a.merge(&json!({"dictation": {"phase": "dreaming"}}));
    assert!(a.dictation.is_none());
}

#[test]
fn a_countdown_runs_down_and_a_stopwatch_up() {
    let down = Timer {
        running: true,
        shown_ms: 5_000,
        mode: TimerMode::Focus,
        total_ms: None,
    };
    assert_eq!(down.shown_after(2_000), 3_000);
    assert_eq!(down.shown_after(9_000), 0);
    let up = Timer {
        mode: TimerMode::Stopwatch,
        ..down
    };
    assert_eq!(up.shown_after(2_000), 7_000);
    let paused = Timer {
        running: false,
        ..down
    };
    assert_eq!(paused.shown_after(2_000), 5_000);
}

#[test]
fn calendar_and_weather_need_their_core_fields() {
    let mut a = Activity::default();
    a.merge(&json!({"calendar": {"title": "Standup"}, "weather": {"condition": "rain"}}));
    assert!(a.calendar.is_none());
    assert!(a.weather.is_none());
    a.merge(
        &json!({"calendar": {"title": "Standup", "starts_ms": 10}, "weather": {"temp_c": 12.5}}),
    );
    assert_eq!(a.calendar.map(|c| c.starts_ms), Some(10));
    assert!(a.weather.is_some());
}

#[test]
fn long_text_is_cut_and_blank_text_dropped() {
    let mut a = Activity::default();
    let long = "x".repeat(500);
    a.merge(&json!({"media": {"title": long, "art": "  ", "playing": true}}));
    let m = a.media.unwrap_or_default();
    assert_eq!(m.title.chars().count(), 200);
    assert!(m.art.is_none());
}

// Byte for byte the payload Flash.exe writes (Flash.Kit.Tests/ShellSurfacesTests.cs).
#[test]
fn the_hosts_activity_line_reads_whole() {
    let line = r#"{"dictation":{"phase":"listening","level":0.25},"timer":{"running":true,"shown_ms":61000,"mode":"focus"},"media":{"title":"Song","artist":"Band","app":"Player","playing":true,"art":"C:\\a.img"},"calendar":{"title":"Standup","starts_ms":1000,"ends_ms":2000},"weather":null}"#;
    let v: serde_json::Value = serde_json::from_str(line).unwrap();
    let mut a = Activity::default();
    a.merge(&v);
    assert_eq!(a.live(), Live::Dictation);
    assert_eq!(
        a.timer,
        Some(Timer {
            running: true,
            shown_ms: 61_000,
            mode: TimerMode::Focus,
            total_ms: None,
        })
    );
    let m = a.media.clone().unwrap();
    assert_eq!(
        (m.title.as_str(), m.art.as_deref()),
        ("Song", Some("C:\\a.img"))
    );
    assert_eq!(
        a.calendar.as_ref().map(|c| (c.starts_ms, c.ends_ms)),
        Some((1000, 2000))
    );
    let cleared: serde_json::Value =
        serde_json::from_str(r#"{"dictation":null,"timer":null,"media":null,"calendar":null}"#)
            .unwrap();
    a.merge(&cleared);
    assert_eq!(a, Activity::default());
}

#[test]
fn a_countdown_length_is_read_for_the_ring() {
    let v = serde_json::json!({"timer": {"running": true, "shown_ms": 60_000, "mode": "focus", "total_ms": 1_500_000}});
    let mut a = Activity::default();
    a.merge(&v);
    assert_eq!(a.timer.and_then(|t| t.total_ms), Some(1_500_000));
}

#[test]
fn a_weather_reading_carries_its_city_and_range_and_null_clears_it() {
    let mut a = Activity::default();
    a.merge(&serde_json::json!({"weather": {"temp_c": 8.8, "condition": "Partly cloudy", "city": "Istanbul", "high_c": 9.0, "low_c": 0.8}}));
    let w = a.weather.clone().unwrap();
    assert_eq!(
        (w.city.as_str(), w.condition.as_str()),
        ("Istanbul", "Partly cloudy")
    );
    assert_eq!(w.range, Some((9.0, 0.8)));
    a.merge(&serde_json::json!({"weather": null}));
    assert_eq!(a.weather, None);
}

#[test]
fn sparks_activity_beats_timer_and_null_or_idle_clears_it() {
    let mut a = Activity::default();
    a.merge(&serde_json::json!({"timer": {"running": true, "shown_ms": 60_000, "mode": "focus"}}));
    assert_eq!(a.live(), Live::Timer);
    a.merge(&serde_json::json!({
        "sparks": {
            "attention": "needs_approval",
            "label": "WinRig · Approve run_shell",
            "approval_id": "apr_1",
            "tool_name": "run_shell",
            "remote_label": "WinRig",
            "thread_id": "thr_1"
        }
    }));
    assert_eq!(a.live(), Live::Sparks);
    assert!(
        a.sparks
            .as_ref()
            .is_some_and(SparksActivity::needs_approval)
    );
    // Idle attention clears sparks cleanly.
    a.merge(&serde_json::json!({"sparks": {"attention": "idle", "label": "Idle"}}));
    assert_eq!(a.sparks, None);
    assert_eq!(a.live(), Live::Timer);
    // Null also clears sparks.
    a.merge(&serde_json::json!({"sparks": {"attention": "running", "label": "1 running"}}));
    assert_eq!(a.live(), Live::Sparks);
    a.merge(&serde_json::json!({"sparks": null}));
    assert_eq!(a.sparks, None);
}
