//! The flash core: the handle the apps own, the plugin contract with its first plugins, the
//! search thread, ranking, storage and settings services, the error kinds and the result block
//! format.
//!
//! This crate holds the logic; `flash-ffi` only translates it to the C ABI.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

// The block reader in the test support is shared with the integration tests, which name the crate
// `flash_core`; this lets the same paths compile inside it.
#[cfg(test)]
extern crate self as flash_core;

pub mod abi;
pub mod abi_browsers;
pub mod abi_capture;
pub mod abi_input;
mod abi_limits;
mod abi_lookups;
pub mod abi_monitor;
pub mod abi_pages;
pub mod abi_plugin;
mod abi_scope;
#[cfg(test)]
mod abi_tests;
pub mod abi_web;
mod action;
pub mod agents;
pub mod ai;
pub mod backup;
pub mod browser_bridge;
pub mod byo_sync;
pub mod calendar;
#[cfg(test)]
mod catalog_tests;
pub mod clock;
pub mod cloud;
#[cfg(test)]
mod commands_tests;
mod core;
mod dangling;
#[cfg(test)]
pub(crate) mod dangling_tests;
pub mod devtools;
#[cfg(test)]
mod devtools_tests;
pub mod dictation;
#[cfg(test)]
mod e2e_tests;
pub mod encrypted_backup;
mod error;
pub mod export;
#[cfg(test)]
mod fallbacks_tests;
pub mod focus;
pub mod front_app;
#[cfg(test)]
mod front_app_tests;
pub(crate) mod fts;
pub mod history;
pub mod home;
#[cfg(test)]
mod home_tests;
pub mod hotkey;
pub mod image_text;
#[cfg(test)]
mod image_text_tests;
pub mod import;
#[cfg(test)]
mod integrations_tests;
#[cfg(test)]
mod keys_tests;
pub mod links;
#[cfg(test)]
mod links_tests;
pub mod lists;
pub mod lists_calendar;
pub mod lists_pages;
pub mod lists_plugin;
#[cfg(test)]
mod lists_tests;
mod loader;
pub mod migrator;
pub mod net;
pub mod notes;
mod notice;
pub mod oauth;
pub mod plugin;
pub mod plugins;
#[cfg(test)]
mod product_rules_tests;
pub(crate) mod program_runs;
pub mod programs;
pub mod qr;
mod ranking;
#[cfg(test)]
mod ranking_tests;
pub mod rates;
pub mod results;
pub mod root;
#[cfg(test)]
mod root_tests;
pub mod row_actions;
#[cfg(test)]
mod row_actions_tests;
mod search;
#[cfg(test)]
mod search_tests;
pub mod settings;
#[cfg(test)]
mod settings_tests;
mod shortcuts;
#[cfg(test)]
mod skipped_rows_tests;
pub mod store;
pub(crate) mod sync;
pub mod sync_engine;
pub mod tags;
#[cfg(test)]
mod test_log;
#[cfg(test)]
mod test_support;
pub mod text_input;
#[cfg(test)]
mod text_tools_tests;
pub mod themes;
mod watch;
pub mod web;
pub mod widgets;
mod writer;
mod writer_state;
pub(crate) mod xml;

pub use crate::abi::{
    BROWSER_FLAG_CAN_RELOAD, BROWSER_FLAGS_MASK, BROWSER_TAB_FLAG_ACTIVE,
    BROWSER_TAB_FLAG_FRONT_WINDOW, BROWSER_TAB_FLAGS_MASK, BrowserTabsState, ExpandMode,
    FILE_SELECTION_FLAG_CURRENT_FOLDER, FILE_SELECTION_FLAG_DIR, FILE_SELECTION_FLAG_PACKAGE,
    FILE_SELECTION_FLAGS_MASK, FILE_SELECTION_MAX_ITEMS, ImageTextLevel, ImageTextPurpose,
    ImageTextRequest, ImageTextStatus, LookupKind, LookupStatus, MAX_BROWSER_STATES,
    MAX_LOOKUP_NAME_BYTES, MAX_LOOKUP_RESULT_BYTES, MAX_TAB_APP_BYTES, MAX_TAB_REF_BYTES, MAX_TABS,
    NOW_PLAYING_MAX_TRACKS, ProgramDone, ProgramOutcome, ProjectSource, STORE_LINE_FLAG_NEW,
    SecretKind, SecretOutcome, SecretReady, StoreLineKind, StoreNoticeEvent, StoreNoticeKind,
    TAB_FLAG_CAN_READING_LIST, TAB_FLAGS_MASK, TAB_URL_MAX_BYTES, TEXT_INPUT_FLAG_NOT_EDITABLE,
    TEXT_INPUT_FLAG_TURKISH, TEXT_INPUT_FLAGS_KNOWN, TEXT_INPUT_MAX_BYTES, TEXT_RESULT_MAX_BYTES,
    TRACK_FLAG_CAN_FAVORITE, TRACK_FLAG_FAVORITED, TRACK_FLAG_PLAYING, TRACK_FLAGS_MASK,
    TextSource, VaultState, VaultStatus,
};
pub use crate::abi_lookups::LookupAnswerInput;
pub use crate::abi_monitor::{
    BLUETOOTH_DEVICE_FLAG_CONNECTED, BLUETOOTH_DEVICE_FLAG_CONNECTING,
    BLUETOOTH_DEVICE_FLAG_DISCONNECTING, BLUETOOTH_DEVICE_FLAGS_MASK, IP_ADDRESS_FLAG_PRIMARY,
    IP_ADDRESS_FLAG_ROUTER, IP_ADDRESS_FLAGS_MASK, MONITOR_FLAG_CHARGED, MONITOR_FLAG_CHARGING,
    MONITOR_FLAG_HAS_BATTERY, MONITOR_FLAG_HAS_DISK, MONITOR_FLAG_ON_POWER, MONITOR_FLAGS_MASK,
    RadioAccess, RadioPower, RadioStatus, WIFI_BAND_2GHZ, WIFI_BAND_5GHZ, WIFI_BAND_6GHZ,
    WIFI_BANDS_MASK, WIFI_NETWORK_FLAG_CURRENT, WIFI_NETWORK_FLAG_JOINING, WIFI_NETWORK_FLAG_KNOWN,
    WIFI_NETWORK_FLAG_SECURED, WIFI_NETWORK_FLAGS_MASK,
};
pub use crate::action::Action;
pub use crate::clock::CoreClock;
pub use crate::cloud::{
    ACCOUNT_FLAG_DELETION_PENDING, ACCOUNT_FLAG_DEVELOPMENT_SERVER, ACCOUNT_FLAG_EMAIL_CHANGE_OPEN,
    ACCOUNT_FLAG_RECOVERY_DUE, ACCOUNT_FLAG_RECOVERY_WAITING, ACCOUNT_FLAG_SERVER,
    ACCOUNT_FLAG_STALE, ACCOUNT_FLAG_TWO_FACTOR, ACCOUNT_NOTICE_RECOVERY_DUE,
    ACCOUNT_NOTICE_RECOVERY_WAITING, AccountChange, AccountReason, AccountSnapshot, AccountState,
    HostServices, HostStatus, SECRET_KEY_BYTES, SECRET_VALUE_BYTES, SecretReadResult,
};
pub use crate::core::{
    Core, CoreConfig, DB_DIR, DeveloperModeHook, Event, EventSink, KeyDecision, MAX_FLUSH,
    PluginToastPayload, db_dir,
};
pub use crate::core::{prepare_store_downgrade, store_schema_info};
pub use crate::dangling::DanglingShortcuts;
pub use crate::error::{Error, ErrorKind};
pub use crate::export::{ExportKind, ExportedFile};
pub use crate::home::{HomeRequest, HomeSections};
pub use crate::import::{
    ImportCounts, ImportFile, ImportItem, ImportPreview, ImportSource, ImportStatus,
};
pub use crate::links::{
    LINK_KIND_ITEM, LINK_KIND_SEARCH, LINK_SCHEME, LinkKind, MAX_LINK_BYTES, MAX_LINK_TEXT_BYTES,
    ParsedLink,
};
pub use crate::plugin::Expansion;
pub use crate::plugins::apps::AppRecord;
pub use crate::plugins::bluetooth::BluetoothDeviceRecord;
pub use crate::plugins::calculator::{DecimalSeparator, HourCycle, Locale, MAX_TIME_ZONE_BYTES};
pub use crate::plugins::clipboard::{Clip, ClipClear, ClipItem, ClipKind, ClipRecentWindow};
pub use crate::plugins::fallbacks::FallbackEdit;
pub use crate::plugins::files::{
    FileChange, FileChangeKind, INDEX_FLAG_DISCARDED, INDEX_FLAG_STALE, INDEX_FLAG_TRUNCATED,
    INDEX_FLAG_UNREACHABLE, IndexRoot, IndexState, IndexStatus, UNREACHABLE_KEEP_DAYS,
};
pub use crate::plugins::ip_addresses::IpAddressRecord;
pub use crate::plugins::menu_items::MenuItemRecord;
pub use crate::plugins::monitor::MonitorSample;
pub use crate::plugins::now_playing::NowPlayingRecord;
pub use crate::plugins::open_windows::OpenWindowRecord;
pub use crate::plugins::personal::app_notes::{
    APP_NOTE_FLAG_LOCKED, AppNoteFeedInput, AppNoteInput, AppNotesView, MAX_APP_NOTE_LIST_BYTES,
    MAX_APP_NOTE_TEXT_BYTES, MAX_APP_NOTE_TOKEN_BYTES, MAX_APP_NOTES,
};
pub use crate::plugins::personal::contacts::{
    ContactInput, ContactValueKind, ContactsView, MAX_CONTACT_TEXT_BYTES, MAX_CONTACT_TOKEN_BYTES,
    MAX_CONTACT_VALUES,
};
pub use crate::plugins::personal::day_words::{
    DAYS_FOR_WEEKDAY_NAMES, NO_LOCAL_DAY, NO_LOCAL_MINUTE, NO_LOCAL_MINUTE_U32, age_words,
    due_words,
};
pub use crate::plugins::personal::reminders::{
    MAX_DAY_DISTANCE, MAX_REMINDER_LIST_BYTES, MAX_REMINDER_TITLE_BYTES, MAX_REMINDER_TOKEN_BYTES,
    MAX_REMINDERS, REMINDER_FLAG_COMPLETED, ReminderFeedInput, ReminderInput, RemindersView,
};
pub use crate::plugins::quicklinks::{
    LinkKind as QuicklinkTargetKind, LinkTarget, Quicklink, QuicklinkInput, RenderedQuicklink,
};
pub use crate::plugins::screenshots::{
    MAX_LATEST_TRIES, MAX_SCREENSHOT_BYTES, MAX_SCREENSHOT_FOLDERS, MAX_SCREENSHOT_PATH_BYTES,
    MAX_SCREENSHOTS, ScreenshotInput, ScreenshotsView,
};
pub use crate::plugins::snippets::{
    ArgumentSpec, Snippet, SnippetInput, SnippetRenderRequest, SnippetsView,
};
pub use crate::plugins::wifi::WifiNetworkRecord;
pub use crate::qr::QrCode;
pub use crate::results::AlignedBytes;
pub use crate::root::{DisabledItem, RootSource};
pub use crate::search::{BlockSections, SearchRequest};
pub use crate::settings::{SettingCheck, SettingDescriptor, SettingKind};
pub use crate::shortcuts::MAX_ITEM_KEY_BYTES;
pub use crate::sync_engine::{
    SYNC_FLAG_CONFLICTS_LOADED, SYNC_FLAG_E2EE, SYNC_FLAG_ENABLED, SYNC_FLAG_PLUGINS,
    SYNC_FLAG_QUICKLINKS, SYNC_FLAG_SETTINGS, SYNC_FLAG_SNIPPETS, SyncConflictAction,
    SyncConflictEntry, SyncReason, SyncRequestKind, SyncSnapshot, SyncState,
};
pub use crate::web::{
    HIDDEN_PANEL_KEEP_MS, HISTORY_MAX_DAYS, HISTORY_MAX_ENTRIES, HISTORY_SCOPE_ROWS,
    HISTORY_TITLE_BYTES, WebCheckResult,
};
pub use flash_index::Priority as IndexPriority;
pub use flash_index::RootState as IndexRootState;
pub use flash_plugin_host::{SecretBytes, SecretString};
pub use flash_search::Key;
pub use flash_store::{SchemaInfo, StoreError};
