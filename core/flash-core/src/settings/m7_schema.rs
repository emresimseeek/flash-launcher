//! Core-owned Milestone M7 settings schemas: Theme Studio (`[theme_studio]`), Opt-In Root Search
//! Widgets (`[widgets]`), Scheduled Encrypted Backups (`[backup]`), BYO-Folder Sync (`[byo_sync]`),
//! and Cloud Sync Client-Side E2EE (`[sync_e2ee]`).
//!
//! All five sections append at the end of `LATE_SECTIONS` after `[browser]` so no earlier setting
//! descriptor index shifts.

use crate::abi::SettingKind;

use super::parse::SettingsSnapshot;
use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

/// Allowed values for `[backup] schedule`.
pub const ALLOWED_BACKUP_SCHEDULES: &[&str] = &["off", "daily", "weekly", "monthly"];

/// Built-in widget ids supported in `[widgets] order`.
pub const ALLOWED_WIDGET_IDS: &[&str] =
    &["next_event", "now_playing", "pinned_notes", "ai_sessions"];

const MAX_WIDGET_SLOTS: usize = 9;
const MAX_THEME_ID_BYTES: usize = 48;
const MAX_PATH_BYTES: usize = 1024;
const MAX_FINGERPRINT_BYTES: usize = 64;
const MIN_BACKUP_KEEP: i64 = 1;
const MAX_BACKUP_KEEP: i64 = 50;

/// The `[theme_studio]` section for custom `.flashtheme` activation and live preview.
pub const THEME_STUDIO_SCHEMA: Schema = Schema {
    section: "theme_studio",
    settings: &[
        SettingDescriptor {
            key: "active_theme_id",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Active custom .flashtheme id; empty uses the curated [ui] theme.",
            check: Some(check_theme_id),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "live_preview",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Live-preview edits across open Flash windows while editing in Theme Studio.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The `[widgets]` section for opt-in Root Search live widgets (off by default).
pub const WIDGETS_SCHEMA: Schema = Schema {
    section: "widgets",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Show the opt-in compact widget strip above empty Root Search (off by default).",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "order",
            kind: SettingKind::StringList,
            default: "[\"next_event\", \"now_playing\", \"pinned_notes\", \"ai_sessions\"]",
            doc: "Ordered list of enabled root widget ids (next_event, now_playing, pinned_notes, ai_sessions).",
            check: Some(check_widget_order),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "compact",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Render widgets as a compact single-row strip.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "show_shortcuts",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Display quick-access shortcut badges (Option+Cmd+1..9 / Ctrl+Alt+1..9) on widget cards.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "plugin_slots",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Optional plugin ids pinned into widget slots.",
            check: Some(check_plugin_slots),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The `[backup]` section for scheduled encrypted local `.flashbackup` archives.
pub const BACKUP_SCHEMA: Schema = Schema {
    section: "backup",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Enable scheduled encrypted local .flashbackup snapshots.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "schedule",
            kind: SettingKind::String,
            default: "\"weekly\"",
            doc: "Backup schedule cadence: \"off\", \"daily\", \"weekly\", or \"monthly\".",
            check: Some(check_backup_schedule),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "directory",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Destination directory for encrypted backups; empty uses <data_dir>/backups/scheduled.",
            check: Some(check_optional_path),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "keep_last_n",
            kind: SettingKind::Integer,
            default: "7",
            doc: "Number of scheduled encrypted backup files to retain (1 to 50).",
            check: Some(check_keep_last_n),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "skip_on_battery",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Defer automatic scheduled backups while running on battery power.",
            check: None,
            sync: SyncRule::Never,
        },
    ],
    check: None,
};

/// The `[byo_sync]` section for zero-cloud Bring-Your-Own-Folder sync (iCloud Drive, Dropbox, Syncthing, Git).
pub const BYO_SYNC_SCHEMA: Schema = Schema {
    section: "byo_sync",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Sync Flash data through a local user-selected folder with no cloud account.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "folder",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Absolute path to the user-selected sync folder.",
            check: Some(check_optional_path),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "auto_watch",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Watch the sync folder for remote changes and merge automatically.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "settings",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include syncable config.toml settings in BYO-Folder sync.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "snippets",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include snippets in BYO-Folder sync.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "quicklinks",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include quicklinks in BYO-Folder sync.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "notes",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include local Markdown notes and tasks in BYO-Folder sync.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "themes",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include custom .flashtheme files in BYO-Folder sync.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "ai_commands",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Include custom AI commands in BYO-Folder sync.",
            check: None,
            sync: SyncRule::Never,
        },
    ],
    check: None,
};

/// The `[sync_e2ee]` section for opt-in client-side end-to-end encryption of Flash Cloud Sync.
pub const SYNC_E2EE_SCHEMA: Schema = Schema {
    section: "sync_e2ee",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Encrypt Flash Cloud Sync record payloads client-side before upload (master key stays in OS Keychain).",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "key_fingerprint",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Non-secret 8-hex fingerprint of the active client-side sync encryption master key.",
            check: Some(check_fingerprint),
            sync: SyncRule::Never,
        },
    ],
    check: None,
};

/// Typed snapshot of `[theme_studio]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeStudioSettings {
    /// Active custom theme slug, or empty string for built-in `[ui] theme`.
    pub active_theme_id: String,
    /// Live-preview edits across windows.
    pub live_preview: bool,
}

impl Default for ThemeStudioSettings {
    fn default() -> Self {
        Self {
            active_theme_id: String::new(),
            live_preview: true,
        }
    }
}

impl ThemeStudioSettings {
    /// Reads `[theme_studio]` from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let Some(table) = snap.section(THEME_STUDIO_SCHEMA.section) else {
            return Self::default();
        };
        Self {
            active_theme_id: table
                .get("active_theme_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            live_preview: table
                .get("live_preview")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        }
    }
}

/// Typed snapshot of `[widgets]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsSettings {
    /// Master opt-in switch (false by default).
    pub enabled: bool,
    /// Ordered enabled built-in widget ids.
    pub order: Vec<String>,
    /// Compact single-row layout flag.
    pub compact: bool,
    /// Show shortcut badges (`1..=9`).
    pub show_shortcuts: bool,
    /// Optional plugin widget ids.
    pub plugin_slots: Vec<String>,
}

impl Default for WidgetsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            order: ALLOWED_WIDGET_IDS.iter().map(|s| (*s).to_owned()).collect(),
            compact: true,
            show_shortcuts: true,
            plugin_slots: Vec::new(),
        }
    }
}

impl WidgetsSettings {
    /// Reads `[widgets]` from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let Some(table) = snap.section(WIDGETS_SCHEMA.section) else {
            return Self::default();
        };
        let order = table.get("order").and_then(Value::as_array).map_or_else(
            || Self::default().order,
            |arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| *s != "focus")
                    .map(str::to_owned)
                    .collect()
            },
        );
        let plugin_slots = table
            .get("plugin_slots")
            .and_then(Value::as_array)
            .map_or_default(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            });
        Self {
            enabled: table
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            order,
            compact: table
                .get("compact")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            show_shortcuts: table
                .get("show_shortcuts")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            plugin_slots,
        }
    }
}

/// Typed snapshot of `[backup]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSettings {
    /// Automatic scheduled backup switch.
    pub enabled: bool,
    /// `"off"`, `"daily"`, `"weekly"`, or `"monthly"`.
    pub schedule: String,
    /// Custom destination folder; empty means `<data_dir>/backups/scheduled`.
    pub directory: String,
    /// Number of scheduled backups to keep (`1..=50`).
    pub keep_last_n: usize,
    /// Defer scheduled backups while on battery.
    pub skip_on_battery: bool,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            schedule: "weekly".to_owned(),
            directory: String::new(),
            keep_last_n: 7,
            skip_on_battery: true,
        }
    }
}

impl BackupSettings {
    /// Reads `[backup]` from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let Some(table) = snap.section(BACKUP_SCHEMA.section) else {
            return Self::default();
        };
        let keep = table
            .get("keep_last_n")
            .and_then(Value::as_integer)
            .unwrap_or(7)
            .clamp(MIN_BACKUP_KEEP, MAX_BACKUP_KEEP);
        Self {
            enabled: table
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            schedule: table
                .get("schedule")
                .and_then(Value::as_str)
                .unwrap_or("weekly")
                .to_owned(),
            directory: table
                .get("directory")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            keep_last_n: usize::try_from(keep).unwrap_or(7),
            skip_on_battery: table
                .get("skip_on_battery")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        }
    }
}

/// Typed snapshot of `[byo_sync]`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent BYO-Folder sync category switches"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByoSyncSettings {
    /// Master switch for BYO-Folder sync.
    pub enabled: bool,
    /// User-selected sync folder path.
    pub folder: String,
    /// Watch folder for remote edits.
    pub auto_watch: bool,
    /// Sync settings.
    pub settings: bool,
    /// Sync snippets.
    pub snippets: bool,
    /// Sync quicklinks.
    pub quicklinks: bool,
    /// Sync notes and tasks.
    pub notes: bool,
    /// Sync custom `.flashtheme` files.
    pub themes: bool,
    /// Sync custom AI commands.
    pub ai_commands: bool,
}

impl Default for ByoSyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            folder: String::new(),
            auto_watch: true,
            settings: true,
            snippets: true,
            quicklinks: true,
            notes: true,
            themes: true,
            ai_commands: true,
        }
    }
}

impl ByoSyncSettings {
    /// Reads `[byo_sync]` from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let Some(table) = snap.section(BYO_SYNC_SCHEMA.section) else {
            return Self::default();
        };
        let b = |k: &str, d: bool| table.get(k).and_then(Value::as_bool).unwrap_or(d);
        Self {
            enabled: b("enabled", false),
            folder: table
                .get("folder")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            auto_watch: b("auto_watch", true),
            settings: b("settings", true),
            snippets: b("snippets", true),
            quicklinks: b("quicklinks", true),
            notes: b("notes", true),
            themes: b("themes", true),
            ai_commands: b("ai_commands", true),
        }
    }
}

/// Typed snapshot of `[sync_e2ee]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncE2eeSettings {
    /// Opt-in client-side E2EE enabled flag.
    pub enabled: bool,
    /// Non-secret 8-hex key fingerprint.
    pub key_fingerprint: String,
}

impl SyncE2eeSettings {
    /// Reads `[sync_e2ee]` from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let Some(table) = snap.section(SYNC_E2EE_SCHEMA.section) else {
            return Self::default();
        };
        Self {
            enabled: table
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            key_fingerprint: table
                .get("key_fingerprint")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }
}

fn check_theme_id(val: &Value) -> Result<(), &'static str> {
    let Some(s) = val.as_str() else {
        return Err("active_theme_id must be a string");
    };
    if s.is_empty() {
        return Ok(());
    }
    if s.len() > MAX_THEME_ID_BYTES
        || !s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        || !s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err("active_theme_id must be empty or a lowercase slug [a-z0-9][a-z0-9_-]{0,47}");
    }
    Ok(())
}

fn check_widget_order(val: &Value) -> Result<(), &'static str> {
    let Some(list) = val.as_array() else {
        return Err("widgets.order must be a list of widget ids");
    };
    if list.len() > MAX_WIDGET_SLOTS {
        return Err("widgets.order allows at most 9 items");
    }
    let mut seen = std::collections::HashSet::with_capacity(list.len());
    for item in list {
        let Some(id) = item.as_str() else {
            return Err("each widget id must be a string");
        };
        // Silently accept legacy "focus" entries so existing config.toml files still validate.
        let valid_builtin = ALLOWED_WIDGET_IDS.contains(&id) || id == "focus";
        let valid_plugin = id.strip_prefix("plugin:").is_some_and(|slug| {
            !slug.is_empty()
                && slug.len() <= 64
                && slug
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        });
        if (!valid_builtin && !valid_plugin) || !seen.insert(id) {
            return Err("widgets.order entries must be unique valid widget ids");
        }
    }
    Ok(())
}

fn check_plugin_slots(val: &Value) -> Result<(), &'static str> {
    let Some(list) = val.as_array() else {
        return Err("widgets.plugin_slots must be a list of plugin ids");
    };
    if list.len() > MAX_WIDGET_SLOTS {
        return Err("widgets.plugin_slots allows at most 9 entries");
    }
    for item in list {
        let Some(id) = item.as_str() else {
            return Err("each plugin slot must be a plugin id string");
        };
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        {
            return Err("each plugin slot must be a valid plugin id");
        }
    }
    Ok(())
}

fn check_backup_schedule(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_BACKUP_SCHEDULES.contains(&s) => Ok(()),
        _ => Err("backup.schedule must be \"off\", \"daily\", \"weekly\", or \"monthly\""),
    }
}

fn check_keep_last_n(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (MIN_BACKUP_KEEP..=MAX_BACKUP_KEEP).contains(&n) => Ok(()),
        _ => Err("backup.keep_last_n must be between 1 and 50"),
    }
}

fn check_optional_path(val: &Value) -> Result<(), &'static str> {
    let Some(s) = val.as_str() else {
        return Err("path must be a string");
    };
    if s.len() > MAX_PATH_BYTES || s.chars().any(char::is_control) {
        return Err("path must be a single-line string under 1024 bytes");
    }
    Ok(())
}

fn check_fingerprint(val: &Value) -> Result<(), &'static str> {
    let Some(s) = val.as_str() else {
        return Err("key_fingerprint must be a string");
    };
    if s.len() > MAX_FINGERPRINT_BYTES || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("key_fingerprint must be empty or hexadecimal");
    }
    Ok(())
}
