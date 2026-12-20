//! Core-owned Flash Focus (`[focus]`) and Offline Dictation (`[dictation]`) settings schemas.
//!
//! Kept as late sections appended after `[clipboard_history]` so no earlier setting index shifts.

use crate::abi::SettingKind;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_VOCAB_TERMS: usize = 512;
const MAX_TERM_BYTES: usize = 128;
const MAX_APP_STYLE_RULES: usize = 256;
const MAX_APP_ID_BYTES: usize = 256;

/// Allowed snooze policy strings for `[focus].snooze_policy`.
pub const ALLOWED_SNOOZE_POLICIES: &[&str] = &["none", "1m", "3m", "5m", "10m"];
/// Allowed dictation engine strings for `[dictation].engine`.
pub const ALLOWED_DICTATION_ENGINES: &[&str] = &[
    "apple_speech",
    "apple_on_device",
    "whisper_local",
    "hybrid_whisper",
];
/// Allowed whisper model sizes for `[dictation].whisper_model`. Legacy `"turbo"` stays accepted so
/// existing config files load cleanly and is normalized to `"base"` by [`DictationSettings`].
pub const ALLOWED_WHISPER_MODELS: &[&str] = &["tiny", "base", "small", "turbo"];
/// Allowed AI post-processing modes for `[dictation_smart].ai_cleanup`.
pub const ALLOWED_AI_CLEANUP_MODES: &[&str] = &["auto", "off", "on_device", "flash_ai"];
/// Allowed hotkey trigger modes for `[dictation].hotkey_mode`.
pub const ALLOWED_HOTKEY_MODES: &[&str] = &["toggle", "hold", "double_tap"];
/// Allowed audio ducking modes while recording for `[dictation].duck_audio`.
pub const ALLOWED_DUCK_MODES: &[&str] = &["off", "duck", "mute"];
/// Allowed per-app dictation style profiles.
pub const ALLOWED_APP_STYLES: &[&str] = &["formal", "casual", "code", "raw"];

/// The `[focus]` section for Flash Focus session defaults and tool pairing.
pub const FOCUS_SCHEMA: Schema = Schema {
    section: "focus",
    settings: &[
        SettingDescriptor {
            key: "default_duration_min",
            kind: SettingKind::Integer,
            default: "25",
            doc: "Default Focus session length in minutes (1 to 480).",
            check: Some(check_duration_min),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_mode",
            kind: SettingKind::String,
            default: "\"block\"",
            doc: "Default Focus mode: \"block\" (block listed apps) or \"allow\" (allow only listed apps).",
            check: Some(check_focus_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "snooze_policy",
            kind: SettingKind::String,
            default: "\"5m\"",
            doc: "Allowed snooze length during Focus: \"none\", \"1m\", \"3m\", \"5m\", or \"10m\".",
            check: Some(check_snooze_policy),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "restore_terminated_apps",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Relaunch apps closed during a Focus session once the session completes.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "pair_focus_dimmer",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Automatically turn on Focus Dimmer when a Focus session starts.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "pair_ambient_noise",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Automatically start Ambient Noise playback when a Focus session starts.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "pair_pomodoro",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Automatically start a Pomodoro cycle alongside a Focus session.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "show_menubar_countdown",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Show the live Focus countdown in the menu bar / system tray while a session runs.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The `[dictation]` section for offline system-wide cursor-anywhere dictation.
pub const DICTATION_SCHEMA: Schema = Schema {
    section: "dictation",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Enable offline cursor-anywhere Dictate commands and waveform pill.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "engine",
            kind: SettingKind::String,
            default: "\"apple_speech\"",
            doc: "Transcription engine: \"apple_speech\" (Apple Speech with online fallback when on-device pack is missing), \"apple_on_device\" (Apple Speech strictly on-device), \"whisper_local\" (local whisper.cpp), or \"hybrid_whisper\" (live OS speech refined by local whisper.cpp).",
            check: Some(check_engine),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "whisper_model",
            kind: SettingKind::String,
            default: "\"base\"",
            doc: "Local whisper.cpp GGML model size: \"tiny\", \"base\" (recommended, 142 MB), or \"small\"; legacy \"turbo\" falls back to \"base\".",
            check: Some(check_whisper_model),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "hotkey_mode",
            kind: SettingKind::String,
            default: "\"toggle\"",
            doc: "Dictation hotkey activation style: \"toggle\", \"hold\", or \"double_tap\".",
            check: Some(check_hotkey_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "duck_audio",
            kind: SettingKind::String,
            default: "\"duck\"",
            doc: "System audio behavior while dictating: \"off\", \"duck\", or \"mute\".",
            check: Some(check_duck_audio),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "keep_history",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Save completed dictations in local on-device Dictation History.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "auto_styling",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Format dictated punctuation and casing based on the active target application.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "vocabulary",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Custom technical terms and preferred spellings applied after transcription.",
            check: Some(check_vocabulary),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "app_styles",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Per-app dictation style overrides (app id = \"formal\" | \"casual\" | \"code\" | \"raw\").",
            check: Some(check_app_styles),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "live_typing",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Stream dictated words live into the focused input while speaking instead of pasting only when finished.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

const MAX_LANGUAGE_BYTES: usize = 32;
const MAX_REPLACEMENT_RULES: usize = 256;
const MAX_REPLACEMENT_BYTES: usize = 128;

/// Late-appended `[dictation_locale]` section (appended after `[sync_e2ee]` so earlier indices
/// never shift) holding the preferred dictation speech recognition language tag.
pub const DICTATION_LOCALE_SCHEMA: Schema = Schema {
    section: "dictation_locale",
    settings: &[SettingDescriptor {
        key: "language",
        kind: SettingKind::String,
        default: "\"auto\"",
        doc: "Preferred dictation language: \"auto\" (system locale) or a BCP-47 tag such as \"en-US\" or \"tr-TR\".",
        check: Some(check_dictation_language),
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

/// Late-appended `[dictation_smart]` section (appended strictly after `[widgets_layout]` so
/// earlier describe indices `0..191` never shift) controlling zero-touch technical recognition,
/// context harvesting, AI cleanup, background Turbo model download, and custom replacements.
pub const DICTATION_SMART_SCHEMA: Schema = Schema {
    section: "dictation_smart",
    settings: &[
        SettingDescriptor {
            key: "phonetic_correction",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Apply built-in technical vocabulary, Turkish/English phonetic fixes, and N-best recovery.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "auto_context",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Harvest transient in-memory app/context hints to bias dictation recognition (never logged).",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "ai_cleanup",
            kind: SettingKind::String,
            default: "\"auto\"",
            doc: "Post-transcription AI cleanup mode: \"auto\", \"off\", \"on_device\", or \"flash_ai\".",
            check: Some(check_ai_cleanup),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "auto_download_turbo",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Automatically download the Base model (ggml-base.bin, 142 MB) in the background when hybrid mode is active (legacy key name preserved).",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "replacements",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Custom heard-to-replacement phrase corrections (e.g. \"enciniks\" = \"nginx\").",
            check: Some(check_replacements),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_duration_min(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(1..=480) => Ok(()),
        _ => Err("must be between 1 and 480 minutes"),
    }
}

fn check_focus_mode(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("block" | "allow") => Ok(()),
        _ => Err("must be \"block\" or \"allow\""),
    }
}

fn check_snooze_policy(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some(s) if ALLOWED_SNOOZE_POLICIES.contains(&s) => Ok(()),
        _ => Err("must be \"none\", \"1m\", \"3m\", \"5m\", or \"10m\""),
    }
}

fn check_engine(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some(s) if ALLOWED_DICTATION_ENGINES.contains(&s) => Ok(()),
        _ => Err(
            "must be \"apple_speech\", \"apple_on_device\", \"whisper_local\", or \"hybrid_whisper\"",
        ),
    }
}

fn check_ai_cleanup(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some(s) if ALLOWED_AI_CLEANUP_MODES.contains(&s) => Ok(()),
        _ => Err("must be \"auto\", \"off\", \"on_device\", or \"flash_ai\""),
    }
}

fn check_replacements(value: &Value) -> Result<(), &'static str> {
    let Value::Table(map) = value else {
        return Err("expected a table of heard phrase to replacement");
    };
    if map.len() > MAX_REPLACEMENT_RULES {
        return Err("at most 256 custom replacement rules");
    }
    for (heard, raw) in map {
        let key = heard.trim();
        if key.is_empty() || key.len() > MAX_REPLACEMENT_BYTES || key.chars().any(char::is_control)
        {
            return Err("a replacement key is empty, too long, or contains a control character");
        }
        let Some(target) = raw.as_str() else {
            return Err("replacement value must be a string");
        };
        let val = target.trim();
        if val.is_empty() || val.len() > MAX_REPLACEMENT_BYTES || val.chars().any(char::is_control)
        {
            return Err("a replacement value is empty, too long, or contains a control character");
        }
    }
    Ok(())
}

fn check_dictation_language(value: &Value) -> Result<(), &'static str> {
    let Some(raw) = value.as_str() else {
        return Err("language must be a string");
    };
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_LANGUAGE_BYTES
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("language must be \"auto\" or a valid BCP-47 locale tag (e.g. \"en-US\")");
    }
    Ok(())
}

fn check_whisper_model(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        // Legacy "turbo" config values are accepted and normalized to "base" on read.
        Some(s) if ALLOWED_WHISPER_MODELS.contains(&s) => Ok(()),
        _ => Err("must be \"tiny\", \"base\", \"small\", or legacy \"turbo\""),
    }
}

fn check_hotkey_mode(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some(s) if ALLOWED_HOTKEY_MODES.contains(&s) => Ok(()),
        _ => Err("must be \"toggle\", \"hold\", or \"double_tap\""),
    }
}

fn check_duck_audio(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some(s) if ALLOWED_DUCK_MODES.contains(&s) => Ok(()),
        _ => Err("must be \"off\", \"duck\", or \"mute\""),
    }
}

fn check_vocabulary(value: &Value) -> Result<(), &'static str> {
    let Value::Array(items) = value else {
        return Err("expected a list of vocabulary terms");
    };
    if items.len() > MAX_VOCAB_TERMS {
        return Err("at most 512 custom vocabulary terms");
    }
    for item in items {
        let Some(term) = item.as_str() else {
            return Err("vocabulary entries must be strings");
        };
        let trimmed = term.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_TERM_BYTES
            || trimmed.chars().any(char::is_control)
        {
            return Err("vocabulary term is empty, too long, or contains a control character");
        }
    }
    Ok(())
}

fn check_app_styles(value: &Value) -> Result<(), &'static str> {
    let Value::Table(map) = value else {
        return Err("expected a table of app id to style");
    };
    if map.len() > MAX_APP_STYLE_RULES {
        return Err("at most 256 per-app style rules");
    }
    for (app, raw) in map {
        if app.is_empty() || app.len() > MAX_APP_ID_BYTES || app.chars().any(char::is_control) {
            return Err("an app id is empty, too long, or contains a control character");
        }
        let Some(style) = raw.as_str() else {
            return Err("style value must be a string");
        };
        if !ALLOWED_APP_STYLES.contains(&style) {
            return Err("style must be \"formal\", \"casual\", \"code\", or \"raw\"");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::parse;

    #[test]
    fn focus_and_dictation_schema_defaults_and_checks() {
        let (snap, warnings) = parse("", &[&FOCUS_SCHEMA, &DICTATION_SCHEMA]).unwrap();
        assert_eq!(warnings.len(), 0);
        assert_eq!(
            snap.get("focus.default_duration_min").as_deref(),
            Some("25")
        );
        assert_eq!(snap.get("focus.default_mode").as_deref(), Some("\"block\""));
        assert_eq!(snap.get("focus.snooze_policy").as_deref(), Some("\"5m\""));
        assert_eq!(
            snap.get("dictation.engine").as_deref(),
            Some("\"apple_speech\"")
        );
        assert_eq!(
            snap.get("dictation.duck_audio").as_deref(),
            Some("\"duck\"")
        );
        assert_eq!(snap.get("dictation.live_typing").as_deref(), Some("true"));
        assert!(check_duration_min(&Value::Integer(25)).is_ok());
        assert!(check_duration_min(&Value::Integer(0)).is_err());
        assert!(check_snooze_policy(&Value::String("none".into())).is_ok());
        assert!(check_snooze_policy(&Value::String("99m".into())).is_err());
        assert!(check_engine(&Value::String("whisper_local".into())).is_ok());
        assert!(check_engine(&Value::String("apple_on_device".into())).is_ok());
        assert!(check_engine(&Value::String("hybrid_whisper".into())).is_ok());
        assert!(check_engine(&Value::String("cloud".into())).is_err());
        assert!(check_whisper_model(&Value::String("base".into())).is_ok());
        assert!(
            check_whisper_model(&Value::String("turbo".into())).is_ok(),
            "legacy turbo stays accepted on load and normalizes to base"
        );
        assert!(check_whisper_model(&Value::String("huge".into())).is_err());
        assert!(check_ai_cleanup(&Value::String("auto".into())).is_ok());
        assert!(check_ai_cleanup(&Value::String("on_device".into())).is_ok());
        assert!(check_ai_cleanup(&Value::String("flash_ai".into())).is_ok());
        assert!(check_ai_cleanup(&Value::String("off".into())).is_ok());
        assert!(check_ai_cleanup(&Value::String("cloud".into())).is_err());
        assert!(check_dictation_language(&Value::String("auto".into())).is_ok());
        assert!(check_dictation_language(&Value::String("tr-TR".into())).is_ok());
        assert!(check_dictation_language(&Value::String("en_US".into())).is_ok());
        assert!(check_dictation_language(&Value::String(String::new())).is_err());
        assert!(check_dictation_language(&Value::String("en US!".into())).is_err());
    }
}
