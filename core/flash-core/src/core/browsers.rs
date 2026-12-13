//! Core entry points for macOS Search Tabs feeds and Windows address-bar URL parsing.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugins::browsers::{
    BookmarksPlugin, BrowserHistoryPlugin, BrowserStateInput, BrowserTabInput, BrowserTabsPlugin,
    BrowsersTailFlags, BrowsersTailPlugin, address_bar_url,
};
use crate::plugins::commands::CommandsPlugin;

use super::Core;
use super::start::RuntimeParts;

pub(super) fn build_browser_plugins(
    config: &super::CoreConfig,
    runtime: &RuntimeParts,
    clock: &Arc<CoreClock>,
    commands: &Arc<CommandsPlugin>,
) -> (
    Arc<BrowserHistoryPlugin>,
    Arc<BookmarksPlugin>,
    Arc<BrowserTabsPlugin>,
    Arc<BrowsersTailPlugin>,
) {
    let cache_root = config.data_dir.join("cache").join("browsers");
    flash_store::sweep_private_copies(&cache_root);
    let setting_enabled = Arc::new(AtomicBool::new(false));
    let tail_flags = Arc::new(BrowsersTailFlags::default());
    let history = Arc::new(BrowserHistoryPlugin::new(
        config.browsers,
        Arc::clone(&setting_enabled),
        Arc::clone(&tail_flags),
        Arc::clone(commands),
        config.home_dir.clone(),
        cache_root.clone(),
        Arc::clone(clock),
        Arc::clone(&runtime.search),
        Arc::clone(&runtime.is_closing),
    ));
    let bookmarks = Arc::new(BookmarksPlugin::new(
        config.browsers,
        Arc::clone(&setting_enabled),
        Arc::clone(&tail_flags),
        config.home_dir.clone(),
        cache_root,
        Arc::clone(&runtime.search),
        Arc::clone(&runtime.is_closing),
    ));
    let tabs = Arc::new(BrowserTabsPlugin::new(
        config.browser_tabs,
        Arc::clone(&tail_flags),
    ));
    let tail = Arc::new(BrowsersTailPlugin::new(
        config.browsers,
        config.browser_tabs,
        setting_enabled,
        tail_flags,
    ));
    (history, bookmarks, tabs, tail)
}

impl Core {
    /// Replaces the RAM-only browser tabs and per-browser states snapshot for `Scope::BrowserTabs`.
    ///
    /// Empty `tabs` and empty `states` clear any held view; non-empty feeds outside
    /// `Scope::BrowserTabs` or when the `browser_tabs` feature bit is off are validated, accepted,
    /// and dropped. Posts `ResultsStale` when an open scope changes. Thread-safe; never logs tabs
    /// or browser names.
    pub fn set_browser_tabs(
        &self,
        tabs: Vec<BrowserTabInput>,
        states: Vec<BrowserStateInput>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.browser_tabs.as_ref().ok_or(Error::NotFound {
            what: "browser_tabs",
        })?;
        if plugin.set_tabs(tabs, states)? {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Parses and normalizes address-bar text from a Windows browser into an HTTP(S) URL.
    ///
    /// Pure: reads no disk, touches no network, logs nothing. Refuses shutdown with
    /// [`Error::ShuttingDown`], inputs over 8,192 bytes with [`Error::InvalidArgument`], and
    /// non-address text (`chrome://`, `edge://`, `about:`, `file:`, empty, search terms) with
    /// [`Error::NotFound`].
    pub fn address_bar_url(&self, text: &str) -> Result<String, Error> {
        self.refuse_when_closing_lock_free()?;
        address_bar_url(text)
    }

    /// Returns the redacted Flash Browser Extension bridge state snapshot serialized as UTF-8 JSON.
    /// Never includes bridge authentication tokens, tab URLs, titles, or page content.
    pub fn browser_state_json(&self) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.browser_bridge.state_json()
    }

    /// Executes one JSON-encoded Flash Browser Extension command (`{"op": ...}`) and returns its
    /// JSON response.
    pub fn browser_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.browser_bridge.handle_command_json(raw)
    }

    pub(super) fn read_browser_tab_field(
        &self,
        field: crate::plugins::snippets::template::BrowserTabField,
    ) -> Option<String> {
        use crate::plugins::snippets::template::BrowserTabField;
        let include_md = field == BrowserTabField::Markdown;
        let tab = self.browser_bridge.active_tab(include_md)?;
        match field {
            BrowserTabField::Url => (!tab.url.is_empty()).then_some(tab.url),
            BrowserTabField::Title => (!tab.title.is_empty()).then_some(tab.title),
            BrowserTabField::Markdown => tab.markdown,
        }
    }
}
