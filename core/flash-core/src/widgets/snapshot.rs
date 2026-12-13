//! Live widget card aggregation and click/shortcut action routing.

use serde::{Deserialize, Serialize};

use crate::abi::TRACK_FLAG_PLAYING;
use crate::calendar::model::CalendarSnapshot;
use crate::notes::FlashNote;
use crate::plugins::now_playing::NowPlayingRecord;
use crate::settings::WidgetsSettings;

const MAX_WIDGET_CARDS: usize = 9;
const MAX_TITLE_CHARS: usize = 64;
const MAX_SUBTITLE_CHARS: usize = 84;
const NEXT_EVENT_HORIZON_S: i64 = 24 * 3600;

/// One live compact widget card rendered in the opt-in Root Search widget strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetCard {
    /// Widget identifier (`"next_event"`, `"now_playing"`, `"focus"`, `"pinned_notes"`,
    /// `"ai_sessions"`, or `"plugin:<id>"`).
    pub id: String,
    /// Kind category for native iconography and styling.
    pub kind: String,
    /// 1-based quick-access slot (`1..=9` for `Option+Cmd+1..9` / `Ctrl+Alt+1..9`).
    pub slot: u8,
    /// Primary label (capped cleanly).
    pub title: String,
    /// Secondary detail line (capped cleanly).
    pub subtitle: String,
    /// Compact status badge (`"In 12m"`, `"Playing"`, `"18:40"`, `"3 pinned"`, `"2 chats"`).
    pub badge: String,
    /// Semantic icon token name.
    pub icon: String,
    /// Highlights live active state (e.g., playing media, active focus session, imminent meeting).
    pub active: bool,
    /// Primary click/shortcut action identifier.
    pub action_id: String,
    /// Optional target argument for `action_id` (e.g. join URL, note id, chat id, plugin id).
    pub action_target: String,
    /// Optional secondary quick action identifier (e.g. `"media_next"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_action_id: Option<String>,
}

/// Complete snapshot of the opt-in Root Search widget strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetsSnapshot {
    /// Mirrors `[widgets] enabled` (`false` by default).
    pub enabled: bool,
    /// Mirrors `[widgets] compact`.
    pub compact: bool,
    /// Mirrors `[widgets] show_shortcuts`.
    pub show_shortcuts: bool,
    /// Ordered enabled built-in widget ids.
    pub order: Vec<String>,
    /// Optional plugin widget ids.
    pub plugin_slots: Vec<String>,
    /// Live widget cards in display order (always empty when `enabled == false`).
    pub cards: Vec<WidgetCard>,
}

/// Result of dispatching a widget click or `Option+Cmd+1..9` / `Ctrl+Alt+1..9` action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetActionOutcome {
    /// Native dispatch kind: `"open_url"`, `"flash_command"`, `"show_scope"`, `"system"`, or `"none"`.
    pub dispatch: String,
    /// Target command/scope/URL string.
    pub target: String,
    /// Optional secondary argument (e.g., note id or chat id).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub arg: String,
}

/// Borrowed live subsystem inputs for [`build_widgets_snapshot`].
#[derive(Default)]
pub struct WidgetInputs<'a> {
    /// Current Unix timestamp in seconds.
    pub now_s: i64,
    /// Optional Calendar snapshot.
    pub calendar: Option<&'a CalendarSnapshot>,
    /// Optional primary Now Playing track.
    pub now_playing: Option<&'a NowPlayingRecord>,
    /// Optional active Focus session `(name, remaining_secs, is_paused)`.
    pub focus: Option<(&'a str, i64, bool)>,
    /// Optional pinned notes slice.
    pub pinned_notes: &'a [FlashNote],
    /// Active AI chats summary `(active_count, latest (id, title, model))`.
    pub ai_chats: (usize, Option<(&'a str, &'a str, &'a str)>),
    /// Optional plugin menu-bar / status summaries `(plugin_id, title, subtitle)`.
    pub plugin_summaries: &'a [(String, String, String)],
}

/// Aggregates ordered live widget cards from core subsystems.
///
/// Guarantees zero work and zero allocations for cards when `settings.enabled == false`.
#[must_use]
pub fn build_widgets_snapshot(
    settings: &WidgetsSettings,
    inputs: &WidgetInputs<'_>,
) -> WidgetsSnapshot {
    if !settings.enabled {
        return WidgetsSnapshot {
            enabled: false,
            compact: settings.compact,
            show_shortcuts: settings.show_shortcuts,
            order: settings.order.clone(),
            plugin_slots: settings.plugin_slots.clone(),
            cards: Vec::new(),
        };
    }

    let mut ordered_ids: Vec<String> = Vec::with_capacity(MAX_WIDGET_CARDS);
    for id in &settings.order {
        if ordered_ids.len() >= MAX_WIDGET_CARDS {
            break;
        }
        if !ordered_ids.contains(id) {
            ordered_ids.push(id.clone());
        }
    }
    for plugin_id in &settings.plugin_slots {
        if ordered_ids.len() >= MAX_WIDGET_CARDS {
            break;
        }
        let prefixed = format!("plugin:{plugin_id}");
        if !ordered_ids.contains(&prefixed) {
            ordered_ids.push(prefixed);
        }
    }

    let mut cards = Vec::with_capacity(ordered_ids.len());
    for id in &ordered_ids {
        let Some(mut card) = build_card(id, inputs) else {
            continue;
        };
        let slot = u8::try_from(cards.len() + 1).unwrap_or(9);
        card.slot = slot;
        cards.push(card);
        if cards.len() >= MAX_WIDGET_CARDS {
            break;
        }
    }

    WidgetsSnapshot {
        enabled: true,
        compact: settings.compact,
        show_shortcuts: settings.show_shortcuts,
        order: settings.order.clone(),
        plugin_slots: settings.plugin_slots.clone(),
        cards,
    }
}

/// Maps a widget click or shortcut invocation to a native shell dispatch action.
#[must_use]
pub fn route_widget_action(
    widget_id: &str,
    action_id: Option<&str>,
    action_target: Option<&str>,
) -> WidgetActionOutcome {
    let target = action_target.unwrap_or_default().trim();
    let act = action_id.unwrap_or_default().trim();
    match (widget_id, act) {
        (_, "join_meeting") if !target.is_empty() => WidgetActionOutcome {
            dispatch: "open_url".to_owned(),
            target: target.to_owned(),
            arg: String::new(),
        },
        ("next_event", _) | (_, "open_calendar") => WidgetActionOutcome {
            dispatch: "flash_command".to_owned(),
            target: "calendar".to_owned(),
            arg: String::new(),
        },
        (_, "media_next") => WidgetActionOutcome {
            dispatch: "system".to_owned(),
            target: "next_track".to_owned(),
            arg: String::new(),
        },
        ("now_playing", _) | (_, "media_toggle") => WidgetActionOutcome {
            dispatch: "system".to_owned(),
            target: "play_pause".to_owned(),
            arg: String::new(),
        },
        ("focus", _) | (_, "focus_toggle") => WidgetActionOutcome {
            dispatch: "flash_command".to_owned(),
            target: "focus_toggle".to_owned(),
            arg: String::new(),
        },
        ("pinned_notes", _) | (_, "open_note") => WidgetActionOutcome {
            dispatch: "flash_command".to_owned(),
            target: "notes".to_owned(),
            arg: target.to_owned(),
        },
        ("ai_sessions", _) | (_, "open_ai_chat") => WidgetActionOutcome {
            dispatch: "flash_command".to_owned(),
            target: "ai_chat".to_owned(),
            arg: target.to_owned(),
        },
        (id, _) if id.starts_with("plugin:") => {
            let plugin_id = id.strip_prefix("plugin:").unwrap_or_default();
            WidgetActionOutcome {
                dispatch: "show_scope".to_owned(),
                target: format!("plugin:{plugin_id}"),
                arg: target.to_owned(),
            }
        }
        _ => WidgetActionOutcome {
            dispatch: "none".to_owned(),
            target: String::new(),
            arg: String::new(),
        },
    }
}

fn build_card(id: &str, inputs: &WidgetInputs<'_>) -> Option<WidgetCard> {
    match id {
        "next_event" => Some(build_next_event_card(inputs)),
        "now_playing" => Some(build_now_playing_card(inputs)),
        "focus" => Some(build_focus_card(inputs)),
        "pinned_notes" => Some(build_pinned_notes_card(inputs)),
        "ai_sessions" => Some(build_ai_sessions_card(inputs)),
        other => other
            .strip_prefix("plugin:")
            .map(|plugin_id| build_plugin_card(plugin_id, inputs)),
    }
}

fn build_next_event_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let horizon = inputs.now_s.saturating_add(NEXT_EVENT_HORIZON_S);
    let next = inputs.calendar.and_then(|snap| {
        snap.events
            .iter()
            .filter(|ev| !ev.all_day && ev.end_s > inputs.now_s && ev.start_s <= horizon)
            .min_by_key(|ev| ev.start_s)
    });
    if let Some(ev) = next {
        let delta_s = ev.start_s.saturating_sub(inputs.now_s);
        let badge = format_countdown(delta_s);
        let active = delta_s <= 15 * 60;
        let cal_label = if ev.calendar_name.trim().is_empty() {
            "Calendar"
        } else {
            ev.calendar_name.trim()
        };
        let (action_id, action_target, subtitle) = if ev.join_url.is_empty() {
            (
                "open_calendar".to_owned(),
                String::new(),
                cal_label.to_owned(),
            )
        } else {
            (
                "join_meeting".to_owned(),
                ev.join_url.clone(),
                format!("{cal_label} · Join"),
            )
        };
        WidgetCard {
            id: "next_event".to_owned(),
            kind: "next_event".to_owned(),
            slot: 0,
            title: clip_text(&ev.title, MAX_TITLE_CHARS),
            subtitle: clip_text(&subtitle, MAX_SUBTITLE_CHARS),
            badge,
            icon: "calendar".to_owned(),
            active,
            action_id,
            action_target,
            secondary_action_id: None,
        }
    } else {
        WidgetCard {
            id: "next_event".to_owned(),
            kind: "next_event".to_owned(),
            slot: 0,
            title: "No Upcoming Events".to_owned(),
            subtitle: "Clear for the next 24h".to_owned(),
            badge: "Free".to_owned(),
            icon: "calendar".to_owned(),
            active: false,
            action_id: "open_calendar".to_owned(),
            action_target: String::new(),
            secondary_action_id: None,
        }
    }
}

fn build_now_playing_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    if let Some(track) = inputs.now_playing {
        let playing = (track.flags & TRACK_FLAG_PLAYING) != 0;
        let title = if track.title.trim().is_empty() {
            "Unknown Track"
        } else {
            track.title.trim()
        };
        let subtitle = if track.artist.trim().is_empty() {
            track.app_name.clone()
        } else {
            track.artist.trim().to_owned()
        };
        WidgetCard {
            id: "now_playing".to_owned(),
            kind: "now_playing".to_owned(),
            slot: 0,
            title: clip_text(title, MAX_TITLE_CHARS),
            subtitle: clip_text(&subtitle, MAX_SUBTITLE_CHARS),
            badge: if playing { "Playing" } else { "Paused" }.to_owned(),
            icon: "music".to_owned(),
            active: playing,
            action_id: "media_toggle".to_owned(),
            action_target: track.token.clone(),
            secondary_action_id: Some("media_next".to_owned()),
        }
    } else {
        WidgetCard {
            id: "now_playing".to_owned(),
            kind: "now_playing".to_owned(),
            slot: 0,
            title: "Nothing Playing".to_owned(),
            subtitle: "Press to Play / Pause".to_owned(),
            badge: "Idle".to_owned(),
            icon: "music".to_owned(),
            active: false,
            action_id: "media_toggle".to_owned(),
            action_target: String::new(),
            secondary_action_id: Some("media_next".to_owned()),
        }
    }
}

fn build_focus_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    if let Some((name, remaining_s, is_paused)) = inputs.focus {
        let mins = remaining_s / 60;
        let secs = remaining_s % 60;
        let badge = format!("{mins:02}:{secs:02}");
        WidgetCard {
            id: "focus".to_owned(),
            kind: "focus".to_owned(),
            slot: 0,
            title: clip_text(name, MAX_TITLE_CHARS),
            subtitle: if is_paused {
                "Focus paused".to_owned()
            } else {
                "Deep focus active".to_owned()
            },
            badge,
            icon: "focus".to_owned(),
            active: !is_paused,
            action_id: "focus_toggle".to_owned(),
            action_target: String::new(),
            secondary_action_id: None,
        }
    } else {
        WidgetCard {
            id: "focus".to_owned(),
            kind: "focus".to_owned(),
            slot: 0,
            title: "Flash Focus".to_owned(),
            subtitle: "Start a focus session".to_owned(),
            badge: "Ready".to_owned(),
            icon: "focus".to_owned(),
            active: false,
            action_id: "focus_toggle".to_owned(),
            action_target: String::new(),
            secondary_action_id: None,
        }
    }
}

fn build_pinned_notes_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let count = inputs.pinned_notes.len();
    if let Some(first) = inputs.pinned_notes.first() {
        let title = if first.title.trim().is_empty() {
            "Untitled Note"
        } else {
            first.title.trim()
        };
        let excerpt = first
            .body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Pinned note");
        let badge = if count == 1 {
            "1 pinned".to_owned()
        } else {
            format!("{count} pinned")
        };
        WidgetCard {
            id: "pinned_notes".to_owned(),
            kind: "pinned_notes".to_owned(),
            slot: 0,
            title: clip_text(title, MAX_TITLE_CHARS),
            subtitle: clip_text(excerpt, MAX_SUBTITLE_CHARS),
            badge,
            icon: "note".to_owned(),
            active: true,
            action_id: "open_note".to_owned(),
            action_target: first.id.clone(),
            secondary_action_id: None,
        }
    } else {
        WidgetCard {
            id: "pinned_notes".to_owned(),
            kind: "pinned_notes".to_owned(),
            slot: 0,
            title: "Pinned Notes".to_owned(),
            subtitle: "Pin a note to surface it here".to_owned(),
            badge: "0 pinned".to_owned(),
            icon: "note".to_owned(),
            active: false,
            action_id: "open_note".to_owned(),
            action_target: String::new(),
            secondary_action_id: None,
        }
    }
}

fn build_ai_sessions_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let (count, latest) = inputs.ai_chats;
    if let Some((chat_id, title, model)) = latest {
        let badge = if count == 1 {
            "1 chat".to_owned()
        } else {
            format!("{count} chats")
        };
        WidgetCard {
            id: "ai_sessions".to_owned(),
            kind: "ai_sessions".to_owned(),
            slot: 0,
            title: clip_text(
                if title.is_empty() { "AI Chat" } else { title },
                MAX_TITLE_CHARS,
            ),
            subtitle: clip_text(
                if model.is_empty() {
                    "Resume Flash AI"
                } else {
                    model
                },
                MAX_SUBTITLE_CHARS,
            ),
            badge,
            icon: "sparkles".to_owned(),
            active: count > 0,
            action_id: "open_ai_chat".to_owned(),
            action_target: chat_id.to_owned(),
            secondary_action_id: None,
        }
    } else {
        WidgetCard {
            id: "ai_sessions".to_owned(),
            kind: "ai_sessions".to_owned(),
            slot: 0,
            title: "Flash AI".to_owned(),
            subtitle: "Start a local or BYOK chat".to_owned(),
            badge: "Ready".to_owned(),
            icon: "sparkles".to_owned(),
            active: false,
            action_id: "open_ai_chat".to_owned(),
            action_target: String::new(),
            secondary_action_id: None,
        }
    }
}

fn build_plugin_card(plugin_id: &str, inputs: &WidgetInputs<'_>) -> WidgetCard {
    if let Some((_, title, subtitle)) = inputs
        .plugin_summaries
        .iter()
        .find(|(id, _, _)| id == plugin_id)
    {
        WidgetCard {
            id: format!("plugin:{plugin_id}"),
            kind: "plugin".to_owned(),
            slot: 0,
            title: clip_text(title, MAX_TITLE_CHARS),
            subtitle: clip_text(subtitle, MAX_SUBTITLE_CHARS),
            badge: "Plugin".to_owned(),
            icon: "puzzle".to_owned(),
            active: true,
            action_id: "open_plugin".to_owned(),
            action_target: plugin_id.to_owned(),
            secondary_action_id: None,
        }
    } else {
        WidgetCard {
            id: format!("plugin:{plugin_id}"),
            kind: "plugin".to_owned(),
            slot: 0,
            title: clip_text(plugin_id, MAX_TITLE_CHARS),
            subtitle: "Open plugin".to_owned(),
            badge: "Plugin".to_owned(),
            icon: "puzzle".to_owned(),
            active: false,
            action_id: "open_plugin".to_owned(),
            action_target: plugin_id.to_owned(),
            secondary_action_id: None,
        }
    }
}

fn format_countdown(delta_s: i64) -> String {
    if delta_s <= 0 {
        return "Now".to_owned();
    }
    let mins = (delta_s + 59) / 60;
    if mins < 60 {
        format!("In {mins}m")
    } else {
        let hrs = mins / 60;
        let rem = mins % 60;
        if rem == 0 {
            format!("In {hrs}h")
        } else {
            format!("In {hrs}h {rem}m")
        }
    }
}

fn clip_text(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}
