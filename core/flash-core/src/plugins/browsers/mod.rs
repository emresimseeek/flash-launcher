//! Browser history and bookmarks plugins (`Scope::BrowserHistory`, `Scope::Bookmarks`).
//!
//! Reads nothing while disabled or while the scopes are closed. When a scope opens, a short-lived
//! `flash-load` thread copies each present browser database into Flash's private temp folder,
//! reads recent history or bookmarks, deletes the copy immediately, and publishes an immutable
//! view in RAM. Leaving the scope releases the view and cancels any running load.

pub mod address_bar;
pub mod bookmarks;
#[cfg(test)]
mod extra_tests;
pub mod history;
pub mod ini;
pub mod limits;
pub mod profiles;
pub mod readers;
pub mod sources;
pub mod tabs;
#[cfg(test)]
mod tabs_tests;
pub mod tail;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use arc_swap::ArcSwap;
use flash_index::Blocked;
use tracing::info;

use crate::abi::{Pick, SettingKind};
use crate::action::Action;
use crate::plugins::apps::AppRecord;
use crate::row_actions::{
    ActionSpec, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, SHORTCUT_MOD_SHIFT, Shortcut,
    ShortcutKey,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule};

pub use self::address_bar::address_bar_url;
pub use self::bookmarks::BookmarksPlugin;
pub use self::history::BrowserHistoryPlugin;
pub use self::tabs::{BrowserStateInput, BrowserTabInput, BrowserTabsPlugin};
pub use self::tail::{BrowsersTailPlugin, TabTailEntry};

use self::profiles::{SkipCounts, is_blocked_path};
use self::readers::ReadTimings;
use self::sources::{ACTIVE_SOURCES, BrowserFamily, find_source, resolve_data_dir};

/// Setting key under `[browsers]` enabling Search Browser History and Search Bookmarks.
pub const BROWSERS_ENABLED_KEY: &str = "enabled";

const BROWSERS_DOC: &str =
    "Lists your browsers' history and bookmarks in Search Browser History and Search Bookmarks.";

/// Schema for the `[browsers]` section in `config.toml`.
pub static BROWSERS_SCHEMA: Schema = Schema {
    section: "browsers",
    settings: &[SettingDescriptor {
        key: BROWSERS_ENABLED_KEY,
        kind: SettingKind::Bool,
        default: "false",
        doc: BROWSERS_DOC,
        check: None,
        sync: SyncRule::Offer,
    }],
    check: None,
};

/// One bookmark record supplied by the host app (Safari on macOS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuppliedBookmark {
    /// Stable bookmark identifier in its source (`WebBookmarkUUID`).
    pub id: String,
    /// Bookmark title (may be empty).
    pub title: String,
    /// Absolute URL.
    pub url: String,
    /// Folder path segments joined by `\n` (empty at top level).
    pub folder: String,
}

/// Shared atomic flags and snapshots read by `BrowsersTailPlugin`.
#[derive(Debug, Default)]
pub struct BrowsersTailFlags {
    /// True while a history load is in flight.
    pub history_loading: AtomicBool,
    /// True while a bookmarks load is in flight.
    pub bookmarks_loading: AtomicBool,
    /// True on macOS when the Safari data folder exists and is covered by the blocked list.
    pub safari_blocked: AtomicBool,
    /// Current tail rows derived from non-Listed browser states in `Scope::BrowserTabs`.
    pub tab_rows: ArcSwap<Vec<TabTailEntry>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScopePhase {
    Closed,
    Loading,
    Loaded,
}

/// Row actions for browser history and bookmark rows (identical shortcut semantics on both OSes).
pub(crate) const BROWSER_ROW_ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Page",
        "Open Page",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Default Browser",
        "Open in Default Browser",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::CopyUrl,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_SHIFT,
        )),
        "Copy URL",
    )),
    ActionSpec::Fixed(RowAction::activate_unkeyed(
        Pick::Action3,
        "Copy as Markdown Link",
        "Copy as Markdown Link",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::SaveAsQuicklink,
        None,
        "Save as Quicklink\u{2026}",
    )),
];

pub(super) fn resolve_effective_home(
    override_home: Option<&Path>,
    config_home: Option<&Path>,
) -> (Option<PathBuf>, bool) {
    if let Some(h) = override_home {
        return (Some(h.to_path_buf()), true);
    }
    if let Some(h) = config_home {
        return (Some(h.to_path_buf()), true);
    }
    (std::env::home_dir(), false)
}

pub(super) fn format_browser_subtitle(
    source_name: &str,
    profile_display: Option<&str>,
    detail: &str,
) -> String {
    match profile_display {
        Some(prof) if !prof.is_empty() => format!("{source_name} ({prof}) \u{00B7} {detail}"),
        _ => format!("{source_name} \u{00B7} {detail}"),
    }
}

pub(super) fn open_url_for_source(source_id: &str, url: &str, apps: &[AppRecord]) -> Action {
    if let Some(source) = find_source(source_id)
        && !source.app_id.is_empty()
        && let Some(app) = apps
            .iter()
            .find(|a| a.stable_id == source.app_id && !a.launch.is_empty())
    {
        return Action::OpenWith(format!("{}\n{url}", app.launch));
    }
    Action::OpenUrl(url.to_owned())
}

pub(super) fn check_safari_blocked(home: &Path, is_override: bool, blocked: &Blocked) -> bool {
    let Some(safari) = ACTIVE_SOURCES
        .iter()
        .find(|s| s.family == BrowserFamily::Safari)
    else {
        return false;
    };
    let data_dir = resolve_data_dir(safari, home, is_override);
    is_blocked_path(&data_dir, blocked)
}

#[expect(
    clippy::too_many_arguments,
    reason = "structured privacy-safe load telemetry fields"
)]
pub(super) fn log_browser_load(
    kind: &str,
    sources: usize,
    profiles: usize,
    rows: usize,
    merged: usize,
    timings: ReadTimings,
    build_ms: u64,
    skips: &SkipCounts,
) {
    info!(
        target: "flash::browsers",
        kind,
        sources,
        profiles,
        rows,
        merged,
        copy_ms = timings.copy_ms,
        read_ms = timings.read_ms,
        build_ms,
        skipped = skips.total(),
        "browsers load"
    );
    let reasons = [
        ("missing", skips.missing),
        ("unreadable", skips.unreadable),
        ("too_large", skips.too_large),
        ("not_utf8", skips.not_utf8),
        ("shape", skips.shape),
        ("sqlite", skips.sqlite),
        ("busy", skips.busy),
        ("copy_failed", skips.copy_failed),
        ("scheme", skips.scheme),
        ("url_too_long", skips.url_too_long),
        ("blocked", skips.blocked),
        ("other_volume", skips.other_volume),
        ("container", skips.container),
        ("cap", skips.cap),
    ];
    for (reason, count) in reasons {
        if count > 0 {
            info!(
                target: "flash::browsers",
                kind,
                reason,
                count,
                "browsers load skip"
            );
        }
    }
}
