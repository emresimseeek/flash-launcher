//! Store plugin integration on [`ExternalPlugins`]: installing/updating `[plugins] store`
//! entries, applying declared setting renames, revoking plugins immediately, and removing them.

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::Error;
use crate::store::rights::PluginRights;

use super::config::folder_key;
use super::service::{ExternalPlugins, lock};

impl ExternalPlugins {
    /// Updates the set of revoked store plugin ids, immediately stopping any revoked store plugin
    /// and refreshing the installed view.
    pub fn set_store_revoked(&self, revoked: BTreeSet<String>) {
        let oauth_specs: Vec<_> = revoked
            .iter()
            .filter_map(|id| self.oauth_grant_spec_current(id))
            .collect();
        *lock(&self.store_revoked) = revoked;
        let mut set = self.set_state();
        self.sync_host(&mut set);
        drop(set);
        self.refresh();
        if let Some(oauth) = self.oauth.get() {
            for spec in &oauth_specs {
                oauth.remove_blocking(spec);
            }
        }
    }

    /// Registers a hook called whenever `[plugins] store` changes with whether any store plugin is installed.
    pub fn set_store_presence_hook(&self, hook: std::sync::Arc<dyn Fn(bool) + Send + Sync>) {
        let _ = self.on_store_presence.set(hook);
    }

    /// Returns true if at least one store plugin is currently listed in `[plugins] store`.
    #[must_use]
    pub fn has_store_plugins(&self) -> bool {
        !self.config.load().store.is_empty()
    }

    /// Returns a snapshot of `[plugins] store` entries `(id, raw_value)`.
    #[must_use]
    pub fn store_config_entries(&self) -> Vec<(String, String)> {
        self.config.load().store.clone()
    }

    /// Returns every permission the currently installed store plugin's manifest declares (from the
    /// live manifest cache or installed `plugin.json`, never from the remote catalog).
    #[must_use]
    pub fn installed_store_rights(&self, data_dir: &Path, id: &str) -> PluginRights {
        let dir = crate::store::install::store_package_dir(data_dir, id);
        let key = folder_key(&dir.to_string_lossy());
        let set = self.set_state();
        if let Some(Ok(manifest)) = set.manifests.get(&key) {
            return PluginRights::of_manifest(manifest.permissions.as_ref());
        }
        drop(set);
        let Ok(bytes) = std::fs::read(dir.join("plugin.json")) else {
            return PluginRights::default();
        };
        serde_json::from_slice::<flash_plugin_protocol::manifest::Manifest>(&bytes).map_or_else(
            |_| PluginRights::default(),
            |manifest| PluginRights::of_manifest(manifest.permissions.as_ref()),
        )
    }

    /// Returns all local and developer box plugin ids (used to detect duplicates before store install).
    #[must_use]
    pub fn non_store_plugin_ids(&self) -> BTreeSet<String> {
        let view = self.view();
        view.entries
            .iter()
            .filter(|e| !e.is_store && !e.id.is_empty())
            .map(|e| e.id.clone())
            .collect()
    }

    /// Persists `[plugins] store."<id>" = "<value>"`, migrates any declared `renames.settings`
    /// inside `[plugin_settings."<id>"]`, and refreshes the host so the box plugin compiles.
    pub fn commit_store_install(
        &self,
        id: &str,
        config_value: &str,
        package_dir: &Path,
        setting_renames: &[(String, Option<String>)],
    ) -> Result<(), Error> {
        let (settings, _wired) = self.settings()?;
        let mut set = self.set_state();
        settings.edit_section(super::config::PLUGINS_SCHEMA.section, "store", |table| {
            if !table.contains_key("store") {
                table.insert("store", toml_edit::Item::Table(toml_edit::Table::new()));
            }
            let map = table
                .get_mut("store")
                .and_then(toml_edit::Item::as_table_mut)
                .ok_or_else(|| Error::Internal {
                    message: "plugins.store is not a table".to_owned(),
                })?;
            map.insert(id, toml_edit::value(config_value));
            Ok(true)
        })?;
        if !setting_renames.is_empty() {
            apply_setting_renames(&settings, id, setting_renames);
        }
        let folder = package_dir.to_string_lossy().into_owned();
        let read = self
            .manifests
            .read_box(package_dir)
            .map(std::sync::Arc::new);
        set.manifests.insert(folder_key(&folder), read);
        self.sync_host(&mut set);
        drop(set);
        self.refresh();
        Ok(())
    }

    /// Removes a store plugin from `[plugins] store`, stops its process, and deletes its package,
    /// box cache, data, and state folders.
    pub fn remove_store_plugin(&self, id: &str) -> Result<(), Error> {
        let (settings, wired) = self.settings()?;
        let mut set = self.set_state();
        let folder = crate::store::install::store_package_dir(&wired.data_dir, id)
            .to_string_lossy()
            .into_owned();
        let oauth_spec = self.oauth_grant_spec_current(id);
        settings.remove_plugin_entry("store", id, id)?;
        lock(&self.secrets).remove_plugin(id);
        lock(&self.last_effective_settings).remove(id);
        lock(&self.store_revoked).remove(id);
        set.forget(&folder_key(&folder));
        self.sync_host(&mut set);
        crate::store::install::delete_store_plugin_code(&wired.data_dir, id);
        if !set.given.iter().any(|g| g.id == id) && !set.awaiting_reap.contains_key(id) {
            self.delete_data_folder(wired, &set, id);
        }
        drop(set);
        if let (Some(oauth), Some(spec)) = (self.oauth.get(), oauth_spec) {
            oauth.remove_blocking(&spec);
        }
        self.refresh();
        Ok(())
    }
}

fn apply_setting_renames(
    settings: &crate::settings::SettingsService,
    plugin_id: &str,
    renames: &[(String, Option<String>)],
) {
    let plugin_id_owned = plugin_id.to_owned();
    let _ = settings.edit_section("plugin_settings", "store_rename", |root| {
        let Some(plugin_tbl) = root
            .get_mut(&plugin_id_owned)
            .and_then(toml_edit::Item::as_table_mut)
        else {
            return Ok(false);
        };
        let mut changed = false;
        for (old_key, new_key) in renames {
            let Some(old_val) = plugin_tbl.remove(old_key) else {
                continue;
            };
            changed = true;
            if let Some(target) = new_key
                && !plugin_tbl.contains_key(target)
            {
                plugin_tbl.insert(target, old_val);
            }
        }
        Ok(changed)
    });
}
