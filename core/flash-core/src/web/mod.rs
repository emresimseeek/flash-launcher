//! Web panel core services: URL classification, panel action table, `[web]` settings, and web
//! history plugin.
//!
//! Nothing in this module logs addresses, hosts, page titles, or history rows; counts and
//! durations only.

pub mod actions;
pub mod history;
#[cfg(test)]
mod tests;
pub mod url;

use flash_plugin_protocol::limits::HIDDEN_PANEL_KEEP_SECS;

use crate::abi::SettingKind;
use crate::settings::{Schema, SettingDescriptor, SyncRule};

pub use self::actions::{web_actions, web_actions_for_os};
pub use self::history::{
    HISTORY_MAX_DAYS, HISTORY_MAX_ENTRIES, HISTORY_SCOPE_ROWS, HISTORY_TITLE_BYTES,
    WebHistoryPlugin,
};
pub use self::url::{WebCheckResult, web_check};

/// Milliseconds a hidden launcher keeps an open web panel before freeing it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "guarded by compile-time assert against u32::MAX"
)]
pub const HIDDEN_PANEL_KEEP_MS: u32 = {
    let ms = HIDDEN_PANEL_KEEP_SECS * 1000;
    assert!(ms <= u32::MAX as u64);
    ms as u32
};

/// `[web]` settings schema: device-local (`SyncRule::Never`).
pub const WEB_SCHEMA: Schema = Schema {
    section: "web",
    settings: &[SettingDescriptor {
        key: "history",
        kind: SettingKind::Bool,
        default: "true",
        doc: "Keep a local history of pages opened in Flash's web panel.",
        check: None,
        sync: SyncRule::Never,
    }],
    check: None,
};
