//! Settings in `config.toml`.
//!
//! Each plugin (and the core itself, `[core]`) declares a [`Schema`]: its section and a static
//! descriptor per key. The core validates kinds and checks, so a plugin only ever sees values of
//! the declared kinds, and each section is then read into its plugin's serde struct with
//! `#[serde(default)]`. The API speaks `section.key` and TOML value fragments (`true`, `500`,
//! `["a", "b"]`), the same grammar as the file.
//!
//! TOML is read and written with `toml_edit` alone, one TOML crate instead of two: its spans give
//! the line and column of every value, and effective values live in the own [`Value`] type, which
//! compares and clones where `toml_edit::Value` carries formatting.

mod agents_schema;
mod edit;
mod ergonomics_schema;
mod late;
mod m2_schema;
mod m3_schema;
mod m4_schema;
mod m5_schema;
mod m6_schema;
mod m7_schema;
mod parse;
mod schema;
mod service;
mod value;

pub use crate::abi::SettingKind;

pub use self::agents_schema::{
    AGENTS_SCHEMA, ALLOWED_AGENT_APPROVAL_POLICIES, ALLOWED_AGENT_DRIVERS,
    ALLOWED_AGENT_WORKTREE_MODES, AgentsSettings,
};
pub use self::ergonomics_schema::{
    AUTO_QUIT_SCHEMA, HYPERKEY_SCHEMA, NOTES_SCHEMA, PASTE_SCHEMA, QUICKLINKS_SCHEMA,
};
pub use self::m2_schema::{
    ALLOWED_RETENTION_DAYS, CLIPBOARD_HISTORY_SCHEMA, DEFAULT_RETENTION_DAYS,
};
pub use self::m3_schema::{
    ALLOWED_AI_CLEANUP_MODES, ALLOWED_APP_STYLES, ALLOWED_DICTATION_ENGINES, ALLOWED_DUCK_MODES,
    ALLOWED_HOTKEY_MODES, ALLOWED_SNOOZE_POLICIES, ALLOWED_WHISPER_MODELS, DICTATION_LOCALE_SCHEMA,
    DICTATION_SCHEMA, DICTATION_SMART_SCHEMA, FOCUS_SCHEMA,
};
pub use self::m4_schema::{
    AI_ROUTING_SCHEMA, AI_SCHEMA, ALLOWED_AI_PROVIDERS, ALLOWED_REASONING_EFFORTS,
};
pub use self::m5_schema::{ALLOWED_MCP_CAPTURE_MODES, MCP_SCHEMA};
pub use self::m6_schema::BROWSER_EXTENSION_SCHEMA;
pub(crate) use self::m7_schema::is_valid_widget_id;
pub use self::m7_schema::{
    ALLOWED_BACKUP_SCHEDULES, ALLOWED_SHORTCUT_DISPLAY_MODES, ALLOWED_WIDGET_IDS,
    ALLOWED_WIDGET_LAYOUTS, ALLOWED_WIDGET_SIZES, BACKUP_SCHEMA, BYO_SYNC_SCHEMA, BackupSettings,
    ByoSyncSettings, DEFAULT_WIDGET_ORDER, SYNC_E2EE_SCHEMA, SyncE2eeSettings, THEME_STUDIO_SCHEMA,
    ThemeStudioSettings, WIDGETS_LAYOUT_SCHEMA, WIDGETS_SCHEMA, WidgetsLayoutSettings,
    WidgetsSettings,
};
pub use self::parse::{
    CoreSettings, SettingsSnapshot, UiSettings, Warning, default_file, is_default_value, parse,
};
pub use self::schema::{
    CLOUD_SCHEMA, COMMANDS_SCHEMA, CORE_SCHEMA, HOME_SCHEMA, ItemRefs, LAUNCHER_SCHEMA,
    MAX_DISABLED, MAX_HIDDEN, MAX_INPUT_SOURCE_ID_BYTES, MAX_PINS, MAX_POP_TO_ROOT_SECONDS,
    MAX_SOURCES_OFF, MAX_SUGGESTIONS, NETWORK_SCHEMA, ROOT_SCHEMA, SYNC_SCHEMA, Schema,
    SectionCheck, SettingCheck, SettingDescriptor, SyncRule, UI_SCHEMA,
};
pub use self::value::{Table, Value, fragment, read_document, typed};

#[cfg(test)]
pub(crate) use self::late::LATE_SECTIONS;
pub(crate) use self::schema::{
    check_key_list, fallback_lists, home_lists, root_lists, string_list,
};
pub(crate) use self::service::{SettingsOrigin, SettingsService, SettingsStart, SyncSettings};

/// The settings file in the data folder.
pub const CONFIG_FILE: &str = "config.toml";
pub(crate) const CONFIG_TMP: &str = "config.toml.tmp";
