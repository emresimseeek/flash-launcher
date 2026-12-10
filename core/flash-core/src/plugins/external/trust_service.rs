//! Trust (review/approve), git fetch, settings, secrets, and entry listing on [`ExternalPlugins`].

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flash_plugin_host::{ChainGitDiscovery, RunStop};
use flash_plugin_protocol::manifest::SettingKind;
use serde_json::Value as JsonValue;
use tracing::info;

use crate::abi::PluginState;
use crate::error::Error;
use crate::lists_plugin::{PluginEntryItem, PluginReviewItem, PluginSettingItem};
use crate::notice::Notice;

use super::approval::{ApprovalRecord, GitSource, read_approval, write_approval};
use super::config::{folder_key, folder_ok, pin_ok};
use super::git::{
    GitFetchConfig, GitFetchOutcome, fetch_repository, resolve_git, swap_git_folder,
    sweep_git_staging,
};
use super::installed::{EvalContext, Manifests, THIS_OS};
use super::review::{DetectedFolderKind, ReviewMode, review_folder};
use super::service::{ExternalPlugins, Wired, lock};
use super::settings::{evaluate_plugin_settings, parse_setting_fragment};

/// One in-memory git staging entry remembered between `git_fetch`, `review`, and `approve`.
#[derive(Debug, Clone)]
pub(super) struct StagedGit {
    pub(super) url: String,
    pub(super) commit: String,
}

impl ExternalPlugins {
    /// Reviews a local plugin, box package, or script folder without modifying config or state.
    pub fn review(&self, folder: &str) -> Result<Vec<PluginReviewItem>, Error> {
        let folder = folder.trim_end_matches(std::path::is_separator);
        if !folder_ok(folder) {
            return Err(Error::InvalidArgument { what: "folder" });
        }
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let path = Path::new(folder);
        let staged = lock(&self.staged_git).get(&folder_key(folder)).cloned();
        let git_source = staged.as_ref().map(|s| GitSource {
            url: s.url.clone(),
            commit: s.commit.clone(),
        });

        let preview = review_folder(
            path,
            THIS_OS,
            None,
            git_source.as_ref(),
            ReviewMode::Install,
        )?;
        let installed_match = self.installed_match(&preview.id, folder);
        let (prior, mode) = match installed_match {
            Some(matched_id) => {
                let prior = read_approval(&wired.data_dir, &matched_id);
                let mode = if git_source.is_some() {
                    ReviewMode::Update
                } else {
                    ReviewMode::ApproveChanges
                };
                (prior, mode)
            }
            None => (None, ReviewMode::Install),
        };
        if prior.is_none() && mode == ReviewMode::Install {
            return Ok(preview.parts);
        }
        let outcome = review_folder(path, THIS_OS, prior.as_ref(), git_source.as_ref(), mode)?;
        Ok(outcome.parts)
    }

    fn installed_match(&self, id: &str, folder: &str) -> Option<String> {
        let view = self.view();
        if let Some(e) = view.any_by_id(id) {
            return Some(e.id.clone());
        }
        let target_key = folder_key(folder);
        view.entries()
            .iter()
            .find(|e| folder_key(&e.folder) == target_key && !e.id.is_empty())
            .map(|e| e.id.clone())
    }

    /// Approves and installs (or updates/re-pins) `folder` only if its current hash equals `hash`.
    pub fn approve(&self, folder: &str, hash: &str) -> Result<(), Error> {
        let folder = folder.trim_end_matches(std::path::is_separator);
        if !folder_ok(folder) || hash.is_empty() || !pin_ok(hash) {
            return Err(Error::InvalidArgument { what: "hash" });
        }
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let path = Path::new(folder);
        let staged = lock(&self.staged_git).get(&folder_key(folder)).cloned();
        let git_source = staged.as_ref().map(|s| GitSource {
            url: s.url.clone(),
            commit: s.commit.clone(),
        });
        let outcome = review_folder(
            path,
            THIS_OS,
            None,
            git_source.as_ref(),
            ReviewMode::Install,
        )?;
        if outcome.hash != hash {
            return Err(Error::PluginRefused {
                reason: "The folder changed after you reviewed it. Review it again.".to_owned(),
            });
        }

        // Check whether this folder is already installed with a different id.
        let target_key = folder_key(folder);
        if let Some(existing) = self
            .view()
            .entries()
            .iter()
            .find(|e| folder_key(&e.folder) == target_key && !e.id.is_empty())
            && existing.id != outcome.id
        {
            return Err(Error::PluginRefused {
                reason: "The identifier changed. Remove the old plugin first.".to_owned(),
            });
        }

        let was_installed = self.view().any_by_id(&outcome.id).is_some();
        let was_disabled = self.config.load().is_disabled(&outcome.id);
        let (install_folder, swapped) = if staged.is_some() {
            if was_installed {
                Self::stop_plugin_for_update(wired, &outcome.id);
            }
            let swapped = match swap_git_folder(&wired.data_dir, &outcome.id, path, |a, b| {
                std::fs::rename(a, b)
            }) {
                Ok(swapped) => swapped,
                Err(err) => {
                    if was_installed && !was_disabled {
                        wired.host.set_enabled(&outcome.id, true);
                    }
                    return Err(err);
                }
            };
            lock(&self.staged_git).remove(&target_key);
            let folder_str = swapped.dest.to_string_lossy().into_owned();
            (folder_str, Some(swapped))
        } else {
            (folder.to_owned(), None)
        };

        let install_res = self.install_detected_kind(outcome.kind, &install_folder);
        let record = ApprovalRecord {
            source: git_source,
            ..outcome.approval_record
        };
        let committed =
            install_res.and_then(|()| write_approval(&wired.data_dir, &outcome.id, &record));
        if let Err(err) = committed {
            if let Some(swapped) = swapped {
                swapped.rollback();
            }
            if was_installed && !was_disabled {
                wired.host.set_enabled(&outcome.id, true);
            }
            return Err(err);
        }
        if let Some(swapped) = swapped {
            swapped.commit();
            let needs_setup = self
                .view()
                .by_id(&outcome.id)
                .is_some_and(|e| e.state == PluginState::NeedsSetup);
            if was_installed && !was_disabled && !needs_setup {
                wired.host.set_enabled(&outcome.id, true);
            }
        }
        self.grant_input_if_declared(&outcome.id, &record.manifest);
        self.refresh();
        Ok(())
    }

    fn install_detected_kind(
        &self,
        kind: DetectedFolderKind,
        install_folder: &str,
    ) -> Result<(), Error> {
        match kind {
            DetectedFolderKind::Local => self.install(install_folder),
            DetectedFolderKind::Box => self.install_box(install_folder),
            DetectedFolderKind::Scripts => self.install_scripts(install_folder),
        }
    }

    fn stop_plugin_for_update(wired: &Wired, id: &str) {
        const UPDATE_STOP_TIMEOUT: Duration = Duration::from_secs(3);
        const UPDATE_STOP_POLL: Duration = Duration::from_millis(10);
        wired.host.set_enabled(id, false);
        let deadline = Instant::now() + UPDATE_STOP_TIMEOUT;
        while Instant::now() < deadline {
            let running = wired
                .host
                .states()
                .iter()
                .find(|s| s.id == id)
                .is_some_and(|s| s.running);
            if !running {
                break;
            }
            std::thread::sleep(UPDATE_STOP_POLL);
        }
    }

    /// Clones `url` into a staging folder (or returns `""` when already up to date).
    pub fn git_fetch(&self, url: &str) -> Result<String, Error> {
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let git_bin = self.discover_git()?;
        let existing_commit = self.existing_git_commit(url, &wired.data_dir);
        let stop = Arc::new(RunStop::new());
        {
            let mut active = lock(&self.active_git_stops);
            if self.loader.is_stopped() {
                return Err(Error::ShuttingDown);
            }
            active.push(Arc::clone(&stop));
        }
        self.git_fetches_in_flight.fetch_add(1, Ordering::AcqRel);
        let res = fetch_repository(
            &wired.data_dir,
            &git_bin,
            url,
            existing_commit.as_deref(),
            &stop,
            &GitFetchConfig::default(),
        );
        self.git_fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
        lock(&self.active_git_stops).retain(|s| !Arc::ptr_eq(s, &stop));

        match res? {
            GitFetchOutcome::UpToDate => Ok(String::new()),
            GitFetchOutcome::Staged {
                folder,
                url,
                commit,
            } => {
                let folder_str = folder.to_string_lossy().into_owned();
                lock(&self.staged_git).insert(folder_key(&folder_str), StagedGit { url, commit });
                Ok(folder_str)
            }
        }
    }

    fn discover_git(&self) -> Result<PathBuf, Error> {
        let mut cache = lock(&self.git_bin);
        if let Some(path) = cache.as_ref() {
            return Ok(path.clone());
        }
        let disc = ChainGitDiscovery::default();
        let path = resolve_git(&disc)?;
        *cache = Some(path.clone());
        Ok(path)
    }

    fn existing_git_commit(&self, url: &str, data_root: &Path) -> Option<String> {
        for entry in self.view().entries() {
            if entry.is_git
                && entry.source == url
                && let Some(rec) = read_approval(data_root, &entry.id)
                && let Some(src) = rec.source
                && src.url == url
            {
                return Some(src.commit);
            }
        }
        None
    }

    /// Cancels all in-flight git fetches on shutdown.
    pub(super) fn cancel_git_fetches(&self) {
        for stop in lock(&self.active_git_stops).iter() {
            stop.stop();
        }
    }

    /// Sweeps leftover git staging folders when no fetch is currently running.
    pub(super) fn sweep_git_if_idle(&self, data_root: &Path) {
        if self.git_fetches_in_flight.load(Ordering::Acquire) == 0 {
            sweep_git_staging(data_root);
        }
    }

    /// Lists declared settings and their evaluated state for installed plugin `id`.
    pub fn plugin_settings(&self, id: &str) -> Result<Vec<PluginSettingItem>, Error> {
        let (settings_svc, _) = self.settings()?;
        let view = self.view();
        let entry = view.by_id(id).ok_or(Error::NotFound { what: "plugin" })?;
        if entry.state == PluginState::Loading || entry.is_scripts {
            return Ok(Vec::new());
        }
        let manifests = self.read.load();
        let Some(Ok(manifest)) = manifests.get(&folder_key(&entry.folder)) else {
            return Ok(Vec::new());
        };
        let snap = settings_svc.snapshot();
        let stored = snap.plugin_settings().get(id);
        let secrets = lock(&self.secrets).view(id);
        let eval =
            evaluate_plugin_settings(manifest, stored, secrets.as_ref(), self.secrets_enabled());
        Ok(eval.records)
    }

    /// Sets (or clears when `value` is empty) one non-secret setting for installed plugin `id`.
    pub fn plugin_setting_set(&self, id: &str, key: &str, value: &str) -> Result<(), Error> {
        let (settings_svc, wired) = self.settings()?;
        let view = self.view();
        let (plugin_index, entry) = view
            .entries()
            .iter()
            .enumerate()
            .find(|(_, e)| e.id == id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let manifests = self.read.load();
        let Some(Ok(manifest)) = manifests.get(&folder_key(&entry.folder)) else {
            return Err(Error::NotFound { what: "plugin" });
        };
        let (key_index, desc) = manifest
            .settings
            .iter()
            .enumerate()
            .find(|(_, s)| s.key == key)
            .ok_or(Error::NotFound { what: "setting" })?;
        if desc.kind == SettingKind::Secret {
            return Err(Error::InvalidArgument {
                what: "secret setting cannot be written to config.toml",
            });
        }
        let edit_val = if value.is_empty() {
            None
        } else {
            let (edit, json_val) = parse_setting_fragment(value)?;
            desc.accepts(&json_val)
                .map_err(|_| Error::InvalidArgument { what: "value" })?;
            Some(edit)
        };
        settings_svc.edit_plugin_setting(id, key, edit_val)?;
        info!(
            target: "flash::plugins",
            core_id = wired.core_id,
            plugin_index,
            key_index,
            cleared = value.is_empty(),
            "plugin setting updated"
        );
        self.apply_plugin_settings_for(id, false);
        Ok(())
    }

    /// Provides (or clears when `value` is empty) one secret setting in RAM for installed plugin `id`.
    pub fn plugin_secret_provide(&self, id: &str, key: &str, value: &str) -> Result<(), Error> {
        let (_, wired) = self.settings()?;
        let view = self.view();
        let (plugin_index, entry) = view
            .entries()
            .iter()
            .enumerate()
            .find(|(_, e)| e.id == id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let manifests = self.read.load();
        let Some(Ok(manifest)) = manifests.get(&folder_key(&entry.folder)) else {
            return Err(Error::NotFound { what: "plugin" });
        };
        let (key_index, desc) = manifest
            .settings
            .iter()
            .enumerate()
            .find(|(_, s)| s.key == key && s.kind == SettingKind::Secret)
            .ok_or(Error::NotFound { what: "secret" })?;
        if !value.is_empty() {
            desc.accepts(&JsonValue::String(value.to_owned()))
                .map_err(|_| Error::InvalidArgument { what: "secret" })?;
        }
        let declared_secrets: Vec<&str> = manifest
            .settings
            .iter()
            .filter(|s| s.kind == SettingKind::Secret)
            .map(|s| s.key.as_str())
            .collect();
        let stored_val = (!value.is_empty()).then(|| value.to_owned());
        let complete = lock(&self.secrets).provide(id, key, stored_val, &declared_secrets);
        info!(
            target: "flash::plugins",
            core_id = wired.core_id,
            plugin_index,
            key_index,
            provided = !value.is_empty(),
            complete,
            "plugin secret provided"
        );
        if complete {
            self.apply_plugin_settings_for(id, true);
        }
        Ok(())
    }

    /// Lists root entries for installed plugin or script folder `id`.
    pub fn plugin_entries(&self, id: &str) -> Result<Vec<PluginEntryItem>, Error> {
        let view = self.view();
        let entry = view
            .any_by_id(id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        if entry.state == PluginState::Loading {
            return Ok(Vec::new());
        }
        if entry.is_scripts {
            let items = view
                .script_rows()
                .iter()
                .filter(|s| s.folder_id == id)
                .map(|s| PluginEntryItem {
                    item_key: format!("plugins:{}", s.stable_id),
                    title: s.title.clone(),
                    keyword: s.keyword.clone(),
                    subtitle: s.subtitle.clone(),
                })
                .collect();
            return Ok(items);
        }
        Ok(vec![PluginEntryItem {
            item_key: format!("plugins:{}", entry.id),
            title: entry.name.clone(),
            keyword: entry.keyword.clone(),
            subtitle: entry.description.clone(),
        }])
    }

    /// Records the latest evaluated effective settings for every known manifest so a later
    /// `config.toml` reload can skip plugins whose effective settings did not change.
    pub(super) fn record_effective_settings(&self, manifests: &Manifests, eval: &EvalContext<'_>) {
        let mut last = lock(&self.last_effective_settings);
        for manifest in manifests.values().filter_map(|m| m.as_ref().ok()) {
            let stored = eval.stored_settings.get(&manifest.id);
            let secrets = eval.secrets.view(&manifest.id);
            let evaluated =
                evaluate_plugin_settings(manifest, stored, secrets.as_ref(), eval.secrets_enabled);
            let needs_setup = evaluated.first_missing_title.is_some();
            last.insert(
                manifest.id.clone(),
                ((*evaluated.effective.map).clone(), needs_setup),
            );
        }
    }

    /// Called when `[plugin_settings]` changed via a hand edit of `config.toml`.
    /// Only notifies plugins whose effective settings or setup state actually changed.
    pub(super) fn plugin_settings_reloaded(&self) {
        let Ok((settings_svc, _)) = self.settings() else {
            return;
        };
        let snap = settings_svc.snapshot();
        let manifests = self.read.load();
        let entries: Vec<(String, String)> = self
            .view()
            .entries()
            .iter()
            .filter(|e| !e.is_scripts && !e.id.is_empty())
            .map(|e| (e.id.clone(), e.folder.clone()))
            .collect();
        // Evaluated before `last_effective_settings` is taken: `sync_host` holds `secrets` while it
        // records into that map, so reading secrets under it would invert the order and deadlock
        // against a running load.
        let evaluated: Vec<_> = entries
            .into_iter()
            .filter_map(|(id, folder)| {
                let key = folder_key(&folder);
                let Some(Ok(manifest)) = manifests.get(&key) else {
                    return None;
                };
                let stored = snap.plugin_settings().get(&id);
                let secrets = lock(&self.secrets).view(&id);
                let eval = evaluate_plugin_settings(
                    manifest,
                    stored,
                    secrets.as_ref(),
                    self.secrets_enabled(),
                );
                let needs_setup = eval.first_missing_title.is_some();
                Some((id, key, eval.effective.map, needs_setup))
            })
            .collect();
        // A plugin removed since the evaluation has already dropped its record; a missing record
        // would otherwise read as changed and send the removed plugin its settings.
        let current = self.read.load();
        let changed_ids: Vec<String> = {
            let last = lock(&self.last_effective_settings);
            evaluated
                .into_iter()
                .filter(|(_, key, _, _)| matches!(current.get(key), Some(Ok(_))))
                .filter(|(id, _, map, needs_setup)| {
                    !last.get(id).is_some_and(|(prev_map, prev_setup)| {
                        prev_map == map.as_ref() && prev_setup == needs_setup
                    })
                })
                .map(|(id, _, _, _)| id)
                .collect()
        };
        for id in changed_ids {
            self.apply_plugin_settings_for(&id, false);
        }
    }

    /// Called by the host's prep thread when a plugin declaring secrets is about to spawn.
    pub(super) fn notify_secrets_wanted(&self, plugin: &str) {
        if let Some(wired) = self.wired.get() {
            wired
                .search
                .post(Notice::PluginSecretsWanted(plugin.to_owned()));
        }
    }

    fn apply_plugin_settings_for(&self, id: &str, is_secrets_answer: bool) {
        let Ok((settings_svc, wired)) = self.settings() else {
            return;
        };
        let view = self.view();
        let Some(entry) = view.by_id(id) else {
            return;
        };
        let manifests = self.read.load();
        let Some(Ok(manifest)) = manifests.get(&folder_key(&entry.folder)) else {
            return;
        };
        let snap = settings_svc.snapshot();
        let stored = snap.plugin_settings().get(id);
        let secrets = lock(&self.secrets).view(id);
        let eval =
            evaluate_plugin_settings(manifest, stored, secrets.as_ref(), self.secrets_enabled());
        let needs_setup = eval.first_missing_title.is_some();
        lock(&self.last_effective_settings)
            .insert(id.to_owned(), ((*eval.effective.map).clone(), needs_setup));

        let was_needs_setup = entry.state == PluginState::NeedsSetup;
        if was_needs_setup != needs_setup
            && let Some(mut set) = self.try_set_state()
        {
            self.sync_host(&mut set);
        }
        if is_secrets_answer {
            wired.host.secrets_provided(
                id,
                Arc::clone(&eval.effective.map),
                eval.secret_values,
                needs_setup,
            );
        } else {
            wired
                .host
                .settings_changed(id, Arc::clone(&eval.effective.map), eval.secret_values);
        }
        self.refresh();
        if !needs_setup {
            // If this plugin's scope is currently active, re-ask the current text so rows update.
            let query_no = wired.search.reserve_query_no();
            wired.host.refresh(id, query_no);
        }
    }
}

/// The dangling-shortcut counts follow the installed set: an alias or hotkey of a removed
/// plugin dangles.
pub(super) fn recount_dangling(wired: &super::service::Wired) {
    if let Some(dangling) = wired.dangling.upgrade() {
        dangling.recount();
    }
}

/// `<data>/plugins/data`, where each plugin gets its working directory.
#[must_use]
pub fn data_root(data_dir: &Path) -> PathBuf {
    data_dir.join("plugins").join("data")
}

/// `<data>/plugins/state`, where each plugin's `storage` and `cache` stores live.
#[must_use]
pub fn state_root(data_dir: &Path) -> PathBuf {
    data_dir.join("plugins").join("state")
}

/// `<data>/plugins/box`, where each sandboxed plugin's compiled code cache lives.
#[must_use]
pub fn box_root(data_dir: &Path) -> PathBuf {
    data_dir.join("plugins").join("box")
}
