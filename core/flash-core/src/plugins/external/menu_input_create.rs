//! Menu-bar items, invoke-time input grants, Create Plugin scaffolding, and dev hot reload on
//! [`ExternalPlugins`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flash_plugin_host::PluginInput;
use flash_plugin_protocol::commands::split_plugin_command;
use flash_plugin_protocol::menu::{CheckedMenuBar, InputSource, MenuReason};
use flash_plugin_scaffold::{
    ScaffoldError, ScaffoldRequest, default_keyword, scaffold_plugin, slug,
};
use tracing::info;

use crate::abi::{PluginMenuItem, PluginState};
use crate::action::{Action, is_line_field};
use crate::error::Error;
use crate::notice::Notice;
use crate::plugins::projects::sources::{ACTIVE_SOURCES, SourceSpec};
use crate::row_actions::THIS_OS;

use super::approval::{APPROVAL_FORMAT, ApprovalRecord, write_approval};
use super::config::{MAX_DEV_FOLDERS, MAX_MENU_BAR_ITEMS, PLUGINS_SCHEMA, folder_key, folder_ok};
use super::menu::{MenuActivation, finalize_menu_activation};
use super::service::{ExternalPlugins, lock};

const DEFAULT_CREATE_DIR_1: &str = "Developer";
const DEFAULT_CREATE_DIR_2: &str = "Flash Plugins";

impl ExternalPlugins {
    /// True when the embedding app opted into plugin menu-bar / tray items.
    #[must_use]
    pub fn menu_bar_enabled(&self) -> bool {
        self.menu_bar_enabled.load(Ordering::Acquire)
    }

    /// True when the embedding app opted into Create Plugin.
    #[must_use]
    pub fn create_plugin_enabled(&self) -> bool {
        self.create_plugin_enabled.load(Ordering::Acquire)
    }

    /// Returns `(plugin_id, title, subtitle)` summaries for all installed non-script plugins,
    /// preferring live menu-bar status snapshots when available.
    #[must_use]
    pub fn widget_summaries(&self) -> Vec<(String, String, String)> {
        let view = self.view();
        let mut out = Vec::with_capacity(view.entries.len());
        for entry in &view.entries {
            if entry.is_scripts
                || entry.id.is_empty()
                || matches!(entry.state, PluginState::Duplicate | PluginState::OtherOs)
            {
                continue;
            }
            let display_name = if entry.name.trim().is_empty() {
                entry.id.as_str()
            } else {
                entry.name.trim()
            };
            if let Some((head, detail)) = self.menus.latest_summary(&entry.id) {
                let title = if head.is_empty() {
                    display_name.to_owned()
                } else {
                    format!("{display_name} \u{00b7} {head}")
                };
                let subtitle = if !detail.is_empty() {
                    detail
                } else if !entry.description.trim().is_empty() {
                    entry.description.trim().to_owned()
                } else {
                    "Live plugin".to_owned()
                };
                out.push((entry.id.clone(), title, subtitle));
                continue;
            }
            let subtitle = if entry.state == PluginState::Ready {
                if entry.description.trim().is_empty() {
                    "Ready".to_owned()
                } else {
                    entry.description.trim().to_owned()
                }
            } else if !entry.detail.trim().is_empty() {
                entry.detail.trim().to_owned()
            } else {
                "Installed plugin".to_owned()
            };
            out.push((entry.id.clone(), display_name.to_owned(), subtitle));
        }
        out
    }

    /// True when developer mode (plugin output) is currently on.
    #[must_use]
    pub fn is_developer_mode(&self) -> bool {
        self.output_on.load(Ordering::Acquire)
    }

    /// Called by `Events::menu` on a host thread when a checked `menuBar` reply arrives.
    pub(super) fn on_menu_received(&self, plugin: &str, menu: &Arc<CheckedMenuBar>) {
        if !self.menu_bar_enabled() {
            return;
        }
        let Some(wired) = self.wired.get() else {
            return;
        };
        let is_box = self.view().by_id(plugin).is_some_and(|e| e.is_box);
        let answered_ms = self
            .clock
            .get()
            .map_or(0, |c| u64::try_from(c.now_ms().max(0)).unwrap_or(0));
        let _ = self
            .menus
            .record(plugin, menu, &wired.data_dir, answered_ms, is_box);
        wired
            .search
            .post(Notice::PluginMenuChanged(plugin.to_owned()));
    }

    /// Restores persisted `menu.json` snapshots for enabled menu-bar plugins during load without
    /// spawning any plugin process.
    pub(super) fn restore_enabled_menus(&self) {
        if !self.menu_bar_enabled() {
            return;
        }
        let Some(wired) = self.wired.get() else {
            return;
        };
        let view = self.view();
        for entry in view.entries() {
            if entry.has_menu_bar
                && entry.menu_bar_on
                && entry.state != PluginState::Off
                && !self.menus.has_snapshot(&entry.id)
            {
                let _ = self
                    .menus
                    .restore_from_disk(&entry.id, &wired.data_dir, entry.is_box);
                wired
                    .search
                    .post(Notice::PluginMenuChanged(entry.id.clone()));
            }
        }
    }

    /// Builds the `FLASH_LIST_KIND_PLUGIN_MENU` records for `plugin_id`.
    /// Returns an empty list when the item is off or hidden.
    pub fn plugin_menu(&self, plugin_id: &str) -> Result<Vec<PluginMenuItem>, Error> {
        if !self.menu_bar_enabled() {
            return Err(Error::InvalidArgument {
                what: "plugin menu bar is not enabled on this core",
            });
        }
        let view = self.view();
        let entry = view
            .by_id(plugin_id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        if !entry.has_menu_bar || !entry.menu_bar_on || entry.state == PluginState::Off {
            return Ok(Vec::new());
        }
        // Keep head.icon_path empty when no template menuBar.icon is declared so the app can fall
        // back to the full-color plugin icon with isTemplate = false.
        let icon = entry.menu_bar_icon_path.as_str();
        Ok(self.menus.build_records(
            &entry.id,
            &entry.name,
            entry.state,
            &entry.detail,
            icon,
            THIS_OS,
        ))
    }

    /// Activates one record of `plugin_id`'s menu snapshot.
    pub fn plugin_menu_activate(
        &self,
        plugin_id: &str,
        snapshot: u32,
        index: u32,
    ) -> Result<Action, Error> {
        if !self.menu_bar_enabled() {
            return Err(Error::InvalidArgument {
                what: "plugin menu bar is not enabled on this core",
            });
        }
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let view = self.view();
        let entry = view
            .by_id(plugin_id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        if !entry.has_menu_bar || !entry.menu_bar_on {
            return Err(Error::NotFound {
                what: "plugin menu item",
            });
        }
        let resolved = self
            .menus
            .resolve_activation(&entry.id, entry.state, snapshot, index)?;
        match finalize_menu_activation(&entry.id, resolved) {
            MenuActivation::Action(action) => Ok(action),
            MenuActivation::SetQuery(text) => {
                Ok(Action::OpenPlugin(format!("{}\n{text}", entry.id)))
            }
            MenuActivation::Run { id, data } => {
                wired.host.run_menu_action(&entry.id, &id, data);
                Ok(Action::Pending)
            }
            MenuActivation::Refresh => {
                wired.host.menu_refresh(&entry.id, MenuReason::Open);
                Ok(Action::None)
            }
            MenuActivation::Hide => {
                self.plugin_menu_set_enabled(&entry.id, false)?;
                Ok(Action::None)
            }
        }
    }

    /// Triggered by `NSMenuDelegate.menuWillOpen`: asks the host for a fresh menu at most once
    /// every 10 seconds per plugin. Never blocks.
    pub fn plugin_menu_opened(&self, plugin_id: &str) -> Result<(), Error> {
        let (plugin_id, _) = split_plugin_command(plugin_id);
        if !self.menu_bar_enabled() {
            return Err(Error::InvalidArgument {
                what: "plugin menu bar is not enabled on this core",
            });
        }
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let view = self.view();
        let Some(entry) = view.by_id(plugin_id) else {
            return Err(Error::NotFound { what: "plugin" });
        };
        if !entry.has_menu_bar || !entry.menu_bar_on || entry.state != PluginState::Ready {
            return Ok(());
        }
        let now_ms = self
            .clock
            .get()
            .map_or(0, |c| u64::try_from(c.now_ms().max(0)).unwrap_or(0));
        if self
            .menus
            .allow_open_refresh(&entry.id, Duration::from_millis(now_ms))
        {
            wired.host.menu_refresh(&entry.id, MenuReason::Open);
        }
        Ok(())
    }

    /// Turns `plugin_id`'s menu-bar / tray item on or off in `[plugins] menu_bar`.
    pub fn plugin_menu_set_enabled(&self, plugin_id: &str, enabled: bool) -> Result<(), Error> {
        let (plugin_id, _) = split_plugin_command(plugin_id);
        if !self.menu_bar_enabled() {
            return Err(Error::InvalidArgument {
                what: "plugin menu bar is not enabled on this core",
            });
        }
        let (settings, wired) = self.settings()?;
        let mut set = self.set_state();
        let entry = self
            .view()
            .by_id(plugin_id)
            .cloned()
            .ok_or(Error::NotFound { what: "plugin" })?;
        if enabled && !entry.has_menu_bar {
            return Err(Error::InvalidArgument {
                what: "this plugin does not declare a menu-bar item",
            });
        }
        let cfg = self.config.load();
        let currently_on = cfg.is_menu_bar_on(plugin_id);
        if enabled && !currently_on && cfg.menu_bar.len() >= MAX_MENU_BAR_ITEMS {
            return Err(Error::InvalidArgument {
                what: "8 plugins already show a menu-bar item",
            });
        }
        if currently_on != enabled {
            settings.edit_section(PLUGINS_SCHEMA.section, "menu_bar", |table| {
                edit_string_list(table, "menu_bar", plugin_id, enabled)
            })?;
        }
        if !enabled {
            self.menus.clear_plugin(plugin_id, &wired.data_dir);
        } else if !self.menus.has_snapshot(plugin_id) {
            let restored = self
                .menus
                .restore_from_disk(plugin_id, &wired.data_dir, entry.is_box);
            if !restored {
                wired.host.menu_refresh(plugin_id, MenuReason::Enable);
            }
        }
        self.sync_host(&mut set);
        self.refresh();
        drop(set);
        wired
            .search
            .post(Notice::PluginMenuChanged(plugin_id.to_owned()));
        Ok(())
    }

    /// Validates that `plugin_id` is installed, declares `source`, and is listed in `[plugins] input`.
    pub fn validate_plugin_input(&self, plugin_id: &str, source: InputSource) -> Result<(), Error> {
        let (plugin_id, _) = split_plugin_command(plugin_id);
        let view = self.view();
        let entry = view
            .by_id(plugin_id)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let declares = match source {
            InputSource::Selection => entry.input_selection,
            InputSource::Clipboard => entry.input_clipboard,
        };
        if !declares || !entry.input_allowed {
            return Err(Error::InvalidArgument {
                what: "input is not allowed for this plugin",
            });
        }
        Ok(())
    }

    /// Forwards an invoke-time input update or clear to the plugin host.
    pub fn set_host_input(&self, plugin_id: &str, input: Option<Arc<PluginInput>>) {
        let (plugin_id, _) = split_plugin_command(plugin_id);
        {
            let mut map = lock(&self.last_input_source);
            match &input {
                Some(inp) => {
                    map.insert(plugin_id.to_owned(), inp.source);
                }
                None => {
                    map.remove(plugin_id);
                }
            }
        }
        if let Some(wired) = self.wired.get() {
            wired.host.set_input(plugin_id, input);
        }
    }

    /// Grants or revokes `[plugins] input` for `plugin_id`.
    pub fn plugin_input_allow(&self, plugin_id: &str, allowed: bool) -> Result<(), Error> {
        let (plugin_id, _) = split_plugin_command(plugin_id);
        let (settings, _wired) = self.settings()?;
        let mut set = self.set_state();
        if self.view().by_id(plugin_id).is_none() {
            return Err(Error::NotFound { what: "plugin" });
        }
        let currently = self.config.load().is_input_allowed(plugin_id);
        if currently != allowed {
            settings.edit_section(PLUGINS_SCHEMA.section, "input", |table| {
                edit_string_list(table, "input", plugin_id, allowed)
            })?;
        }
        if !allowed {
            self.set_host_input(plugin_id, None);
        }
        self.sync_host(&mut set);
        self.refresh();
        Ok(())
    }

    /// Grants `[plugins] input` if the newly approved manifest declares `permissions.input`.
    pub(super) fn grant_input_if_declared(&self, plugin_id: &str, manifest_json: &str) {
        let declares_input =
            serde_json::from_str::<flash_plugin_protocol::manifest::Manifest>(manifest_json)
                .ok()
                .and_then(|m| m.permissions)
                .is_some_and(|p| !p.input.is_empty());
        if !declares_input {
            return;
        }
        if let Ok((settings, _)) = self.settings() {
            let _ = settings.edit_section(PLUGINS_SCHEMA.section, "input", |table| {
                edit_string_list(table, "input", plugin_id, true)
            });
        }
    }

    /// Creates a new plugin folder from `template_id` and `name`, pins and approves it, adds it
    /// to `[plugins] dev`, grants `input` if the template declares it, and returns the editor
    /// open action (`OpenInApp` or `RevealFile`).
    pub fn plugin_create(
        &self,
        template_id: &str,
        name: &str,
        installed_apps_by_id: &HashMap<String, String>,
        integrations_enabled: bool,
        home_dir: Option<&Path>,
    ) -> Result<Action, Error> {
        if !self.create_plugin_enabled() {
            return Err(Error::InvalidArgument {
                what: "Create Plugin is not enabled on this core",
            });
        }
        if !self.is_developer_mode() {
            return Err(Error::InvalidArgument {
                what: "Turn on Developer Mode in Settings > Advanced first.",
            });
        }
        let (settings, wired) = self.settings()?;
        let cfg = self.config.load();
        if cfg.dev.len() >= MAX_DEV_FOLDERS {
            return Err(Error::InvalidArgument {
                what: "8 Create Plugin folders are already active.",
            });
        }

        let trimmed = name.trim();
        let slug_str = slug(trimmed);
        if trimmed.is_empty() {
            return Err(Error::InvalidArgument {
                what: "Type a name for the plugin first.",
            });
        }
        if slug_str.is_empty() {
            return Err(Error::InvalidArgument {
                what: "Use letters or digits in the name.",
            });
        }

        let author = if cfg.author.is_empty() {
            "local".to_owned()
        } else {
            cfg.author.clone()
        };
        let parent_dir = resolve_create_parent_dir(&cfg, home_dir)?;

        let candidate_kw = default_keyword(&slug_str);
        let kw_taken = self.keyword_is_taken(&candidate_kw);
        let keyword = (!kw_taken && !candidate_kw.is_empty()).then_some(candidate_kw.as_str());

        let out = scaffold_plugin(&ScaffoldRequest {
            template_id,
            name: trimmed,
            author: &author,
            keyword,
            parent_dir: &parent_dir,
        })
        .map_err(map_scaffold_error)?;

        let folder_str = out.folder.to_string_lossy().into_owned();

        let pin = self
            .pins
            .pin(&out.folder)
            .map_err(|e| Error::PluginRefused {
                reason: e.words().to_owned(),
            })?;
        let raw_manifest =
            std::fs::read_to_string(out.folder.join("plugin.json")).unwrap_or_default();

        self.install(&folder_str)?;
        let _ = write_approval(
            &wired.data_dir,
            &out.id,
            &ApprovalRecord {
                format: APPROVAL_FORMAT,
                hash: pin,
                kind: "local".to_owned(),
                manifest: raw_manifest,
                scripts: Vec::new(),
                source: None,
            },
        );
        settings.edit_section(PLUGINS_SCHEMA.section, "dev", |table| {
            edit_string_list(table, "dev", &folder_str, true)
        })?;
        if out.declares_input {
            settings.edit_section(PLUGINS_SCHEMA.section, "input", |table| {
                edit_string_list(table, "input", &out.id, true)
            })?;
        }

        let mut set = self.set_state();
        self.sync_host(&mut set);
        self.refresh();
        drop(set);

        let editor_pref = cfg.editor.clone();
        Ok(pick_editor_action(
            &folder_str,
            &editor_pref,
            installed_apps_by_id,
            integrations_enabled,
        ))
    }

    fn keyword_is_taken(&self, kw: &str) -> bool {
        if kw.is_empty() {
            return false;
        }
        let folded = flash_search::fold(kw);
        let view = self.view();
        view.entries().iter().any(|e| e.keyword_folded == folded)
            || view
                .script_rows()
                .iter()
                .any(|s| s.keyword_folded == folded)
    }

    /// Reconciles the dev watcher with the current developer mode and `[plugins] dev` folders.
    pub(super) fn sync_dev_watcher(self: &Arc<Self>) {
        if self.loader.is_stopped() || !self.is_developer_mode() {
            self.dev_watch.stop();
            return;
        }
        let cfg = self.config.load();
        let local_keys: HashSet<String> = cfg.local.iter().map(|(f, _)| folder_key(f)).collect();
        let folders: Vec<PathBuf> = cfg
            .dev
            .iter()
            .filter(|f| local_keys.contains(&folder_key(f)))
            .map(PathBuf::from)
            .collect();
        if folders.is_empty() {
            self.dev_watch.stop();
            return;
        }
        let weak = Arc::downgrade(self);
        self.dev_watch.set_folders(
            folders,
            Arc::new(move |folder| {
                if let Some(svc) = weak.upgrade() {
                    svc.queue_dev_repin(folder);
                }
            }),
        );
    }

    /// Queues a re-pin job for `folder` onto the plugin loader thread.
    pub fn queue_dev_repin(self: &Arc<Self>, folder: PathBuf) {
        if self.loader.is_stopped() || !self.is_developer_mode() {
            return;
        }
        lock(&self.pending_repins).push(folder);
        self.queue_load();
    }

    /// Drains and processes all queued dev re-pin jobs on the loader thread.
    pub(super) fn drain_dev_repins(&self) {
        loop {
            if self.loader.is_stopped() || !self.is_developer_mode() {
                lock(&self.pending_repins).clear();
                return;
            }
            let next = {
                let mut q = lock(&self.pending_repins);
                if q.is_empty() {
                    return;
                }
                q.remove(0)
            };
            self.repin_dev_folder(&next);
        }
    }

    /// Re-pins a single dev folder after a save: holds the plugin, hashes in full, and if the
    /// hash changed updates `[plugins] local`, swaps the manifest, resets crashes, and marks stale.
    fn repin_dev_folder(&self, folder: &Path) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        let Some(settings) = wired.settings_arc() else {
            return;
        };
        let folder_str = folder.to_string_lossy().into_owned();
        let key = folder_key(&folder_str);
        let cfg = self.config.load();
        if !cfg.is_dev_folder(&folder_str) {
            return;
        }
        let Some((config_folder, old_pin)) = cfg
            .local
            .iter()
            .find(|(f, _)| folder_key(f) == key)
            .cloned()
        else {
            return;
        };
        let plugin_id = self
            .view()
            .entries()
            .iter()
            .find(|e| folder_key(&e.folder) == key)
            .map_or_default(|e| e.id.clone());
        if !plugin_id.is_empty() {
            wired.host.hold(&plugin_id, true);
        }

        let started = Instant::now();
        let Ok(new_pin) = self.pins.pin(Path::new(&config_folder)) else {
            if !plugin_id.is_empty() {
                wired.host.hold(&plugin_id, false);
            }
            return;
        };
        let hash_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        if new_pin == old_pin || self.loader.is_stopped() || !self.is_developer_mode() {
            if !plugin_id.is_empty() {
                wired.host.hold(&plugin_id, false);
            }
            info!(target: "flash::plugins", result = "unchanged", hash_ms, "dev repin");
            return;
        }

        let read = self.manifests.read(Path::new(&config_folder));
        let is_invalid = read.is_err();

        let _ = settings.edit_section(PLUGINS_SCHEMA.section, "local", |table| {
            if !table.contains_key("local") {
                table.insert("local", toml_edit::Item::Table(toml_edit::Table::new()));
            }
            let Some(t) = table
                .get_mut("local")
                .and_then(toml_edit::Item::as_table_like_mut)
            else {
                return Err(Error::Internal {
                    message: "plugins.local is not a table".to_owned(),
                });
            };
            t.insert(&config_folder, toml_edit::value(new_pin.as_str()));
            Ok(true)
        });

        let mut set = self.set_state();
        set.newer_read(key, read.map(Arc::new));
        self.sync_host(&mut set);
        self.refresh();
        if !plugin_id.is_empty() {
            wired.host.reset_crashes(&plugin_id);
            wired.host.hold(&plugin_id, false);
            let held_source = lock(&self.last_input_source).get(&plugin_id).copied();
            let entry = self.view().by_id(&plugin_id).cloned();
            let still_valid = match (held_source, entry) {
                (Some(InputSource::Selection), Some(e)) => e.input_selection && e.input_allowed,
                (Some(InputSource::Clipboard), Some(e)) => e.input_clipboard && e.input_allowed,
                (None, _) => true,
                (_, None) => false,
            };
            if !still_valid {
                self.set_host_input(&plugin_id, None);
            }
        }
        drop(set);

        if !plugin_id.is_empty() {
            if self.menu_bar_enabled()
                && self
                    .view()
                    .by_id(&plugin_id)
                    .is_some_and(|e| e.has_menu_bar && e.menu_bar_on)
            {
                wired.host.menu_refresh(&plugin_id, MenuReason::Reload);
            }
            if is_latest_plugin_base(&wired.search, &plugin_id) {
                wired.search.mark_stale();
            }
        }
        info!(
            target: "flash::plugins",
            result = if is_invalid { "invalid" } else { "changed" },
            hash_ms,
            "dev repin"
        );
    }
}

fn is_latest_plugin_base(search: &crate::search::Shared, plugin_id: &str) -> bool {
    search
        .latest_plugin()
        .as_deref()
        .map(|p| split_plugin_command(p).0)
        == Some(plugin_id)
}

fn resolve_create_parent_dir(
    cfg: &super::config::PluginsConfig,
    home_dir: Option<&Path>,
) -> Result<PathBuf, Error> {
    let parent_dir = if !cfg.create_folder.is_empty() {
        PathBuf::from(&cfg.create_folder)
    } else if let Some(home) = home_dir {
        home.join(DEFAULT_CREATE_DIR_1).join(DEFAULT_CREATE_DIR_2)
    } else {
        return Err(Error::InvalidArgument {
            what: "Set a Plugin folder in Settings > Advanced first.",
        });
    };
    let parent_str = parent_dir.to_string_lossy();
    let has_parent_dir = parent_dir
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir));
    if has_parent_dir || !folder_ok(&parent_str) {
        return Err(Error::InvalidArgument {
            what: "create_folder must be an absolute path without parent traversal",
        });
    }
    Ok(parent_dir)
}

/// Picks the editor action for a newly created plugin folder: `[plugins] editor` preference first,
/// then the first installed editor from the editor source table, falling back to `RevealFile`.
#[must_use]
pub fn pick_editor_action(
    folder: &str,
    preferred_editor: &str,
    installed_apps_by_id: &HashMap<String, String>,
    integrations_enabled: bool,
) -> Action {
    pick_editor_action_from(
        ACTIVE_SOURCES,
        folder,
        preferred_editor,
        installed_apps_by_id,
        integrations_enabled,
    )
}

/// [`pick_editor_action`] over the editor source table `sources`.
pub(super) fn pick_editor_action_from(
    sources: &[SourceSpec],
    folder: &str,
    preferred_editor: &str,
    installed_apps_by_id: &HashMap<String, String>,
    integrations_enabled: bool,
) -> Action {
    // The editor payload lists paths one per line, so a folder or app path with a line break
    // could open more than the new folder; the folder is only revealed then.
    if !integrations_enabled || !is_line_field(folder) {
        return Action::RevealFile(folder.to_owned());
    }
    let installed = |app_id: &str| {
        installed_apps_by_id
            .get(app_id)
            .filter(|launch| is_line_field(launch))
    };
    if !preferred_editor.is_empty()
        && let Some(spec) = sources.iter().find(|s| s.app_id == preferred_editor)
        && let Some(launch) = installed(spec.app_id)
    {
        return Action::OpenInApp(format!(
            "{}\n{launch}\n{folder}",
            spec.family.open_mode().as_str()
        ));
    }
    for spec in sources {
        if let Some(launch) = installed(spec.app_id) {
            return Action::OpenInApp(format!(
                "{}\n{launch}\n{folder}",
                spec.family.open_mode().as_str()
            ));
        }
    }
    Action::RevealFile(folder.to_owned())
}

fn edit_string_list(
    table: &mut dyn toml_edit::TableLike,
    key: &str,
    value: &str,
    present: bool,
) -> Result<bool, Error> {
    if !table.contains_key(key) {
        table.insert(key, toml_edit::Item::Value(toml_edit::Array::new().into()));
    }
    let list = table
        .get_mut(key)
        .and_then(toml_edit::Item::as_array_mut)
        .ok_or_else(|| Error::Internal {
            message: format!("plugins.{key} is not an array"),
        })?;
    if present {
        if !list.iter().any(|v| v.as_str() == Some(value)) {
            list.push(value);
        }
    } else {
        list.retain(|v| v.as_str() != Some(value));
    }
    Ok(true)
}

fn map_scaffold_error(err: ScaffoldError) -> Error {
    match err {
        ScaffoldError::UnknownTemplate => Error::InvalidArgument {
            what: "unknown plugin template",
        },
        ScaffoldError::InvalidName => Error::InvalidArgument {
            what: "Type a name for the plugin first.",
        },
        ScaffoldError::EmptySlug => Error::InvalidArgument {
            what: "Use letters or digits in the name.",
        },
        ScaffoldError::InvalidAuthor => Error::InvalidArgument {
            what: "Author must use lowercase letters, digits, or - (1-32 characters).",
        },
        ScaffoldError::FolderExists(slug) => Error::PluginRefused {
            reason: format!("A folder named {slug} already exists."),
        },
        ScaffoldError::Io(source) => Error::Io {
            context: "creating plugin folder",
            source,
        },
    }
}
