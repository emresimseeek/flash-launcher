//! The core handle and its search, activation, home, settings and app-event entry points.

mod account;
mod app_objects;
mod browsers;
mod builders;
mod builtins;
mod calendar;
mod capture;
mod config;
mod content;
mod events;
mod files;
mod integrations;
mod items_settings;
mod lifecycle;
mod lookups;
pub(crate) mod mcp;
pub(crate) mod mcp_local;
mod mcp_ops;
#[cfg(test)]
mod mcp_tests;
mod migrator;
mod monitor;
mod pack16_a;
mod pack16_b;
mod pack16_c;
mod pack16_d;
mod pack16_e;
mod pack16_f;
mod pack16_g;
mod pack30_a;
mod pack30_b;
mod pack30_c;
mod pack30_d;
mod pack36_a;
mod pack36_b;
mod pack36_c;
mod pack36_d;
mod pack36_e;
mod pack36_f;
mod pages_api;
mod passwords;
mod personal;
mod plugins_api;
mod programs;
mod screenshots;
mod search_scope;
mod seed;
mod shortcuts;
mod small_wins;
mod start;
mod store_api;
mod studio;
#[cfg(test)]
mod studio_tests;
mod test_hooks;
#[cfg(test)]
mod tests;
mod text_tools;
mod web_api;

pub use self::config::CoreConfig;
pub use self::events::{DeveloperModeHook, Event, EventSink, KeyDecision, PluginToastPayload};
pub(crate) use self::seed::named_item_keys;
pub use self::start::{prepare_store_downgrade, store_schema_info};

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use flash_search::Key;
use tracing::{error, info};

use crate::abi::Pick;
use crate::action::Action;
use crate::calendar::CalendarService;
use crate::clock::{CoreClock, days};
use crate::cloud::{CloudService, HostServices};
use crate::core::pack16_a::Pack16ABuiltins;
use crate::core::pack16_b::Pack16BBuiltins;
use crate::core::pack16_c::Pack16CBuiltins;
use crate::core::pack16_d::Pack16DBuiltins;
use crate::core::pack16_e::Pack16EBuiltins;
use crate::core::pack16_f::Pack16FBuiltins;
use crate::core::pack16_g::Pack16GBuiltins;
use crate::core::pack30_a::Pack30ABuiltins;
use crate::core::pack30_b::Pack30BBuiltins;
use crate::core::pack30_c::Pack30CBuiltins;
use crate::core::pack30_d::Pack30DBuiltins;
use crate::core::pack36_a::Pack36ABuiltins;
use crate::core::pack36_b::Pack36BBuiltins;
use crate::core::pack36_c::Pack36CBuiltins;
use crate::core::pack36_d::Pack36DBuiltins;
use crate::core::pack36_e::Pack36EBuiltins;
use crate::core::pack36_f::Pack36FBuiltins;
use crate::core::personal::{PersonalBuiltins, PersonalFlags};
use crate::dangling::Dangling;
use crate::error::Error;
use crate::history::QueryHistory;
use crate::home::{HomeRequest, HomeSections};
use crate::image_text::ImageTextLane;
use crate::plugin::{Plugin, PluginEvent, Reply};
use crate::plugins::{
    apple_shortcuts::AppleShortcutsPlugin,
    apps::AppRecord,
    calc_history::CalcHistoryPlugin,
    calculator::CalculatorPlugin,
    clipboard::ClipboardPlugin,
    commands::CommandsPlugin,
    external::ExternalPlugins,
    fallbacks::FallbacksPlugin,
    files::{FilesPlugin, IndexerHandle},
    passwords::Passwords,
    quicklinks::QuicklinksPlugin,
    screenshots::ScreenshotsPlugin,
    snippets::SnippetsPlugin,
    text::TextPlugin,
    windows::WindowsPlugin,
};
use crate::program_runs::ProgramRuns;
use crate::ranking::Ranking;
use crate::results::AlignedBytes;
use crate::results::BlockBuilder;
use crate::root::{RootRulesHolder, disable_able};
use crate::row_actions::{ActionsOut, RowAction, RowActionFinish, RowPlace};
use crate::search::{LastBlock, Resolved, ResolvedKey, SearchRequest, Shared};
use crate::settings::{SettingsService, home_lists};
use crate::shortcuts::Shortcuts;
use crate::sync::lock;
use crate::text_input::TextInputHolder;
use crate::watch::ConfigWatcher;
use crate::web::WebHistoryPlugin;
use crate::writer::WriterHandle;

#[cfg(test)]
pub(crate) use self::test_hooks::HeldLock;

// Labels only: lets one log tell two cores apart without printing pointers.
pub(super) static NEXT_CORE_ID: AtomicU64 = AtomicU64::new(1);

/// Looks up the registered plugin and stable id of an `item_key` (`plugin:stable-id`).
pub(crate) fn find_plugin<'a>(
    plugins: &'a [Arc<dyn Plugin>],
    item_key: &'a str,
) -> Option<(usize, &'a Arc<dyn Plugin>, &'a str)> {
    let (name, stable_id) = item_key.split_once(':')?;
    let index = plugins.iter().position(|p| p.name() == name)?;
    Some((index, &plugins[index], stable_id))
}

/// Longest `flush` a caller may ask for: caps how long a caller can block waiting for disk drains.
pub const MAX_FLUSH: Duration = Duration::from_secs(60);

/// The folder inside the data folder that holds flash.db, its `-wal`/`-shm` and a damaged copy.
/// The config watcher watches the data folder root, so nothing that
/// is written on every pick may live there.
pub const DB_DIR: &str = "db";

/// The database folder of `data_dir`.
#[must_use]
pub fn db_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(DB_DIR)
}

/// The core handle. Every method is safe to call from any thread.
///
/// Lock order: the settings file lock, the
/// quicklinks, clipboard or snippets write lock, then ranking, then the writer. Nothing takes them
/// the other way round, and none is held while the event callback runs. The search thread never
/// waits for the clipboard lock: it loads the mirror snapshot, and only `try_lock`s to drop clips
/// the writer could not store. The writer never takes it, since delete and clear wait for
/// the writer while they hold it.
///
/// The key path ([`Core::key_typed`]) takes none of these: it reads an atomic, loads the
/// snippets snapshot and locks the snippets plugin's key-state mutex, which nothing else locks.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent opt-in scope feature flags"
)]
pub struct Core {
    pub(super) id: u64,
    pub(super) data_dir: PathBuf,
    pub(super) box_helper: Option<PathBuf>,
    pub(super) host_services: Option<Arc<dyn HostServices>>,
    pub(super) cloud: Option<Arc<CloudService>>,
    pub(super) rates: Option<Arc<crate::rates::RatesService>>,
    pub(super) events: Option<EventSink>,
    // Joined by `shutdown` so that no event reaches the app after the handle is gone.
    pub(super) workers: Arc<Mutex<Workers>>,
    // Set first in `shutdown`; the key path reads it instead of taking `workers`.
    pub(super) is_closing: Arc<AtomicBool>,
    pub(super) search: Arc<Shared>,
    pub(super) program_runs: Arc<ProgramRuns>,
    pub(super) plugins: Arc<[Arc<dyn Plugin>]>,
    // The plugins whose `hears_keys` is true, in registry order, computed once.
    pub(super) key_listeners: Arc<[Arc<dyn Plugin>]>,
    pub(super) clock: Arc<CoreClock>,
    pub(super) ranking: Arc<Ranking>,
    pub(super) settings: Arc<SettingsService>,
    pub(super) shortcuts: Arc<Shortcuts>,
    pub(super) dangling: Arc<Dangling>,
    pub(super) root_rules: Arc<RootRulesHolder>,
    pub(super) row_controls: bool,
    pub(super) tertiary_key: bool,
    pub(super) link_entries: bool,
    pub(super) query_history: QueryHistory,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) apps: Option<Arc<crate::plugins::apps::AppsPlugin>>,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) commands: Option<Arc<CommandsPlugin>>,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) quicklinks: Option<Arc<QuicklinksPlugin>>,
    // `None` in test registries without the plugin.
    pub(super) calculator: Option<Arc<CalculatorPlugin>>,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) calc_history: Option<Arc<CalcHistoryPlugin>>,
    pub(super) calc_history_enabled: bool,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) clipboard: Option<Arc<ClipboardPlugin>>,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) snippets: Option<Arc<SnippetsPlugin>>,
    // `None` in test registries without the plugin; its methods are then NotFound.
    pub(super) files: Option<Arc<FilesPlugin>>,
    // `None` in test registries without the plugin; its list is then NotFound.
    pub(super) fallbacks: Option<Arc<FallbacksPlugin>>,
    // `None` in test registries without the local plugins; their calls are then NotFound.
    pub(super) external: Option<Arc<ExternalPlugins>>,
    // `None` in test registries without the plugin; its refresh call is then InvalidArgument.
    pub(super) apple_shortcuts: Option<Arc<AppleShortcutsPlugin>>,
    pub(super) processes: Option<Arc<crate::plugins::processes::ProcessesPlugin>>,
    pub(super) audio: Option<Arc<crate::plugins::audio::AudioDevicesPlugin>>,
    pub(super) timer_state: Option<Arc<crate::plugins::timers::state::TimerState>>,
    pub(super) processes_enabled: bool,
    pub(super) audio_devices_enabled: bool,
    pub(super) timers_enabled: bool,
    // `None` in test registries without the text plugin; its calls are then InvalidArgument.
    pub(super) text: Option<Arc<TextPlugin>>,
    pub(super) text_input: Arc<TextInputHolder>,
    pub(super) selected_text: bool,
    pub(super) color_picker_enabled: bool,
    // `None` in test registries without the windows plugin; its calls are then NotFound.
    pub(super) windows: Option<Arc<WindowsPlugin>>,
    pub(super) open_windows: Option<Arc<crate::plugins::open_windows::OpenWindowsPlugin>>,
    pub(super) open_windows_enabled: bool,
    pub(super) snippet_templates: bool,
    pub(super) random: Option<Arc<crate::devtools::random::RandomStream>>,
    pub(super) menu_items: Option<Arc<crate::plugins::menu_items::MenuItemsPlugin>>,
    pub(super) menu_items_enabled: bool,
    pub(super) projects: Option<Arc<crate::plugins::projects::ProjectsPlugin>>,
    pub(super) obsidian: Option<Arc<crate::plugins::obsidian::ObsidianPlugin>>,
    pub(super) browser_history: Option<Arc<crate::plugins::browsers::BrowserHistoryPlugin>>,
    pub(super) bookmarks: Option<Arc<crate::plugins::browsers::BookmarksPlugin>>,
    pub(super) browser_tabs: Option<Arc<crate::plugins::browsers::BrowserTabsPlugin>>,
    pub(super) browser_tabs_enabled: bool,
    pub(super) shell: Option<Arc<crate::plugins::shell::ShellPlugin>>,
    pub(super) terminal_resolver: Option<Arc<crate::plugins::terminals::TerminalResolver>>,
    pub(super) packages: Option<Arc<crate::plugins::packages::PackagesPlugin>>,
    pub(super) monitor: Option<Arc<crate::plugins::monitor::MonitorPlugin>>,
    pub(super) ip_addresses: Option<Arc<crate::plugins::ip_addresses::IpAddressesPlugin>>,
    pub(super) bluetooth: Option<Arc<crate::plugins::bluetooth::BluetoothPlugin>>,
    pub(super) wifi: Option<Arc<crate::plugins::wifi::WifiPlugin>>,
    pub(super) shell_enabled: bool,
    pub(super) terminals_enabled: bool,
    pub(super) packages_enabled: bool,
    pub(super) monitor_enabled: bool,
    pub(super) ip_addresses_enabled: bool,
    pub(super) bluetooth_enabled: bool,
    pub(super) wifi_enabled: bool,
    pub(super) store: Option<Arc<crate::store::StorePlugin>>,
    pub(super) store_enabled: bool,
    pub(super) plugin_secrets_enabled: bool,
    pub(super) plugin_views_enabled: bool,
    pub(super) plugin_core_caps_enabled: bool,
    pub(super) plugin_commands_enabled: bool,
    pub(super) plugin_rich_ui_enabled: bool,
    pub(super) plugin_visuals_enabled: bool,
    pub(super) front_app: Arc<crate::front_app::FrontApp>,
    pub(super) file_selection: Option<Arc<crate::plugins::file_selection::FileSelectionPlugin>>,
    pub(super) file_selection_enabled: bool,
    pub(super) plugin_menu_bar_enabled: bool,
    pub(super) create_plugin_enabled: bool,
    pub(super) integrations_enabled: bool,
    pub(super) home_dir: Option<PathBuf>,
    pub(super) front_tab: Option<Arc<crate::plugins::front_tab::FrontTabPlugin>>,
    pub(super) front_tab_enabled: bool,
    pub(super) now_playing: Option<Arc<crate::plugins::now_playing::NowPlayingPlugin>>,
    pub(super) now_playing_enabled: bool,
    pub(super) web_history: Option<Arc<WebHistoryPlugin>>,
    pub(super) web_panel_enabled: bool,
    pub(super) plugin_oauth_enabled: bool,
    pub(super) oauth: Arc<crate::oauth::OAuthService>,
    pub(super) screenshots: Option<Arc<ScreenshotsPlugin>>,
    pub(super) screenshots_enabled: bool,
    pub(super) personal: PersonalBuiltins,
    pub(super) personal_flags: PersonalFlags,
    pub(super) emoji_enabled: bool,
    pub(super) small_wins_enabled: bool,
    pub(super) pack16_a: Pack16ABuiltins,
    pub(super) pack16_b: Pack16BBuiltins,
    pub(super) pack16_c: Pack16CBuiltins,
    pub(super) pack16_d: Pack16DBuiltins,
    pub(super) pack16_e: Pack16EBuiltins,
    pub(super) pack16_f: Pack16FBuiltins,
    pub(super) pack16_g: Pack16GBuiltins,
    pub(super) pack36_a: Pack36ABuiltins,
    pub(super) pack36_b: Pack36BBuiltins,
    pub(super) pack36_c: Pack36CBuiltins,
    pub(super) pack30_a: Pack30ABuiltins,
    pub(super) pack36_d: Pack36DBuiltins,
    pub(super) pack36_e: Pack36EBuiltins,
    pub(super) pack30_b: Pack30BBuiltins,
    pub(super) pack36_f: Pack36FBuiltins,
    pub(super) pack30_c: Pack30CBuiltins,
    pub(super) pack30_d: Pack30DBuiltins,
    pub(super) calendar: Arc<CalendarService>,
    pub(super) calendar_enabled: bool,
    pub(super) focus: Arc<crate::focus::FocusService>,
    pub(super) dictation: Arc<crate::dictation::DictationService>,
    pub(super) ai: Arc<crate::ai::AiService>,
    pub(super) agents: Arc<crate::agents::AgentsService>,
    pub(super) agents_enabled: bool,
    pub(super) mcp: Arc<crate::core::mcp::McpService>,
    pub(super) browser_bridge: Arc<crate::browser_bridge::BrowserBridgeService>,
    pub(super) studio: Arc<self::studio::StudioService>,
    pub(super) image_text: Arc<ImageTextLane>,
    pub(super) shown_scope: AtomicU32,
    pub(super) passwords: Option<Arc<Passwords>>,
    pub(super) onepassword_enabled: bool,
    pub(super) bitwarden_enabled: bool,
    pub(super) text_records_enabled: bool,
    pub(super) arguments_enabled: bool,
    pub(super) clip_tools_enabled: bool,
    pub(super) sync_enabled_flag: bool,
    pub(super) sync: Option<Arc<crate::sync_engine::SyncShared>>,
    // Each joined at its fixed point of `shutdown`, not with the other workers.
    pub(super) search_thread: Mutex<Option<JoinHandle<()>>>,
    pub(super) writer: Mutex<Option<(WriterHandle, JoinHandle<()>)>>,
    pub(super) indexer: Mutex<Option<(IndexerHandle, JoinHandle<()>)>>,
    pub(super) watcher: Mutex<Option<ConfigWatcher>>,
}

#[derive(Default)]
pub(crate) struct Workers {
    pub(crate) handles: Vec<JoinHandle<()>>,
    // Set once by `shutdown`; checked under the same lock as the spawn, so a callback that
    // re-enters while free waits for it cannot start a thread nobody joins.
    pub(crate) is_closing: bool,
}

impl Core {
    /// Queues a search and returns its query number at once. The result block arrives
    /// later through the event sink, from the search thread. Refused with
    /// [`Error::ShuttingDown`] once shutdown has started.
    pub fn search(&self, req: &SearchRequest<'_>) -> Result<u64, Error> {
        self.search_with_plugin_options(req, "", "")
    }

    /// Queues a search with optional plugin filter dropdown and pagination cursor (`api >= 1.12`).
    pub fn search_with_plugin_options(
        &self,
        req: &SearchRequest<'_>,
        filter: &str,
        cursor: &str,
    ) -> Result<u64, Error> {
        self.validate_search_scope(req.scope)?;
        if req.scope == crate::abi::Scope::StoreSource
            && !req.plugin.is_empty()
            && let Some(store) = &self.store
        {
            store.ensure_source_loaded(req.plugin);
        }
        self.release_other_integration_scopes(req.scope);
        if req.scope == crate::abi::Scope::BrowserTabs
            && let Some(browser_tabs) = &self.browser_tabs
        {
            browser_tabs.ensure_open();
        }
        let (f, c) = if self.plugin_rich_ui_enabled {
            (filter, cursor)
        } else {
            ("", "")
        };
        let max_text = self.query_text_cap(req.scope, req.plugin);
        let query_no = self
            .search
            .submit_with_plugin_options(req, max_text, f, c)?;
        let is_page_scope = req.scope == crate::abi::Scope::PluginPage;
        if (is_page_scope || req.scope == crate::abi::Scope::Plugin)
            && let Some(external) = &self.external
        {
            external.note_scope_query(req.plugin, query_no, is_page_scope);
        }
        Ok(query_no)
    }

    /// The action for row `row` of block `block_no` of `query_no`, the latest delivered query. Both blocks of a two-phase query resolve, each to what it showed. The plugin
    /// gets the row's argument. A successful pick teaches ranking: nothing for a
    /// plugin that does not learn, frecency only when the row carried an argument, otherwise
    /// frecency and the query pick of the block's folded query.
    pub fn activate(
        &self,
        query_no: u64,
        block_no: u64,
        row: u32,
        pick: Pick,
    ) -> Result<Action, Error> {
        let Resolved {
            key,
            folded,
            raw_query,
            arg,
            is_home,
            is_root_search,
        } = self.search.resolve(query_no, block_no, row)?;
        let (plugin, stable_id) = self.plugin_of(&key)?;
        self.validate_activate_pick(plugin.id(), pick)?;
        let action = plugin.activate(stable_id, &arg, pick)?;
        if matches!(action, Action::TimersChanged) {
            self.search.mark_stale();
        }
        if let Action::StoreTask(ref task) = action {
            self.enqueue_store_task(task);
        }
        if let Action::ShowList(ref list) = action {
            if list == "projects"
                && let Some(projects) = &self.projects
            {
                projects.ensure_loading();
            } else if list == "obsidian"
                && let Some(obsidian) = &self.obsidian
            {
                obsidian.ensure_loading();
            } else if list == "browser-history"
                && let Some(browser_history) = &self.browser_history
            {
                browser_history.ensure_loading();
            } else if list == "bookmarks"
                && let Some(bookmarks) = &self.bookmarks
            {
                bookmarks.ensure_loading();
            } else if list == "browser-tabs"
                && let Some(browser_tabs) = &self.browser_tabs
            {
                browser_tabs.ensure_open();
            }
        }
        // `[core] learning = false` records nothing new; what was learned still ranks.
        let learning_on = self.settings.snapshot().core().learning;
        if is_root_search && learning_on {
            self.query_history.record(&raw_query);
        }
        let non_learning_pick = !matches!(pick, Pick::Primary | Pick::Alternate)
            && matches!(
                plugin.id(),
                crate::abi::PluginId::BROWSER_HISTORY | crate::abi::PluginId::BOOKMARKS
            );
        if !plugin.learns() || !learning_on || non_learning_pick {
            return Ok(action);
        }
        let now = days(self.clock.now_ms());
        // Lock order: ranking, then writer. Nothing takes them the other way round.
        // A pick from the empty window has no typed text to remember it for, so it only counts
        // as a use; a pick for "" would boost the item in every later empty search.
        if arg.is_empty() && !is_home && plugin.learns_queries(stable_id) {
            self.ranking
                .record(&key, &folded, now, |ops| self.send_writes(ops));
        } else {
            // A query_picks row per argument (`gh rust`, `gh go`, ...) would only be junk.
            self.ranking
                .record_use(&key, now, |ops| self.send_writes(ops));
        }
        Ok(action)
    }

    /// The empty window's block, built now on the caller's thread from RAM only: flash's own rows,
    /// the pins in order, then suggested apps and commands by frecency. It takes a new query and
    /// block number, so every older search stops and delivers nothing, and it becomes the block
    /// [`Core::activate`] and [`Core::row_item_key`] resolve until a newer search is delivered. No
    /// event fires for it. A `suggestion_limit` above 12 is [`Error::InvalidArgument`]; once
    /// shutdown has started it is [`Error::ShuttingDown`].
    pub fn home(&self, req: &HomeRequest) -> Result<(AlignedBytes, HomeSections), Error> {
        self.refuse_when_closing()?;
        self.release_other_integration_scopes(crate::abi::Scope::Root);
        if let Some(passwords) = &self.passwords {
            passwords.on_scope_left(crate::plugins::passwords::Provider::OnePassword);
            passwords.on_scope_left(crate::plugins::passwords::Provider::Bitwarden);
        }
        if i64::from(req.suggestion_limit) > crate::settings::MAX_SUGGESTIONS {
            return Err(Error::InvalidArgument {
                what: "suggestion_limit",
            });
        }
        self.build_home_block(req)
    }

    /// The item key (`plugin:stable-id`) of row `row` of block `block_no` of `query_no`, under the
    /// same rules as [`Core::activate`]; it records nothing. The key may hold a path, so it is
    /// never logged. Refused once the core is closing, like every other call that starts work then.
    pub fn row_item_key(&self, query_no: u64, block_no: u64, row: u32) -> Result<String, Error> {
        self.refuse_when_closing()?;
        Ok(self.search.resolve(query_no, block_no, row)?.key)
    }

    /// The action list of row `row` of block `block_no` of `query_no`, in display order, resolved
    /// under the rules of [`Core::row_item_key`]. Whether the item is pinned is read now, whatever
    /// block the row came from. It records nothing and reads RAM only; it does not check that the
    /// item still exists, which a later [`Core::activate`] reports.
    pub fn row_actions(
        &self,
        query_no: u64,
        block_no: u64,
        row: u32,
    ) -> Result<Vec<RowAction>, Error> {
        self.refuse_when_closing_lock_free()?;
        let ResolvedKey {
            key,
            arg,
            row,
            sections,
        } = self.search.resolve_key(query_no, block_no, row)?;
        let (plugin, stable_id) = self.plugin_of(&key)?;
        let place = sections.map_or(RowPlace::Search, |s| s.place_of(row));
        let settings = self.settings.snapshot();
        let is_pinned = home_lists(&settings).0.contains(&key.as_str());
        let mut out = ActionsOut::new(place, is_pinned);
        plugin.row_actions_at(stable_id, &arg, place, &mut out);
        let is_password_item = matches!(
            plugin.id(),
            crate::abi::PluginId::ONEPASSWORD | crate::abi::PluginId::BITWARDEN
        ) && stable_id.starts_with("item.");
        let can_disable =
            self.row_controls && !is_password_item && disable_able(&self.plugins, &key);
        let learns = self.row_controls && !is_password_item && plugin.learns();
        let linkable = self.link_entries && crate::links::is_linkable(&self.plugins, &key);
        Ok(out.finish_with(RowActionFinish {
            row_controls: self.row_controls,
            disable_able: can_disable,
            learns,
            tertiary_key: self.tertiary_key,
            link_entries: self.link_entries,
            linkable,
        }))
    }

    /// Parses and validates a `flash://` link without checking whether the target item exists now.
    /// RAM only and allowed inside the event callback.
    pub fn link_parse(&self, url: &str) -> Result<crate::links::ParsedLink, Error> {
        self.refuse_when_closing_lock_free()?;
        crate::links::parse(&self.plugins, url)
    }

    /// Builds a single-row confirmation result block for `item_key` with optional `text` argument,
    /// replacing the resolvable block until a newer search is delivered.
    pub fn link_item_block(&self, item_key: &str, text: &str) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing()?;
        let mut builder = BlockBuilder::new();
        let mut last = LastBlock::default();
        let mut block = crate::links::build_item_block(
            &self.plugins,
            item_key,
            text,
            || self.search.begin_home(),
            &mut builder,
            &mut last,
        )?;
        self.search.keep_home(&mut block, &mut last);
        Ok(block)
    }

    /// Formats an ASCII `flash://item/<encoded key>` link for a linkable item.
    /// RAM only and allowed inside the event callback.
    pub fn link_for(&self, item_key: &str) -> Result<String, Error> {
        self.refuse_when_closing_lock_free()?;
        crate::links::format_item_link(&self.plugins, item_key)
    }

    /// One key the user typed: the decision comes back in the same
    /// call. Call it from one thread, for every key, in order. It never waits for the disk, the
    /// search thread or settings, never logs and allocates nothing; once shutdown has started it is
    /// [`Error::ShuttingDown`].
    ///
    /// The text of an [`KeyDecision::Expand`] is the snippet's own `Arc<str>`, which the plugin
    /// keeps alive until the next `key_typed` on this core or until the core is dropped, even when
    /// the snippet is updated or removed in between: a bridge may lend its bytes to the
    /// app for exactly that long.
    pub fn key_typed(&self, key: Key) -> Result<KeyDecision, Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let event = PluginEvent::KeyTyped(key);
        for listener in self.key_listeners.iter() {
            match catch_unwind(AssertUnwindSafe(|| listener.on_event(&event))) {
                // The first expansion decides; later listeners do not hear this key.
                Ok(Ok(Reply::Expand(expansion))) => return Ok(KeyDecision::Expand(expansion)),
                Ok(Ok(Reply::ExpandTemplate { erase, text })) => {
                    return Ok(KeyDecision::ExpandTemplate { erase, text });
                }
                Ok(Ok(Reply::ExpandThenKey(expansion))) => {
                    return Ok(KeyDecision::ExpandThenKey(expansion));
                }
                Ok(Ok(Reply::ExpandTemplateThenKey { erase, text })) => {
                    return Ok(KeyDecision::ExpandTemplateThenKey { erase, text });
                }
                Ok(Ok(Reply::ExpandArguments { erase, snippet_id })) => {
                    return Ok(KeyDecision::ExpandArguments { erase, snippet_id });
                }
                Ok(Ok(Reply::ExpandArgumentsThenKey { erase, snippet_id })) => {
                    return Ok(KeyDecision::ExpandArgumentsThenKey { erase, snippet_id });
                }
                Ok(Ok(Reply::None | Reply::Changed)) => {}
                Ok(Err(err)) => return Err(err),
                // One bad plugin cannot take the key path down; the key still reached the
                // target app, since the monitor only listens.
                Err(_) => {
                    error!(target: "flash::core", core_id = self.id, plugin = listener.name(), "a key listener panicked");
                }
            }
        }
        Ok(KeyDecision::None)
    }

    /// Replaces the installed apps. Invalid input changes nothing.
    pub fn apps_sync(&self, apps: &[AppRecord]) -> Result<(), Error> {
        self.route(&PluginEvent::AppsSync(apps))?;
        // The first successful sync arms the dangling report and always sends one.
        self.dangling.arm();
        Ok(())
    }

    /// Adds or updates `added` and removes the `removed` stable ids, atomically.
    pub fn apps_changed(&self, added: &[AppRecord], removed: &[&str]) -> Result<(), Error> {
        self.route(&PluginEvent::AppsChanged { added, removed })?;
        self.dangling.recount();
        Ok(())
    }

    /// The label this core uses in log lines.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }
    /// The data folder this core was created with.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub(super) fn send_writes(&self, ops: impl IntoIterator<Item = flash_store::WriteOp>) {
        if let Some((writer, _)) = lock(&self.writer).as_ref() {
            for op in ops {
                writer.send(op);
            }
        }
    }

    pub(super) fn builtin<'a, T>(
        &self,
        slot: Option<&'a Arc<T>>,
        what: &'static str,
    ) -> Result<&'a T, Error> {
        self.refuse_when_closing()?;
        slot.map(Arc::as_ref).ok_or(Error::NotFound { what })
    }

    // User content is written synchronously. The writer handle is cloned out of its
    // lock first, so a slow commit never blocks shutdown from taking it.
    pub(super) fn commit(&self, ops: Vec<flash_store::WriteOp>) -> Result<(), Error> {
        let writer = lock(&self.writer)
            .as_ref()
            .map(|(w, _)| w.clone())
            .ok_or(Error::ShuttingDown)?;
        writer.commit(ops)
    }

    // Every plugin hears every app event; any change makes the shown results stale.
    // Settings changes go to the owning plugin only, from the settings service.
    pub(super) fn route(&self, event: &PluginEvent<'_>) -> Result<(), Error> {
        let mut changed = false;
        for plugin in self.plugins.iter() {
            changed |= plugin.on_event(event)? == Reply::Changed;
        }
        if changed {
            self.search.mark_stale();
        }
        Ok(())
    }
    /// Returns a safe idle Flash Focus state JSON (Bridge v1 ABI compatibility no-op).
    pub fn focus_state_json(&self) -> Result<String, Error> {
        self.refuse_when_closing()?;
        crate::focus::FocusStatePayload::idle_state_json()
    }

    /// Safe idle no-op handler for Bridge v1 `flash_focus_command_json` (never starts timers or writes DB).
    pub fn focus_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        crate::focus::FocusStatePayload::idle_command_json(raw)
    }

    /// Executes one JSON-encoded offline Dictation command and returns its JSON result.
    pub fn dictation_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.dictation.sync_snapshot(&self.settings.snapshot());
        self.dictation
            .handle_command_json_with_ai(raw, &|local_only| self.ai.dictation_ai_target(local_only))
    }

    /// Returns the Flash AI state snapshot (providers, models, active stream, counts) as JSON.
    /// Never includes raw API keys.
    pub fn ai_state_json(&self) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.ai.state_json()
    }

    /// Executes one JSON-encoded Flash AI command and returns its JSON result.
    pub fn ai_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        let needs_context = raw.contains("\"ask\"")
            || raw.contains("\"chat_send\"")
            || raw.contains("\"resolve_context\"");
        let ctx = if needs_context {
            self.gather_ai_context()
        } else {
            crate::ai::context::AiContextInputs::default()
        };
        self.ai.handle_command_json(raw, &ctx)
    }

    /// Returns the Flash MCP Hub state snapshot (gateway mode, servers, clients, counts) as JSON.
    /// Never includes bearer tokens, env values, headers, or OAuth secrets.
    pub fn mcp_state_json(&self) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.mcp.state_json()
    }

    /// Executes one JSON-encoded Flash MCP Hub command (`{"op": ...}`) and returns its JSON result.
    pub fn mcp_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.mcp.handle_command_json(raw)
    }

    /// Returns whether `FLASH_CONFIG_FLAG2_AGENTS` was enabled by the host app.
    #[must_use]
    pub fn agents_enabled(&self) -> bool {
        self.agents_enabled
    }

    /// Returns the redacted Flash Agents state snapshot (projects, inbox, presence, active runs,
    /// pending approvals, and automations) as UTF-8 JSON.
    pub fn agents_state_json(&self) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.agents.state_json()
    }

    /// Executes one JSON-encoded Flash Agents command (`{"op": ...}`) and returns its UTF-8 JSON
    /// reply.
    pub fn agents_command_json(&self, raw: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        self.agents.handle_command_json(raw)
    }

    fn gather_ai_context(&self) -> crate::ai::context::AiContextInputs {
        let clipboard = self
            .clipboard
            .as_ref()
            .and_then(|c| c.latest_text().ok())
            .unwrap_or_default();
        let selection = self
            .text_input
            .snapshot()
            .map_or_default(|t| t.text.to_string());
        let front_app = match self.front_app.get() {
            crate::front_app::FrontAppKind::None => String::new(),
            kind => format!("{kind:?}"),
        };
        let notes = self
            .personal
            .notes
            .as_ref()
            .and_then(|n| n.list_notes().ok())
            .unwrap_or_default()
            .into_iter()
            .take(5)
            .map(|n| (n.title, n.body))
            .collect();
        let now_s = self.clock.now_ms() / 1000;
        let cal_snap = self.calendar.snapshot();
        let (zone, hour_12) = self.calendar.locale_parts();
        let calendar_events = cal_snap
            .events
            .iter()
            .filter(|e| e.all_day || e.end_s >= now_s)
            .take(8)
            .map(|e| {
                if e.all_day && !e.start_date.is_empty() {
                    format!("{} (all-day): {}", e.start_date, e.title)
                } else {
                    let (sy, sm, sd, sh, smin) =
                        crate::calendar::model::unix_to_local_parts(e.start_s, zone.as_ref());
                    let (_, _, _, eh, emin) = crate::calendar::model::unix_to_local_parts(
                        e.end_s.max(e.start_s),
                        zone.as_ref(),
                    );
                    let start_t = crate::calendar::model::format_clock_hm(sh, smin, hour_12);
                    let end_t = crate::calendar::model::format_clock_hm(eh, emin, hour_12);
                    format!("{sy:04}-{sm:02}-{sd:02} {start_t}–{end_t}: {}", e.title)
                }
            })
            .collect();
        let files = self.files.as_ref().map_or_default(|f| {
            f.search_metadata("", 10)
                .into_iter()
                .map(|info| info.path)
                .collect()
        });
        crate::ai::context::AiContextInputs {
            clipboard,
            selection,
            front_app,
            window_title: String::new(),
            notes,
            calendar_events,
            files,
            has_screen_image: false,
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.shutdown();
        info!(target: "flash::core", core_id = self.id, "core freed");
    }
}
