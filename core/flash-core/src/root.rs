//! Root search controls: source toggles, root sensitivity and disabled items.
//!
//! [`RootRules`] is rebuilt on start-up and whenever `[root]` changes, never per keystroke,
//! and published through an [`ArcSwap`] so the search worker and empty-window builder read it
//! lock-free.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arc_swap::{ArcSwap, Guard};
use flash_search::Tier;
use tracing::info;

use crate::abi::RecordKind;
use crate::core::find_plugin;
use crate::plugin::{Plugin, RowScratch};
use crate::settings::{ROOT_SCHEMA, SettingsSnapshot, root_lists};
use crate::shortcuts::valid_item_key;

/// The effective `[root]` rules, index-aligned with the core's plugin registry.
#[derive(Debug, Default)]
pub(crate) struct RootRules {
    generation: u64,
    sources_off: Vec<bool>,
    quicklinks_off: bool,
    floor: Option<Tier>,
    disabled_by_plugin: Vec<Vec<Arc<str>>>,
    disabled_id_sets: HashMap<&'static str, HashSet<Arc<str>>>,
    disabled_keys: HashSet<Arc<str>>,
    disabled_list: Vec<Arc<str>>,
}

impl RootRules {
    /// Builds rules from `settings` against `plugins`.
    pub(crate) fn from_settings(
        plugins: &[Arc<dyn Plugin>],
        settings: &SettingsSnapshot,
        generation: u64,
    ) -> RootRules {
        let (sources_off_names, sensitivity, disabled_names) = root_lists(settings);
        let sources_off_set: HashSet<&str> = sources_off_names.into_iter().collect();
        let sources_off: Vec<bool> = plugins
            .iter()
            .map(|p| p.source_title().is_some() && sources_off_set.contains(p.name()))
            .collect();
        let quicklinks_off = plugins
            .iter()
            .zip(&sources_off)
            .any(|(p, &off)| off && p.name() == "quicklinks");
        let floor = match sensitivity {
            "high" => Some(Tier::Substring),
            _ => None,
        };
        let mut disabled_by_plugin: Vec<Vec<Arc<str>>> = vec![Vec::new(); plugins.len()];
        let mut disabled_id_sets: HashMap<&'static str, HashSet<Arc<str>>> = HashMap::new();
        let mut disabled_keys = HashSet::with_capacity(disabled_names.len());
        let mut disabled_list = Vec::with_capacity(disabled_names.len());
        for key in disabled_names {
            let owned: Arc<str> = Arc::from(key);
            disabled_list.push(Arc::clone(&owned));
            if disable_able(plugins, key)
                && let Some((index, plugin, stable_id)) = find_plugin(plugins, key)
            {
                let id: Arc<str> = Arc::from(stable_id);
                disabled_by_plugin[index].push(Arc::clone(&id));
                disabled_id_sets
                    .entry(plugin.name())
                    .or_default()
                    .insert(id);
                disabled_keys.insert(owned);
            }
        }
        RootRules {
            generation,
            sources_off,
            quicklinks_off,
            floor,
            disabled_by_plugin,
            disabled_id_sets,
            disabled_keys,
            disabled_list,
        }
    }

    /// Monotonic generation bumped on each rebuild.
    #[must_use]
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether plugin `index` is turned off in root search.
    #[must_use]
    pub(crate) fn is_source_off(&self, index: usize) -> bool {
        self.sources_off.get(index).copied().unwrap_or(false)
    }

    /// Whether the quicklinks source is turned off in root search.
    #[must_use]
    pub(crate) fn quicklinks_off(&self) -> bool {
        self.quicklinks_off
    }

    /// Minimum tier for root search (`Some(Tier::Substring)` under high sensitivity, `None` under low).
    #[must_use]
    pub(crate) fn floor(&self) -> Option<Tier> {
        self.floor
    }

    /// Disabled stable ids for plugin `index`.
    #[must_use]
    pub(crate) fn disabled_ids(&self, index: usize) -> &[Arc<str>] {
        self.disabled_by_plugin
            .get(index)
            .map_or(&[], Vec::as_slice)
    }

    /// Whether `item_key` is disabled.
    #[must_use]
    pub(crate) fn is_disabled(&self, item_key: &str) -> bool {
        self.disabled_keys.contains(item_key)
    }

    /// O(1) zero-allocation check for whether `(plugin, stable_id)` is disabled.
    #[must_use]
    pub(crate) fn is_disabled_pair(&self, plugin: &str, stable_id: &str) -> bool {
        self.disabled_id_sets
            .get(plugin)
            .is_some_and(|ids| ids.contains(stable_id))
    }

    /// Configured disabled keys in config order, including keys whose plugin or item is missing.
    #[must_use]
    pub(crate) fn disabled_list(&self) -> &[Arc<str>] {
        &self.disabled_list
    }
}

/// Lock-free holder of the active [`RootRules`].
pub(crate) struct RootRulesHolder {
    plugins: Arc<[Arc<dyn Plugin>]>,
    current: ArcSwap<RootRules>,
    generation: AtomicU64,
    core_id: u64,
}

impl RootRulesHolder {
    /// Creates a holder with default rules; [`RootRulesHolder::rebuild`] populates it on start-up.
    pub(crate) fn new(plugins: Arc<[Arc<dyn Plugin>]>, core_id: u64) -> RootRulesHolder {
        let len = plugins.len();
        RootRulesHolder {
            plugins,
            current: ArcSwap::from_pointee(RootRules {
                generation: 0,
                sources_off: vec![false; len],
                quicklinks_off: false,
                floor: None,
                disabled_by_plugin: vec![Vec::new(); len],
                disabled_id_sets: HashMap::new(),
                disabled_keys: HashSet::new(),
                disabled_list: Vec::new(),
            }),
            generation: AtomicU64::new(0),
            core_id,
        }
    }

    /// Rebuilds the rules from `settings` and publishes the new snapshot.
    pub(crate) fn rebuild(&self, settings: &SettingsSnapshot) {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let rules = RootRules::from_settings(&self.plugins, settings, generation);
        let sources_off = rules.sources_off.iter().filter(|&&off| off).count();
        let disabled = rules.disabled_list.len();
        let high = rules.floor.is_some();
        self.current.store(Arc::new(rules));
        // Counts and mode only: never log source names, item keys or titles.
        info!(
            target: "flash::core",
            core_id = self.core_id,
            section = ROOT_SCHEMA.section,
            sources_off,
            disabled,
            high,
            "root rules rebuilt"
        );
    }

    /// Borrows the active rules without cloning the `Arc`.
    pub(crate) fn load(&self) -> Guard<Arc<RootRules>> {
        self.current.load()
    }
}

/// One disabled item as `flash_disabled_list` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisabledItem {
    /// The item key as `config.toml` lists it.
    pub item_key: String,
    /// The item's title, or empty when no such item exists now.
    pub title: String,
    /// The item's record kind, or `None` when no such item exists now.
    pub kind: Option<RecordKind>,
    /// True when the item does not exist now.
    pub is_missing: bool,
}

/// One toggleable root source as `flash_root_sources` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootSource {
    /// The source's plugin name (item-key prefix, e.g. `"files"`).
    pub name: &'static str,
    /// The display title for Settings (e.g. `"Files"`).
    pub title: &'static str,
    /// True when `[root] sources_off` names this source.
    pub is_off: bool,
}

/// Whether `item_key` may be disabled through `[root] disabled` and offered Disable in ⌘K:
/// a valid key of a learning plugin, excluding `files:` (which use `[files] exclude`).
#[must_use]
pub(crate) fn disable_able(plugins: &[Arc<dyn Plugin>], item_key: &str) -> bool {
    valid_item_key(item_key)
        && !item_key.starts_with("files:")
        && !item_key.starts_with("bookmarks:")
        && find_plugin(plugins, item_key).is_some_and(|(_, p, _)| p.learns())
}

/// Builds the disabled-items list in config order, resolving each item's current title and kind.
pub(crate) fn resolve_disabled(
    plugins: &[Arc<dyn Plugin>],
    rules: &RootRules,
) -> Vec<DisabledItem> {
    let mut views: Vec<Option<Arc<dyn crate::plugin::PluginView>>> = vec![None; plugins.len()];
    let mut scratch = RowScratch::default();
    let mut out = Vec::with_capacity(rules.disabled_list().len());
    for key in rules.disabled_list() {
        let mut resolved = None;
        if let Some((index, plugin, stable_id)) = find_plugin(plugins, key) {
            let view = views[index].get_or_insert_with(|| plugin.view());
            if let Some(slot) = view.slot_of(stable_id) {
                scratch.clear();
                if let Some(row) = view.item_row(slot, &mut scratch) {
                    resolved = Some((row.title.to_owned(), row.kind));
                }
            }
        }
        match resolved {
            Some((title, kind)) => out.push(DisabledItem {
                item_key: key.to_string(),
                title,
                kind: Some(kind),
                is_missing: false,
            }),
            None => out.push(DisabledItem {
                item_key: key.to_string(),
                title: String::new(),
                kind: None,
                is_missing: true,
            }),
        }
    }
    out
}

/// Lists every plugin with a `source_title` in registry order, with its off state.
pub(crate) fn list_root_sources(plugins: &[Arc<dyn Plugin>], rules: &RootRules) -> Vec<RootSource> {
    plugins
        .iter()
        .enumerate()
        .filter_map(|(index, plugin)| {
            let title = plugin.source_title()?;
            Some(RootSource {
                name: plugin.name(),
                title,
                is_off: rules.is_source_off(index),
            })
        })
        .collect()
}
