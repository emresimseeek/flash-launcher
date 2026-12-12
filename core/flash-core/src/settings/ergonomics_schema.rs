//! Core-owned ergonomic settings schemas (`[hyperkey]`, `[auto_quit]`, `[notes]`,
//! `[quicklinks]`, and `[paste]`).

use crate::abi::SettingKind;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_APP_RULES: usize = 256;
const MAX_APP_ID_BYTES: usize = 256;
const MIN_IDLE_MINUTES: i64 = 1;
const MAX_IDLE_MINUTES: i64 = 1_440;

/// The core-owned `[hyperkey]` section for native modifier remapping.
pub const HYPERKEY_SCHEMA: Schema = Schema {
    section: "hyperkey",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Remap Caps Lock into a Hyper modifier while held.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "tap_action",
            kind: SettingKind::String,
            default: "\"escape\"",
            doc: "What a quick tap of Caps Lock sends when Hyper Key is enabled: \"escape\", \"caps_lock\" or \"none\".",
            check: Some(check_tap_action),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "include_shift",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include Shift in Hyper (Control+Option+Shift+Command); turn off for Control+Option+Command.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The core-owned `[auto_quit]` section for quitting idle background apps.
pub const AUTO_QUIT_SCHEMA: Schema = Schema {
    section: "auto_quit",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Quit inactive regular applications after their idle timeout.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "idle_minutes",
            kind: SettingKind::Integer,
            default: "30",
            doc: "Default minutes an inactive app stays open before Auto-Quit closes it (1 to 1440).",
            check: Some(check_idle_minutes),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "excluded_apps",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Bundle ids or app ids that Auto-Quit never closes.",
            check: Some(check_app_id_list),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "app_timeouts",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Per-app idle timeout in minutes (bundle id = \"15\"); overrides the default.",
            check: Some(check_app_timeouts),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The core-owned `[notes]` section for Flash Notes and Tasks preferences.
pub const NOTES_SCHEMA: Schema = Schema {
    section: "notes",
    settings: &[
        SettingDescriptor {
            key: "hide_when_sharing",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Hide the floating Flash Notes window during screen sharing and screen recording.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "move_checked_tasks_down",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Move completed tasks below open tasks automatically.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "show_pinned_in_root",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Surface pinned Flash Notes when searching from Root Search.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The core-owned `[quicklinks]` section for Quicklink icons and argument prefill.
pub const QUICKLINKS_SCHEMA: Schema = Schema {
    section: "quicklinks",
    settings: &[
        SettingDescriptor {
            key: "favicon_provider",
            kind: SettingKind::String,
            default: "\"off\"",
            doc: "Where Quicklinks fetch website favicons: \"off\", \"duckduckgo\" or \"google\".",
            check: Some(check_favicon_provider),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "pass_selected_text",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Pre-fill an empty Quicklink argument with the frontmost app's selected text.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The core-owned `[paste]` section for per-application paste shortcut overrides.
pub const PASTE_SCHEMA: Schema = Schema {
    section: "paste",
    settings: &[SettingDescriptor {
        key: "app_shortcuts",
        kind: SettingKind::StringMap,
        default: "{}",
        doc: "Per-app paste shortcut override (bundle id = \"cmd_v\", \"cmd_shift_v\", \"ctrl_shift_v\" or \"type\").",
        check: Some(check_app_paste_shortcuts),
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

fn check_tap_action(value: &Value) -> Result<(), &'static str> {
    match value.as_str().unwrap_or_default() {
        "escape" | "caps_lock" | "none" => Ok(()),
        _ => Err("must be \"escape\", \"caps_lock\" or \"none\""),
    }
}

fn check_idle_minutes(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(n) if (MIN_IDLE_MINUTES..=MAX_IDLE_MINUTES).contains(&n) => Ok(()),
        _ => Err("must be 1 to 1440"),
    }
}

fn check_favicon_provider(value: &Value) -> Result<(), &'static str> {
    match value.as_str().unwrap_or_default() {
        "off" | "duckduckgo" | "google" => Ok(()),
        _ => Err("must be \"off\", \"duckduckgo\" or \"google\""),
    }
}

fn valid_app_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_APP_ID_BYTES && !id.chars().any(char::is_control)
}

fn check_app_id_list(value: &Value) -> Result<(), &'static str> {
    let Value::Array(items) = value else {
        return Err("expected a list of app ids");
    };
    if items.len() > MAX_APP_RULES {
        return Err("at most 256 apps");
    }
    for item in items {
        let Some(s) = item.as_str() else {
            return Err("expected a list of app ids");
        };
        if !valid_app_id(s) {
            return Err("an app id is empty, too long, or contains a control character");
        }
    }
    Ok(())
}

fn check_app_timeouts(value: &Value) -> Result<(), &'static str> {
    let Value::Table(map) = value else {
        return Err("expected a table of app id to minutes");
    };
    if map.len() > MAX_APP_RULES {
        return Err("at most 256 per-app rules");
    }
    for (app, raw) in map {
        if !valid_app_id(app) {
            return Err("an app id is empty, too long, or contains a control character");
        }
        let Some(s) = raw.as_str() else {
            return Err("timeout must be a string integer from 1 to 1440");
        };
        let Ok(mins) = s.parse::<i64>() else {
            return Err("timeout must be a string integer from 1 to 1440");
        };
        if !(MIN_IDLE_MINUTES..=MAX_IDLE_MINUTES).contains(&mins) {
            return Err("timeout must be a string integer from 1 to 1440");
        }
    }
    Ok(())
}

fn check_app_paste_shortcuts(value: &Value) -> Result<(), &'static str> {
    let Value::Table(map) = value else {
        return Err("expected a table of app id to paste mode");
    };
    if map.len() > MAX_APP_RULES {
        return Err("at most 256 per-app rules");
    }
    for (app, raw) in map {
        if !valid_app_id(app) {
            return Err("an app id is empty, too long, or contains a control character");
        }
        match raw.as_str().unwrap_or_default() {
            "cmd_v" | "ctrl_v" | "cmd_shift_v" | "ctrl_shift_v" | "shift_insert" | "type" => {}
            _ => {
                return Err(
                    "must be \"cmd_v\", \"ctrl_v\", \"cmd_shift_v\", \"ctrl_shift_v\", \"shift_insert\" or \"type\"",
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::parse;

    #[test]
    fn ergonomic_schemas_parse_defaults_and_validate() {
        let schemas = [
            &HYPERKEY_SCHEMA,
            &AUTO_QUIT_SCHEMA,
            &NOTES_SCHEMA,
            &QUICKLINKS_SCHEMA,
            &PASTE_SCHEMA,
        ];
        let (snap, warnings) = parse("", &schemas).unwrap();
        assert_eq!(warnings.len(), 0);
        assert_eq!(snap.get("hyperkey.enabled").as_deref(), Some("false"));
        assert_eq!(
            snap.get("hyperkey.tap_action").as_deref(),
            Some("\"escape\"")
        );
        assert_eq!(snap.get("auto_quit.idle_minutes").as_deref(), Some("30"));
        assert_eq!(
            snap.get("notes.hide_when_sharing").as_deref(),
            Some("false")
        );
        assert_eq!(
            snap.get("quicklinks.favicon_provider").as_deref(),
            Some("\"off\"")
        );
        assert!(check_tap_action(&Value::String("bad".into())).is_err());
        assert!(check_idle_minutes(&Value::Integer(0)).is_err());
        assert!(check_favicon_provider(&Value::String("bing".into())).is_err());
    }
}
