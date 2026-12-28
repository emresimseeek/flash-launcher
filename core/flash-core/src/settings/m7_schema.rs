//! Core-owned Milestone M7 settings schemas: Theme Studio (`[theme_studio]`), Opt-In Root Search
//! Widgets (`[widgets]` and late-appended `[widgets_layout]`), Scheduled Encrypted Backups
//! (`[backup]`), BYO-Folder Sync (`[byo_sync]`), and Cloud Sync Client-Side E2EE (`[sync_e2ee]`).
//!
//! All sections append at the end of `LATE_SECTIONS` in merge order so no earlier setting
//! descriptor index shifts.

use std::collections::BTreeMap;

use crate::abi::SettingKind;

use super::parse::SettingsSnapshot;
use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

/// Allowed values for `[backup] schedule`.
pub const ALLOWED_BACKUP_SCHEDULES: &[&str] = &["off", "daily", "weekly", "monthly"];

/// Built-in widget ids supported in `[widgets] order`.
pub const ALLOWED_WIDGET_IDS: &[&str] = &[
    "now_playing",
    "next_event",
    "weather",
    "system_monitor",
    "focus_timer",
    "world_clock",
    "pinned_notes",
    "clipboard_quick",
    "ai_sessions",
];

/// Default built-in widget ids enabled when opting into Root Search Widgets.
pub const DEFAULT_WIDGET_ORDER: &[&str] =
    &["next_event", "now_playing", "pinned_notes", "ai_sessions"];

/// Allowed values for `[widgets_layout] layout`.
pub const ALLOWED_WIDGET_LAYOUTS: &[&str] = &["strip", "grid"];

/// Allowed values for `[widgets_layout] shortcut_display`.
pub const ALLOWED_SHORTCUT_DISPLAY_MODES: &[&str] = &["on_modifier", "always", "off"];

/// Allowed per-widget sizes in `[widgets_layout] sizes`.
pub const ALLOWED_WIDGET_SIZES: &[&str] = &["compact", "medium", "wide"];

const MAX_WIDGET_SLOTS: usize = 9;
const MAX_WIDGET_SIZES_JSON_BYTES: usize = 4096;
const MAX_WIDGET_CONFIG_JSON_BYTES: usize = 16_384;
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
            doc: "Ordered list of enabled root widget ids (now_playing, next_event, weather, system_monitor, focus_timer, world_clock, pinned_notes, clipboard_quick, ai_sessions, or plugin:<id>).",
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
            doc: if cfg!(target_os = "linux") {
                "Encrypt Flash Cloud Sync record payloads client-side before upload (master key stays in OS keyring)."
            } else {
                "Encrypt Flash Cloud Sync record payloads client-side before upload (master key stays in OS Keychain)."
            },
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

/// Late-appended `[widgets_layout]` section (appended after `[ai_routing]` so earlier descriptor
/// indices never shift). Holds responsive Bento layout mode, shortcut display mode, per-widget
/// size overrides, and per-widget configuration JSON.
pub const WIDGETS_LAYOUT_SCHEMA: Schema = Schema {
    section: "widgets_layout",
    settings: &[
        SettingDescriptor {
            key: "layout",
            kind: SettingKind::String,
            default: "\"strip\"",
            doc: "Root Search widget layout mode: \"strip\" (single row) or \"grid\" (up to 2 rows).",
            check: Some(check_widget_layout),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "shortcut_display",
            kind: SettingKind::String,
            default: "\"on_modifier\"",
            doc: "Shortcut badge display mode on widget cards: \"on_modifier\", \"always\", or \"off\".",
            check: Some(check_shortcut_display),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "sizes",
            kind: SettingKind::String,
            default: "\"{}\"",
            doc: "JSON object mapping widget ids to explicit card sizes (\"compact\", \"medium\", or \"wide\").",
            check: Some(check_widget_sizes_json),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "config",
            kind: SettingKind::String,
            default: "\"{}\"",
            doc: "JSON object mapping widget ids to per-widget configuration dictionaries.",
            check: Some(check_widget_config_json),
            sync: SyncRule::PLAIN,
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

/// Typed snapshot of `[widgets_layout]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsLayoutSettings {
    /// Layout mode: `"strip"` or `"grid"`.
    pub layout: String,
    /// Shortcut badge display mode: `"on_modifier"`, `"always"`, or `"off"`.
    pub shortcut_display: String,
    /// Per-widget size overrides (`widget_id -> "compact"|"medium"|"wide"`).
    pub sizes: BTreeMap<String, String>,
    /// Per-widget configuration JSON object.
    pub config: serde_json::Value,
}

impl Default for WidgetsLayoutSettings {
    fn default() -> Self {
        Self {
            layout: "strip".to_owned(),
            shortcut_display: "on_modifier".to_owned(),
            sizes: BTreeMap::new(),
            config: serde_json::Value::Object(serde_json::Map::new()),
        }
    }
}

impl WidgetsLayoutSettings {
    /// Reads `[widgets_layout]` from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let Some(table) = snap.section(WIDGETS_LAYOUT_SCHEMA.section) else {
            return Self::default();
        };
        let layout = table
            .get("layout")
            .and_then(Value::as_str)
            .filter(|s| ALLOWED_WIDGET_LAYOUTS.contains(s))
            .unwrap_or("strip")
            .to_owned();
        let shortcut_display = table
            .get("shortcut_display")
            .and_then(Value::as_str)
            .filter(|s| ALLOWED_SHORTCUT_DISPLAY_MODES.contains(s))
            .unwrap_or("on_modifier")
            .to_owned();
        let sizes = table
            .get("sizes")
            .and_then(Value::as_str)
            .map_or_default(parse_widget_sizes_map);
        let config = table.get("config").and_then(Value::as_str).map_or_else(
            || serde_json::Value::Object(serde_json::Map::new()),
            parse_widget_config_object,
        );
        Self {
            layout,
            shortcut_display,
            sizes,
            config,
        }
    }
}

/// Typed snapshot of `[widgets]` merged with `[widgets_layout]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsSettings {
    /// Master opt-in switch (false by default).
    pub enabled: bool,
    /// Ordered enabled built-in widget ids.
    pub order: Vec<String>,
    /// Compact single-row layout flag (kept in sync with `layout == "strip"`).
    pub compact: bool,
    /// Show shortcut badges (`1..=9`; kept in sync with `shortcut_display != "off"`).
    pub show_shortcuts: bool,
    /// Optional plugin widget ids.
    pub plugin_slots: Vec<String>,
    /// Layout mode: `"strip"` or `"grid"`.
    pub layout: String,
    /// Shortcut display mode: `"on_modifier"`, `"always"`, or `"off"`.
    pub shortcut_display: String,
    /// Per-widget size overrides (`widget_id -> "compact"|"medium"|"wide"`).
    pub sizes: BTreeMap<String, String>,
    /// Per-widget JSON configuration object.
    pub config: serde_json::Value,
}

impl Default for WidgetsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            order: DEFAULT_WIDGET_ORDER
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            compact: true,
            show_shortcuts: true,
            plugin_slots: Vec::new(),
            layout: "strip".to_owned(),
            shortcut_display: "on_modifier".to_owned(),
            sizes: BTreeMap::new(),
            config: serde_json::Value::Object(serde_json::Map::new()),
        }
    }
}

impl WidgetsSettings {
    /// Reads `[widgets]` and `[widgets_layout]` from a settings snapshot, keeping legacy
    /// `[widgets].compact` and `[widgets].show_shortcuts` cleanly synchronized.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let layout_cfg = WidgetsLayoutSettings::from_snapshot(snap);
        let Some(table) = snap.section(WIDGETS_SCHEMA.section) else {
            return Self {
                compact: layout_cfg.layout == "strip",
                show_shortcuts: layout_cfg.shortcut_display != "off",
                layout: layout_cfg.layout,
                shortcut_display: layout_cfg.shortcut_display,
                sizes: layout_cfg.sizes,
                config: layout_cfg.config,
                ..Self::default()
            };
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
        let raw_compact = table
            .get("compact")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let raw_show_shortcuts = table
            .get("show_shortcuts")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        // Sync [widgets_layout].layout with legacy [widgets].compact.
        let (layout, compact) = if layout_cfg.layout == "grid" || !raw_compact {
            ("grid".to_owned(), false)
        } else {
            ("strip".to_owned(), true)
        };

        // Sync [widgets_layout].shortcut_display with legacy [widgets].show_shortcuts.
        let (shortcut_display, show_shortcuts) = match layout_cfg.shortcut_display.as_str() {
            "off" => ("off".to_owned(), false),
            "always" => ("always".to_owned(), true),
            _ if !raw_show_shortcuts => ("off".to_owned(), false),
            _ => ("on_modifier".to_owned(), true),
        };

        Self {
            enabled: table
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            order,
            compact,
            show_shortcuts,
            plugin_slots,
            layout,
            shortcut_display,
            sizes: layout_cfg.sizes,
            config: layout_cfg.config,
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

/// Returns `true` when `id` is a valid built-in widget id or `plugin:<slug>` widget slot id.
#[must_use]
pub(crate) fn is_valid_widget_id(id: &str) -> bool {
    ALLOWED_WIDGET_IDS.contains(&id)
        || id
            .strip_prefix("plugin:")
            .is_some_and(is_valid_plugin_slot_id)
}

fn is_valid_plugin_slot_id(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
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
        let valid = is_valid_widget_id(id) || id == "focus";
        if !valid || !seen.insert(id) {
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
        if !is_valid_plugin_slot_id(id) {
            return Err("each plugin slot must be a valid plugin id");
        }
    }
    Ok(())
}

fn check_widget_layout(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_WIDGET_LAYOUTS.contains(&s) => Ok(()),
        _ => Err("widgets_layout.layout must be \"strip\" or \"grid\""),
    }
}

fn check_shortcut_display(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_SHORTCUT_DISPLAY_MODES.contains(&s) => Ok(()),
        _ => Err("widgets_layout.shortcut_display must be \"on_modifier\", \"always\", or \"off\""),
    }
}

fn check_widget_sizes_json(val: &Value) -> Result<(), &'static str> {
    let Some(raw) = val.as_str() else {
        return Err("widgets_layout.sizes must be a JSON object string");
    };
    if raw.len() > MAX_WIDGET_SIZES_JSON_BYTES {
        return Err("widgets_layout.sizes exceeds 4096 bytes");
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Err("widgets_layout.sizes must be a valid JSON object");
    };
    for (k, v) in &map {
        if !is_valid_widget_id(k) {
            return Err("widgets_layout.sizes keys must be valid widget ids");
        }
        let Some(sz) = v.as_str() else {
            return Err("widgets_layout.sizes values must be \"compact\", \"medium\", or \"wide\"");
        };
        if !ALLOWED_WIDGET_SIZES.contains(&sz) {
            return Err("widgets_layout.sizes values must be \"compact\", \"medium\", or \"wide\"");
        }
    }
    Ok(())
}

fn check_widget_config_json(val: &Value) -> Result<(), &'static str> {
    let Some(raw) = val.as_str() else {
        return Err("widgets_layout.config must be a JSON object string");
    };
    if raw.len() > MAX_WIDGET_CONFIG_JSON_BYTES {
        return Err("widgets_layout.config exceeds 16384 bytes");
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Err("widgets_layout.config must be a valid JSON object");
    };
    for (k, v) in &map {
        if !is_valid_widget_id(k) || !v.is_object() {
            return Err("widgets_layout.config must map valid widget ids to JSON objects");
        }
    }
    Ok(())
}

fn parse_widget_sizes_map(raw: &str) -> BTreeMap<String, String> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if is_valid_widget_id(&k)
            && let Some(sz) = v.as_str()
            && ALLOWED_WIDGET_SIZES.contains(&sz)
        {
            out.insert(k, sz.to_owned());
        }
    }
    out
}

fn parse_widget_config_object(raw: &str) -> serde_json::Value {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(serde_json::Value::Object(map)) => {
            let clean = map
                .into_iter()
                .filter(|(k, v)| is_valid_widget_id(k) && v.is_object())
                .collect();
            serde_json::Value::Object(clean)
        }
        _ => serde_json::Value::Object(serde_json::Map::new()),
    }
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
