//! Enriched per-widget card dispatch and builders for Calendar, Now Playing, Notes & Tasks,
//! Flash AI, and installed plugin widget slots.
//!
//! Live utility widget builders (Weather, System Monitor, Focus Timer, World Clock, and
//! privacy-filtered Recent Clipboard) live in `cards_live.rs`.

use serde_json::{Value as JsonValue, json};

use crate::abi::TRACK_FLAG_PLAYING;
use crate::calendar::model::CalendarEvent;
use crate::notes::{FlashNote, FlashTask, TaskPriority};

pub use super::cards_live::is_sensitive_or_concealed_clip;
use super::cards_live::{
    build_clipboard_quick_card, build_focus_timer_card, build_system_monitor_card,
    build_weather_card, build_world_clock_card,
};
use super::snapshot::{WidgetCard, WidgetInlineAction, WidgetInputs};

pub(super) const MAX_TITLE_CHARS: usize = 64;
const MAX_SUBTITLE_CHARS: usize = 84;
pub(super) const MAX_EXCERPT_CHARS: usize = 120;
const NEXT_EVENT_HORIZON_S: i64 = 24 * 3600;
const MAX_TASK_ITEMS: usize = 3;

/// Builds one enriched [`WidgetCard`] for a built-in widget id or `plugin:<id>` slot.
///
/// Legacy `"focus"` and unknown built-in ids return `None` so existing configs degrade cleanly.
#[must_use]
pub(super) fn build_card(
    id: &str,
    inputs: &WidgetInputs<'_>,
    widget_config: Option<&JsonValue>,
) -> Option<WidgetCard> {
    match id {
        "next_event" => Some(build_next_event_card(inputs)),
        "now_playing" => Some(build_now_playing_card(inputs)),
        "weather" => Some(build_weather_card(inputs, widget_config)),
        "system_monitor" => Some(build_system_monitor_card(inputs, widget_config)),
        "focus_timer" => Some(build_focus_timer_card(inputs, widget_config)),
        "world_clock" => Some(build_world_clock_card(inputs, widget_config)),
        "pinned_notes" => Some(build_pinned_notes_card(inputs, widget_config)),
        "clipboard_quick" => Some(build_clipboard_quick_card(inputs)),
        "ai_sessions" => Some(build_ai_sessions_card(inputs)),
        other => other
            .strip_prefix("plugin:")
            .map(|plugin_id| build_plugin_card(plugin_id, inputs)),
    }
}

pub(super) struct CardDraft {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) badge: String,
    pub(super) icon: &'static str,
    pub(super) accent_tone: &'static str,
    pub(super) status_kind: &'static str,
    pub(super) active: bool,
    pub(super) action_id: &'static str,
    pub(super) action_target: String,
    pub(super) secondary_action_id: Option<&'static str>,
    pub(super) actions: Vec<WidgetInlineAction>,
    pub(super) payload: JsonValue,
}

pub(super) fn finish_card(d: CardDraft) -> WidgetCard {
    WidgetCard {
        id: d.id,
        kind: d.kind,
        slot: 0,
        title: clip_text(&d.title, MAX_TITLE_CHARS),
        subtitle: clip_text(&d.subtitle, MAX_SUBTITLE_CHARS),
        badge: d.badge,
        icon: d.icon.to_owned(),
        active: d.active,
        action_id: d.action_id.to_owned(),
        action_target: d.action_target,
        secondary_action_id: d.secondary_action_id.map(str::to_owned),
        size: String::new(),
        col_span: 0,
        row_index: 0,
        accent_tone: d.accent_tone.to_owned(),
        status_kind: d.status_kind.to_owned(),
        actions: d.actions,
        payload: d.payload,
    }
}

fn build_next_event_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let horizon = inputs.now_s.saturating_add(NEXT_EVENT_HORIZON_S);
    let mut upcoming: Vec<&CalendarEvent> = inputs.calendar.map_or_default(|snap| {
        snap.events
            .iter()
            .map(AsRef::as_ref)
            .filter(|ev| {
                !ev.all_day && !ev.is_declined() && ev.end_s > inputs.now_s && ev.start_s <= horizon
            })
            .collect()
    });
    upcoming.sort_by_key(|ev| ev.start_s);
    let all_day_count = inputs.calendar.map_or(0, |snap| {
        snap.events
            .iter()
            .filter(|ev| ev.all_day && !ev.is_declined())
            .count()
    });

    if let Some(ev) = upcoming.first().copied() {
        build_upcoming_event_card(
            ev,
            upcoming.get(1).copied(),
            upcoming.len(),
            all_day_count,
            inputs.now_s,
        )
    } else {
        finish_card(CardDraft {
            id: "next_event".to_owned(),
            kind: "next_event".to_owned(),
            title: "No Upcoming Events".to_owned(),
            subtitle: "Clear for the next 24h".to_owned(),
            badge: "Free".to_owned(),
            icon: "calendar",
            accent_tone: "indigo",
            status_kind: "idle",
            active: false,
            action_id: "open_calendar",
            action_target: String::new(),
            secondary_action_id: None,
            actions: vec![inline_action(
                "new_calendar_event",
                "+ Event",
                "plus",
                "",
                "secondary",
            )],
            payload: json!({
                "upcoming_count": 0,
                "all_day_count": all_day_count,
                "next_event": JsonValue::Null,
            }),
        })
    }
}

fn build_upcoming_event_card(
    ev: &CalendarEvent,
    second: Option<&CalendarEvent>,
    upcoming_count: usize,
    all_day_count: usize,
    now_s: i64,
) -> WidgetCard {
    let delta_s = ev.start_s.saturating_sub(now_s);
    let status_kind = if delta_s <= 0 {
        "live"
    } else if delta_s <= 5 * 60 {
        "urgent"
    } else {
        "idle"
    };
    let cal_label = non_empty_or(&ev.calendar_name, "Calendar");
    let (action_id, action_target, subtitle) = if ev.join_url.is_empty() {
        ("open_calendar", String::new(), cal_label.to_owned())
    } else {
        (
            "join_meeting",
            ev.join_url.clone(),
            format!("{cal_label} \u{00b7} Join"),
        )
    };
    let mut actions = Vec::new();
    if !ev.join_url.is_empty() {
        actions.push(inline_action(
            "join_meeting",
            "Join",
            "video",
            &ev.join_url,
            "primary",
        ));
    }
    actions.push(inline_action(
        "open_calendar",
        "Schedule",
        "calendar",
        "",
        "secondary",
    ));

    finish_card(CardDraft {
        id: "next_event".to_owned(),
        kind: "next_event".to_owned(),
        title: ev.title.clone(),
        subtitle,
        badge: format_countdown(delta_s),
        icon: "calendar",
        accent_tone: "indigo",
        status_kind,
        active: delta_s <= 15 * 60,
        action_id,
        action_target,
        secondary_action_id: None,
        actions,
        payload: json!({
            "event_id": ev.item_key,
            "title": clip_text(&ev.title, MAX_TITLE_CHARS),
            "start_s": ev.start_s,
            "end_s": ev.end_s,
            "delta_s": delta_s,
            "calendar_name": cal_label,
            "color_hex": ev.color_hex,
            "join_url": ev.join_url,
            "video_provider": detect_video_provider(&ev.join_url),
            "upcoming_count": upcoming_count,
            "all_day_count": all_day_count,
            "next_event": second.map(event_preview_json),
        }),
    })
}

fn event_preview_json(ev: &CalendarEvent) -> JsonValue {
    json!({
        "event_id": ev.item_key,
        "title": clip_text(&ev.title, MAX_TITLE_CHARS),
        "start_s": ev.start_s,
        "end_s": ev.end_s,
        "calendar_name": non_empty_or(&ev.calendar_name, "Calendar"),
        "color_hex": ev.color_hex,
        "join_url": ev.join_url,
        "video_provider": detect_video_provider(&ev.join_url),
    })
}

fn build_now_playing_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let Some(track) = inputs.now_playing else {
        return finish_card(CardDraft {
            id: "now_playing".to_owned(),
            kind: "now_playing".to_owned(),
            title: "Nothing Playing".to_owned(),
            subtitle: "Press to Play / Pause".to_owned(),
            badge: "Idle".to_owned(),
            icon: "music",
            accent_tone: "rose",
            status_kind: "idle",
            active: false,
            action_id: "media_toggle",
            action_target: String::new(),
            secondary_action_id: Some("media_next"),
            actions: vec![inline_action(
                "media_toggle",
                "Play Last",
                "play",
                "",
                "secondary",
            )],
            payload: json!({ "playing": false }),
        });
    };

    let playing = (track.flags & TRACK_FLAG_PLAYING) != 0;
    let title = non_empty_or(&track.title, "Unknown Track");
    let subtitle = non_empty_or(&track.artist, track.app_name.trim());
    let (toggle_label, toggle_icon) = if playing {
        ("Pause", "pause")
    } else {
        ("Play", "play")
    };
    finish_card(CardDraft {
        id: "now_playing".to_owned(),
        kind: "now_playing".to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        badge: if playing { "Playing" } else { "Paused" }.to_owned(),
        icon: "music",
        accent_tone: "rose",
        status_kind: if playing { "live" } else { "paused" },
        active: playing,
        action_id: "media_toggle",
        action_target: track.token.clone(),
        secondary_action_id: Some("media_next"),
        actions: vec![
            inline_action("media_prev", "Previous", "backward", &track.token, "icon"),
            inline_action(
                "media_toggle",
                toggle_label,
                toggle_icon,
                &track.token,
                "primary",
            ),
            inline_action("media_next", "Next", "forward", &track.token, "icon"),
        ],
        payload: json!({
            "playing": playing,
            "title": clip_text(title, MAX_TITLE_CHARS),
            "artist": clip_text(track.artist.trim(), MAX_SUBTITLE_CHARS),
            "album": clip_text(track.album.trim(), MAX_SUBTITLE_CHARS),
            "app_name": track.app_name,
            "icon_key": track.icon_key,
            "token": track.token,
        }),
    })
}

fn build_pinned_notes_card(inputs: &WidgetInputs<'_>, cfg: Option<&JsonValue>) -> WidgetCard {
    let mode = match cfg_str(cfg, "mode") {
        Some("notes") => "notes",
        Some("tasks") => "tasks",
        _ => "auto",
    };
    let open_tasks: Vec<&FlashTask> = inputs
        .open_tasks
        .iter()
        .filter(|t| !t.completed)
        .take(MAX_TASK_ITEMS)
        .collect();
    let open_task_count = inputs.open_tasks.iter().filter(|t| !t.completed).count();

    let mut actions: Vec<WidgetInlineAction> = open_tasks
        .iter()
        .map(|task| {
            inline_action(
                "toggle_task",
                &clip_text(&task.title, 36),
                "circle",
                &task.id,
                "checkbox",
            )
        })
        .collect();
    actions.push(inline_action(
        "quick_add_note",
        "+ Note",
        "plus",
        "",
        "secondary",
    ));

    let payload = build_notes_payload(mode, inputs.pinned_notes, &open_tasks, open_task_count);
    let (title, subtitle, badge, action_target) =
        notes_card_headline(mode, inputs.pinned_notes, &open_tasks, open_task_count);

    finish_card(CardDraft {
        id: "pinned_notes".to_owned(),
        kind: "pinned_notes".to_owned(),
        title,
        subtitle,
        badge,
        icon: "note",
        accent_tone: "amber",
        status_kind: "idle",
        active: false,
        action_id: "open_note",
        action_target,
        secondary_action_id: Some("quick_add_note"),
        actions,
        payload,
    })
}

fn build_notes_payload(
    mode: &str,
    pinned_notes: &[FlashNote],
    open_tasks: &[&FlashTask],
    open_task_count: usize,
) -> JsonValue {
    let pinned_note = pinned_notes.first().map(|first| {
        json!({
            "id": first.id,
            "title": clip_text(non_empty_or(&first.title, "Untitled Note"), MAX_TITLE_CHARS),
            "excerpt": clip_text(note_excerpt(&first.body), MAX_EXCERPT_CHARS),
            "updated_at": first.updated_at,
        })
    });
    let tasks: Vec<JsonValue> = open_tasks
        .iter()
        .map(|task| {
            json!({
                "id": task.id,
                "title": clip_text(&task.title, MAX_TITLE_CHARS),
                "completed": task.completed,
                "priority": priority_label(task.priority),
                "due_date": task.due_date,
            })
        })
        .collect();
    json!({
        "mode": mode,
        "pinned_count": pinned_notes.len(),
        "open_task_count": open_task_count,
        "pinned_note": pinned_note,
        "tasks": tasks,
    })
}

fn notes_card_headline(
    mode: &str,
    pinned_notes: &[FlashNote],
    open_tasks: &[&FlashTask],
    open_task_count: usize,
) -> (String, String, String, String) {
    let show_tasks_primary = (mode == "tasks" && !open_tasks.is_empty())
        || (mode == "auto" && pinned_notes.is_empty() && !open_tasks.is_empty());
    if show_tasks_primary {
        let top = open_tasks[0];
        let sub = if !top.due_date.is_empty() {
            format!("Due {}", top.due_date)
        } else if open_task_count > 1 {
            format!("+{} more open", open_task_count - 1)
        } else {
            "Open task".to_owned()
        };
        return (
            top.title.clone(),
            sub,
            plural_badge(open_task_count, "task", "tasks"),
            String::new(),
        );
    }
    if let Some(first) = pinned_notes.first() {
        return (
            non_empty_or(&first.title, "Untitled Note").to_owned(),
            note_excerpt(&first.body).to_owned(),
            plural_badge(pinned_notes.len(), "pinned", "pinned"),
            first.id.clone(),
        );
    }
    (
        "Pinned Notes".to_owned(),
        "Pin a note or add a task".to_owned(),
        "0 pinned".to_owned(),
        String::new(),
    )
}

fn build_ai_sessions_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let (count, latest) = inputs.ai_chats;
    let Some((chat_id, title, model)) = latest else {
        return finish_card(CardDraft {
            id: "ai_sessions".to_owned(),
            kind: "ai_sessions".to_owned(),
            title: "Flash AI".to_owned(),
            subtitle: "Start a local or BYOK chat".to_owned(),
            badge: "Ready".to_owned(),
            icon: "sparkles",
            accent_tone: "violet",
            status_kind: "idle",
            active: false,
            action_id: "open_ai_chat",
            action_target: String::new(),
            secondary_action_id: Some("new_ai_chat"),
            actions: vec![inline_action(
                "new_ai_chat",
                "New Chat",
                "plus",
                "",
                "primary",
            )],
            payload: json!({ "chat_count": 0 }),
        });
    };

    let resolved_title = non_empty_or(title, "AI Chat");
    let resolved_model = non_empty_or(model, "Resume Flash AI");
    finish_card(CardDraft {
        id: "ai_sessions".to_owned(),
        kind: "ai_sessions".to_owned(),
        title: resolved_title.to_owned(),
        subtitle: resolved_model.to_owned(),
        badge: plural_badge(count, "chat", "chats"),
        icon: "sparkles",
        accent_tone: "violet",
        status_kind: "idle",
        active: false,
        action_id: "open_ai_chat",
        action_target: chat_id.to_owned(),
        secondary_action_id: Some("new_ai_chat"),
        actions: vec![inline_action("new_ai_chat", "+ New", "plus", "", "primary")],
        payload: json!({
            "chat_count": count,
            "latest_chat_id": chat_id,
            "latest_title": clip_text(resolved_title, MAX_TITLE_CHARS),
            "model": model,
        }),
    })
}

fn build_plugin_card(plugin_id: &str, inputs: &WidgetInputs<'_>) -> WidgetCard {
    let actions = vec![inline_action(
        "open_plugin",
        "Open",
        "arrow.up.right",
        plugin_id,
        "secondary",
    )];
    let summary = inputs
        .plugin_summaries
        .iter()
        .find(|(id, _, _)| id == plugin_id);
    let (title, subtitle, active, status_kind, installed) = match summary {
        Some((_, t, s)) => (t.clone(), s.clone(), true, "live", true),
        None => (
            plugin_id.to_owned(),
            "Open plugin".to_owned(),
            false,
            "idle",
            false,
        ),
    };
    finish_card(CardDraft {
        id: format!("plugin:{plugin_id}"),
        kind: "plugin".to_owned(),
        title,
        subtitle,
        badge: "Plugin".to_owned(),
        icon: "puzzle",
        accent_tone: "slate",
        status_kind,
        active,
        action_id: "open_plugin",
        action_target: plugin_id.to_owned(),
        secondary_action_id: None,
        actions,
        payload: json!({
            "plugin_id": plugin_id,
            "installed": installed,
        }),
    })
}

pub(super) fn inline_action(
    id: &str,
    label: &str,
    icon: &str,
    target: &str,
    style: &str,
) -> WidgetInlineAction {
    WidgetInlineAction {
        id: id.to_owned(),
        label: label.to_owned(),
        icon: icon.to_owned(),
        target: target.to_owned(),
        style: style.to_owned(),
    }
}

pub(super) fn non_empty_or<'a>(raw: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    }
}

pub(super) fn cfg_str<'a>(cfg: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    cfg.and_then(|c| c.get(key))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn clip_text(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

fn note_excerpt(body: &str) -> &str {
    body.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Pinned note")
}

fn plural_badge(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn detect_video_provider(join_url: &str) -> &'static str {
    let lower = join_url.trim().to_ascii_lowercase();
    if lower.is_empty() {
        ""
    } else if lower.contains("zoom.us") {
        "Zoom"
    } else if lower.contains("meet.google.com") {
        "Meet"
    } else if lower.contains("teams.microsoft.com") || lower.contains("teams.live.com") {
        "Teams"
    } else if lower.contains("webex.com") {
        "Webex"
    } else if lower.contains("facetime.apple.com") {
        "FaceTime"
    } else {
        "Video"
    }
}

fn priority_label(priority: TaskPriority) -> &'static str {
    match priority {
        TaskPriority::None => "none",
        TaskPriority::Low => "low",
        TaskPriority::Medium => "medium",
        TaskPriority::High => "high",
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
