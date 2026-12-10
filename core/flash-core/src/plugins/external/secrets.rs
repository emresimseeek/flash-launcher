//! RAM-only storage for plugin secrets provided by the embedding app.
//!
//! Secrets are never written to disk and never printed in `Debug` or logs.

use std::collections::HashMap;
use std::fmt;

use flash_plugin_host::SecretString;

/// Snapshot of one plugin's answered secret keys (`Some(v)` = provided, `None` = empty/absent).
#[derive(Clone, Default)]
pub struct PluginSecretsView {
    entries: HashMap<String, Option<SecretString>>,
}

impl PluginSecretsView {
    /// Returns `None` if the app has not answered for `key`, `Some(None)` if answered empty, or
    /// `Some(Some(val))` if a secret value is held.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Option<&str>> {
        self.entries
            .get(key)
            .map(|opt| opt.as_ref().map(SecretString::as_str))
    }

    /// True when every key in `declared_keys` has been answered at least once.
    #[must_use]
    pub fn is_complete(&self, declared_keys: &[&str]) -> bool {
        declared_keys.iter().all(|k| self.entries.contains_key(*k))
    }
}

impl fmt::Debug for PluginSecretsView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginSecretsView")
            .field("count", &self.entries.len())
            .field("values", &"***")
            .finish()
    }
}

/// RAM-only map of `plugin_id -> PluginSecretsView`.
#[derive(Default)]
pub struct SecretsStore {
    by_plugin: HashMap<String, PluginSecretsView>,
}

impl SecretsStore {
    /// Records one secret answer for `(plugin_id, key)`. `value = None` means empty/cleared.
    /// Returns `true` when every key in `declared_keys` now has an answer.
    pub fn provide(
        &mut self,
        plugin_id: &str,
        key: &str,
        value: Option<String>,
        declared_keys: &[&str],
    ) -> bool {
        let entry = self.by_plugin.entry(plugin_id.to_owned()).or_default();
        entry
            .entries
            .insert(key.to_owned(), value.map(SecretString::from_string));
        entry.is_complete(declared_keys)
    }

    /// Returns a cloned view of `plugin_id`'s answered secrets, if any.
    #[must_use]
    pub fn view(&self, plugin_id: &str) -> Option<PluginSecretsView> {
        self.by_plugin.get(plugin_id).cloned()
    }

    /// Removes all RAM secrets for `plugin_id`.
    pub fn remove_plugin(&mut self, plugin_id: &str) {
        self.by_plugin.remove(plugin_id);
    }
}

impl fmt::Debug for SecretsStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretsStore")
            .field("plugins", &self.by_plugin.len())
            .field("values", &"***")
            .finish()
    }
}
