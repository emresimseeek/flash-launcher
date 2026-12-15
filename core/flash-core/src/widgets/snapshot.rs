//! Live widget card aggregation, Bento layout resolution, and click/shortcut action routing.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::calendar::model::CalendarSnapshot;
use crate::notes::{FlashNote, FlashTask};
use crate::plugins::now_playing::NowPlayingRecord;
use crate::settings::WidgetsSettings;

use super::cards::build_card;
use super::layout::{ShortcutDisplayMode, WidgetLayoutMode, WidgetSize, compute_bento_layout};

const MAX_WIDGET_CARDS: usize = 9;

/// One inline interactive control rendered directly inside a widget card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetInlineAction {
    /// Action identifier routed through [`route_widget_action`].
    pub id: String,
    /// Short display label (e.g. `"Join"`, `"25m"`, `"+ New"`, `"Copy"`).
    pub label: String,
    /// Semantic icon token (e.g. `"video"`, `"play"`, `"pause"`, `"plus"`, `"copy"`).
    pub icon: String,
    /// Optional target argument passed to [`route_widget_action`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// Visual presentation hint: `"primary"`, `"secondary"`, `"icon"`, `"chip"`, or `"checkbox"`.
    #[serde(default)]
    pub style: String,
}

/// One live widget card rendered in the opt-in Root Search widget strip or Bento grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetCard {
    /// Widget identifier (`"now_playing"`, `"next_event"`, `"weather"`, `"system_monitor"`,
    /// `"focus_timer"`, `"world_clock"`, `"pinned_notes"`, `"clipboard_quick"`, `"ai_sessions"`,
    /// or `"plugin:<id>"`).
    pub id: String,
    /// Kind category for native iconography and styling.
    pub kind: String,
    /// 1-based quick-access slot (`1..=9` for `Option+Cmd+1..9` / `Ctrl+Alt+1..9`).
    pub slot: u8,
    /// Primary label (capped cleanly).
    pub title: String,
    /// Secondary detail line (capped cleanly).
    pub subtitle: String,
    /// Compact status badge (`"In 12m"`, `"Playing"`, `"25:00"`, `"3 pinned"`, `"2 chats"`).
    pub badge: String,
    /// Semantic icon token name.
    pub icon: String,
    /// Highlights live active state (e.g., playing media, running timer, imminent meeting).
    pub active: bool,
    /// Primary click/shortcut action identifier.
    pub action_id: String,
    /// Optional target argument for `action_id` (e.g. join URL, note id, chat id, plugin id).
    pub action_target: String,
    /// Optional secondary quick action identifier (e.g. `"media_next"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_action_id: Option<String>,
    /// Resolved size tier (`"compact"`, `"medium"`, or `"wide"`).
    #[serde(default)]
    pub size: String,
    /// 12-column grid span computed by [`compute_bento_layout`] (`1..=12`).
    #[serde(default)]
    pub col_span: u8,
    /// 0-based Bento row index (`0` in strip mode; `0` or `1` in grid mode).
    #[serde(default)]
    pub row_index: u8,
    /// Semantic jewel-gradient accent tone (`"indigo"`, `"rose"`, `"sky"`, `"emerald"`,
    /// `"coral"`, `"azure"`, `"amber"`, `"teal"`, `"violet"`, `"slate"`).
    #[serde(default)]
    pub accent_tone: String,
    /// Lifecycle status (`"idle"`, `"live"`, `"urgent"`, `"paused"`, or `"done"`).
    #[serde(default)]
    pub status_kind: String,
    /// Ordered inline interactive controls rendered inside the card.
    #[serde(default)]
    pub actions: Vec<WidgetInlineAction>,
    /// Typed per-kind structured payload (strictly free of secrets and sensitive clips).
    #[serde(default)]
    pub payload: JsonValue,
}

/// Complete snapshot of the opt-in Root Search widget strip or Bento grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetsSnapshot {
    /// Mirrors `[widgets] enabled` (`false` by default).
    pub enabled: bool,
    /// Mirrors `[widgets] compact` (kept in sync with `layout == "strip"`).
    pub compact: bool,
    /// Mirrors `[widgets] show_shortcuts` (kept in sync with `shortcut_display != "off"`).
    pub show_shortcuts: bool,
    /// Ordered enabled built-in widget ids.
    pub order: Vec<String>,
    /// Optional plugin widget ids.
    pub plugin_slots: Vec<String>,
    /// Live widget cards in display order (always empty when `enabled == false`).
    pub cards: Vec<WidgetCard>,
    /// Layout mode (`"strip"` or `"grid"`).
    #[serde(default)]
    pub layout: String,
    /// Shortcut badge display mode (`"on_modifier"`, `"always"`, or `"off"`).
    #[serde(default)]
    pub shortcut_display: String,
    /// Number of active Bento rows (`0`, `1`, or `2`).
    #[serde(default)]
    pub row_count: u8,
    /// Explicit per-widget size overrides (`widget_id -> "compact"|"medium"|"wide"`).
    #[serde(default)]
    pub sizes: BTreeMap<String, String>,
    /// Per-widget JSON configuration object.
    #[serde(default)]
    pub config: JsonValue,
}

/// Result of dispatching a widget click, inline control, or `Option+Cmd+1..9` / `Ctrl+Alt+1..9`
/// shortcut action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetActionOutcome {
    /// Native dispatch kind: `"open_url"`, `"flash_command"`, `"show_scope"`, `"system"`,
    /// `"widget_inline"`, or `"none"`.
    pub dispatch: String,
    /// Target command/scope/URL/inline-op string.
    pub target: String,
    /// Optional secondary argument (e.g., note id, task id, clip id, preset seconds, chat id).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub arg: String,
}

/// One clipboard history entry passed into the `clipboard_quick` card builder.
///
/// Implements a redacted [`fmt::Debug`] so clipboard previews never reach logs.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct WidgetClipItem {
    /// 64-char hex clip identifier.
    pub id: String,
    /// Clip kind: `"text"`, `"image"`, or `"files"`.
    pub kind: String,
    /// Single-line trimmed preview text (redacted in `Debug`).
    pub preview: String,
    /// Source application id (bundle id or AUMID), empty when unknown.
    pub source_app: String,
    /// Clip tags (auto or user tags).
    pub tags: Vec<String>,
    /// Last copied or pasted timestamp in Unix ms.
    pub last_used_ms: i64,
    /// True when the clip is pinned.
    pub pinned: bool,
    /// True when marked concealed/sensitive by the clipboard capture pipeline.
    pub concealed: bool,
}

impl fmt::Debug for WidgetClipItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WidgetClipItem")
            .field("id_len", &self.id.len())
            .field("kind", &self.kind)
            .field("preview", &"***")
            .field("pinned", &self.pinned)
            .field("concealed", &self.concealed)
            .field("last_used_ms", &self.last_used_ms)
            .finish_non_exhaustive()
    }
}

/// One hourly forecast entry for [`WidgetWeatherInput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetHourlyPoint {
    /// Local hour label (e.g. `"18h"`).
    pub hour: String,
    /// Temperature in whole degrees Celsius.
    pub temp_c: i32,
    /// WMO weather code.
    pub weather_code: u16,
    /// True for daytime icon rendering.
    pub is_day: bool,
}

/// Optional live weather reading supplied to the `weather` widget builder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetWeatherInput {
    /// Configured display city name.
    pub city: String,
    /// Current temperature in whole degrees Celsius.
    pub temp_c: i32,
    /// Daily high in whole degrees Celsius.
    pub high_c: i32,
    /// Daily low in whole degrees Celsius.
    pub low_c: i32,
    /// Short human-readable condition label (e.g. `"Partly Cloudy"`).
    pub condition: String,
    /// WMO weather code.
    pub weather_code: u16,
    /// True when daytime.
    pub is_day: bool,
    /// Upcoming hourly forecast points (up to 5).
    pub hourly: Vec<WidgetHourlyPoint>,
}

/// Optional live system monitor sample supplied to the `system_monitor` widget builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WidgetSystemInput {
    /// CPU usage percentage (`0..=100`).
    pub cpu_percent: u8,
    /// Memory usage percentage (`0..=100`).
    pub ram_percent: u8,
    /// Root disk usage percentage (`0..=100`).
    pub disk_percent: u8,
    /// Optional battery charge percentage (`0..=100`) on laptops.
    pub battery_percent: Option<u8>,
    /// True when plugged in and charging.
    pub battery_charging: bool,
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
    /// Optional active Focus / Timer session `(name, remaining_secs, is_paused)`.
    pub focus: Option<(&'a str, i64, bool)>,
    /// Optional pinned notes slice.
    pub pinned_notes: &'a [FlashNote],
    /// Optional open tasks slice for the Notes & Tasks widget.
    pub open_tasks: &'a [FlashTask],
    /// Optional recent clipboard entries (concealed/sensitive entries are strictly filtered out).
    pub recent_clips: &'a [WidgetClipItem],
    /// Optional live weather reading.
    pub weather: Option<&'a WidgetWeatherInput>,
    /// Optional live system monitor sample.
    pub system: Option<WidgetSystemInput>,
    /// Active AI chats summary `(active_count, latest (id, title, model))`.
    pub ai_chats: (usize, Option<(&'a str, &'a str, &'a str)>),
    /// Active/installed plugin summaries `(plugin_id, title, subtitle)`.
    pub plugin_summaries: &'a [(String, String, String)],
}

/// Aggregates ordered live widget cards from core subsystems and solves their 12-column Bento
/// layout.
///
/// Guarantees zero card work and zero card allocations when `settings.enabled == false`.
#[must_use]
pub fn build_widgets_snapshot(
    settings: &WidgetsSettings,
    inputs: &WidgetInputs<'_>,
) -> WidgetsSnapshot {
    let layout_mode = WidgetLayoutMode::parse(&settings.layout).unwrap_or(if settings.compact {
        WidgetLayoutMode::Strip
    } else {
        WidgetLayoutMode::Grid
    });
    let shortcut_mode = ShortcutDisplayMode::parse(&settings.shortcut_display).unwrap_or(
        if settings.show_shortcuts {
            ShortcutDisplayMode::OnModifier
        } else {
            ShortcutDisplayMode::Off
        },
    );
    let compact = layout_mode == WidgetLayoutMode::Strip;
    let show_shortcuts = shortcut_mode != ShortcutDisplayMode::Off;
    let config_obj = if settings.config.is_object() {
        settings.config.clone()
    } else {
        JsonValue::Object(serde_json::Map::new())
    };

    if !settings.enabled {
        return WidgetsSnapshot {
            enabled: false,
            compact,
            show_shortcuts,
            order: settings.order.clone(),
            plugin_slots: settings.plugin_slots.clone(),
            cards: Vec::new(),
            layout: layout_mode.as_str().to_owned(),
            shortcut_display: shortcut_mode.as_str().to_owned(),
            row_count: 0,
            sizes: settings.sizes.clone(),
            config: config_obj,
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
    let mut resolved_sizes = Vec::with_capacity(ordered_ids.len());
    for id in &ordered_ids {
        let per_widget_cfg = config_obj.get(id.as_str());
        let Some(mut card) = build_card(id, inputs, per_widget_cfg) else {
            continue;
        };
        let slot = u8::try_from(cards.len() + 1).unwrap_or(9);
        card.slot = slot;
        let size = settings
            .sizes
            .get(&card.id)
            .and_then(|raw| WidgetSize::parse(raw))
            .unwrap_or_else(|| WidgetSize::default_for_kind(&card.kind));
        resolved_sizes.push(size);
        cards.push(card);
        if cards.len() >= MAX_WIDGET_CARDS {
            break;
        }
    }

    let bento = compute_bento_layout(&resolved_sizes, layout_mode);
    for (card, placement) in cards.iter_mut().zip(&bento.slots) {
        placement.size.as_str().clone_into(&mut card.size);
        card.col_span = placement.col_span;
        card.row_index = placement.row_index;
    }

    WidgetsSnapshot {
        enabled: true,
        compact,
        show_shortcuts,
        order: settings.order.clone(),
        plugin_slots: settings.plugin_slots.clone(),
        cards,
        layout: layout_mode.as_str().to_owned(),
        shortcut_display: shortcut_mode.as_str().to_owned(),
        row_count: bento.row_count,
        sizes: settings.sizes.clone(),
        config: config_obj,
    }
}

/// Maps a widget click, inline control, or shortcut invocation to a native shell dispatch action.
#[must_use]
pub fn route_widget_action(
    widget_id: &str,
    action_id: Option<&str>,
    action_target: Option<&str>,
) -> WidgetActionOutcome {
    let target = action_target.unwrap_or_default().trim();
    let act = action_id.unwrap_or_default().trim();

    // Match explicit inline action ids first so per-button controls never fall through to card defaults.
    match act {
        "join_meeting" if !target.is_empty() => outcome("open_url", target, ""),
        "open_calendar" => outcome("flash_command", "calendar", target),
        "new_calendar_event" => outcome("flash_command", "new_calendar_event", target),
        "media_prev" => outcome("system", "previous_track", target),
        "media_toggle" => outcome("system", "play_pause", ""),
        "media_next" => outcome("system", "next_track", ""),
        "media_seek" => outcome("system", "media_seek", target),
        "timer_preset" => outcome("widget_inline", "timer_preset", target),
        "timer_toggle" => outcome("widget_inline", "timer_toggle", target),
        "timer_extend" => outcome(
            "widget_inline",
            "timer_extend",
            if target.is_empty() { "300" } else { target },
        ),
        "timer_reset" => outcome("widget_inline", "timer_reset", target),
        "toggle_task" => outcome("widget_inline", "toggle_task", target),
        "quick_add_note" => outcome("flash_command", "quick_note", target),
        "open_note" => outcome("flash_command", "notes", target),
        "copy_clip" => outcome("widget_inline", "copy_clip", target),
        "open_clipboard" => outcome("show_scope", "clipboard", target),
        "new_ai_chat" => outcome("flash_command", "new_ai_chat", target),
        "open_ai_chat" => outcome("flash_command", "ai_chat", target),
        "open_monitor" => outcome("flash_command", "system_monitor", target),
        "open_battery" => outcome("flash_command", "battery_health", target),
        "open_world_clock" => outcome("flash_command", "world_clock", target),
        "open_widget_config" => outcome(
            "flash_command",
            "widget_config",
            if target.is_empty() { widget_id } else { target },
        ),
        _ => route_widget_default(widget_id, target),
    }
}

fn route_widget_default(widget_id: &str, target: &str) -> WidgetActionOutcome {
    match widget_id {
        "next_event" => outcome("flash_command", "calendar", ""),
        "now_playing" => outcome("system", "play_pause", ""),
        "weather" => outcome(
            "flash_command",
            "widget_config",
            if target.is_empty() { "weather" } else { target },
        ),
        "system_monitor" => outcome("flash_command", "system_monitor", target),
        "focus_timer" => outcome("widget_inline", "timer_toggle", target),
        "world_clock" => outcome("flash_command", "world_clock", target),
        "pinned_notes" => outcome("flash_command", "notes", target),
        "clipboard_quick" => outcome("show_scope", "clipboard", target),
        "ai_sessions" => outcome("flash_command", "ai_chat", target),
        id if id.starts_with("plugin:") => {
            let plugin_id = id.strip_prefix("plugin:").unwrap_or_default();
            outcome("show_scope", &format!("plugin:{plugin_id}"), target)
        }
        _ => outcome("none", "", ""),
    }
}

fn outcome(dispatch: &str, target: &str, arg: &str) -> WidgetActionOutcome {
    WidgetActionOutcome {
        dispatch: dispatch.to_owned(),
        target: target.to_owned(),
        arg: arg.to_owned(),
    }
}
