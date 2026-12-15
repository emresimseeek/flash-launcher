//! Enriched card builders for live utility widgets: Weather, System Monitor, Focus Timer,
//! World Clock, and privacy-filtered Recent Clipboard.
//!
//! Privacy invariant: never log clipboard text, secrets, passwords, or user queries.

use serde_json::{Value as JsonValue, json};

use super::cards::{
    CardDraft, MAX_EXCERPT_CHARS, MAX_TITLE_CHARS, cfg_str, clip_text, finish_card, inline_action,
    non_empty_or,
};
use super::snapshot::{WidgetCard, WidgetClipItem, WidgetInputs, WidgetWeatherInput};

const SENSITIVE_TAGS: &[&str] = &[
    "concealed",
    "sensitive",
    "password",
    "passwords",
    "secret",
    "secrets",
    "otp",
    "2fa",
    "totp",
    "keychain",
    "private",
    "credential",
];

const SENSITIVE_APP_HINTS: &[&str] = &[
    "com.apple.passwords",
    "com.apple.keychainaccess",
    "1password",
    "bitwarden",
    "keepass",
    "lastpass",
    "dashlane",
    "enpass",
    "protonpass",
    "nordpass",
    "keepersecurity",
];

const SECRET_TOKEN_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "sk-",
    "sk_live_",
    "rk_live_",
    "akia",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "flsh-",
    "enc:v1:",
];

/// Returns `true` when `clip` is concealed, originates from a password manager, carries a
/// sensitive tag, or contains secret-shaped text (OTP URIs, PEM keys, API tokens, JWTs).
#[must_use]
pub fn is_sensitive_or_concealed_clip(clip: &WidgetClipItem) -> bool {
    if clip.concealed {
        return true;
    }
    if clip
        .tags
        .iter()
        .any(|t| SENSITIVE_TAGS.contains(&t.trim().to_ascii_lowercase().as_str()))
    {
        return true;
    }
    let app_lower = clip.source_app.trim().to_ascii_lowercase();
    if !app_lower.is_empty()
        && SENSITIVE_APP_HINTS
            .iter()
            .any(|hint| app_lower.contains(hint))
    {
        return true;
    }
    let text = clip.preview.trim();
    if text.is_empty() {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("otpauth://")
        || lower.contains("otpauth-migration://")
        || (lower.contains("-----begin ") && lower.contains("private key"))
        || lower.starts_with("bearer ")
        || SECRET_TOKEN_PREFIXES
            .iter()
            .any(|prefix| lower.starts_with(prefix))
    {
        return true;
    }
    text.starts_with("eyJ") && text.matches('.').count() == 2 && !text.contains(' ')
}

pub(super) fn build_weather_card(inputs: &WidgetInputs<'_>, cfg: Option<&JsonValue>) -> WidgetCard {
    let city = cfg_str(cfg, "city").unwrap_or_default();
    let unit = match cfg_str(cfg, "unit") {
        Some("f" | "F") => "f",
        _ => "c",
    };
    let unit_symbol = if unit == "f" {
        "\u{00b0}F"
    } else {
        "\u{00b0}C"
    };
    if let Some(w) = inputs.weather {
        return build_weather_live_card(w, city, unit, unit_symbol);
    }

    let configured = !city.is_empty();
    let (title, subtitle, badge, action_label, action_style) = if configured {
        (
            city.to_owned(),
            "Ready for live forecast",
            unit_symbol,
            "Configure",
            "secondary",
        )
    } else {
        (
            "Weather".to_owned(),
            "Set a weather city in Settings",
            "Setup",
            "Set City",
            "primary",
        )
    };
    finish_card(CardDraft {
        id: "weather".to_owned(),
        kind: "weather".to_owned(),
        title,
        subtitle: subtitle.to_owned(),
        badge: badge.to_owned(),
        icon: "cloud.sun",
        accent_tone: "sky",
        status_kind: "idle",
        active: false,
        action_id: "open_widget_config",
        action_target: "weather".to_owned(),
        secondary_action_id: None,
        actions: vec![inline_action(
            "open_widget_config",
            action_label,
            "sliders",
            "weather",
            action_style,
        )],
        payload: json!({
            "configured": configured,
            "city": city,
            "unit": unit,
            "hourly": [],
        }),
    })
}

fn build_weather_live_card(
    w: &WidgetWeatherInput,
    cfg_city: &str,
    unit: &str,
    unit_symbol: &str,
) -> WidgetCard {
    let display_city = non_empty_or(&w.city, non_empty_or(cfg_city, "Weather"));
    let temp = format_temp(w.temp_c, unit);
    let high = format_temp(w.high_c, unit);
    let low = format_temp(w.low_c, unit);
    let hourly: Vec<JsonValue> = w
        .hourly
        .iter()
        .take(5)
        .map(|pt| {
            json!({
                "hour": pt.hour,
                "temp": format_temp(pt.temp_c, unit),
                "weather_code": pt.weather_code,
                "is_day": pt.is_day,
            })
        })
        .collect();
    finish_card(CardDraft {
        id: "weather".to_owned(),
        kind: "weather".to_owned(),
        title: display_city.to_owned(),
        subtitle: format!("{} \u{00b7} H:{high}\u{00b0} L:{low}\u{00b0}", w.condition),
        badge: format!("{temp}{unit_symbol}"),
        icon: "cloud.sun",
        accent_tone: "sky",
        status_kind: "live",
        active: false,
        action_id: "open_widget_config",
        action_target: "weather".to_owned(),
        secondary_action_id: None,
        actions: vec![inline_action(
            "open_widget_config",
            "City",
            "sliders",
            "weather",
            "secondary",
        )],
        payload: json!({
            "configured": true,
            "city": display_city,
            "unit": unit,
            "temp": temp,
            "high": high,
            "low": low,
            "condition": w.condition,
            "weather_code": w.weather_code,
            "is_day": w.is_day,
            "hourly": hourly,
        }),
    })
}

pub(super) fn build_system_monitor_card(
    inputs: &WidgetInputs<'_>,
    cfg: Option<&JsonValue>,
) -> WidgetCard {
    let style = match cfg_str(cfg, "style") {
        Some("rings") => "rings",
        _ => "sparkline",
    };
    let actions = vec![
        inline_action("open_monitor", "Monitor", "cpu", "", "secondary"),
        inline_action("open_battery", "Battery", "battery", "", "icon"),
    ];

    let Some(sys) = inputs.system else {
        return finish_card(CardDraft {
            id: "system_monitor".to_owned(),
            kind: "system_monitor".to_owned(),
            title: "System Monitor".to_owned(),
            subtitle: "CPU, Memory & Battery".to_owned(),
            badge: "Live".to_owned(),
            icon: "cpu",
            accent_tone: "emerald",
            status_kind: "idle",
            active: false,
            action_id: "open_monitor",
            action_target: String::new(),
            secondary_action_id: None,
            actions,
            payload: json!({ "style": style, "sampled": false }),
        });
    };

    let cpu = sys.cpu_percent.min(100);
    let ram = sys.ram_percent.min(100);
    let high_load = cpu >= 85 || ram >= 85;
    let subtitle = match sys.battery_percent {
        Some(bat) if sys.battery_charging => format!("RAM {ram}% \u{00b7} BAT {bat}% Charging"),
        Some(bat) => format!("RAM {ram}% \u{00b7} BAT {bat}%"),
        None => format!("RAM {ram}% \u{00b7} SSD {}%", sys.disk_percent.min(100)),
    };
    finish_card(CardDraft {
        id: "system_monitor".to_owned(),
        kind: "system_monitor".to_owned(),
        title: format!("CPU {cpu}%"),
        subtitle,
        badge: format!("{cpu}%"),
        icon: "cpu",
        accent_tone: "emerald",
        status_kind: if high_load { "urgent" } else { "live" },
        active: high_load,
        action_id: "open_monitor",
        action_target: String::new(),
        secondary_action_id: None,
        actions,
        payload: json!({
            "style": style,
            "sampled": true,
            "cpu_percent": cpu,
            "ram_percent": ram,
            "disk_percent": sys.disk_percent.min(100),
            "battery_percent": sys.battery_percent,
            "battery_charging": sys.battery_charging,
        }),
    })
}

pub(super) fn build_focus_timer_card(
    inputs: &WidgetInputs<'_>,
    cfg: Option<&JsonValue>,
) -> WidgetCard {
    let default_preset_secs = cfg
        .and_then(|c| c.get("default_preset_secs"))
        .and_then(JsonValue::as_i64)
        .filter(|&s| (60..=10_800).contains(&s))
        .unwrap_or(1500);

    if let Some((name, remaining_secs, is_paused)) = inputs.focus {
        let clamped = remaining_secs.max(0);
        let status_kind = if clamped == 0 {
            "done"
        } else if is_paused {
            "paused"
        } else {
            "live"
        };
        let title = non_empty_or(name, "Focus Timer");
        let subtitle = match status_kind {
            "done" => "Session complete",
            "paused" => "Paused",
            _ => "Running",
        };
        let (toggle_label, toggle_icon) = if is_paused {
            ("Resume", "play")
        } else {
            ("Pause", "pause")
        };
        return finish_card(CardDraft {
            id: "focus_timer".to_owned(),
            kind: "focus_timer".to_owned(),
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
            badge: if clamped == 0 {
                "Done".to_owned()
            } else {
                format_mmss(clamped)
            },
            icon: "timer",
            accent_tone: "coral",
            status_kind,
            active: status_kind == "live",
            action_id: "timer_toggle",
            action_target: String::new(),
            secondary_action_id: Some("timer_reset"),
            actions: vec![
                inline_action("timer_toggle", toggle_label, toggle_icon, "", "primary"),
                inline_action("timer_extend", "+5m", "plus", "300", "chip"),
                inline_action("timer_reset", "Reset", "reset", "", "icon"),
            ],
            payload: json!({
                "state": status_kind,
                "name": clip_text(title, MAX_TITLE_CHARS),
                "remaining_secs": clamped,
                "is_paused": is_paused,
                "default_preset_secs": default_preset_secs,
                "presets_secs": [300, 900, 1500, 2700],
            }),
        });
    }

    finish_card(CardDraft {
        id: "focus_timer".to_owned(),
        kind: "focus_timer".to_owned(),
        title: "Focus Timer".to_owned(),
        subtitle: "Quick Pomodoro & countdown".to_owned(),
        badge: format_mmss(default_preset_secs),
        icon: "timer",
        accent_tone: "coral",
        status_kind: "idle",
        active: false,
        action_id: "timer_preset",
        action_target: default_preset_secs.to_string(),
        secondary_action_id: None,
        actions: vec![
            inline_action("timer_preset", "5m", "timer", "300", "chip"),
            inline_action("timer_preset", "15m", "timer", "900", "chip"),
            inline_action("timer_preset", "25m", "timer", "1500", "chip"),
            inline_action("timer_preset", "45m", "timer", "2700", "chip"),
        ],
        payload: json!({
            "state": "idle",
            "remaining_secs": 0,
            "is_paused": false,
            "default_preset_secs": default_preset_secs,
            "presets_secs": [300, 900, 1500, 2700],
        }),
    })
}

pub(super) fn build_world_clock_card(
    inputs: &WidgetInputs<'_>,
    cfg: Option<&JsonValue>,
) -> WidgetCard {
    let preset = match cfg_str(cfg, "preset") {
        Some("europe_us") => "europe_us",
        Some("istanbul_apac") => "istanbul_apac",
        _ => "global_remote",
    };
    let hour_12 = cfg
        .and_then(|c| c.get("hour_12"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let (preset_label, cities): (&str, &[(&str, &str, i64)]) = match preset {
        "europe_us" => (
            "Europe + US",
            &[
                ("BER", "Europe/Berlin", 1),
                ("LON", "Europe/London", 0),
                ("NYC", "America/New_York", -5),
                ("SFO", "America/Los_Angeles", -8),
            ],
        ),
        "istanbul_apac" => (
            "Istanbul + APAC",
            &[
                ("IST", "Europe/Istanbul", 3),
                ("DXB", "Asia/Dubai", 4),
                ("SGP", "Asia/Singapore", 8),
                ("TYO", "Asia/Tokyo", 9),
            ],
        ),
        _ => (
            "Global Remote",
            &[
                ("IST", "Europe/Istanbul", 3),
                ("LON", "Europe/London", 0),
                ("NYC", "America/New_York", -5),
                ("SFO", "America/Los_Angeles", -8),
            ],
        ),
    };

    let city_entries: Vec<JsonValue> = cities
        .iter()
        .map(|&(code, iana, utc_offset_h)| {
            let sec_of_day = inputs
                .now_s
                .saturating_add(utc_offset_h * 3600)
                .rem_euclid(86_400);
            let hour = u32::try_from(sec_of_day / 3600).unwrap_or(0);
            let min = u32::try_from((sec_of_day % 3600) / 60).unwrap_or(0);
            json!({
                "code": code,
                "iana": iana,
                "utc_offset_hours": utc_offset_h,
                "time": format_clock_time(hour, min, hour_12),
                "is_working_hours": (9..18).contains(&hour),
            })
        })
        .collect();

    let summary = cities
        .iter()
        .take(2)
        .zip(&city_entries)
        .map(|(&(code, _, _), entry)| {
            format!("{code} {}", entry["time"].as_str().unwrap_or("--:--"))
        })
        .collect::<Vec<_>>()
        .join(" \u{00b7} ");

    finish_card(CardDraft {
        id: "world_clock".to_owned(),
        kind: "world_clock".to_owned(),
        title: "World Clock".to_owned(),
        subtitle: if summary.is_empty() {
            preset_label.to_owned()
        } else {
            summary
        },
        badge: preset_label.to_owned(),
        icon: "globe",
        accent_tone: "azure",
        status_kind: "idle",
        active: false,
        action_id: "open_world_clock",
        action_target: preset.to_owned(),
        secondary_action_id: None,
        actions: vec![inline_action(
            "open_world_clock",
            "Clocks",
            "globe",
            preset,
            "secondary",
        )],
        payload: json!({
            "preset": preset,
            "preset_label": preset_label,
            "hour_12": hour_12,
            "cities": city_entries,
        }),
    })
}

pub(super) fn build_clipboard_quick_card(inputs: &WidgetInputs<'_>) -> WidgetCard {
    let safe_clips: Vec<&WidgetClipItem> = inputs
        .recent_clips
        .iter()
        .filter(|clip| !is_sensitive_or_concealed_clip(clip))
        .collect();

    let Some(latest) = safe_clips.first().copied() else {
        return finish_card(CardDraft {
            id: "clipboard_quick".to_owned(),
            kind: "clipboard_quick".to_owned(),
            title: "Recent Clipboard".to_owned(),
            subtitle: "Copy text, links, or images".to_owned(),
            badge: "Empty".to_owned(),
            icon: "clipboard",
            accent_tone: "teal",
            status_kind: "idle",
            active: false,
            action_id: "open_clipboard",
            action_target: String::new(),
            secondary_action_id: None,
            actions: Vec::new(),
            payload: json!({ "has_clip": false, "safe_count": 0 }),
        });
    };

    let (clip_type, color_hex, url_host, subtitle) = classify_clip(latest);
    let fallback_title = match latest.kind.as_str() {
        "image" => "Image Clip",
        "files" => "Files Clip",
        _ => "Clipboard Item",
    };
    let title = non_empty_or(&latest.preview, fallback_title);
    finish_card(CardDraft {
        id: "clipboard_quick".to_owned(),
        kind: "clipboard_quick".to_owned(),
        title: title.to_owned(),
        subtitle,
        badge: format_relative_age(inputs.now_s, latest.last_used_ms),
        icon: "clipboard",
        accent_tone: "teal",
        status_kind: "idle",
        active: false,
        action_id: "open_clipboard",
        action_target: latest.id.clone(),
        secondary_action_id: Some("copy_clip"),
        actions: vec![inline_action(
            "copy_clip",
            "Copy",
            "copy",
            &latest.id,
            "primary",
        )],
        payload: json!({
            "has_clip": true,
            "clip_id": latest.id,
            "clip_type": clip_type,
            "kind": latest.kind,
            "preview": clip_text(title, MAX_EXCERPT_CHARS),
            "color_hex": color_hex,
            "url_host": url_host,
            "pinned": latest.pinned,
            "last_used_ms": latest.last_used_ms,
            "safe_count": safe_clips.len(),
        }),
    })
}

fn classify_clip(clip: &WidgetClipItem) -> (&'static str, String, String, String) {
    match clip.kind.as_str() {
        "image" => ("image", String::new(), String::new(), "Image".to_owned()),
        "files" => ("files", String::new(), String::new(), "Files".to_owned()),
        _ => {
            let trimmed = clip.preview.trim();
            if let Some(hex) = parse_hex_color(trimmed) {
                return ("color", hex.clone(), String::new(), format!("Color {hex}"));
            }
            if let Some(host) = extract_url_host(trimmed) {
                return (
                    "url",
                    String::new(),
                    host.clone(),
                    format!("Link \u{00b7} {host}"),
                );
            }
            let detail = if clip.pinned {
                "Pinned text"
            } else {
                "Recent text"
            };
            ("text", String::new(), String::new(), detail.to_owned())
        }
    }
}

fn parse_hex_color(text: &str) -> Option<String> {
    let hex = text.strip_prefix('#')?;
    if matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{}", hex.to_ascii_uppercase()))
    } else {
        None
    }
}

fn extract_url_host(text: &str) -> Option<String> {
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))?;
    let host = rest
        .split(['/', '?', '#', ' '])
        .next()
        .filter(|h| !h.is_empty() && h.contains('.'))?;
    Some(host.to_ascii_lowercase())
}

fn format_temp(temp_c: i32, unit: &str) -> i32 {
    if unit == "f" {
        (temp_c * 9 + 2) / 5 + 32
    } else {
        temp_c
    }
}

fn format_mmss(secs: i64) -> String {
    let clamped = secs.max(0);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

fn format_clock_time(hour: u32, min: u32, hour_12: bool) -> String {
    if hour_12 {
        let (h, suffix) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        format!("{h}:{min:02} {suffix}")
    } else {
        format!("{hour:02}:{min:02}")
    }
}

fn format_relative_age(now_s: i64, last_used_ms: i64) -> String {
    if last_used_ms <= 0 || now_s <= 0 {
        return "Recent".to_owned();
    }
    let delta_s = now_s.saturating_sub(last_used_ms / 1000).max(0);
    if delta_s < 60 {
        "Just now".to_owned()
    } else if delta_s < 3600 {
        format!("{}m ago", delta_s / 60)
    } else if delta_s < 86_400 {
        format!("{}h ago", delta_s / 3600)
    } else {
        format!("{}d ago", delta_s / 86_400)
    }
}
