//! Hermetic tests for opt-in Root Search Widgets.

use crate::abi::TRACK_FLAG_PLAYING;
use crate::notes::FlashNote;
use crate::plugins::now_playing::NowPlayingRecord;
use crate::settings::WidgetsSettings;

use super::snapshot::{WidgetInputs, build_widgets_snapshot, route_widget_action};

#[test]
fn disabled_by_default_returns_zero_cards() {
    let settings = WidgetsSettings::default();
    assert!(!settings.enabled);
    let snap = build_widgets_snapshot(&settings, &WidgetInputs::default());
    assert!(!snap.enabled);
    assert_eq!(snap.cards.len(), 0);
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

    assert_eq!(snap.cards[1].id, "pinned_notes");
    assert_eq!(snap.cards[1].slot, 2);
    assert_eq!(snap.cards[1].title, "Release Checklist");

    assert_eq!(snap.cards[2].id, "ai_sessions");
    assert_eq!(snap.cards[2].slot, 3);
    assert_eq!(snap.cards[2].badge, "3 chats");

    assert_eq!(snap.cards[3].id, "next_event");
    assert_eq!(snap.cards[3].slot, 4);

    assert_eq!(snap.cards[4].id, "plugin:github");
    assert_eq!(snap.cards[4].slot, 5);
}

#[test]
fn route_widget_action_maps_click_targets_cleanly() {
    let join = route_widget_action(
        "next_event",
        Some("join_meeting"),
        Some("https://meet.example/abc"),
    );
    assert_eq!(join.dispatch, "open_url");
    assert_eq!(join.target, "https://meet.example/abc");

    let play = route_widget_action("now_playing", Some("media_toggle"), None);
    assert_eq!(play.dispatch, "system");
    assert_eq!(play.target, "play_pause");

    let next = route_widget_action("now_playing", Some("media_next"), None);
    assert_eq!(next.dispatch, "system");
    assert_eq!(next.target, "next_track");

    let plugin = route_widget_action("plugin:linear", Some("open_plugin"), None);
    assert_eq!(plugin.dispatch, "show_scope");
    assert_eq!(plugin.target, "plugin:linear");
}
