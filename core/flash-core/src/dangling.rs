//! Shortcuts whose item does not exist now: the count behind `flash_shortcuts_dangling` and its
//! push event `SHORTCUTS_DANGLING_CHANGED`.
//!
//! The core stays silent until the first successful apps sync of the instance, because before it
//! every `apps:` shortcut looks dangling. That sync always reports, so the app's badge starts from a
//! known state; later triggers report only a changed pair. Each trigger recounts after its change
//! is published, under one mutex, and stores the pair into the search slot; the search thread fires
//! it after the queued notices and only if it differs from the last pair fired (search.rs).

use std::sync::{Arc, Mutex};

use crate::plugin::{Plugin, PluginView};
use crate::search::Shared;
use crate::shortcuts::{Shortcuts, ShortcutsSnapshot};

/// Counts of shortcuts whose item does not exist now ([`crate::Core::dangling_shortcuts`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DanglingShortcuts {
    /// Alias names, one per name in an item's list.
    pub aliases: u32,
    /// Hotkey entries.
    pub hotkeys: u32,
}

/// The pull's count: a key whose plugin is not registered or does not learn, or whose stable id
/// the plugin's current view does not know, is dangling. Counts only; logs nothing.
pub(crate) fn count(
    plugins: &[Arc<dyn Plugin>],
    snapshot: &ShortcutsSnapshot,
) -> DanglingShortcuts {
    // One pinned view per plugin for the whole count, taken the first time a key needs it.
    let mut views: Vec<Option<Arc<dyn PluginView>>> = plugins.iter().map(|_| None).collect();
    let mut dangling = |item_key: &str| -> bool {
        let Some((index, plugin, stable_id)) = crate::core::find_plugin(plugins, item_key) else {
            return true;
        };
        if !plugin.learns() {
            return true;
        }
        let view = views[index].get_or_insert_with(|| plugin.view());
        if !view.is_dangling_ready() {
            return false;
        }
        !view.has_item(stable_id)
    };
    let mut out = DanglingShortcuts::default();
    for key in snapshot.alias_targets() {
        if dangling(key) {
            out.aliases = out.aliases.saturating_add(1);
        }
    }
    for key in snapshot.hotkey_targets() {
        if dangling(key) {
            out.hotkeys = out.hotkeys.saturating_add(1);
        }
    }
    out
}

/// The push side: arming and the recount triggers.
pub(crate) struct Dangling {
    // Held across count and store, so a recount can never be stored after a newer one: the last
    // stored pair is always the current one.
    is_armed: Mutex<bool>,
    plugins: Arc<[Arc<dyn Plugin>]>,
    shortcuts: Arc<Shortcuts>,
    search: Arc<Shared>,
    // Recounts that reached the count, so a test can see a trigger that stored an unchanged pair.
    #[cfg(test)]
    pub(crate) recounts: std::sync::atomic::AtomicUsize,
}

impl Dangling {
    pub(crate) fn new(
        plugins: &Arc<[Arc<dyn Plugin>]>,
        shortcuts: &Arc<Shortcuts>,
        search: &Arc<Shared>,
    ) -> Dangling {
        Dangling {
            is_armed: Mutex::new(false),
            plugins: Arc::clone(plugins),
            shortcuts: Arc::clone(shortcuts),
            search: Arc::clone(search),
            #[cfg(test)]
            recounts: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// The current counts, for the pull.
    pub(crate) fn current(&self) -> DanglingShortcuts {
        count(&self.plugins, &self.shortcuts.snapshot())
    }

    /// After a successful apps sync: from now on this core reports.
    pub(crate) fn arm(&self) {
        let mut armed = crate::sync::lock(&self.is_armed);
        *armed = true;
        self.search.store_dangling(self.current());
    }

    /// After a published change that may change the counts; nothing before the first sync.
    pub(crate) fn recount(&self) {
        #[cfg(test)]
        self.recounts
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let armed = crate::sync::lock(&self.is_armed);
        if *armed {
            self.search.store_dangling(self.current());
        }
    }

    /// After a file batch or a finished scan: only a shortcut on a `files:` key can change, so
    /// without one the trigger costs this one flag check.
    pub(crate) fn recount_if_files_targeted(&self) {
        if self.shortcuts.snapshot().targets_files() {
            self.recount();
        }
    }
}
