//! Hermetic unit tests for opt-in Root Search Widgets, 12-column Bento layout solver,
//! all 9 built-in card builders, plugin slots, clipboard privacy filtering, and action routing.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;

use crate::abi::TRACK_FLAG_PLAYING;
use crate::calendar::model::{AttendeeResponse, CalendarEvent, CalendarProvider, CalendarSnapshot};
use crate::notes::{FlashNote, FlashTask, TaskPriority};
use crate::plugins::now_playing::NowPlayingRecord;
use crate::settings::{ALLOWED_WIDGET_IDS, WidgetsSettings};

use super::cards::is_sensitive_or_concealed_clip;
use super::layout::{
    BENTO_COLUMNS, MIN_CARD_SPAN, ShortcutDisplayMode, WidgetLayoutMode, WidgetSize,
    compute_bento_layout,
};
use super::snapshot::{
    WidgetClipItem, WidgetHourlyPoint, WidgetInputs, WidgetSystemInput, WidgetWeatherInput,
    build_widgets_snapshot, route_widget_action,
};

fn sample_event(
    key: &str,
    title: &str,
    start_s: i64,
    end_s: i64,
    join_url: &str,
    color_hex: &str,
) -> Arc<CalendarEvent> {
    Arc::new(CalendarEvent {
        account_id: 1,
        provider: CalendarProvider::Google,
        calendar_id: 1,
        calendar_name: "Work".to_owned(),
        color_hex: color_hex.to_owned(),
        account_address: "me@example.com".to_owned(),
        item_key: key.to_owned(),
        instance_id: key.to_owned(),
        series_id: key.to_owned(),
        start_s,
        end_s,
        start_date: String::new(),
        end_date: String::new(),
        all_day: false,
        title: title.to_owned(),
        folded_title: title.to_ascii_lowercase(),
        location: String::new(),
        folded_meta: String::new(),
        notes: String::new(),
        join_url: join_url.to_owned(),
        web_url: String::new(),
        flags: 0,
        response: AttendeeResponse::Accepted,
        href: String::new(),
        etag: String::new(),
        attendees: Vec::new(),
    })
}

fn assert_layout_invariants(sizes: &[WidgetSize], mode: WidgetLayoutMode) {
    let layout = compute_bento_layout(sizes, mode);
    assert_eq!(layout.slots.len(), sizes.len());
    if sizes.is_empty() {
        assert_eq!(layout.row_count, 0);
        assert_eq!(layout.page_count, 0);
        assert!(!layout.overflows);
        return;
    }

    assert!(layout.row_count >= 1);
    assert!(layout.row_count <= mode.max_rows_per_page());
    assert_eq!(layout.overflows, layout.page_count > 1);

    let mut row_sums: BTreeMap<(u8, u8), u8> = BTreeMap::new();
    for (slot, &expected_size) in layout.slots.iter().zip(sizes) {
        assert_eq!(slot.size, expected_size);
        assert!(
            (MIN_CARD_SPAN..=BENTO_COLUMNS).contains(&slot.col_span),
            "col_span {} out of bounds for mode {:?}",
            slot.col_span,
            mode
        );
        assert!(slot.row_index < mode.max_rows_per_page());
        assert!(slot.page_index < layout.page_count);
        *row_sums
            .entry((slot.page_index, slot.row_index))
            .or_insert(0) += slot.col_span;
    }

    for ((page, row), sum) in row_sums {
        assert_eq!(
            sum, BENTO_COLUMNS,
            "row ({page}, {row}) summed to {sum} instead of 12 for sizes {sizes:?} in {mode:?}"
        );
    }
}

#[test]
fn disabled_by_default_returns_zero_cards() {
    let settings = WidgetsSettings::default();
    assert!(!settings.enabled);
    assert_eq!(settings.layout, "strip");
    assert_eq!(settings.shortcut_display, "on_modifier");
    let snap = build_widgets_snapshot(&settings, &WidgetInputs::default());
    assert!(!snap.enabled);
    assert_eq!(snap.cards.len(), 0);
    assert_eq!(snap.row_count, 0);
    assert_eq!(snap.layout, "strip");
    assert_eq!(snap.shortcut_display, "on_modifier");
}

#[test]
fn bento_layout_covers_zero_through_nine_cards_in_strip_and_grid() {
    for count in 0..=9_usize {
        for uniform in [WidgetSize::Compact, WidgetSize::Medium, WidgetSize::Wide] {
            let sizes = vec![uniform; count];
            assert_layout_invariants(&sizes, WidgetLayoutMode::Strip);
            assert_layout_invariants(&sizes, WidgetLayoutMode::Grid);
        }

        // Mixed realistic patterns: alternating Medium / Compact and leading Wide.
        let mixed: Vec<WidgetSize> = (0..count)
            .map(|i| {
                if i % 2 == 0 {
                    WidgetSize::Medium
                } else {
                    WidgetSize::Compact
                }
            })
            .collect();
        assert_layout_invariants(&mixed, WidgetLayoutMode::Strip);
        assert_layout_invariants(&mixed, WidgetLayoutMode::Grid);

        if count > 0 {
            let mut with_wide = mixed.clone();
            with_wide[0] = WidgetSize::Wide;
            assert_layout_invariants(&with_wide, WidgetLayoutMode::Strip);
            assert_layout_invariants(&with_wide, WidgetLayoutMode::Grid);
        }
    }
}

#[test]
fn bento_layout_exact_autofill_and_stretch_rules() {
    // 1 card stretches to full 12 columns.
    let one = compute_bento_layout(&[WidgetSize::Compact], WidgetLayoutMode::Strip);
    assert_eq!(one.slots[0].col_span, 12);
    assert!(!one.overflows);

    // 2 cards: Medium + Compact stretches proportionally to 8 + 4 = 12.
    let two = compute_bento_layout(
        &[WidgetSize::Medium, WidgetSize::Compact],
        WidgetLayoutMode::Strip,
    );
    assert_eq!(
        two.slots.iter().map(|s| s.col_span).collect::<Vec<_>>(),
        vec![8, 4]
    );
    assert!(!two.overflows);

    // 3 Medium cards pack cleanly 4 + 4 + 4 = 12 on 1 row in both Strip and Grid.
    for mode in [WidgetLayoutMode::Strip, WidgetLayoutMode::Grid] {
        let three = compute_bento_layout(&[WidgetSize::Medium; 3], mode);
        assert_eq!(three.row_count, 1);
        assert!(!three.overflows);
        assert_eq!(
            three.slots.iter().map(|s| s.col_span).collect::<Vec<_>>(),
            vec![4, 4, 4]
        );
    }

    // 4 non-Wide cards in Strip fit on 1 row as 3 + 3 + 3 + 3 = 12 with zero overflow.
    let four_strip = compute_bento_layout(
        &[
            WidgetSize::Medium,
            WidgetSize::Medium,
            WidgetSize::Compact,
            WidgetSize::Compact,
        ],
        WidgetLayoutMode::Strip,
    );
    assert_eq!(four_strip.row_count, 1);
    assert!(!four_strip.overflows);
    assert_eq!(
        four_strip
            .slots
            .iter()
            .map(|s| s.col_span)
            .collect::<Vec<_>>(),
        vec![3, 3, 3, 3]
    );

    // 4 Medium cards in Grid balance neatly 2 + 2 across 2 rows (6+6, 6+6).
    let four_grid = compute_bento_layout(&[WidgetSize::Medium; 4], WidgetLayoutMode::Grid);
    assert_eq!(four_grid.row_count, 2);
    assert!(!four_grid.overflows);
    assert_eq!(
        four_grid
            .slots
            .iter()
            .map(|s| (s.row_index, s.col_span))
            .collect::<Vec<_>>(),
        vec![(0, 6), (0, 6), (1, 6), (1, 6)]
    );

    // 6 Medium cards in Grid pack 3 + 3 across 2 rows with zero overflow.
    let six_grid = compute_bento_layout(&[WidgetSize::Medium; 6], WidgetLayoutMode::Grid);
    assert_eq!(six_grid.row_count, 2);
    assert!(!six_grid.overflows);
    assert_eq!(
        six_grid
            .slots
            .iter()
            .map(|s| (s.row_index, s.col_span))
            .collect::<Vec<_>>(),
        vec![(0, 4), (0, 4), (0, 4), (1, 4), (1, 4), (1, 4)]
    );

    // 9 cards in Grid pack 8 on page 0 (4+4) and 1 stretched card (12) on page 1.
    let nine_grid = compute_bento_layout(&[WidgetSize::Compact; 9], WidgetLayoutMode::Grid);
    assert_eq!(nine_grid.row_count, 2);
    assert!(nine_grid.overflows);
    assert_eq!(nine_grid.page_count, 2);
    assert_eq!(nine_grid.slots[8].page_index, 1);
    assert_eq!(nine_grid.slots[8].col_span, 12);
}

#[test]
fn enabled_aggregates_live_cards_in_configured_order() {
    let settings = WidgetsSettings {
        enabled: true,
        order: vec![
            "focus".to_owned(),
            "now_playing".to_owned(),
            "pinned_notes".to_owned(),
            "ai_sessions".to_owned(),
            "next_event".to_owned(),
        ],
        compact: true,
        show_shortcuts: true,
        plugin_slots: vec!["github".to_owned()],
        ..WidgetsSettings::default()
    };
    let track = NowPlayingRecord {
        token: "music".to_owned(),
        title: "Midnight City".to_owned(),
        artist: "M83".to_owned(),
        album: "Hurry Up".to_owned(),
        app_name: "Music".to_owned(),
        icon_key: "com.apple.Music".to_owned(),
        flags: TRACK_FLAG_PLAYING,
    };
    let note = FlashNote {
        id: "note-1".to_owned(),
        title: "Release Checklist".to_owned(),
        body: "Verify all gates before tagging".to_owned(),
        pinned: true,
        created_at: 1000,
        updated_at: 1000,
    };
    let plugin_summaries = vec![(
        "github".to_owned(),
        "GitHub".to_owned(),
        "2 open PRs".to_owned(),
    )];
    let inputs = WidgetInputs {
        now_s: 1_700_000_000,
        calendar: None,
        now_playing: Some(&track),
        focus: Some(("Deep Work", 1120, false)),
        pinned_notes: &[note],
        open_tasks: &[],
        recent_clips: &[],
        weather: None,
        system: None,
        ai_chats: (3, Some(("chat-1", "Refactor plan", "llama3.2"))),
        plugin_summaries: &plugin_summaries,
    };
    let snap = build_widgets_snapshot(&settings, &inputs);
    assert!(snap.enabled);
    // Legacy "focus" entry in order is silently skipped; 4 built-ins + 1 plugin slot = 5 cards.
    assert_eq!(snap.cards.len(), 5);
    assert_eq!(snap.cards[0].id, "now_playing");
    assert_eq!(snap.cards[0].slot, 1);
    assert_eq!(snap.cards[0].title, "Midnight City");
    assert_eq!(snap.cards[0].badge, "Playing");
    assert_eq!(snap.cards[0].status_kind, "live");
    assert_eq!(snap.cards[0].accent_tone, "rose");

    assert_eq!(snap.cards[1].id, "pinned_notes");
    assert_eq!(snap.cards[1].slot, 2);
    assert_eq!(snap.cards[1].title, "Release Checklist");
    assert!(
        !snap.cards[1].active,
        "pinned_notes must not force active mud"
    );

    assert_eq!(snap.cards[2].id, "ai_sessions");
    assert_eq!(snap.cards[2].slot, 3);
    assert_eq!(snap.cards[2].badge, "3 chats");
    assert!(
        !snap.cards[2].active,
        "ai_sessions must not force active mud"
    );

    assert_eq!(snap.cards[3].id, "next_event");
    assert_eq!(snap.cards[3].slot, 4);

    assert_eq!(snap.cards[4].id, "plugin:github");
    assert_eq!(snap.cards[4].slot, 5);
}

fn sample_clip(
    id_char: &str,
    preview: &str,
    source_app: &str,
    tags: &[&str],
    concealed: bool,
) -> WidgetClipItem {
    WidgetClipItem {
        id: id_char.repeat(64),
        kind: "text".to_owned(),
        preview: preview.to_owned(),
        source_app: source_app.to_owned(),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        last_used_ms: 1_700_000_000_000,
        pinned: false,
        concealed,
    }
}

fn sample_full_inputs_parts(
    now_s: i64,
) -> (
    CalendarSnapshot,
    NowPlayingRecord,
    WidgetWeatherInput,
    FlashNote,
    FlashTask,
    WidgetClipItem,
) {
    let cal = CalendarSnapshot {
        events: vec![
            sample_event(
                "calendar:1111",
                "Design Sync",
                now_s + 240,
                now_s + 2040,
                "https://meet.google.com/abc-defg-hij",
                "#5B6CE6",
            ),
            sample_event(
                "calendar:2222",
                "Architecture Review",
                now_s + 3600,
                now_s + 5400,
                "https://zoom.us/j/123456",
                "#34A853",
            ),
        ],
        oldest_sync_s: now_s,
        window_start: "2026-12-15".to_owned(),
    };
    let track = NowPlayingRecord {
        token: "spotify".to_owned(),
        title: "Blinding Lights".to_owned(),
        artist: "The Weeknd".to_owned(),
        album: "After Hours".to_owned(),
        app_name: "Spotify".to_owned(),
        icon_key: "com.spotify.client".to_owned(),
        flags: TRACK_FLAG_PLAYING,
    };
    let weather = WidgetWeatherInput {
        city: "Istanbul".to_owned(),
        temp_c: 22,
        high_c: 25,
        low_c: 16,
        condition: "Partly Cloudy".to_owned(),
        weather_code: 2,
        is_day: true,
        hourly: vec![WidgetHourlyPoint {
            hour: "18h".to_owned(),
            temp_c: 21,
            weather_code: 2,
            is_day: true,
        }],
    };
    let note = FlashNote {
        id: "note-abc".to_owned(),
        title: "Sprint Goals".to_owned(),
        body: "Ship wave 1A core widgets cleanly".to_owned(),
        pinned: true,
        created_at: now_s * 1000,
        updated_at: now_s * 1000,
    };
    let task = FlashTask {
        id: "task-1".to_owned(),
        title: "Verify Bento grid solver".to_owned(),
        notes: String::new(),
        priority: TaskPriority::High,
        due_date: "2026-12-16".to_owned(),
        completed: false,
        completed_at: 0,
        created_at: now_s * 1000,
        updated_at: now_s * 1000,
    };
    let mut clip = sample_clip("a", "#D6CFC2", "com.apple.Terminal", &["design"], false);
    clip.last_used_ms = (now_s - 120) * 1000;
    (cal, track, weather, note, task, clip)
}

#[test]
fn all_nine_builtin_card_builders_emit_rich_payloads_and_actions() {
    assert_eq!(ALLOWED_WIDGET_IDS.len(), 9);
    let now_s = 1_700_000_000;
    let (cal, track, weather, note, task, clip) = sample_full_inputs_parts(now_s);
    let settings = WidgetsSettings {
        enabled: true,
        order: ALLOWED_WIDGET_IDS.iter().map(|s| (*s).to_owned()).collect(),
        layout: "grid".to_owned(),
        compact: false,
        shortcut_display: "on_modifier".to_owned(),
        show_shortcuts: true,
        sizes: BTreeMap::from([("weather".to_owned(), "wide".to_owned())]),
        config: json!({
            "weather": { "city": "Istanbul", "unit": "c" },
            "world_clock": { "preset": "istanbul_apac", "hour_12": false },
            "system_monitor": { "style": "rings" }
        }),
        plugin_slots: Vec::new(),
    };
    let inputs = WidgetInputs {
        now_s,
        calendar: Some(&cal),
        now_playing: Some(&track),
        focus: Some(("Deep Focus", 1478, false)),
        pinned_notes: &[note],
        open_tasks: &[task],
        recent_clips: &[clip],
        weather: Some(&weather),
        system: Some(WidgetSystemInput {
            cpu_percent: 42,
            ram_percent: 61,
            disk_percent: 54,
            battery_percent: Some(88),
            battery_charging: true,
        }),
        ai_chats: (2, Some(("chat-9", "Bento Grid Notes", "claude-sonnet"))),
        plugin_summaries: &[],
    };

    let snap = build_widgets_snapshot(&settings, &inputs);
    assert_eq!(snap.cards.len(), 9);
    assert_eq!(snap.layout, "grid");
    assert_eq!(snap.row_count, 2);

    let by_id = |id: &str| snap.cards.iter().find(|c| c.id == id).unwrap();
    assert_eq!(by_id("now_playing").payload["album"], json!("After Hours"));
    assert_eq!(by_id("now_playing").actions.len(), 3);

    let ev = by_id("next_event");
    assert_eq!(ev.status_kind, "urgent");
    assert_eq!(ev.payload["video_provider"], json!("Meet"));
    assert_eq!(ev.payload["upcoming_count"], json!(2));
    assert_eq!(
        ev.payload["next_event"]["title"],
        json!("Architecture Review")
    );
    assert!(ev.actions.iter().any(|a| a.id == "join_meeting"));

    let wx = by_id("weather");
    assert_eq!((wx.size.as_str(), wx.col_span), ("wide", 12));
    assert_eq!(wx.payload["temp"], json!(22));
    assert_eq!(wx.payload["hourly"].as_array().unwrap().len(), 1);

    let sm = by_id("system_monitor");
    assert_eq!(sm.payload["style"], json!("rings"));
    assert_eq!(sm.payload["cpu_percent"], json!(42));

    let ft = by_id("focus_timer");
    assert_eq!(
        (ft.status_kind.as_str(), ft.badge.as_str()),
        ("live", "24:38")
    );
    assert!(ft.actions.iter().any(|a| a.id == "timer_extend"));

    let wc = by_id("world_clock");
    assert_eq!(wc.payload["preset"], json!("istanbul_apac"));
    assert_eq!(wc.payload["cities"].as_array().unwrap().len(), 4);

    let pn = by_id("pinned_notes");
    assert!(!pn.active);
    assert_eq!(pn.payload["pinned_note"]["title"], json!("Sprint Goals"));
    assert!(
        pn.actions
            .iter()
            .any(|a| a.id == "toggle_task" && a.target == "task-1")
    );

    let cb = by_id("clipboard_quick");
    assert_eq!(
        (cb.badge.as_str(), cb.payload["clip_type"].as_str()),
        ("2m ago", Some("color"))
    );
    assert_eq!(cb.payload["color_hex"], json!("#D6CFC2"));

    let ai = by_id("ai_sessions");
    assert!(!ai.active);
    assert_eq!(ai.badge, "2 chats");
    assert!(ai.actions.iter().any(|a| a.id == "new_ai_chat"));
}

#[test]
fn clipboard_quick_strictly_filters_concealed_and_sensitive_items() {
    let secret_clips = vec![
        sample_clip(
            "1",
            "normal looking but concealed",
            "com.apple.TextEdit",
            &[],
            true,
        ),
        sample_clip(
            "2",
            "tagged secret",
            "com.apple.Safari",
            &["Password"],
            false,
        ),
        sample_clip(
            "3",
            "copied from 1Password",
            "com.1password.1password",
            &[],
            false,
        ),
        sample_clip(
            "4",
            "otpauth://totp/Flash?secret=JBSWY3DPEHPK3PXP",
            "",
            &[],
            false,
        ),
        sample_clip("5", "-----BEGIN OPENSSH PRIVATE KEY-----", "", &[], false),
        sample_clip(
            "6",
            "ghp_1234567890abcdef1234567890abcdef1234",
            "",
            &[],
            false,
        ),
        sample_clip("7", "FLSH-ABCD-EFGH-IJKL-MNOP", "", &[], false),
        sample_clip(
            "8",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.signature",
            "",
            &[],
            false,
        ),
    ];

    for clip in &secret_clips {
        assert!(is_sensitive_or_concealed_clip(clip));
        assert!(!format!("{clip:?}").contains(&clip.preview));
    }

    let mut safe_clip = sample_clip(
        "9",
        "https://docs.rs/serde_json/latest",
        "com.apple.Safari",
        &[],
        false,
    );
    safe_clip.last_used_ms = 1_699_999_940_000;
    assert!(!is_sensitive_or_concealed_clip(&safe_clip));

    let mut all = secret_clips;
    all.push(safe_clip);
    let settings = WidgetsSettings {
        enabled: true,
        order: vec!["clipboard_quick".to_owned()],
        ..WidgetsSettings::default()
    };
    let inputs = WidgetInputs {
        now_s: 1_700_000_000,
        recent_clips: &all,
        ..WidgetInputs::default()
    };
    let snap = build_widgets_snapshot(&settings, &inputs);
    let card = &snap.cards[0];
    assert_eq!(card.title, "https://docs.rs/serde_json/latest");
    assert_eq!(card.payload["clip_type"], json!("url"));
    assert_eq!(card.payload["url_host"], json!("docs.rs"));
    assert_eq!(card.payload["safe_count"], json!(1));
}

fn assert_route(wid: &str, act: Option<&str>, target: Option<&str>, exp: (&str, &str, &str)) {
    let out = route_widget_action(wid, act, target);
    assert_eq!(
        (out.dispatch.as_str(), out.target.as_str(), out.arg.as_str()),
        exp,
        "route mismatch for ({wid}, {act:?})"
    );
}

#[test]
fn route_widget_action_maps_legacy_and_media_targets_cleanly() {
    assert_route(
        "next_event",
        Some("join_meeting"),
        Some("https://meet.example/abc"),
        ("open_url", "https://meet.example/abc", ""),
    );
    assert_route(
        "now_playing",
        Some("media_toggle"),
        None,
        ("system", "play_pause", ""),
    );
    assert_route(
        "now_playing",
        Some("media_next"),
        None,
        ("system", "next_track", ""),
    );
    assert_route(
        "now_playing",
        Some("media_prev"),
        None,
        ("system", "previous_track", ""),
    );
    assert_route(
        "now_playing",
        Some("media_seek"),
        Some("42"),
        ("system", "media_seek", "42"),
    );
    assert_route(
        "plugin:linear",
        Some("open_plugin"),
        None,
        ("show_scope", "plugin:linear", ""),
    );
    assert_eq!(
        ShortcutDisplayMode::parse("on_modifier"),
        Some(ShortcutDisplayMode::OnModifier)
    );
    assert_eq!(
        ShortcutDisplayMode::parse("always"),
        Some(ShortcutDisplayMode::Always)
    );
    assert_eq!(
        ShortcutDisplayMode::parse("off"),
        Some(ShortcutDisplayMode::Off)
    );
    assert_eq!(ShortcutDisplayMode::parse("invalid"), None);
}

#[test]
fn route_widget_action_maps_inline_utility_targets_cleanly() {
    assert_route(
        "focus_timer",
        Some("timer_preset"),
        Some("1500"),
        ("widget_inline", "timer_preset", "1500"),
    );
    assert_route(
        "focus_timer",
        Some("timer_toggle"),
        None,
        ("widget_inline", "timer_toggle", ""),
    );
    assert_route(
        "focus_timer",
        Some("timer_extend"),
        None,
        ("widget_inline", "timer_extend", "300"),
    );
    assert_route(
        "focus_timer",
        Some("timer_reset"),
        None,
        ("widget_inline", "timer_reset", ""),
    );
    assert_route(
        "pinned_notes",
        Some("toggle_task"),
        Some("task-42"),
        ("widget_inline", "toggle_task", "task-42"),
    );
    assert_route(
        "pinned_notes",
        Some("quick_add_note"),
        None,
        ("flash_command", "quick_note", ""),
    );
    assert_route(
        "clipboard_quick",
        Some("copy_clip"),
        Some("deadbeef"),
        ("widget_inline", "copy_clip", "deadbeef"),
    );
    assert_route(
        "clipboard_quick",
        None,
        None,
        ("show_scope", "clipboard", ""),
    );
    assert_route(
        "ai_sessions",
        Some("new_ai_chat"),
        None,
        ("flash_command", "new_ai_chat", ""),
    );
    assert_route(
        "system_monitor",
        Some("open_monitor"),
        None,
        ("flash_command", "system_monitor", ""),
    );
    assert_route(
        "system_monitor",
        Some("open_battery"),
        None,
        ("flash_command", "battery_health", ""),
    );
    assert_route(
        "world_clock",
        Some("open_world_clock"),
        Some("europe_us"),
        ("flash_command", "world_clock", "europe_us"),
    );
    assert_route(
        "weather",
        Some("open_widget_config"),
        Some("weather"),
        ("flash_command", "widget_config", "weather"),
    );
}
