//! Alias, hotkey and dangling-shortcut methods on `Core`.

use super::{Core, find_plugin};
use crate::abi::Pick;
use crate::action::Action;
use crate::clock::days;
use crate::dangling::DanglingShortcuts;
use crate::error::Error;
use crate::shortcuts::valid_item_key;

impl Core {
    /// The registered plugin that may carry aliases and hotkeys for `item_key`: a valid key
    /// whose prefix names a plugin that learns. The item itself need not exist now.
    pub(super) fn check_target(&self, item_key: &str) -> Result<(), Error> {
        let allowed = valid_item_key(item_key)
            && find_plugin(&self.plugins, item_key).is_some_and(|(_, p, stable_id)| {
                if !p.allows_shortcut(stable_id) {
                    return false;
                }
                if p.id() == crate::abi::PluginId::PACKAGES {
                    return matches!(stable_id, "brew.search" | "brew.upgrade_all");
                }
                true
            });
        if allowed {
            Ok(())
        } else {
            Err(Error::InvalidArgument { what: "item_key" })
        }
    }

    /// Adds `alias` to `item_key` in config.toml. An alias already on another item is
    /// [`Error::InvalidArgument`]; already on this one it is Ok and writes nothing.
    pub fn alias_add(&self, item_key: &str, alias: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.check_target(item_key)?;
        self.settings.alias_add(item_key, alias)
    }

    /// Removes an alias, matched by its folded form; unknown is [`Error::NotFound`].
    pub fn alias_remove(&self, alias: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.settings.alias_remove(alias)
    }

    /// `(alias as written, item key)` in folded-alias order.
    pub fn aliases(&self) -> Result<Vec<(String, String)>, Error> {
        self.refuse_when_closing()?;
        Ok(self.shortcuts.snapshot().aliases())
    }

    /// Sets `item_key`'s hotkey; the launcher combo or one another item uses is
    /// [`Error::InvalidArgument`].
    pub fn hotkey_set(&self, item_key: &str, combo: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.check_target(item_key)?;
        self.settings.hotkey_set(item_key, combo)
    }

    /// Removes `item_key`'s hotkey; none is [`Error::NotFound`].
    pub fn hotkey_remove(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.settings.hotkey_remove(item_key)
    }

    /// `(canonical combo, item key)` in item-key order; never the launcher hotkey, which the app
    /// reads with `setting_get("commands.launcher_hotkey")`.
    pub fn hotkeys(&self) -> Result<Vec<(String, String)>, Error> {
        self.refuse_when_closing()?;
        Ok(self.shortcuts.snapshot().hotkeys())
    }

    /// The action of the item bound to `combo`: an urgent answer, so a return value.
    /// An invalid combo is [`Error::InvalidArgument`]; an unknown one, the launcher combo (the app
    /// shows flash itself) and an item that is gone are [`Error::NotFound`]. A launch teaches
    /// frecency only.
    pub fn hotkey_fired(&self, combo: &str) -> Result<Action, Error> {
        self.refuse_when_closing()?;
        let canonical = crate::hotkey::canonical(combo)
            .map_err(|_| Error::InvalidArgument { what: "combo" })?;
        let item_key = self
            .shortcuts
            .snapshot()
            .hotkey(&canonical)
            .cloned()
            .ok_or(Error::NotFound { what: "hotkey" })?;
        let (plugin, stable_id) = self.plugin_of(&item_key).map_err(|err| match err {
            Error::Internal { .. } => Error::NotFound { what: "hotkey" },
            other => other,
        })?;
        let action = plugin.activate(stable_id, "", Pick::Primary)?;
        if self.may_learn(plugin.as_ref()) && plugin.learns_from_hotkeys() {
            self.ranking
                .record_use(&item_key, days(self.clock.now_ms()), |ops| {
                    self.send_writes(ops);
                });
        }
        Ok(action)
    }

    /// How many alias names and hotkey entries in config.toml name items that do not exist now:
    /// a plugin that is not registered or does not learn, or a
    /// stable id its current view does not know. The settings screen reads it once when it opens;
    /// after the first apps sync the core also pushes every change as
    /// [`crate::Event::ShortcutsDanglingChanged`]. Returns counts only and logs nothing.
    /// [`Error::ShuttingDown`] once shutdown has started.
    pub fn dangling_shortcuts(&self) -> Result<DanglingShortcuts, Error> {
        self.refuse_when_closing()?;
        Ok(self.dangling.current())
    }
}
