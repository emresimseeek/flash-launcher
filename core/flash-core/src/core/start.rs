//! Core start-up: opening the store, wiring plugins and starting background threads.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex};

use tracing::{info, warn};

use super::builders::{attach_rates_settings, init_cloud_and_sync};
use super::builtins::build_default_plugins;
pub(super) use super::builtins::{Builtins, RuntimeParts};
use super::personal::PersonalFlags;
use super::seed::WEB_SEARCHES;
use super::{Core, CoreConfig, Workers, db_dir, plugins_api};
use crate::clock::{CoreClock, civil_date, days};
use crate::dangling::Dangling;
use crate::error::Error;
use crate::image_text::ImageTextLane;
use crate::notice::Notice;
use crate::plugin::Plugin;
use crate::plugins::clipboard::{CLIPBOARD_SCHEMA, ClipAttach};
use crate::plugins::external::ExternalDeps;
use crate::plugins::files::{self, IndexerConfig};
use crate::program_runs::ProgramRuns;
use crate::ranking::Ranking;
use crate::root::RootRulesHolder;
use crate::search::{self, SearchStart, Shared};
use crate::settings::CLIPBOARD_HISTORY_SCHEMA;
use crate::settings::{SettingsService, SettingsStart};
use crate::shortcuts::Shortcuts;
use crate::sync::lock;
use crate::watch;
use crate::writer::{self, WriterHandle};

/// File name of `path` for messages and logs; never the full path.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

// What opening flash.db found that the user or the log should hear about.
fn report_open(started: &flash_store::Started, search: &Shared, id: u64) {
    if let Some(moved) = &started.moved_aside {
        let file = file_name(moved);
        warn!(target: "flash::core", core_id = id, file = %file, "flash.db was damaged and moved aside");
        search.post(Notice::Error(Error::DatabaseMovedAside { file }));
    }
    let skipped = started.skipped;
    if skipped.any() {
        // Counts only: no ids, hashes or text.
        warn!(
            target: "flash::core",
            core_id = id,
            snippets = skipped.snippets,
            quicklinks = skipped.quicklinks,
            clips = skipped.clips,
            ranking = skipped.ranking,
            window_commands = skipped.window_commands,
            window_layouts = skipped.window_layouts,
            "unreadable database rows skipped"
        );
        search.post(Notice::Error(Error::RowsSkipped {
            snippets: skipped.snippets,
            quicklinks: skipped.quicklinks,
            clips: skipped.clips,
            ranking: skipped.ranking,
            window_commands: skipped.window_commands,
            window_layouts: skipped.window_layouts,
        }));
    }
    let (frecency, picks) = started.pruned;
    if frecency + picks > 0 {
        info!(target: "flash::core", core_id = id, frecency, picks, "old ranking rows pruned");
    }
}

/// Opens flash.db in the `db` folder of `data_dir`, creating both folders first.
fn open_store(data_dir: &Path, now_ms: i64) -> Result<flash_store::Started, Error> {
    std::fs::create_dir_all(data_dir).map_err(|source| Error::Io {
        context: "creating the data folder",
        source,
    })?;
    let db = db_dir(data_dir);
    std::fs::create_dir_all(&db).map_err(|source| Error::Io {
        context: "creating the database folder",
        source,
    })?;
    Ok(flash_store::start(
        &db,
        civil_date(now_ms),
        days(now_ms),
        flash_search::PRUNE_AFTER_DAYS,
    )?)
}

/// Returns the schema version bounds compiled into this core build.
#[must_use]
pub fn store_schema_info() -> flash_store::SchemaInfo {
    flash_store::schema_info()
}

/// Backs up and prepares `flash.db` under `data_dir` for an older build targeting `target_version`.
pub fn prepare_store_downgrade(data_dir: &Path, target_version: u32) -> Result<bool, Error> {
    let db = db_dir(data_dir);
    Ok(flash_store::prepare_downgrade(&db, target_version)?)
}

impl Core {
    /// Creates a core with the built-in plugins: opens and migrates flash.db, loads the ranking
    /// mirror and the settings, then starts the search thread, the writer and the config watcher.
    ///
    /// A database written by a newer flash fails with [`Error::DatabaseTooNew`] and is not
    /// touched. A failure leaves no thread running.
    pub fn new(config: CoreConfig) -> Result<Core, Error> {
        Self::with_external(config, ExternalDeps::production())
    }

    /// [`Core::new`] with the local plugins read and run by `external`: tests and benches pass a
    /// fake host so no process starts.
    pub fn with_external(mut config: CoreConfig, external: ExternalDeps) -> Result<Core, Error> {
        config.validate()?;
        let clock = config
            .clock
            .get_or_insert_with(|| Arc::new(CoreClock::system()))
            .clone();
        let (plugins, builtins) = build_default_plugins(&config, external, &clock);
        Self::with_registry(config, plugins, builtins)
    }

    pub(super) fn with_registry(
        config: CoreConfig,
        plugins: Vec<Arc<dyn Plugin>>,
        mut builtins: Builtins,
    ) -> Result<Core, Error> {
        config.validate()?;
        let seed_web_searches = config.seed_web_searches;
        let (id, search, workers, is_closing, program_runs) = builtins.take_runtime();
        let clock = config
            .clock
            .clone()
            .unwrap_or_else(|| Arc::new(CoreClock::system()));
        let plugins: Arc<[Arc<dyn Plugin>]> = plugins.into();
        let key_listeners: Arc<[Arc<dyn Plugin>]> =
            plugins.iter().filter(|p| p.hears_keys()).cloned().collect();

        // Everything below up to the thread starts runs on the caller's thread, so start-up
        // problems are queued as notices before the thread that fires them exists.
        let now = clock.now_ms();
        // Open, prune and load share one corruption path, because damage in a table page only
        // shows up once rows are read.
        let started = open_store(&config.data_dir, now)?;
        report_open(&started, &search, id);
        let ranking = Arc::new(Ranking::from_rows(started.rows));
        builtins.load(
            (started.quicklinks, started.next_quicklink_id),
            (started.snippets, started.next_snippet_id),
            (started.window_commands, started.next_window_command_id),
            (started.window_layouts, started.next_window_layout_id),
            id,
        );
        let clip_rows = started.clips;
        let timer_rows = (started.timers, started.next_timer_id);
        let shell_history = started.shell_history;
        if let Some(external) = &builtins.external {
            external
                .command_meta()
                .load_initial(started.plugin_command_meta);
        }
        let shortcuts = Arc::new(Shortcuts::new());
        let dangling = Arc::new(Dangling::new(&plugins, &shortcuts, &search));
        let root_rules = Arc::new(RootRulesHolder::new(Arc::clone(&plugins), id));
        if let Some(fallbacks) = &builtins.fallbacks {
            fallbacks.attach_root_rules(Arc::clone(&root_rules));
            if let Some(external) = &builtins.external {
                fallbacks.attach_external(Arc::clone(external));
            }
        }
        builtins.small_wins.attach_shortcuts(Arc::clone(&shortcuts));
        let developer_mode = plugins_api::developer_mode_hook(
            config.developer_mode.clone(),
            builtins.external.as_ref(),
            builtins.commands.as_ref(),
            builtins.calendar.as_ref(),
        );
        let settings = Arc::new(SettingsService::start(SettingsStart {
            dir: &config.data_dir,
            plugins: Arc::clone(&plugins),
            shared: Arc::clone(&search),
            developer_mode: developer_mode.clone(),
            shortcuts: Arc::clone(&shortcuts),
            dangling: Arc::clone(&dangling),
            root_rules: Arc::clone(&root_rules),
            core_id: id,
        })?);
        if let Some(hook) = &developer_mode {
            hook(settings.developer_mode());
        }
        builtins.apply_start_settings(&settings);

        let core = build_core(
            id,
            config,
            workers,
            is_closing,
            search,
            program_runs,
            plugins,
            key_listeners,
            clock,
            ranking,
            settings,
            shortcuts,
            dangling,
            root_rules,
            builtins,
        );
        core.attach_external();
        let seed = seed_web_searches && !started.quicklink_seeds.iter().any(|s| s == WEB_SEARCHES);
        core.start_threads(started.writer, clip_rows, timer_rows, shell_history, seed)?;
        info!(target: "flash::core", core_id = core.id, "core created");
        Ok(core)
    }

    fn start_threads(
        &self,
        store: flash_store::WriterConn,
        clip_rows: Vec<flash_store::ClipRow>,
        timer_rows: (Vec<flash_store::TimerRow>, i64),
        shell_history: Vec<flash_store::ShellHistoryRow>,
        seed: bool,
    ) -> Result<(), Error> {
        let search_thread = search::spawn(SearchStart {
            shared: Arc::clone(&self.search),
            plugins: Arc::clone(&self.plugins),
            ranking: Arc::clone(&self.ranking),
            shortcuts: Arc::clone(&self.shortcuts),
            root_rules: Arc::clone(&self.root_rules),
            passwords: self.passwords.clone(),
            events: self.events.clone(),
            core_id: self.id,
        })
        .map_err(|source| Error::Io {
            context: "starting the search thread",
            source,
        })?;
        *lock(&self.search_thread) = Some(search_thread);
        let writer = writer::spawn(
            store,
            Arc::clone(&self.search),
            self.id,
            self.data_dir.clone(),
        )
        .map_err(|source| Error::Io {
            context: "starting the writer thread",
            source,
        })?;
        let writer_handle = writer.0.clone();
        *lock(&self.writer) = Some(writer);
        if let Some(ts) = &self.timer_state {
            ts.attach_writer(writer_handle.clone());
            ts.load(timer_rows.0, timer_rows.1);
        }
        if let Some(shell) = &self.shell {
            shell.attach(shell_history, writer_handle.clone());
        }
        if let Some(passwords) = &self.passwords {
            let writer_for_pw = writer_handle.clone();
            passwords.attach(
                Arc::clone(&self.ranking),
                Arc::clone(&self.dangling),
                Arc::new(move |ops| {
                    for op in ops {
                        writer_for_pw.send(op);
                    }
                }),
            );
        }
        self.attach_sync(writer_handle.clone());
        self.attach_focus_and_dictation(writer_handle.clone())?;
        self.attach_ai(writer_handle.clone())?;
        self.attach_mcp();
        self.attach_agents(writer_handle.clone())?;
        self.attach_browser_bridge();
        self.attach_studio();
        if let Some(store) = &self.store {
            store
                .runtime()
                .attach_settings(Arc::downgrade(&self.settings));
            if let Some(commands) = &self.commands {
                store.runtime().attach_commands(Arc::downgrade(commands));
            }
            if let Some(cloud) = &self.cloud {
                let cloud = Arc::clone(cloud);
                store
                    .runtime()
                    .attach_proxy_resolver(Arc::new(move |host: &str| {
                        cloud.proxy_choice_for(host)
                    }));
            }
            store.runtime().start_if_installed();
        }
        self.start_with_writer(clip_rows, writer_handle, seed)?;
        self.attach_core_caps();
        self.start_watcher();
        Ok(())
    }

    fn start_watcher(&self) {
        match watch::start(&self.data_dir, Arc::clone(&self.settings), self.id) {
            Ok(watcher) => *lock(&self.watcher) = Some(watcher),
            Err(err) => {
                // Not fatal: settings still work through the API, only hand edits wait
                // for the next start.
                warn!(target: "flash::core", core_id = self.id, "config.toml is not watched; hand edits apply at the next start");
                self.search.post(Notice::Error(Error::Io {
                    context: "watching config.toml",
                    source: std::io::Error::other(err),
                }));
            }
        }
    }

    // Everything that needs the writer: the seed worker, the clipboard and the file indexer.
    fn start_with_writer(
        &self,
        clip_rows: Vec<flash_store::ClipRow>,
        writer: WriterHandle,
        seed: bool,
    ) -> Result<(), Error> {
        if seed {
            self.start_seed(writer.clone())?;
        }
        self.attach_clipboard(clip_rows, writer.clone())?;
        self.attach_image_text(writer.clone());
        self.attach_calendar(writer.clone());
        self.attach_calc_history(writer.clone());
        self.attach_web_history(writer.clone());
        self.start_indexer(writer)
    }

    // After the writer, so a rename's ranking writes always have a writer to go to.
    fn start_indexer(&self, writer: WriterHandle) -> Result<(), Error> {
        let Some(files) = &self.files else {
            return Ok(());
        };
        // Weak: the tracker holds the plugins, and so this hook, itself.
        let dangling = Arc::downgrade(&self.dangling);
        let _ = files.shared().on_published.set(Box::new(move || {
            if let Some(dangling) = dangling.upgrade() {
                dangling.recount_if_files_targeted();
            }
        }));
        let started = files::spawn(IndexerConfig {
            dir: files::index_dir(&self.data_dir),
            files: Arc::clone(files.shared()),
            search: Arc::clone(&self.search),
            ranking: Arc::clone(&self.ranking),
            writer,
            core_id: self.id,
        })
        .map_err(|source| Error::Io {
            context: "starting the indexer thread",
            source,
        })?;
        files.attach_indexer(started.0.clone());
        *lock(&self.indexer) = Some(started);
        Ok(())
    }

    // Before `new` returns, so no app call can reach the plugin unattached.
    fn attach_clipboard(
        &self,
        rows: Vec<flash_store::ClipRow>,
        writer: WriterHandle,
    ) -> Result<(), Error> {
        let Some(clipboard) = &self.clipboard else {
            return Ok(());
        };
        let search_reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let newest_use = search_reader.newest_clip_use()?;
        // One run-time warn per core for an unreadable row, whichever reader meets it.
        let app_reader = flash_store::open_reader(&db_dir(&self.data_dir))?
            .sharing_warnings_with(&search_reader);
        clipboard.attach(ClipAttach {
            rows,
            newest_use,
            search_reader,
            app_reader,
            writer,
            clock: Arc::clone(&self.clock),
            shared: Arc::clone(&self.search),
            data_dir: self.data_dir.clone(),
            settings: self
                .settings
                .snapshot()
                .section(CLIPBOARD_SCHEMA.section)
                .cloned(),
            history_settings: self
                .settings
                .snapshot()
                .section(CLIPBOARD_HISTORY_SCHEMA.section)
                .cloned(),
            host_services: self.host_services.clone(),
        });
        Ok(())
    }

    fn attach_calc_history(&self, writer: WriterHandle) {
        let Some(calc_history) = &self.calc_history else {
            return;
        };
        calc_history.attach(writer, db_dir(&self.data_dir));
    }

    fn attach_focus_and_dictation(&self, writer: WriterHandle) -> Result<(), Error> {
        let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let categories = reader
            .load_focus_categories()?
            .into_iter()
            .map(crate::focus::state::FocusCategory::from_row)
            .collect();
        let session = reader
            .load_focus_session()?
            .map(crate::focus::state::FocusSession::from_row);
        let history = reader.load_dictation_history(flash_store::MAX_DICTATION_HISTORY)?;
        let snap = self.settings.snapshot();
        self.focus.attach(
            categories,
            session,
            crate::focus::FocusDefaults::from_snapshot(&snap),
            writer.clone(),
            Arc::clone(&self.search),
        );
        self.dictation.attach(
            history,
            crate::dictation::DictationSettings::from_snapshot(&snap),
            writer,
            Arc::clone(&self.search),
        );
        Ok(())
    }

    fn attach_ai(&self, writer: WriterHandle) -> Result<(), Error> {
        let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let commands = reader.load_ai_commands()?;
        let chats = reader.load_ai_chats()?;
        let mut messages = Vec::with_capacity(chats.len());
        for chat in &chats {
            let rows = reader.load_ai_messages(&chat.id)?;
            messages.push((chat.id.clone(), rows));
        }
        let memories = reader.load_ai_memories()?;
        let quick_history = reader.load_ai_quick_history()?;
        let cached_models = reader.load_ai_model_cache()?;
        let snap = self.settings.snapshot();
        self.ai.attach(
            writer,
            Arc::clone(&self.search),
            self.host_services.clone(),
            crate::ai::AiSettings::from_snapshot(&snap),
            commands,
            chats,
            messages,
            memories,
            quick_history,
            cached_models,
        );
        if let Some(cmds_plugin) = &self.commands {
            let initial: Vec<_> = self
                .ai
                .custom_commands_snapshot()
                .into_iter()
                .map(|c| crate::plugins::commands::CustomAiCommandEntry {
                    id: c.id,
                    title: c.title,
                    slug: c.slug,
                    icon: c.icon,
                })
                .collect();
            if !initial.is_empty() {
                cmds_plugin.set_custom_ai_commands(initial);
            }
            let cmds_for_obs = Arc::clone(cmds_plugin);
            let search_for_obs = Arc::clone(&self.search);
            self.ai.set_commands_observer(Arc::new(move |custom_cmds| {
                let entries = custom_cmds
                    .into_iter()
                    .map(|c| crate::plugins::commands::CustomAiCommandEntry {
                        id: c.id,
                        title: c.title,
                        slug: c.slug,
                        icon: c.icon,
                    })
                    .collect();
                cmds_for_obs.set_custom_ai_commands(entries);
                search_for_obs.mark_stale();
            }));
        }
        let ai_for_hook = Arc::clone(&self.ai);
        self.settings.set_ai_hook(Arc::new(move |next_snap| {
            ai_for_hook.on_settings_changed(next_snap);
        }));
        Ok(())
    }

    fn attach_mcp(&self) {
        let snap = self.settings.snapshot();
        let mcp_settings = crate::core::mcp::McpSettings::from_snapshot(&snap);
        let local_server = Arc::new(crate::core::mcp_local::FlashLocalMcpServer::new(
            mcp_settings.local_server_enabled,
            mcp_settings.local_server_write_enabled,
            crate::core::mcp_local::LocalMcpDeps {
                clock: Arc::clone(&self.clock),
                notes: self.personal.notes.clone(),
                calendar: Arc::clone(&self.calendar),
                clipboard: self.clipboard.clone(),
                snippets: self.snippets.clone(),
                files: self.files.clone(),
                windows: self.windows.clone(),
                agents: Some(Arc::clone(&self.agents)),
            },
        ));
        self.mcp
            .attach(Arc::clone(&self.search), local_server, mcp_settings);
        self.ai.attach_mcp(Arc::clone(&self.mcp));
        let mcp_for_hook = Arc::clone(&self.mcp);
        self.settings.set_mcp_hook(Arc::new(move |next_snap| {
            mcp_for_hook.on_settings_changed(next_snap);
        }));
    }

    fn attach_agents(&self, writer: WriterHandle) -> Result<(), Error> {
        let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let projects = reader.load_agent_projects()?;
        let threads = reader.load_agent_inbox_threads(true)?;
        let mut runs = Vec::new();
        for thread in &threads {
            runs.extend(reader.load_agent_runs(&thread.id)?);
        }
        let approvals = reader.load_pending_agent_approvals()?;
        let automations = reader.load_agent_automations()?;
        let mcp_overrides = reader.load_agent_project_mcp_overrides()?;
        let mcp_trusts = reader.load_agent_project_mcp_trusts()?;
        let environments = reader.load_agent_environments()?;
        let project_links = reader.load_agent_project_links()?;
        let pending_ops = reader.load_agent_remote_pending_ops()?;
        let max_outbox_seq = reader.max_agent_remote_outbox_seq()?;
        let snap = self.settings.snapshot();
        let mut agents_cfg = crate::settings::AgentsSettings::from_snapshot(&snap);
        if !self.agents_enabled {
            agents_cfg.enabled = false;
        }
        self.agents.attach(
            writer,
            Arc::clone(&self.search),
            Arc::clone(&self.ai),
            Arc::clone(&self.mcp),
            self.host_services.clone(),
            self.agents_enabled,
            agents_cfg,
            crate::agents::AgentsLoadedRows {
                projects,
                threads,
                runs,
                approvals,
                automations,
                mcp_overrides,
                mcp_trusts,
                environments,
                project_links,
                pending_ops,
                max_outbox_seq,
            },
        );
        let agents_for_hook = Arc::clone(&self.agents);
        self.settings.set_agents_hook(Arc::new(move |next_snap| {
            agents_for_hook.on_settings_changed(next_snap);
        }));
        Ok(())
    }

    fn attach_browser_bridge(&self) {
        let snap = self.settings.snapshot();
        let browser_settings = crate::browser_bridge::BrowserBridgeSettings::from_snapshot(&snap);
        self.browser_bridge
            .attach(Arc::clone(&self.search), browser_settings);
        if let Some(browser_tabs) = &self.browser_tabs {
            browser_tabs.attach_bridge(Arc::clone(&self.browser_bridge));
            let tabs_plugin = Arc::clone(browser_tabs);
            self.browser_bridge.set_tabs_observer(Arc::new(move |tabs| {
                tabs_plugin.set_bridge_tabs(&tabs);
            }));
        }
        let bridge_for_hook = Arc::clone(&self.browser_bridge);
        self.settings.set_browser_hook(Arc::new(move |next_snap| {
            bridge_for_hook.on_settings_changed(next_snap);
        }));
    }

    fn attach_studio(&self) {
        let snap = self.settings.snapshot();
        self.studio
            .attach(Arc::clone(&self.search), &self.data_dir, &snap);
        let studio_for_hook = Arc::clone(&self.studio);
        let dir_for_hook = self.data_dir.clone();
        self.settings.set_studio_hook(Arc::new(move |next_snap| {
            studio_for_hook.on_settings_changed(&dir_for_hook, next_snap);
        }));
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "internal constructor assembling Core struct literal from start()"
)]
fn build_core(
    id: u64,
    config: CoreConfig,
    workers: Arc<Mutex<Workers>>,
    is_closing: Arc<AtomicBool>,
    search: Arc<Shared>,
    program_runs: Arc<ProgramRuns>,
    plugins: Arc<[Arc<dyn Plugin>]>,
    key_listeners: Arc<[Arc<dyn Plugin>]>,
    clock: Arc<CoreClock>,
    ranking: Arc<Ranking>,
    settings: Arc<SettingsService>,
    shortcuts: Arc<Shortcuts>,
    dangling: Arc<Dangling>,
    root_rules: Arc<RootRulesHolder>,
    builtins: Builtins,
) -> Core {
    let (cloud, sync) = init_cloud_and_sync(&config, &clock, &settings);
    let calendar = builtins.calendar.unwrap_or_else(|| {
        crate::calendar::CalendarService::new(
            db_dir(&config.data_dir),
            Arc::clone(&clock),
            config.host_services.clone(),
        )
    });
    let oauth = super::plugins_api::init_oauth(
        &config,
        &clock,
        &search,
        builtins.external.as_ref(),
        Some(&calendar),
    );
    let personal_flags = PersonalFlags::from_config(&config);
    let host_services = config.host_services;
    attach_rates_settings(builtins.rates.as_ref(), &settings);
    let image_text = builtins
        .image_text
        .unwrap_or_else(|| ImageTextLane::new(Arc::clone(&search), false, false));
    let focus = builtins
        .focus
        .unwrap_or_else(|| Arc::new(crate::focus::FocusService::new(Arc::clone(&clock))));
    let dictation = builtins
        .dictation
        .unwrap_or_else(|| Arc::new(crate::dictation::DictationService::new(Arc::clone(&clock))));
    let ai = Arc::new(crate::ai::AiService::new(
        Arc::clone(&clock),
        env!("CARGO_PKG_VERSION").to_owned(),
    ));
    let agents = Arc::new(crate::agents::AgentsService::new(
        config.data_dir.clone(),
        Arc::clone(&clock),
    ));
    let mcp = Arc::new(crate::core::mcp::McpService::new(
        env!("CARGO_PKG_VERSION").to_owned(),
    ));
    let browser_bridge = Arc::new(crate::browser_bridge::BrowserBridgeService::new(
        config.data_dir.clone(),
        config.home_dir.clone(),
        config.box_helper.clone(),
        Arc::clone(&clock),
    ));
    let studio = Arc::new(super::studio::StudioService::new(&config.data_dir));
    Core {
        id,
        data_dir: config.data_dir,
        box_helper: config.box_helper,
        host_services,
        cloud,
        rates: builtins.rates,
        events: config.events,
        workers,
        is_closing,
        search,
        program_runs,
        plugins,
        key_listeners,
        clock,
        ranking,
        settings,
        shortcuts,
        dangling,
        root_rules,
        row_controls: config.row_controls,
        tertiary_key: config.tertiary_key,
        link_entries: config.link_entries,
        query_history: crate::history::QueryHistory::default(),
        apps: builtins.apps,
        commands: builtins.commands,
        quicklinks: builtins.quicklinks,
        calculator: builtins.calculator,
        calc_history: builtins.calc_history,
        calc_history_enabled: config.calc_history,
        web_history: builtins.web_history,
        web_panel_enabled: config.web_panel,
        plugin_oauth_enabled: config.plugin_oauth,
        oauth,
        screenshots: builtins.screenshots,
        screenshots_enabled: config.screenshots,
        personal: builtins.personal,
        personal_flags,
        emoji_enabled: config.emoji,
        small_wins_enabled: config.small_wins,
        pack16_a: builtins.pack16_a,
        pack16_b: builtins.pack16_b,
        pack16_c: builtins.pack16_c,
        pack16_d: builtins.pack16_d,
        pack16_e: builtins.pack16_e,
        pack16_f: builtins.pack16_f,
        pack16_g: builtins.pack16_g,
        pack36_a: builtins.pack36_a,
        pack36_b: builtins.pack36_b,
        pack36_c: builtins.pack36_c,
        pack30_a: builtins.pack30_a,
        pack36_d: builtins.pack36_d,
        pack36_e: builtins.pack36_e,
        pack30_b: builtins.pack30_b,
        pack36_f: builtins.pack36_f,
        pack30_c: builtins.pack30_c,
        pack30_d: builtins.pack30_d,
        calendar,
        calendar_enabled: config.calendar,
        focus,
        dictation,
        ai,
        agents,
        agents_enabled: config.agents,
        mcp,
        browser_bridge,
        studio,
        image_text,
        clipboard: builtins.clipboard,
        snippets: builtins.snippets,
        files: builtins.files,
        fallbacks: builtins.fallbacks,
        external: builtins.external,
        apple_shortcuts: builtins.apple_shortcuts,
        processes: builtins.processes,
        audio: builtins.audio,
        timer_state: builtins.timer_state,
        processes_enabled: config.processes,
        audio_devices_enabled: config.audio_devices,
        timers_enabled: config.timers,
        text: builtins.text,
        text_input: builtins.text_input,
        selected_text: config.selected_text,
        color_picker_enabled: config.color_picker,
        windows: builtins.windows,
        open_windows: builtins.open_windows,
        open_windows_enabled: config.open_windows,
        snippet_templates: config.snippet_templates,
        random: builtins.random,
        menu_items: builtins.menu_items,
        menu_items_enabled: config.menu_items,
        projects: builtins.projects,
        obsidian: builtins.obsidian,
        browser_history: builtins.browser_history,
        bookmarks: builtins.bookmarks,
        browser_tabs: builtins.browser_tabs,
        browser_tabs_enabled: config.browser_tabs,
        shell: builtins.shell,
        terminal_resolver: builtins.terminal_resolver,
        packages: builtins.packages,
        monitor: builtins.monitor,
        ip_addresses: builtins.ip_addresses,
        bluetooth: builtins.bluetooth,
        wifi: builtins.wifi,
        store: builtins.store,
        shell_enabled: config.shell,
        terminals_enabled: config.terminals,
        packages_enabled: config.packages,
        monitor_enabled: config.monitor,
        ip_addresses_enabled: config.ip_addresses,
        bluetooth_enabled: config.bluetooth,
        wifi_enabled: config.wifi,
        store_enabled: config.store,
        plugin_secrets_enabled: config.plugin_secrets,
        plugin_views_enabled: config.plugin_views,
        plugin_core_caps_enabled: config.plugin_core_caps,
        plugin_commands_enabled: config.plugin_commands,
        plugin_rich_ui_enabled: config.plugin_rich_ui,
        plugin_visuals_enabled: config.plugin_visuals,
        front_app: builtins.front_app,
        file_selection: builtins.file_selection,
        file_selection_enabled: config.file_selection,
        plugin_menu_bar_enabled: config.plugin_menu_bar,
        create_plugin_enabled: config.create_plugin,
        integrations_enabled: config.integrations,
        home_dir: std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from),
        front_tab: builtins.front_tab,
        front_tab_enabled: config.front_tab,
        now_playing: builtins.now_playing,
        now_playing_enabled: config.now_playing,
        shown_scope: AtomicU32::new(crate::abi::Scope::Root as u32),
        passwords: builtins.passwords,
        onepassword_enabled: config.onepassword,
        bitwarden_enabled: config.bitwarden,
        text_records_enabled: config.text_records,
        arguments_enabled: config.arguments,
        clip_tools_enabled: config.clip_tools,
        sync_enabled_flag: config.sync,
        sync,
        search_thread: Mutex::new(None),
        writer: Mutex::new(None),
        indexer: Mutex::new(None),
        watcher: Mutex::new(None),
    }
}
