//! Live feed updates, home/pin/disable controls, and settings accessors on [`Core`].

use std::sync::atomic::Ordering;

use crate::error::Error;
use crate::plugins::calculator::{Locale, MAX_TIME_ZONE_BYTES};
use crate::plugins::fallbacks::{FallbackEdit, is_fallback_key};
use crate::results::AlignedBytes;
use crate::root::{DisabledItem, RootSource, disable_able, list_root_sources, resolve_disabled};
use crate::settings::{SettingDescriptor, home_lists};
use crate::shortcuts::valid_item_key;

use super::{Core, find_plugin};

impl Core {
    /// Replaces the running processes snapshot; an empty list clears it. Non-empty feeds post
    /// `ResultsStale` so an open Kill Process scope re-searches.
    pub fn set_processes(
        &self,
        records: Vec<crate::plugins::processes::ProcessRecord>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let non_empty = !records.is_empty();
        let plugin = self
            .processes
            .as_ref()
            .ok_or(Error::NotFound { what: "processes" })?;
        plugin.set(records)?;
        if non_empty {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Updates the local IANA time zone and clock hour cycle used by date and time calculations.
    ///
    /// Thread-safe and allowed inside the event callback; stores nothing on disk. A well-formed
    /// zone id that is not in the bundled database is accepted and treated as unknown (with one
    /// count-only warning, never logging the id). Marks results stale when either value changes.
    pub fn set_locale(&self, locale: &Locale) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if locale
            .time_zone
            .as_deref()
            .is_some_and(|tz| tz.len() > MAX_TIME_ZONE_BYTES)
        {
            return Err(Error::InvalidArgument {
                what: "locale.time_zone",
            });
        }
        let Some(calc) = &self.calculator else {
            return Ok(());
        };
        let (changed, unknown_zone) = calc.set_locale(locale);
        self.update_calendar_locale(locale);
        if let Some(timers) = &self.timer_state {
            timers.set_time_zone(calc.current_locale_tz().0);
        }
        if unknown_zone {
            tracing::warn!(
                target: "flash::core",
                core_id = self.id,
                unknown_time_zone = 1_u32,
                "local time zone not in bundled database"
            );
        }
        if changed {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Reads the current currency rates status (loading the disk cache once if not yet loaded).
    ///
    /// Returns zeroed flags when `CoreConfig::rates` was not set. Blocking; never call on the UI
    /// thread.
    pub fn rates_status(&self) -> Result<crate::rates::RatesStatus, Error> {
        self.refuse_when_closing_lock_free()?;
        let Some(rates) = &self.rates else {
            return Ok(crate::rates::RatesStatus::default());
        };
        rates.status()
    }

    /// Stores or deletes (`None` / empty) the user's optional `CoinGecko` Demo API key in the OS
    /// keychain. Blocking; never call on the UI thread.
    pub fn rates_key_set(&self, key: Option<&str>) -> Result<(), crate::rates::RatesKeyError> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(crate::rates::RatesKeyError::Cancelled);
        }
        let Some(rates) = &self.rates else {
            return Err(crate::rates::RatesKeyError::NotFound);
        };
        rates.set_key(key)
    }

    /// Test hook: parses ECB XML bytes, dates them as the last expected publication for the core
    /// clock, saves the disk cache, and publishes them.
    pub fn test_rates_seed(&self, ecb_xml: &[u8]) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        let Some(rates) = &self.rates else {
            return Err(Error::NotFound { what: "rates" });
        };
        rates.seed_ecb(ecb_xml)
    }

    /// Test hook: returns how many `flash.rates` worker threads have been started on this core.
    #[must_use]
    pub fn test_rates_threads_started(&self) -> usize {
        self.rates
            .as_ref()
            .map_or(0, |r| r.stats().threads_started.load(Ordering::Relaxed))
    }

    /// Replaces the open windows snapshot; an empty list clears it. Posts `ResultsStale` whenever
    /// the list changes (including emptying a non-empty list); an empty feed over an empty list
    /// posts nothing.
    pub fn set_open_windows(
        &self,
        records: Vec<crate::plugins::open_windows::OpenWindowRecord>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.open_windows.as_ref().ok_or(Error::NotFound {
            what: "open_windows",
        })?;
        if plugin.set(records)? {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Replaces the menu items snapshot; an empty list clears it. Posts `ResultsStale` whenever
    /// the list changes (including emptying a non-empty list); an empty feed over an empty list
    /// posts nothing.
    pub fn set_menu_items(
        &self,
        icon_key: String,
        records: Vec<crate::plugins::menu_items::MenuItemRecord>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self
            .menu_items
            .as_ref()
            .ok_or(Error::NotFound { what: "menu_items" })?;
        crate::plugins::menu_items::validate_menu_items(&icon_key, &records)?;
        let changed_cheatsheet = self.pack16_e.set_menu_items(&icon_key, &records);
        let changed_menu = plugin.set(icon_key, records)?;
        if changed_menu || changed_cheatsheet {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Maps `app_id` through this OS's front-app registry and stores only the mapped kind in RAM.
    /// An empty string clears the held kind. Never allocates, locks, logs, or posts an event.
    pub fn set_front_app(&self, app_id: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.front_app.set_id(app_id)
    }

    /// Replaces the file-selection snapshot; an empty list clears it. Posts `ResultsStale`
    /// whenever the list changes (including emptying a non-empty list); an empty feed over an
    /// empty list posts nothing.
    pub fn set_file_selection(
        &self,
        records: Vec<crate::plugins::file_selection::FileSelectionRecord>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.file_selection.as_ref().ok_or(Error::NotFound {
            what: "file_selection",
        })?;
        if plugin.set(records)? {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Replaces the RAM-only front-tab snapshot; `None` clears it. Posts `ResultsStale` whenever
    /// the snapshot changes (including clearing a held tab); clearing an empty snapshot posts
    /// nothing.
    pub fn set_front_tab(
        &self,
        tab: Option<crate::plugins::front_tab::FrontTabRecord>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self
            .front_tab
            .as_ref()
            .ok_or(Error::NotFound { what: "front_tab" })?;
        if plugin.set_tab(tab)? {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Replaces the audio devices snapshot; an empty list clears it. Non-empty feeds post
    /// `ResultsStale` so an open audio scope re-searches.
    pub fn set_audio_devices(
        &self,
        records: &[crate::plugins::audio::AudioDeviceRecord],
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let non_empty = !records.is_empty();
        let plugin = self
            .audio
            .as_ref()
            .ok_or(Error::NotFound { what: "audio" })?;
        plugin.set(records)?;
        if non_empty {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Every active timer, pomodoro, and keep-awake entry as a `FLASH_LIST_KIND_TIMERS` block.
    pub fn timer_list(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let state = self
            .timer_state
            .as_ref()
            .ok_or(Error::NotFound { what: "timers" })?;
        let items = state.list();
        crate::lists::timers_block(&items)
    }

    /// Applies an edit (`PAUSE`, `RESUME`, `STOP`, `SKIP`) to timer/pomodoro/keep-awake `id`.
    pub fn timer_edit(&self, id: u64, edit: u32) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let state = self
            .timer_state
            .as_ref()
            .ok_or(Error::NotFound { what: "timers" })?;
        state.edit(id, edit)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Every built-in command of this system as a list block, in table order, under the title the
    /// settings window shows. A fixed table: it works before any search and changes no state.
    pub fn command_list(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        if let Some(commands) = &self.commands {
            let view = commands.current_view();
            crate::lists::commands_block(view.enabled())
        } else {
            crate::lists::commands_block(crate::plugins::commands::commands())
        }
    }

    /// Every eligible fallback entry once, as a list block: the shown ones in shown order (all of
    /// them, not only the 12 a block shows), then the hidden ones in default order, flagged. It
    /// works whether or not this core puts fallback rows into its blocks, so the settings pages work
    /// either way, and it shows every quicklink edit that has returned. RAM only, records nothing.
    pub fn fallback_list(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let view = self
            .fallbacks
            .as_ref()
            .ok_or(Error::NotFound { what: "fallbacks" })?
            .snapshot();
        crate::lists::fallbacks_block(view.entries())
    }

    /// Moves, removes or adds back the fallback entry `item_key` (the rules of [`FallbackEdit`]),
    /// writing `[fallbacks]` in config.toml in one write; an edit that changes nothing writes
    /// nothing. A key that is not a fallback item key is [`Error::InvalidArgument`]; one no entry has
    /// now, or a move of an entry that is not shown, is [`Error::NotFound`].
    pub fn fallback_edit(&self, item_key: &str, edit: FallbackEdit) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !is_fallback_key(item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        let defaults = self
            .fallbacks
            .as_ref()
            .ok_or(Error::NotFound { what: "fallbacks" })?
            .default_keys();
        let keys: Vec<&str> = defaults.iter().map(|k| &**k).collect();
        self.settings.fallback_edit(&keys, item_key, edit)
    }

    /// How the rows of block `block_no` of `query_no` split into Results, Files and fallback rows,
    /// under the rules of [`Core::activate`] (the latest delivered query, one of its kept blocks). A
    /// block outside the root scope reports every row as Results; an empty-window block is
    /// [`Error::InvalidArgument`]. Takes one short lock and allocates nothing.
    pub fn block_sections(
        &self,
        query_no: u64,
        block_no: u64,
    ) -> Result<crate::search::BlockSections, Error> {
        self.refuse_when_closing_lock_free()?;
        self.search.block_sections(query_no, block_no)
    }

    /// Every shortcut this system's row-action tables use that carries a modifier, once each,
    /// sorted by its combo text, as a list block: the hotkey recorders refuse these. Bare keys are
    /// left out, since a recorder refuses a bare key anyway. Read from the plugins' tables, so it
    /// works before any search, records nothing, and never runs on a keystroke.
    pub fn row_action_shortcuts(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let mut shortcuts = Vec::with_capacity(128);
        for plugin in self.plugins.iter() {
            plugin.shortcuts(&mut shortcuts);
        }
        crate::row_actions::shortcuts_of_actions(&crate::row_actions::PINNED_MOVES, &mut shortcuts);
        shortcuts.retain(|s| s.mods != 0);
        shortcuts.sort_unstable();
        shortcuts.dedup();
        let os = crate::row_actions::THIS_OS;
        let mut combos: Vec<_> = shortcuts.into_iter().map(|s| (s, s.combo(os))).collect();
        combos.sort_unstable_by(|a, b| a.1.as_str().cmp(b.1.as_str()));
        combos.dedup_by(|a, b| a.1 == b.1);
        crate::lists::shortcuts_block(&combos)
    }

    // The registered plugin of `item_key` when the key is well formed and names one of `allowed`.
    fn home_target(&self, item_key: &str, allowed: &[&str]) -> Result<(), Error> {
        let named = valid_item_key(item_key)
            && find_plugin(&self.plugins, item_key)
                .is_some_and(|(_, p, _)| allowed.contains(&p.name()));
        if named {
            Ok(())
        } else {
            Err(Error::InvalidArgument { what: "item_key" })
        }
    }

    /// Pins `item_key` (an app, command or quicklink) at `position`, the index it gets in the pin
    /// list without itself; `u32::MAX` or any position past the end appends, and an item already
    /// pinned moves. At most 20 pins. The item need not exist now. Writes `[home] pins` in
    /// config.toml; a move to where it is writes nothing.
    pub fn pin_set(&self, item_key: &str, position: u32) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.home_target(item_key, &crate::home::PINNABLE)?;
        self.settings.pin_set(item_key, position)
    }

    /// Unpins `item_key`; one that is not pinned is [`Error::NotFound`].
    pub fn pin_remove(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !valid_item_key(item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        self.settings.pin_remove(item_key)
    }

    /// The pins in order, as config.toml lists them, missing items included.
    pub fn pins(&self) -> Result<Vec<String>, Error> {
        self.refuse_when_closing()?;
        let settings = self.settings.snapshot();
        Ok(home_lists(&settings)
            .0
            .into_iter()
            .map(str::to_owned)
            .collect())
    }

    /// Never suggests `item_key` (an app or command) again; typing still finds it and it may
    /// still be pinned. At most 500 hidden items: at the cap the hidden items that do not exist
    /// now are dropped first. Already hidden is Ok and writes nothing.
    pub fn suggestion_hide(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.home_target(item_key, &crate::home::SUGGESTED_FROM)?;
        self.settings
            .suggestion_hide(item_key, |key| self.item_exists(key))
    }

    /// Suggests every hidden item again; nothing hidden is Ok and writes nothing.
    pub fn suggestion_unhide_all(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.settings.suggestion_unhide_all()
    }

    /// Disables `item_key` so root search and the empty window omit it; an alias, hotkey or link
    /// still reaches it. Already disabled is Ok and writes nothing. At the 500-entry cap, missing
    /// items are dropped first in the same write; still full is [`Error::InvalidArgument`].
    pub fn item_disable(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !disable_able(&self.plugins, item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        self.settings
            .item_disable(item_key, |key| self.item_exists(key))
    }

    /// Enables a disabled `item_key`; an unlisted key is [`Error::NotFound`].
    pub fn item_enable(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !valid_item_key(item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        self.settings.item_enable(item_key)
    }

    /// Every disabled item in `[root] disabled` order, with its current title and kind (or marked
    /// missing when no such item exists now). RAM only, allowed in callbacks.
    pub fn disabled_items(&self) -> Result<Vec<DisabledItem>, Error> {
        self.refuse_when_closing_lock_free()?;
        let rules = self.root_rules.load();
        Ok(resolve_disabled(&self.plugins, &rules))
    }

    /// Every toggleable root source in registry order, with its display title and off state.
    /// RAM only, allowed in callbacks.
    pub fn root_sources(&self) -> Result<Vec<RootSource>, Error> {
        self.refuse_when_closing_lock_free()?;
        let rules = self.root_rules.load();
        Ok(list_root_sources(&self.plugins, &rules))
    }

    // Whether the current view of the key's plugin knows the item.
    fn item_exists(&self, item_key: &str) -> bool {
        find_plugin(&self.plugins, item_key)
            .is_some_and(|(_, plugin, id)| plugin.view().has_item(id))
    }

    /// The effective value of `section.key` as a TOML fragment; unknown keys are
    /// [`Error::NotFound`].
    pub fn setting_get(&self, key_path: &str) -> Result<String, Error> {
        self.settings.get(key_path)
    }

    /// Writes `section.key = value` into config.toml, keeping comments and order.
    /// `value` is a TOML fragment such as `true`, `500`, `"text"` or `["a", "b"]`.
    pub fn setting_set(&self, key_path: &str, value: &str) -> Result<(), Error> {
        self.settings.set(key_path, value)
    }

    /// Every setting as `("section.key", descriptor)`: `[core]` first, then the plugins in
    /// registry order, each in declared order.
    #[must_use]
    pub fn setting_descriptors(&self) -> Vec<(String, &'static SettingDescriptor)> {
        self.settings.descriptors().to_vec()
    }

    /// Descriptor `index` in [`Core::setting_descriptors`] order; the key path is owned by the
    /// core and lives as long as it.
    #[must_use]
    pub fn setting_descriptor(&self, index: usize) -> Option<(&str, &'static SettingDescriptor)> {
        self.settings
            .descriptors()
            .get(index)
            .map(|(key, desc)| (key.as_str(), *desc))
    }
}
