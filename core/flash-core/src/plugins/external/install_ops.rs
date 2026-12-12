//! External plugin installation, script registration, removal, enable/disable, and config edits.

//!
//! Lock order: the install/remove lock (`set`), then the publish lock, then the host's own. The
//! rows-slot map is a leaf. No lock is held across a manifest read or a hash, so a plugin folder
//! on a dead volume blocks only the call that reads it.

use std::path::Path;
use std::sync::Arc;

use flash_plugin_check::{ScriptMode, check_script_folder, script_folder_id};
use flash_plugin_host::ScriptOutcome;
use flash_plugin_host::manifest_io::ManifestProblem;
use tracing::{debug, warn};

use super::config::{MAX_PLUGINS, folder_key, folder_ok};
use super::git::is_flash_git_folder;
use super::hash::HashRefusal;
use super::installed::{ScriptRowEntry, THIS_OS};
use super::rows::RowsSlot;
use super::scripts::format_script_outcome;
use crate::action::Action;
use crate::error::Error;
use crate::notice::Notice;

use super::service::{ExternalPlugins, SetState, Wired, data_folder_name};
use super::trust_service::{box_root, data_root, recount_dangling, state_root};
use crate::sync::lock;

impl ExternalPlugins {
    /// Installs `folder`: reads and checks its plugin.json, hashes it (blocking), then pins the
    /// hash in config.toml. Installing a folder again pins its current hash.
    pub fn install(&self, folder: &str) -> Result<(), Error> {
        self.install_plugin_entry(folder, false)
    }

    /// Installs a sandboxed box plugin folder `folder`: checks `plugin.json` and `plugin.wasm`,
    /// hashes the folder (blocking), and pins it under `[plugins] box`.
    pub fn install_box(&self, folder: &str) -> Result<(), Error> {
        self.install_plugin_entry(folder, true)
    }

    fn install_plugin_entry(&self, folder: &str, is_box: bool) -> Result<(), Error> {
        let folder = folder.trim_end_matches(std::path::is_separator);
        if !folder_ok(folder) {
            return Err(Error::InvalidArgument { what: "folder" });
        }
        let manifest_read = if is_box {
            self.manifests.read_box(Path::new(folder))
        } else {
            self.manifests.read(Path::new(folder))
        };
        let manifest = manifest_read.map_err(|problem| match problem {
            ManifestProblem::Missing => Error::NotFound {
                what: "plugin.json",
            },
            ManifestProblem::Invalid(field) => Error::PluginRefused { reason: field },
            ManifestProblem::NeedsNewerFlash(api) => Error::PluginRefused {
                reason: format!("api: {api} needs a newer version of Flash"),
            },
        })?;
        if !manifest.supports_os(THIS_OS) {
            return Err(Error::PluginRefused {
                reason: THIS_OS.other_os_message().to_owned(),
            });
        }
        let pin = self
            .pins
            .pin(Path::new(folder))
            .map_err(|refusal| match refusal {
                HashRefusal::Unreadable => Error::Io {
                    context: "hashing the plugin folder",
                    source: std::io::Error::other(refusal.words()),
                },
                other => Error::PluginRefused {
                    reason: other.words().to_owned(),
                },
            })?;
        let (settings, wired) = self.settings()?;
        let mut set = self.set_state();
        self.refuse_conflicts(&set, folder, &manifest)?;
        let map_key = if is_box { "box" } else { "local" };
        settings.edit_section(super::config::PLUGINS_SCHEMA.section, map_key, |table| {
            let map = folder_map(table, map_key)?;
            let existing = map
                .iter()
                .map(|(k, _)| k.to_owned())
                .find(|k| folder_key(k) == folder_key(folder));
            if let Some(existing) = existing {
                map.remove(&existing);
            }
            map.insert(folder, toml_edit::value(pin.as_str()));
            Ok(true)
        })?;
        set.newer_read(folder_key(folder), Ok(Arc::new(manifest)));
        self.sync_host(&mut set);
        self.refresh();
        drop(set);
        recount_dangling(wired);
        Ok(())
    }

    /// Installs a script command folder `folder` (absolute): checks script headers, hashes the
    /// folder, and pins it under `[plugins] scripts`.
    pub fn install_scripts(&self, folder: &str) -> Result<(), Error> {
        let folder = folder.trim_end_matches(std::path::is_separator);
        if !folder_ok(folder) {
            return Err(Error::InvalidArgument { what: "folder" });
        }
        let path = Path::new(folder);
        if path.join("plugin.json").exists() {
            return Err(Error::PluginRefused {
                reason: "this folder is a plugin; install it as one".to_owned(),
            });
        }
        let report = check_script_folder(path, false).map_err(|source| Error::Io {
            context: "reading the script folder",
            source,
        })?;
        if report.candidate_count == 0 {
            return Err(Error::NotFound {
                what: "script command",
            });
        }
        let pin = self.pins.pin(path).map_err(|refusal| match refusal {
            HashRefusal::Unreadable => Error::Io {
                context: "hashing the script folder",
                source: std::io::Error::other(refusal.words()),
            },
            other => Error::PluginRefused {
                reason: other.words().to_owned(),
            },
        })?;
        let id = script_folder_id(path);
        let (settings, wired) = self.settings()?;
        let mut set = self.set_state();
        self.refuse_script_conflicts(&set, folder, &id)?;
        settings.edit_section(super::config::PLUGINS_SCHEMA.section, "scripts", |table| {
            let map = folder_map(table, "scripts")?;
            let existing = map
                .iter()
                .map(|(k, _)| k.to_owned())
                .find(|k| folder_key(k) == folder_key(folder));
            if let Some(existing) = existing {
                map.remove(&existing);
            }
            map.insert(folder, toml_edit::value(pin.as_str()));
            Ok(true)
        })?;
        set.script_changed.remove(&id);
        set.newer_script_read(folder_key(folder), Ok(Arc::new(report)));
        self.sync_host(&mut set);
        self.refresh();
        drop(set);
        recount_dangling(wired);
        Ok(())
    }

    fn refuse_script_conflicts(&self, set: &SetState, folder: &str, id: &str) -> Result<(), Error> {
        let config = self.config.load();
        let other_scripts: Vec<&str> = config
            .scripts
            .iter()
            .map(|(f, _)| f.as_str())
            .filter(|f| folder_key(f) != folder_key(folder))
            .collect();
        if config.local.len() + config.box_plugins.len() + other_scripts.len() >= MAX_PLUGINS {
            return Err(Error::PluginRefused {
                reason: "more than 64 plugins".to_owned(),
            });
        }
        for (plugin_folder, _) in config.local.iter().chain(config.box_plugins.iter()) {
            if let Some(Ok(m)) = set.manifests.get(&folder_key(plugin_folder))
                && m.id == id
            {
                return Err(Error::PluginRefused {
                    reason: "id: another installed plugin has it".to_owned(),
                });
            }
        }
        for other in other_scripts {
            if script_folder_id(Path::new(other)) == id {
                return Err(Error::PluginRefused {
                    reason: "id: another installed script folder has it".to_owned(),
                });
            }
        }
        Ok(())
    }

    fn refuse_conflicts(
        &self,
        set: &SetState,
        folder: &str,
        manifest: &flash_plugin_protocol::manifest::Manifest,
    ) -> Result<(), Error> {
        let config = self.config.load();
        let others: Vec<&str> = config
            .local
            .iter()
            .chain(config.box_plugins.iter())
            .map(|(f, _)| f.as_str())
            .filter(|f| folder_key(f) != folder_key(folder))
            .collect();
        if others.len() + config.scripts.len() >= MAX_PLUGINS {
            return Err(Error::PluginRefused {
                reason: "more than 64 plugins".to_owned(),
            });
        }
        let keyword = manifest.keyword.as_deref().map(flash_search::fold);
        for other in others {
            let Some(Ok(theirs)) = set.manifests.get(&folder_key(other)) else {
                continue;
            };
            if theirs.id == manifest.id {
                return Err(Error::PluginRefused {
                    reason: "id: another installed plugin has it".to_owned(),
                });
            }
            let their_keyword = theirs.keyword.as_deref().map(flash_search::fold);
            if keyword.is_some() && keyword == their_keyword {
                return Err(Error::PluginRefused {
                    reason: "keyword: another installed plugin has it".to_owned(),
                });
            }
        }
        for (script_folder, _) in &config.scripts {
            if script_folder_id(Path::new(script_folder)) == manifest.id {
                return Err(Error::PluginRefused {
                    reason: "id: another installed script folder has it".to_owned(),
                });
            }
            if let Some(ref kw) = keyword
                && let Some(Ok(report)) = set.script_folders.get(&folder_key(script_folder))
                && report.commands.iter().any(|c| {
                    c.header
                        .keyword
                        .as_deref()
                        .map(flash_search::fold)
                        .as_deref()
                        == Some(kw.as_str())
                })
            {
                return Err(Error::PluginRefused {
                    reason: "keyword: an installed script command has it".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// The folder and config map key (`local`, `box`, or `scripts`) of `id`.
    fn folder_of(&self, set: &SetState, id: &str) -> Option<(String, &'static str)> {
        let config = self.config.load();
        if let Some((folder, _)) = config.local.iter().find(|(folder, _)| {
            matches!(set.manifests.get(&folder_key(folder)), Some(Ok(m)) if m.id == id)
        }) {
            return Some((folder.clone(), "local"));
        }
        if let Some((folder, _)) = config.box_plugins.iter().find(|(folder, _)| {
            matches!(set.manifests.get(&folder_key(folder)), Some(Ok(m)) if m.id == id)
        }) {
            return Some((folder.clone(), "box"));
        }
        if config.store.iter().any(|(sid, _)| sid == id) {
            return Some((id.to_owned(), "store"));
        }
        config
            .scripts
            .iter()
            .find(|(folder, _)| script_folder_id(Path::new(folder)) == id)
            .map(|(folder, _)| (folder.clone(), "scripts"))
    }

    /// Removes the plugin or script folder `id` from `[plugins]` and stops it; its own folder is
    /// never touched, and its data folder goes once its process is reaped.
    pub fn remove(&self, id: &str) -> Result<(), Error> {
        let (settings, wired) = self.settings()?;
        let mut set = self.set_state();
        let (folder, map_key) = self
            .folder_of(&set, id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let oauth_spec = self.oauth_grant_spec_current(id);
        settings.remove_plugin_entry(map_key, &folder, id)?;
        self.menus.clear_plugin(id, &wired.data_dir);
        self.command_meta.clear_plugin(id);
        self.images.clear_plugin(id);
        self.forget_replies(id);
        wired.host.set_input(id, None);
        lock(&self.secrets).remove_plugin(id);
        lock(&self.last_effective_settings).remove(id);
        if map_key == "scripts" {
            set.forget_scripts(&folder_key(&folder), id);
        } else {
            set.forget(&folder_key(&folder));
        }
        self.sync_host(&mut set);
        if !set.given.iter().any(|g| g.id == id)
            && !set.given_scripts.iter().any(|g| g.id == id)
            && !set.awaiting_reap.contains_key(id)
        {
            self.delete_data_folder(wired, &set, id);
        }
        self.refresh();
        drop(set);
        if let (Some(oauth), Some(spec)) = (self.oauth.get(), oauth_spec) {
            oauth.remove_blocking(&spec);
        }
        recount_dangling(wired);
        Ok(())
    }

    /// Turns the plugin or script folder `id` on or off.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), Error> {
        let (settings, wired) = self.settings()?;
        let mut set = self.set_state();
        let (_, map_key) = self
            .folder_of(&set, id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let is_disabled = self.config.load().is_disabled(id);
        if is_disabled == enabled {
            settings.edit_section(super::config::PLUGINS_SCHEMA.section, "disabled", |table| {
                if !table.contains_key("disabled") {
                    table.insert(
                        "disabled",
                        toml_edit::Item::Value(toml_edit::Array::new().into()),
                    );
                }
                let list = table
                    .get_mut("disabled")
                    .and_then(toml_edit::Item::as_array_mut)
                    .ok_or_else(|| Error::Internal {
                        message: "plugins.disabled is not an array".to_owned(),
                    })?;
                if enabled {
                    list.retain(|v| v.as_str() != Some(id));
                } else {
                    list.push(id);
                }
                Ok(true)
            })?;
        }
        self.sync_host(&mut set);
        if map_key != "scripts" {
            wired.host.set_enabled(id, enabled);
        }
        if !enabled {
            self.images.clear_plugin(id);
            self.forget_replies(id);
        }
        self.refresh();
        Ok(())
    }

    /// Queues a one-shot script command with up to 3 positional arguments; never blocks.
    pub(super) fn run_script_args(&self, folder_id: &str, file: &str, arguments: &[String]) {
        if let Some(wired) = self.wired.get() {
            wired.host.run_script_args(folder_id, file, arguments);
        }
    }

    /// Handles activating a script whose folder is not READY.
    pub(super) fn script_not_ready(&self, script: &ScriptRowEntry) -> Action {
        if script.mode == ScriptMode::Compact {
            if let Some(wired) = self.wired.get() {
                wired.search.post(Notice::PluginAction {
                    plugin: script.folder_id.clone(),
                    action: Action::ShowMessage(script.state_detail.clone()),
                    origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
                });
            }
            Action::Pending
        } else {
            Action::None
        }
    }

    /// Handles the completion of a one-shot script run from the host.
    pub(super) fn script_finished(&self, plugin: &str, file: &str, outcome: &ScriptOutcome) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        let outcome_kind = match outcome {
            ScriptOutcome::Exited { code: 0, .. } => "ok",
            ScriptOutcome::Exited { .. } => "failed",
            ScriptOutcome::TimedOut => "timed_out",
            ScriptOutcome::Changed => "changed",
            ScriptOutcome::NotStarted(_) => "not_started",
            ScriptOutcome::Busy => "busy",
        };
        debug!(
            target: "flash::plugins",
            core_id = wired.core_id,
            outcome = outcome_kind,
            "script command finished"
        );
        if *outcome == ScriptOutcome::Changed {
            let mut set = self.set_state();
            set.script_changed.insert(plugin.to_owned());
            self.sync_host(&mut set);
            drop(set);
            self.refresh();
        }
        let stable_id = format!("{plugin}#{file}");
        let script_meta = self
            .view()
            .script_by_id(&stable_id)
            .map(|s| (s.mode, s.title.clone()));
        match script_meta {
            Some((ScriptMode::FullOutput, title)) if self.views_enabled() => {
                self.push_script_output_page(plugin, file, &title, outcome);
            }
            Some((ScriptMode::Inline, _)) => {
                let now_ms = self.clock.get().map_or(1, |c| c.now_ms());
                self.inline_cache.record(&stable_id, outcome, now_ms);
                wired.search.mark_stale();
            }
            Some((ScriptMode::Compact | ScriptMode::FullOutput, _)) => {
                wired.search.post(Notice::PluginAction {
                    plugin: plugin.to_owned(),
                    action: Action::ShowMessage(format_script_outcome(outcome)),
                    origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
                });
            }
            _ => {}
        }
    }

    /// A process of `id` was reaped: its data folder goes when the plugin is no longer installed
    /// and no other process of it waits for its reap.
    pub(super) fn reaped(&self, id: &str) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        let mut set = self.set_state();
        if let Some(waiting) = set.awaiting_reap.get_mut(id) {
            *waiting -= 1;
            if *waiting == 0 {
                set.awaiting_reap.remove(id);
            }
        }
        self.delete_data_folder(wired, &set, id);
    }

    /// Deletes the data folder of `id` when it is not installed and no process of it is unreaped;
    /// under the install/remove lock, so a quick reinstall either waits or makes it skip.
    pub(super) fn delete_data_folder(&self, wired: &Wired, set: &SetState, id: &str) {
        let config = self.config.load();
        let installed = set
            .manifests
            .values()
            .any(|m| matches!(m, Ok(m) if m.id == id))
            || config
                .scripts
                .iter()
                .any(|(f, _)| script_folder_id(Path::new(f)) == id);
        if installed || set.awaiting_reap.contains_key(id) || self.loader.is_stopped() {
            return;
        }
        let name = data_folder_name(id);
        for root in [
            data_root(&wired.data_dir),
            state_root(&wired.data_dir),
            box_root(&wired.data_dir),
        ] {
            let folder = root.join(&name);
            match std::fs::remove_dir_all(&folder) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    warn!(target: "flash::plugins", core_id = wired.core_id, kind = ?err.kind(), "a plugin data folder was not deleted");
                }
            }
        }
        let git_folder = wired.data_dir.join("plugins").join("git").join(&name);
        if is_flash_git_folder(&wired.data_dir, &git_folder) {
            match std::fs::remove_dir_all(&git_folder) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    warn!(target: "flash::plugins", core_id = wired.core_id, kind = ?err.kind(), "a plugin git folder was not deleted");
                }
            }
        }
    }

    /// Deletes every data, state, and box cache folder whose plugin is not installed, when every
    /// installed entry's manifest was read; one that is unknown right now never loses its data.
    pub(super) fn sweep_orphans(&self, wired: &Wired, set: &SetState) {
        let config = self.config.load();
        let all_read = config
            .local
            .iter()
            .chain(config.box_plugins.iter())
            .all(|(folder, _)| matches!(set.manifests.get(&folder_key(folder)), Some(Ok(_))));
        if !all_read {
            return;
        }
        for root in [
            data_root(&wired.data_dir),
            state_root(&wired.data_dir),
            box_root(&wired.data_dir),
        ] {
            let Ok(dir) = std::fs::read_dir(root) else {
                continue;
            };
            for entry in dir.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let id = name.replacen('_', "/", 1);
                self.delete_data_folder(wired, set, &id);
            }
        }
        self.sweep_git_if_idle(&wired.data_dir);
    }

    /// Records the host's state change in the view.
    pub(super) fn states_changed(&self) {
        self.refresh();
    }

    /// A prep re-read the plugin's manifest and it differs: the set takes the new one.
    pub(super) fn manifest_changed(
        &self,
        id: &str,
        manifest: Arc<flash_plugin_protocol::manifest::Manifest>,
    ) {
        let mut set = self.set_state();
        // By the host's own set: a loader read in between may have found the file half written
        // and left no manifest with this id.
        let Some(folder) = set
            .given
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.folder.to_string_lossy().into_owned())
        else {
            return;
        };
        set.newer_read(folder_key(&folder), Ok(manifest));
        self.sync_host(&mut set);
        self.refresh();
    }

    /// The rows slot of `id`, while it is installed.
    pub(super) fn slot(&self, id: &str) -> Option<Arc<RowsSlot>> {
        lock(&self.slots).get(id).cloned()
    }

    /// Drops what `id`'s replies left behind, its rows and its pages, so a plugin installed or
    /// turned on again starts from nothing it asked for before, such as a wider query.
    fn forget_replies(&self, id: &str) {
        if let Some(slot) = self.slot(id) {
            slot.clear();
        }
        let _ = self.page_close(id, 0);
    }
}

fn folder_map<'a>(
    table: &'a mut dyn toml_edit::TableLike,
    key: &str,
) -> Result<&'a mut dyn toml_edit::TableLike, Error> {
    if !table.contains_key(key) {
        table.insert(
            key,
            toml_edit::Item::Value(toml_edit::InlineTable::new().into()),
        );
    }
    table
        .get_mut(key)
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or_else(|| Error::Internal {
            message: format!("plugins.{key} is not a table"),
        })
}
