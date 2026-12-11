//! In-app Plugin Store: native integrations, signed store catalog, installation, updates,
//! kill-list enforcement, source viewer, and author publishing.

mod actions;
use actions::notice_to_row;
pub(crate) mod catalog;
pub(crate) mod fetch;
pub(crate) mod install;
pub(crate) mod native;
pub(crate) mod publish;
pub(crate) mod rights;
pub(crate) mod schedule;
pub(crate) mod source;
pub(crate) mod state;
pub(crate) mod worker;

#[cfg(test)]
mod rights_tests;
#[cfg(test)]
mod test_package;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier as MatchTier, search_keys};
use flash_types::store::decode_hex_fixed;

use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind, StoreNoticeKind};
use crate::action::Action;
use crate::error::Error;
use crate::lists_plugin::StoreDetailLine;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ActionsOut, ENTER, RowAction, RowActionKind, RowPlace, Shortcut, ShortcutKey,
};
use crate::settings::{ItemRefs, Schema, SettingDescriptor, SettingsSnapshot, SyncRule, Value};
use crate::store::catalog::{STORE_SCOPE_ROWS, build_plugin_detail_lines};
use crate::store::fetch::StoreFixtureSource;
use crate::store::native::{current_os, find_listed_native};
use crate::store::publish::{prepare_publish_draft, submission_detail_lines};
use crate::store::worker::{StoreCommand, StoreRuntime};
use crate::sync::lock;

/// Settings schema for `[store]`, registered after core sections so existing indices never shift.
pub const STORE_SCHEMA: Schema = Schema {
    section: "store",
    settings: &[
        SettingDescriptor {
            key: "auto_update",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Install updates of store plugins in the background when they ask for nothing new.",
            check: None,
            sync: SyncRule::Sync {
                refs: ItemRefs::None,
            },
        },
        SettingDescriptor {
            key: "development_root",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Developers only: the public key of a development store, as 64 hex characters. Read only in developer mode with a development server.",
            check: Some(check_dev_root),
            sync: SyncRule::Never,
        },
    ],
    check: None,
};

fn check_dev_root(value: &Value) -> Result<(), &'static str> {
    let Some(raw) = value.as_str() else {
        return Ok(());
    };
    if raw.is_empty() {
        return Ok(());
    }
    if raw.len() != 64
        || !raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("development_root must be empty or 64 lowercase hex characters");
    }
    Ok(())
}

/// Built-in Store plugin serving `Scope::Store`, `Scope::StoreSource`, `Scope::StorePublish`,
/// and Home safety notices.
pub struct StorePlugin {
    enabled: bool,
    runtime: Arc<StoreRuntime>,
}

impl StorePlugin {
    /// Creates a new `StorePlugin`.
    #[must_use]
    pub(crate) fn new(enabled: bool, runtime: Arc<StoreRuntime>) -> Self {
        Self { enabled, runtime }
    }

    /// Returns the shared store runtime.
    #[must_use]
    pub(crate) fn runtime(&self) -> &Arc<StoreRuntime> {
        &self.runtime
    }

    /// Returns typed detail lines for `item_key` (`store:native.<name>`, `store:file:<idx>`,
    /// `store:sub:<id>`, `store:<id>`, plus `storefile:<idx>` / `storesub:<id>`), reading RAM only.
    pub fn detail_lines(&self, item_key: &str) -> Result<Vec<StoreDetailLine>, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument { what: "store" });
        }
        if let Some(idx_str) = item_key
            .strip_prefix("store:file:")
            .or_else(|| item_key.strip_prefix("storefile:"))
        {
            let idx: usize = idx_str
                .parse()
                .map_err(|_| Error::NotFound { what: "store file" })?;
            let guard = lock(&self.runtime.source_files);
            let Some((_, files)) = guard.as_ref() else {
                return Err(Error::NotFound { what: "store file" });
            };
            let file = files
                .get(idx)
                .ok_or(Error::NotFound { what: "store file" })?;
            return Ok(file.detail_lines());
        }
        if let Some(sub_str) = item_key
            .strip_prefix("store:sub:")
            .or_else(|| item_key.strip_prefix("storesub:"))
        {
            let sub_id: i64 = sub_str
                .parse()
                .map_err(|_| Error::NotFound { what: "submission" })?;
            let st = lock(&self.runtime.state);
            let sub = st
                .submissions
                .iter()
                .find(|s| s.id == sub_id)
                .ok_or(Error::NotFound { what: "submission" })?;
            return Ok(submission_detail_lines(sub));
        }
        if let Some(rest) = item_key.strip_prefix("store:") {
            if rest.starts_with("native.") {
                let entry = find_listed_native(rest, current_os(), self.runtime.native_features)
                    .ok_or(Error::NotFound { what: "store item" })?;
                return Ok(entry.detail_lines());
            }
            let catalog = lock(&self.runtime.catalog).clone();
            let Some(catalog) = catalog else {
                return Err(Error::NotFound { what: "store item" });
            };
            let plugin = catalog
                .find(rest)
                .ok_or(Error::NotFound { what: "store item" })?;
            let installed = self.runtime.installed_store_map();
            let listing = lock(&self.runtime.listings).get(rest).cloned();
            if listing.is_none() {
                self.runtime.enqueue(StoreCommand::FetchListing {
                    id: rest.to_owned(),
                });
            }
            let revoked = lock(&self.runtime.state).revoked_ids.clone();
            return Ok(build_plugin_detail_lines(
                plugin,
                installed.get(rest),
                listing.as_ref(),
                &revoked,
            ));
        }
        Err(Error::NotFound { what: "store item" })
    }

    /// Uploads the prepared publish draft using `bearer_token`.
    pub fn upload_draft(&self, bearer_token: &str) {
        self.runtime.upload_draft_now(bearer_token);
    }

    /// Refreshes persisted publish submissions using `bearer_token`.
    pub fn refresh_submissions(&self, bearer_token: &str) {
        self.runtime.refresh_submissions_now(bearer_token);
    }

    /// Prepares a publish draft from `folder` (blocks on file walk + checks + bundle encode).
    pub fn publish_prepare(&self, folder: &Path) -> Result<(), Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument { what: "store" });
        }
        let dev_mode = self
            .runtime
            .settings
            .get()
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|s| s.snapshot().core().developer_mode);
        if !dev_mode {
            return Err(Error::InvalidArgument {
                what: "developer_mode",
            });
        }
        let draft = prepare_publish_draft(folder)?;
        *lock(&self.runtime.draft) = Some(draft);
        self.runtime.search.mark_stale();
        Ok(())
    }

    /// Test hook: sets or clears the local fixture folder and pinned root public key.
    pub fn test_set_source(&self, folder: &str, root_key_hex: &str) -> Result<(), Error> {
        if folder.is_empty() {
            *lock(&self.runtime.fixture) = None;
            return Ok(());
        }
        let root_key = decode_hex_fixed::<32>(root_key_hex).ok_or(Error::InvalidArgument {
            what: "root_key_hex",
        })?;
        *lock(&self.runtime.fixture) = Some(StoreFixtureSource {
            folder: PathBuf::from(folder),
            root_key,
        });
        Ok(())
    }

    /// Fast atomic check for `flash_home`: returns true only when undismissed home notices exist.
    #[must_use]
    pub fn has_home_notices(&self) -> bool {
        self.enabled && self.runtime.has_home_notices.load(Ordering::Acquire)
    }

    /// Builds home notice rows (`REVOKED` and `CHECK_STALE`, at most 3).
    #[must_use]
    pub(crate) fn home_notice_rows(&self) -> Vec<OwnedStoreRow> {
        if !self.has_home_notices() {
            return Vec::new();
        }
        let st = lock(&self.runtime.state);
        st.home_notices().into_iter().map(notice_to_row).collect()
    }

    /// Ensures source files for `plugin_id` are loaded into RAM (no-op if already loaded for it).
    pub fn ensure_source_loaded(&self, plugin_id: &str) {
        if !self.enabled || plugin_id.is_empty() {
            return;
        }
        let already = lock(&self.runtime.source_files)
            .as_ref()
            .is_some_and(|(loaded_id, _)| loaded_id == plugin_id);
        if !already {
            self.runtime.enqueue(StoreCommand::FetchSource {
                id: plugin_id.to_owned(),
            });
        }
    }

    /// Called when entering a store scope (`Store`, `StoreSource`, `StorePublish`).
    pub fn on_scope_shown(&self, scope: Scope, plugin_id: &str) {
        if !self.enabled {
            return;
        }
        match scope {
            Scope::Store => self.runtime.enqueue(StoreCommand::OpenScope),
            Scope::StoreSource => {
                if !plugin_id.is_empty() {
                    self.runtime.enqueue(StoreCommand::FetchSource {
                        id: plugin_id.to_owned(),
                    });
                }
            }
            Scope::StorePublish => {
                self.runtime.ensure_state_loaded();
            }
            _ => {}
        }
    }

    /// Called when leaving a store scope or hiding the launcher panel.
    pub fn on_scope_left(&self, scope: Scope) {
        if matches!(
            scope,
            Scope::Store | Scope::StoreSource | Scope::StorePublish
        ) {
            self.runtime.drop_ram_caches();
        }
    }

    fn settings_snapshot(&self) -> Option<Arc<SettingsSnapshot>> {
        self.runtime
            .settings
            .get()
            .and_then(std::sync::Weak::upgrade)
            .map(|s| s.snapshot())
    }
}

/// Owned row representation used by `StoreView`.
#[derive(Debug, Clone)]
pub(crate) struct OwnedStoreRow {
    pub stable_id: String,
    pub kind: RecordKind,
    pub title: String,
    pub subtitle: String,
    pub icon_key: String,
    pub accessory: String,
}

struct StoreView {
    enabled: bool,
    rows: Vec<OwnedStoreRow>,
    keys: KeySet,
}

impl StoreView {
    fn from_rows(enabled: bool, rows: Vec<OwnedStoreRow>) -> Self {
        let mut builder = KeySet::builder();
        for row in &rows {
            let alt = [row.subtitle.as_str(), row.stable_id.as_str()];
            builder.push_item(&row.title, &alt);
        }
        Self {
            enabled,
            rows,
            keys: builder.build(),
        }
    }
}

impl PluginView for StoreView {
    fn search<'v>(&'v self, query: &mut Query<'_>, sink: &mut Sink<'v>) {
        if !self.enabled {
            return;
        }
        if query.folded.is_empty() {
            for (slot, _) in (0_u32..)
                .zip(&self.rows)
                .take(sink.capacity().min(STORE_SCOPE_ROWS))
            {
                sink.push(Hit {
                    plugin: PluginId::STORE,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: MatchTier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::STORE, query, sink);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let item = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: item.kind,
            title: &item.title,
            subtitle: &item.subtitle,
            icon_key: &item.icon_key,
            accessory: &item.accessory,
            stable_id: &item.stable_id,
            title_is_key: hit.key_index == 0,
            arg: &item.stable_id,
        })
    }
}

impl Plugin for StorePlugin {
    fn id(&self) -> u16 {
        PluginId::STORE
    }

    fn name(&self) -> &'static str {
        "store"
    }

    fn scope(&self) -> Scope {
        Scope::Store
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.enabled
            && matches!(
                scope,
                Scope::Store | Scope::StoreSource | Scope::StorePublish
            )
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled
            && matches!(
                scope,
                Scope::Store | Scope::StoreSource | Scope::StorePublish
            )
    }

    fn row_cap(&self, scope: Scope) -> Option<usize> {
        matches!(
            scope,
            Scope::Store | Scope::StoreSource | Scope::StorePublish
        )
        .then_some(STORE_SCOPE_ROWS)
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&STORE_SCHEMA)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(StoreView::from_rows(
            self.enabled,
            self.build_store_scope_rows(),
        ))
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        let rows = match scope {
            Scope::Store => self.build_store_scope_rows(),
            Scope::StoreSource => self.build_source_scope_rows(),
            Scope::StorePublish => self.build_publish_scope_rows(),
            _ => Vec::new(),
        };
        Arc::new(StoreView::from_rows(self.enabled, rows))
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let action_key = stable_id;
        if !self.enabled {
            return Err(Error::InvalidArgument { what: "store" });
        }
        if let Some(id) = action_key.strip_prefix("native.") {
            let full_id = format!("native.{id}");
            return self.activate_native(&full_id, pick);
        }
        if let Some(notice_str) = action_key.strip_prefix("notice:") {
            let notice_id: u64 = notice_str
                .parse()
                .map_err(|_| Error::NotFound { what: "notice" })?;
            return self.activate_notice(notice_id, pick);
        }
        if let Some(idx_str) = action_key.strip_prefix("file:") {
            let idx: usize = idx_str.parse().map_err(|_| Error::NotFound {
                what: "source file",
            })?;
            return self.activate_source_file(idx, pick);
        }
        if action_key == "publish:send" {
            return Ok(Action::StoreTask("publish".to_owned()));
        }
        if action_key.starts_with("sub:") {
            return Ok(Action::StoreTask("refresh".to_owned()));
        }
        self.activate_store_plugin(action_key, pick)
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        self.fill_row_actions(stable_id, out);
    }
}

impl StorePlugin {
    fn fill_row_actions(&self, stable_id: &str, out: &mut ActionsOut) {
        if let Some(id) = stable_id.strip_prefix("native.") {
            self.fill_native_actions(id, out);
            return;
        }
        if let Some(notice_str) = stable_id.strip_prefix("notice:") {
            self.fill_notice_actions(notice_str, out);
            return;
        }
        if stable_id.starts_with("file:") {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Copy File Text",
                "Copy File Text",
            ));
            out.push(RowAction::activate(
                Pick::Alternate,
                Shortcut::primary(ShortcutKey::Enter, 0),
                "Copy Path",
                "Copy Path",
            ));
            return;
        }
        if stable_id == "publish:send" {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Publish Plugin",
                "Publish Plugin",
            ));
            return;
        }
        if stable_id.starts_with("sub:") {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Refresh",
                "Refresh",
            ));
            return;
        }
        self.fill_store_plugin_actions(stable_id, out);
    }

    fn fill_native_actions(&self, id: &str, out: &mut ActionsOut) {
        let full_id = format!("native.{id}");
        let Some(entry) = find_listed_native(&full_id, current_os(), self.runtime.native_features)
        else {
            return;
        };
        let installed = self
            .settings_snapshot()
            .is_some_and(|s| entry.is_installed(&s));
        if installed {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Open Settings",
                "Open Settings",
            ));
            out.push(RowAction::activate(
                Pick::Alternate,
                Shortcut::primary(ShortcutKey::Enter, 0),
                "Uninstall",
                "Uninstall",
            ));
        } else {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Install",
                "Install",
            ));
        }
    }

    fn fill_notice_actions(&self, notice_str: &str, out: &mut ActionsOut) {
        let Ok(notice_id) = notice_str.parse::<u64>() else {
            return;
        };
        let kind = lock(&self.runtime.state)
            .notices
            .iter()
            .find(|n| n.id == notice_id)
            .and_then(state::PersistedNotice::notice_kind);
        match kind {
            Some(StoreNoticeKind::Revoked) => {
                out.push(RowAction::activate(
                    Pick::Primary,
                    ENTER,
                    "Show in Store",
                    "Show in Store",
                ));
                out.push(RowAction::activate(
                    Pick::Alternate,
                    Shortcut::primary(ShortcutKey::Enter, 0),
                    "Remove Plugin",
                    "Remove Plugin",
                ));
                out.push(activate_no_shortcut(Pick::Action3, "Dismiss"));
            }
            Some(StoreNoticeKind::CheckStale) => {
                out.push(RowAction::activate(
                    Pick::Primary,
                    ENTER,
                    "Check Now",
                    "Check Now",
                ));
                out.push(RowAction::activate(
                    Pick::Alternate,
                    Shortcut::primary(ShortcutKey::Enter, 0),
                    "Dismiss",
                    "Dismiss",
                ));
            }
            _ => {}
        }
    }

    fn fill_store_plugin_actions(&self, id: &str, out: &mut ActionsOut) {
        let revoked = lock(&self.runtime.state).revoked_ids.contains(id);
        if revoked {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Remove Plugin",
                "Remove Plugin",
            ));
            out.push(activate_no_shortcut(Pick::Action3, "Copy Plugin ID"));
            return;
        }
        let installed = self.runtime.installed_store_map();
        let catalog = lock(&self.runtime.catalog).clone();
        let plugin = catalog.as_ref().and_then(|c| c.find(id));
        if let Some(info) = installed.get(id) {
            if plugin.is_some_and(|p| p.has_update(info)) {
                out.push(RowAction::activate(
                    Pick::Primary,
                    ENTER,
                    "Update Plugin",
                    "Update Plugin",
                ));
            } else {
                out.push(RowAction::activate(
                    Pick::Primary,
                    ENTER,
                    "Open Plugin",
                    "Open Plugin",
                ));
            }
            out.push(RowAction::activate(
                Pick::Alternate,
                Shortcut::primary(ShortcutKey::Enter, 0),
                "View Source Code",
                "View Source Code",
            ));
            out.push(activate_no_shortcut(Pick::Action3, "Uninstall Plugin"));
            out.push(activate_no_shortcut(Pick::Action4, "Open Settings"));
            out.push(activate_no_shortcut(Pick::Action5, "Copy Plugin ID"));
            return;
        }
        if plugin.is_some_and(|p| {
            matches!(
                p.eligibility,
                crate::store::catalog::EntryEligibility::Eligible(_)
            )
        }) {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Install Plugin",
                "Install Plugin",
            ));
        }
        out.push(RowAction::activate(
            Pick::Alternate,
            Shortcut::primary(ShortcutKey::Enter, 0),
            "View Source Code",
            "View Source Code",
        ));
        out.push(activate_no_shortcut(Pick::Action3, "Copy Plugin ID"));
    }
}

const fn activate_no_shortcut(pick: Pick, title: &'static str) -> RowAction {
    RowAction {
        kind: RowActionKind::Activate,
        pick,
        shortcut: None,
        flags: 0,
        title: Cow::Borrowed(title),
        footer: Cow::Borrowed(title),
        title_with_app: "",
        footer_with_app: "",
        extra: None,
    }
}
