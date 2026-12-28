//! Core-owned clipboard history settings schema (`[clipboard_history]`).
//!
//! Kept as its own late section so adding retention, at-rest encryption, and per-app
//! auto-tagging keys never shifts earlier descriptor indices in `[clipboard]`.

use crate::abi::SettingKind;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_APP_TAG_RULES: usize = 256;
const MAX_APP_ID_BYTES: usize = 256;
const MAX_TAGS_VALUE_BYTES: usize = 128;

/// Allowed retention day counts (`0` = unlimited).
pub const ALLOWED_RETENTION_DAYS: &[i64] = &[0, 1, 7, 30, 90, 180, 365];
/// Default retention window in days (`90` days).
pub const DEFAULT_RETENTION_DAYS: i64 = 90;

/// The `[clipboard_history]` section for retention, at-rest encryption, and per-app auto-tags.
pub const CLIPBOARD_HISTORY_SCHEMA: Schema = Schema {
    section: "clipboard_history",
    settings: &[
        SettingDescriptor {
            key: "retention_days",
            kind: SettingKind::Integer,
            default: "90",
            doc: "Auto-delete unpinned clipboard entries older than this many days (1, 7, 30, 90, 180, 365, or 0 for unlimited).",
            check: Some(check_retention_days),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "encrypt_at_rest",
            kind: SettingKind::Bool,
            default: "false",
            doc: if cfg!(target_os = "linux") {
                "Encrypt stored clipboard history text, metadata, and side files on disk using an OS keyring key."
            } else {
                "Encrypt stored clipboard history text, metadata, and side files on disk using an OS keychain key."
            },
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "app_tags",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Automatic clipboard tags by source app id (app id = \"tag\" or comma-separated tags).",
            check: Some(check_app_tags),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_retention_days(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(n) if ALLOWED_RETENTION_DAYS.contains(&n) => Ok(()),
        _ => Err("must be 0, 1, 7, 30, 90, 180, or 365"),
    }
}

fn check_app_tags(value: &Value) -> Result<(), &'static str> {
    let Value::Table(map) = value else {
        return Err("expected a table of app id to tag");
    };
    if map.len() > MAX_APP_TAG_RULES {
        return Err("at most 256 per-app tag rules");
    }
    for (app, raw) in map {
        if app.is_empty() || app.len() > MAX_APP_ID_BYTES || app.chars().any(char::is_control) {
            return Err("an app id is empty, too long, or contains a control character");
        }
        let Some(tags) = raw.as_str() else {
            return Err("tag value must be a non-empty string");
        };
        let trimmed = tags.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_TAGS_VALUE_BYTES
            || trimmed.chars().any(char::is_control)
        {
            return Err("tag value is empty, too long, or contains a control character");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::parse;

    #[test]
    fn clipboard_history_schema_defaults_and_checks() {
        let (snap, warnings) = parse("", &[&CLIPBOARD_HISTORY_SCHEMA]).unwrap();
        assert_eq!(warnings.len(), 0);
        assert_eq!(
            snap.get("clipboard_history.retention_days").as_deref(),
            Some("90")
        );
        assert_eq!(
            snap.get("clipboard_history.encrypt_at_rest").as_deref(),
            Some("false")
        );
        assert_eq!(
            snap.get("clipboard_history.app_tags").as_deref(),
            Some("{}")
        );
        assert!(check_retention_days(&Value::Integer(0)).is_ok());
        assert!(check_retention_days(&Value::Integer(7)).is_ok());
        assert!(check_retention_days(&Value::Integer(14)).is_err());
        assert!(check_retention_days(&Value::Integer(-1)).is_err());
    }
}
