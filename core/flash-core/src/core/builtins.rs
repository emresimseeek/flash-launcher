//! Built-in plugin registry, runtime parts, and default plugin assembly.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tracing::warn;

use super::builders::{
    build_integration_plugins, build_password_plugins, build_shell_packages_plugins,
    build_system_plugins, new_runtime_parts, push_plugin,
};
use super::calendar::build_calendar;
use super::capture::{build_capture, clipboard_features, native_features};
use super::pack16_a::{Pack16ABuiltins, build_pack16_a_plugins};
use super::pack16_b::{Pack16BBuiltins, build_pack16_b_plugins};
use super::pack16_c::{Pack16CBuiltins, build_pack16_c_plugins};
use super::pack16_d::{Pack16DBuiltins, build_pack16_d_plugins};
use super::pack16_e::{Pack16EBuiltins, build_pack16_e_plugins};
use super::pack16_f::{Pack16FBuiltins, build_pack16_f_plugins};
use super::pack16_g::{Pack16GBuiltins, build_pack16_g_plugins};
use super::pack30_a::{Pack30ABuiltins, build_pack30_a_plugins};
use super::pack30_b::{Pack30BBuiltins, build_pack30_b_plugins};
use super::pack30_c::{Pack30CBuiltins, build_pack30_c_plugins};
use super::pack30_d::{Pack30DBuiltins, build_pack30_d_plugins};
use super::pack36_a::{Pack36ABuiltins, build_pack36_a_plugins};
use super::pack36_b::{Pack36BBuiltins, build_pack36_b_plugins};
use super::pack36_c::{Pack36CBuiltins, build_pack36_c_plugins};
use super::pack36_d::{Pack36DBuiltins, build_pack36_d_plugins};
use super::pack36_e::{Pack36EBuiltins, build_pack36_e_plugins};
use super::pack36_f::{Pack36FBuiltins, build_pack36_f_plugins};
use super::personal::{PersonalBuiltins, build_personal_plugins};
use super::small_wins::{SmallWinsBuiltins, build_small_wins_plugins};
use super::{CoreConfig, NEXT_CORE_ID, Workers};
use crate::clock::CoreClock;
use crate::devtools::random::RandomStream;
use crate::front_app::FrontApp;
use crate::image_text::ImageTextLane;
use crate::plugin::Plugin;
use crate::plugins::apple_shortcuts::AppleShortcutsPlugin;
use crate::plugins::apps::AppsPlugin;
use crate::plugins::audio::AudioDevicesPlugin;
use crate::plugins::bluetooth::BluetoothPlugin;
use crate::plugins::browsers::{
    BROWSERS_SCHEMA, BookmarksPlugin, BrowserHistoryPlugin, BrowserTabsPlugin, BrowsersTailPlugin,
};
use crate::plugins::calc_history::CalcHistoryPlugin;
use crate::plugins::calculator::{CALCULATOR_SCHEMA, CalculatorPlugin};
use crate::plugins::capture::CapturePlugin;
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::commands::{CommandsPlugin, command_groups};
use crate::plugins::devtools::{DEVTOOLS_SCHEMA, DevToolsPlugin};
use crate::plugins::emoji::EMOJI_SCHEMA;
use crate::plugins::external::{
    ExternalDeps, ExternalEntries, ExternalPageRows, ExternalPlugins, ExternalRows,
};
use crate::plugins::fallbacks::FallbacksPlugin;
use crate::plugins::file_selection::FileSelectionPlugin;
use crate::plugins::files::{FILES_SCHEMA, FilesPlugin};
use crate::plugins::front_tab::FrontTabPlugin;
use crate::plugins::ip_addresses::IpAddressesPlugin;
use crate::plugins::menu_items::MenuItemsPlugin;
use crate::plugins::monitor::MonitorPlugin;
use crate::plugins::now_playing::NowPlayingPlugin;
use crate::plugins::obsidian::{OBSIDIAN_SCHEMA, ObsidianPlugin, ObsidianTailPlugin};
use crate::plugins::open_windows::OpenWindowsPlugin;
use crate::plugins::packages::{PACKAGES_SCHEMA, PackagesPlugin};
use crate::plugins::passwords::{
    BITWARDEN_SCHEMA, ONEPASSWORD_SCHEMA, PasswordPlugin, Passwords, Provider,
};
use crate::plugins::processes::ProcessesPlugin;
use crate::plugins::projects::{IntegrationPresence, PROJECTS_SCHEMA, ProjectsPlugin};
use crate::plugins::quicklinks::{QuicklinksFeatures, QuicklinksPlugin};
use crate::plugins::screenshots::ScreenshotsPlugin;
use crate::plugins::settings_panes::SettingsPanesPlugin;
use crate::plugins::shell::{SHELL_SCHEMA, ShellPlugin};
use crate::plugins::snippets::{SNIPPETS_SCHEMA, SnippetsFeatures, SnippetsPlugin};
use crate::plugins::terminals::{TERMINALS_SCHEMA, TerminalResolver, TerminalsPlugin};
use crate::plugins::text::TextPlugin;
use crate::plugins::timers::{TIMERS_SCHEMA, TimerListPlugin, TimersPlugin, state::TimerState};
use crate::plugins::wifi::WifiPlugin;
use crate::plugins::windows::{WINDOWS_SCHEMA, WindowsPlugin};
use crate::program_runs::{OsProgramRunner, ProgramRuns};
use crate::search::Shared;
use crate::settings::SettingsService;
use crate::text_input::TextInputHolder;
use crate::web::WebHistoryPlugin;

/// The built-in plugins the core talks to beyond the plugin trait: quicklink and snippet storage,
/// the calculator's and snippets' start-up settings, the clipboard's attach.
#[derive(Default)]
pub(super) struct Builtins {
    pub(super) apps: Option<Arc<AppsPlugin>>,
    pub(super) commands: Option<Arc<CommandsPlugin>>,
    pub(super) quicklinks: Option<Arc<QuicklinksPlugin>>,
    pub(super) calculator: Option<Arc<CalculatorPlugin>>,
    pub(super) calc_history: Option<Arc<CalcHistoryPlugin>>,
    pub(super) web_history: Option<Arc<WebHistoryPlugin>>,
    pub(super) screenshots: Option<Arc<ScreenshotsPlugin>>,
    pub(super) calendar: Option<Arc<crate::calendar::CalendarService>>,
    pub(super) calendar_plugin: Option<Arc<crate::plugins::calendar::CalendarPlugin>>,
    pub(super) focus: Option<Arc<crate::focus::FocusService>>,
    pub(super) focus_plugin: Option<Arc<crate::focus::FocusPlugin>>,
    pub(super) dictation: Option<Arc<crate::dictation::DictationService>>,
    pub(super) capture: Option<Arc<CapturePlugin>>,
    pub(super) personal: PersonalBuiltins,
    pub(super) small_wins: SmallWinsBuiltins,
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
    pub(super) image_text: Option<Arc<ImageTextLane>>,
    pub(super) clipboard: Option<Arc<ClipboardPlugin>>,
    pub(super) snippets: Option<Arc<SnippetsPlugin>>,
    pub(super) files: Option<Arc<FilesPlugin>>,
    pub(super) fallbacks: Option<Arc<FallbacksPlugin>>,
    pub(super) external: Option<Arc<ExternalPlugins>>,
    pub(super) apple_shortcuts: Option<Arc<AppleShortcutsPlugin>>,
    pub(super) processes: Option<Arc<ProcessesPlugin>>,
    pub(super) audio: Option<Arc<AudioDevicesPlugin>>,
    pub(super) timers: Option<Arc<TimersPlugin>>,
    pub(super) timer_state: Option<Arc<TimerState>>,
    pub(super) text: Option<Arc<TextPlugin>>,
    pub(super) windows: Option<Arc<WindowsPlugin>>,
    pub(super) devtools: Option<Arc<DevToolsPlugin>>,
    pub(super) open_windows: Option<Arc<OpenWindowsPlugin>>,
    pub(super) random: Option<Arc<RandomStream>>,
    pub(super) menu_items: Option<Arc<MenuItemsPlugin>>,
    pub(super) emoji: Option<Arc<crate::plugins::emoji::EmojiPlugin>>,
    pub(super) passwords: Option<Arc<Passwords>>,
    pub(super) projects: Option<Arc<ProjectsPlugin>>,
    pub(super) obsidian: Option<Arc<ObsidianPlugin>>,
    pub(super) browser_history: Option<Arc<BrowserHistoryPlugin>>,
    pub(super) bookmarks: Option<Arc<BookmarksPlugin>>,
    pub(super) browser_tabs: Option<Arc<BrowserTabsPlugin>>,
    pub(super) shell: Option<Arc<ShellPlugin>>,
    pub(super) terminals: Option<Arc<TerminalsPlugin>>,
    pub(super) terminal_resolver: Option<Arc<TerminalResolver>>,
    pub(super) packages: Option<Arc<PackagesPlugin>>,
    pub(super) monitor: Option<Arc<MonitorPlugin>>,
    pub(super) ip_addresses: Option<Arc<IpAddressesPlugin>>,
    public_ip: Option<Arc<crate::plugins::public_ip::PublicIpPlugin>>,
    pub(super) rates: Option<Arc<crate::rates::RatesService>>,
    pub(super) bluetooth: Option<Arc<BluetoothPlugin>>,
    pub(super) wifi: Option<Arc<WifiPlugin>>,
    pub(super) store: Option<Arc<crate::store::StorePlugin>>,
    pub(super) front_app: Arc<FrontApp>,
    pub(super) file_selection: Option<Arc<FileSelectionPlugin>>,
    pub(super) front_tab: Option<Arc<FrontTabPlugin>>,
    pub(super) now_playing: Option<Arc<NowPlayingPlugin>>,
    pub(super) text_input: Arc<TextInputHolder>,
    pub(super) core_id: Option<u64>,
    pub(super) search: Option<Arc<Shared>>,
    pub(super) workers: Option<Arc<Mutex<Workers>>>,
    pub(super) is_closing: Option<Arc<AtomicBool>>,
    pub(super) program_runs: Option<Arc<ProgramRuns>>,
}

impl Builtins {
    #[expect(
        clippy::type_complexity,
        reason = "internal tuple unpacking five runtime primitives built together"
    )]
    pub(super) fn take_runtime(
        &mut self,
    ) -> (
        u64,
        Arc<Shared>,
        Arc<Mutex<Workers>>,
        Arc<AtomicBool>,
        Arc<ProgramRuns>,
    ) {
        let id = self
            .core_id
            .take()
            .unwrap_or_else(|| NEXT_CORE_ID.fetch_add(1, Ordering::Relaxed));
        let search = self.search.take().unwrap_or_else(Shared::new);
        let workers = self
            .workers
            .take()
            .unwrap_or_else(|| Arc::new(Mutex::new(Workers::default())));
        let is_closing = self
            .is_closing
            .take()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let program_runs = self.program_runs.take().unwrap_or_else(|| {
            Arc::new(ProgramRuns::new(
                id,
                Arc::clone(&is_closing),
                Arc::clone(&workers),
                Arc::clone(&search),
                Arc::new(OsProgramRunner),
            ))
        });
        (id, search, workers, is_closing, program_runs)
    }

    // The user content loaded at start-up, before any thread runs.
    pub(super) fn load(
        &self,
        quicklinks: (Vec<flash_store::QuicklinkRow>, i64),
        snippets: (Vec<flash_store::SnippetRow>, i64),
        window_commands: (Vec<flash_store::WindowCommandRow>, i64),
        window_layouts: (Vec<flash_store::WindowLayoutRow>, i64),
        core_id: u64,
    ) {
        if let Some(plugin) = &self.quicklinks {
            plugin.load(quicklinks.0, quicklinks.1);
        }
        if let Some(plugin) = &self.snippets {
            let disabled = plugin.load(snippets.0, snippets.1);
            if disabled > 0 {
                // The count only: keywords are typed triggers and never reach the log.
                warn!(target: "flash::core", core_id, disabled, "snippets with conflicting keywords disabled");
            }
        }
        if let Some(plugin) = &self.windows {
            plugin.load(
                window_commands.0,
                window_commands.1,
                window_layouts.0,
                window_layouts.1,
            );
        }
    }

    // The start-up delivery of [calculator], [snippets] and [files]; later changes arrive as
    // SettingsChanged.
    pub(super) fn apply_start_settings(&self, settings: &SettingsService) {
        let snapshot = settings.snapshot();
        if let (Some(calculator), Some(values)) = (
            &self.calculator,
            snapshot.section(CALCULATOR_SCHEMA.section),
        ) {
            calculator.apply_settings(values);
        }
        if let (Some(snippets), Some(values)) =
            (&self.snippets, snapshot.section(SNIPPETS_SCHEMA.section))
        {
            snippets.apply_settings(values);
        }
        if let (Some(files), Some(values)) = (&self.files, snapshot.section(FILES_SCHEMA.section)) {
            files.apply_settings(values);
        }
        if let (Some(fallbacks), Some(values)) = (
            &self.fallbacks,
            snapshot.section(crate::plugins::fallbacks::FALLBACKS_SCHEMA.section),
        ) {
            fallbacks.apply_settings(values);
        }
        if let (Some(timers), Some(values)) =
            (&self.timers, snapshot.section(TIMERS_SCHEMA.section))
        {
            timers.apply_settings(values);
        }
        if let (Some(windows), Some(values)) =
            (&self.windows, snapshot.section(WINDOWS_SCHEMA.section))
        {
            windows.apply_settings(values);
        }
        if let (Some(devtools), Some(values)) =
            (&self.devtools, snapshot.section(DEVTOOLS_SCHEMA.section))
        {
            devtools.apply_settings(values);
        }
        if let (Some(projects), Some(values)) =
            (&self.projects, snapshot.section(PROJECTS_SCHEMA.section))
        {
            projects.apply_settings(values);
        }
        if let (Some(obsidian), Some(values)) =
            (&self.obsidian, snapshot.section(OBSIDIAN_SCHEMA.section))
        {
            obsidian.apply_settings(values);
        }
        if let (Some(browser_history), Some(values)) = (
            &self.browser_history,
            snapshot.section(BROWSERS_SCHEMA.section),
        ) {
            browser_history.apply_settings(values);
        }
        self.personal.apply_settings(&snapshot);
        if let (Some(web_history), Some(values)) = (
            &self.web_history,
            snapshot.section(crate::web::WEB_SCHEMA.section),
        ) {
            web_history.apply_settings(values);
        }
        if let (Some(shell), Some(values)) = (&self.shell, snapshot.section(SHELL_SCHEMA.section)) {
            shell.apply_settings(values);
        }
        if let (Some(terminals), Some(values)) =
            (&self.terminals, snapshot.section(TERMINALS_SCHEMA.section))
        {
            terminals.apply_settings(values);
        }
        if let (Some(packages), Some(values)) =
            (&self.packages, snapshot.section(PACKAGES_SCHEMA.section))
        {
            packages.apply_settings(values);
        }
        if let Some(passwords) = &self.passwords {
            if let Some(values) = snapshot.section(ONEPASSWORD_SCHEMA.section) {
                passwords.apply_settings(Provider::OnePassword, values);
            }
            if let Some(values) = snapshot.section(BITWARDEN_SCHEMA.section) {
                passwords.apply_settings(Provider::Bitwarden, values);
            }
        }
        if let (Some(emoji), Some(values)) = (&self.emoji, snapshot.section(EMOJI_SCHEMA.section)) {
            emoji.apply_settings(values);
        }
    }
}

pub(super) struct RuntimeParts {
    pub(super) core_id: u64,
    pub(super) search: Arc<Shared>,
    pub(super) workers: Arc<Mutex<Workers>>,
    pub(super) is_closing: Arc<AtomicBool>,
    pub(super) program_runs: Arc<ProgramRuns>,
}

#[expect(
    clippy::too_many_lines,
    reason = "wires all built-in plugins once at start-up"
)]
pub(super) fn build_default_plugins(
    config: &CoreConfig,
    external: ExternalDeps,
    clock: &Arc<CoreClock>,
) -> (Vec<Arc<dyn Plugin>>, Builtins) {
    let runtime = new_runtime_parts();
    let external = ExternalPlugins::new(external);
    let random = (config.dev_tools || config.snippet_templates || config.arguments || config.sync)
        .then_some(config.random_key)
        .flatten()
        .map(|key| Arc::new(RandomStream::new(key)));
    let presence = Arc::new(IntegrationPresence::default());
    let front_app = Arc::new(FrontApp::new());
    let apps = Arc::new(AppsPlugin::with_features(
        config.app_actions,
        config.file_selection,
    ));
    let commands = Arc::new(CommandsPlugin::with_front_app(
        command_groups(config),
        Some(Arc::clone(&presence)),
        random.clone(),
        Arc::clone(clock),
        Arc::clone(&front_app),
    ));
    let snippets = Arc::new(SnippetsPlugin::with_features(SnippetsFeatures {
        snippet_templates: config.snippet_templates,
        text_records: config.text_records,
        expansion_modes: config.snippet_expansion_modes,
        arguments: config.arguments,
    }));
    let quicklinks = Arc::new(QuicklinksPlugin::with_features(
        QuicklinksFeatures {
            text_records: config.text_records,
            arguments: config.arguments,
            web_panel: config.web_panel,
        },
        Some(Arc::clone(&apps)),
        Some(Arc::clone(&snippets)),
        config.home_dir.clone().unwrap_or_default(),
    ));
    let calc_history = Arc::new(CalcHistoryPlugin::new(
        config.calc_history,
        Arc::clone(clock),
        runtime.core_id,
    ));
    let web_history = Arc::new(WebHistoryPlugin::new(config.web_panel, Arc::clone(clock)));
    let (screenshots, image_text, capture) = build_capture(config, &runtime.search, clock);
    let (calendar, calendar_plugin) = build_calendar(config, clock, &commands);
    let rates = config.rates.then(|| {
        let search_for_stale = Arc::clone(&runtime.search);
        Arc::new(crate::rates::RatesService::new(
            crate::rates::RatesServiceConfig {
                data_dir: config.data_dir.clone(),
                clock: Arc::clone(clock),
                host: config.host_services.clone(),
                latest_query: runtime.search.latest_arc(),
                on_stale: Arc::new(move || search_for_stale.mark_stale()),
                user_agent: format!("Flash/{}", env!("CARGO_PKG_VERSION")),
                online_rates: true,
                proxy_setting: flash_http::ProxySetting::System,
            },
        ))
    });
    let calculator = Arc::new(CalculatorPlugin::with_services(
        config.decimal_separator,
        Arc::clone(clock),
        Some(Arc::clone(&calc_history)),
        config.calc_history,
        rates.clone(),
    ));
    {
        let commands_for_rates = Arc::clone(&commands);
        calculator.set_online_rates_hook(Arc::new(move |on| {
            commands_for_rates.set_rates_enabled(on);
        }));
    }
    let public_ip = Arc::new(crate::plugins::public_ip::PublicIpPlugin::new(
        Arc::clone(clock),
        rates.clone(),
    ));
    let clipboard = Arc::new(ClipboardPlugin::with_features(clipboard_features(config)));
    commands.attach_clipboard(Arc::clone(&clipboard));
    let files = Arc::new(FilesPlugin::with_feature_flags(
        config.file_search_threads,
        config.home_dir.clone(),
        crate::plugins::files::FileFeatures::default()
            .with(
                crate::plugins::files::FileFeatures::FILE_ACTIONS,
                config.file_actions,
            )
            .with(
                crate::plugins::files::FileFeatures::TEXT_RECORDS,
                config.text_records,
            )
            .with(
                crate::plugins::files::FileFeatures::FILE_SELECTION,
                config.file_selection,
            )
            .with(
                crate::plugins::files::FileFeatures::PACK16_A,
                config.pack16_a,
            )
            .with(
                crate::plugins::files::FileFeatures::PACK16_B,
                config.pack16_b,
            ),
    ));
    let file_selection = Arc::new(FileSelectionPlugin::new(
        config.home_dir.clone(),
        config.file_actions,
        config.file_selection,
    ));
    let front_tab = Arc::new(FrontTabPlugin::new(config.front_tab));
    let now_playing = Arc::new(NowPlayingPlugin::new(config.now_playing));
    let text_input = Arc::new(TextInputHolder::new());
    let fallbacks = Arc::new(FallbacksPlugin::with_text_input(
        Arc::clone(&quicklinks),
        Arc::clone(&text_input),
        config.fallbacks,
    ));
    fallbacks.attach_commands(Arc::clone(&commands));
    let sys = build_system_plugins(config, &runtime, clock, &text_input, random.clone());
    let (projects, obsidian, obsidian_tail) =
        build_integration_plugins(config, &runtime, &presence, &commands);
    let (browser_history, bookmarks, browser_tabs, browsers_tail) =
        super::browsers::build_browser_plugins(config, &runtime, clock, &commands);
    let (shell, terminals, terminal_resolver, packages) =
        build_shell_packages_plugins(config, &runtime, clock);
    let (passwords, op_plugin, bw_plugin) = build_password_plugins(config, &runtime, clock);
    let personal = build_personal_plugins(config, &runtime, &commands, clock, random.clone());
    let focus = Arc::new(crate::focus::FocusService::new(Arc::clone(clock)));
    let dictation = Arc::new(crate::dictation::DictationService::new(Arc::clone(clock)));
    let focus_plugin = Arc::new(crate::focus::FocusPlugin::new(
        Arc::clone(&focus),
        Arc::clone(&dictation),
    ));
    let small_wins = build_small_wins_plugins(config, &quicklinks, &files);
    let pack16_a = build_pack16_a_plugins(config, &files, clock, &calculator, &terminal_resolver);
    let pack16_b = build_pack16_b_plugins(config, &files, &file_selection, &runtime.search);
    let pack16_c = build_pack16_c_plugins(
        config,
        &runtime.program_runs,
        &terminal_resolver,
        &runtime.search,
        &clipboard,
        &commands,
    );
    let pack16_d = build_pack16_d_plugins(config, &runtime.search);
    let pack16_e = build_pack16_e_plugins(config, clock, &clipboard, &runtime.search);
    let pack16_f = build_pack16_f_plugins(config, clock, &runtime.search);
    let pack16_g = build_pack16_g_plugins(config, &file_selection, &clipboard);
    let pack36_a = build_pack36_a_plugins(config, &runtime.search);
    let pack36_b = build_pack36_b_plugins(config, clock, &runtime.search);
    let pack36_c = build_pack36_c_plugins(config);
    let pack30_a = build_pack30_a_plugins(config);
    let pack36_d = build_pack36_d_plugins(config);
    let pack36_e = build_pack36_e_plugins(config);
    let pack30_b = build_pack30_b_plugins(config);
    let pack36_f = build_pack36_f_plugins(config);
    let pack30_c = build_pack30_c_plugins(config);
    let pack30_d = build_pack30_d_plugins(config);
    let builtins = Builtins {
        apps: Some(apps),
        commands: Some(commands),
        quicklinks: Some(quicklinks),
        calculator: Some(calculator),
        calc_history: Some(calc_history),
        web_history: Some(web_history),
        screenshots: Some(screenshots),
        calendar: Some(calendar),
        calendar_plugin: Some(calendar_plugin),
        focus: Some(focus),
        focus_plugin: Some(focus_plugin),
        dictation: Some(dictation),
        capture,
        personal,
        small_wins,
        pack16_a,
        pack16_b,
        pack16_c,
        pack16_d,
        pack16_e,
        pack16_f,
        pack16_g,
        pack36_a,
        pack36_b,
        pack36_c,
        pack30_a,
        pack36_d,
        pack36_e,
        pack30_b,
        pack36_f,
        pack30_c,
        pack30_d,
        image_text: Some(image_text),
        clipboard: Some(clipboard),
        snippets: Some(snippets),
        files: Some(files),
        fallbacks: Some(fallbacks),
        external: Some(Arc::clone(&external)),
        apple_shortcuts: Some(sys.apple_shortcuts),
        processes: Some(sys.processes),
        audio: Some(sys.audio),
        timers: Some(sys.timers),
        timer_state: Some(sys.timer_state),
        text: Some(sys.text),
        windows: Some(sys.windows),
        devtools: Some(sys.devtools),
        open_windows: Some(sys.open_windows),
        random,
        menu_items: Some(sys.menu_items),
        emoji: Some(sys.emoji),
        passwords: Some(passwords),
        projects: Some(projects),
        obsidian: Some(obsidian),
        browser_history: Some(browser_history),
        bookmarks: Some(bookmarks),
        browser_tabs: Some(browser_tabs),
        shell: Some(shell),
        terminals: Some(terminals),
        terminal_resolver: Some(terminal_resolver),
        packages: Some(packages),
        monitor: Some(Arc::new(MonitorPlugin::new())),
        ip_addresses: Some(Arc::new(IpAddressesPlugin::new())),
        public_ip: Some(public_ip),
        rates,
        bluetooth: Some(Arc::new(BluetoothPlugin::new())),
        wifi: Some(Arc::new(WifiPlugin::new())),
        store: Some(Arc::new(crate::store::StorePlugin::new(
            config.store,
            crate::store::worker::StoreRuntime::new(
                config.data_dir.clone(),
                Arc::clone(clock),
                config.box_helper.is_some(),
                native_features(config),
                Arc::clone(&external),
                Arc::clone(&runtime.search),
                format!("Flash/{}", env!("CARGO_PKG_VERSION")),
            ),
        ))),
        front_app,
        file_selection: Some(file_selection),
        front_tab: Some(front_tab),
        now_playing: Some(now_playing),
        text_input,
        core_id: Some(runtime.core_id),
        search: Some(runtime.search),
        workers: Some(runtime.workers),
        is_closing: Some(runtime.is_closing),
        program_runs: Some(runtime.program_runs),
    };
    let templates_home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let templates = Arc::new(crate::plugins::templates::PluginTemplatesPlugin::new(
        config.create_plugin,
        templates_home,
    ));
    let plugins = collect_default_plugins(
        &builtins,
        sys.settings_panes,
        sys.timer_list,
        obsidian_tail,
        browsers_tail,
        op_plugin,
        bw_plugin,
        templates,
    );
    (plugins, builtins)
}

#[expect(
    clippy::too_many_arguments,
    reason = "gathers the fixed built-in plugins into registry order"
)]
fn collect_default_plugins(
    builtins: &Builtins,
    settings_panes: Arc<SettingsPanesPlugin>,
    timer_list: Arc<TimerListPlugin>,
    obsidian_tail: Arc<ObsidianTailPlugin>,
    browsers_tail: Arc<BrowsersTailPlugin>,
    op_plugin: Arc<PasswordPlugin>,
    bw_plugin: Arc<PasswordPlugin>,
    templates: Arc<crate::plugins::templates::PluginTemplatesPlugin>,
) -> Vec<Arc<dyn Plugin>> {
    // Registry order only fixes iteration; ties between plugins use their ids.
    let mut plugins: Vec<Arc<dyn Plugin>> = Vec::new();
    push_plugin(&mut plugins, builtins.apps.as_ref());
    push_plugin(&mut plugins, builtins.commands.as_ref());
    push_plugin(&mut plugins, builtins.quicklinks.as_ref());
    push_plugin(&mut plugins, builtins.calculator.as_ref());
    push_plugin(&mut plugins, builtins.calc_history.as_ref());
    push_plugin(&mut plugins, builtins.clipboard.as_ref());
    push_plugin(&mut plugins, builtins.snippets.as_ref());
    push_plugin(&mut plugins, builtins.files.as_ref());
    push_plugin(&mut plugins, builtins.fallbacks.as_ref());
    if let Some(external) = builtins.external.as_ref() {
        plugins.push(Arc::new(ExternalEntries::new(Arc::clone(external))));
        plugins.push(Arc::new(ExternalRows::new(Arc::clone(external))));
        plugins.push(Arc::new(ExternalPageRows::new(Arc::clone(external))));
    }
    plugins.push(templates);
    plugins.push(settings_panes);
    push_plugin(&mut plugins, builtins.apple_shortcuts.as_ref());
    push_plugin(&mut plugins, builtins.processes.as_ref());
    push_plugin(&mut plugins, builtins.audio.as_ref());
    push_plugin(&mut plugins, builtins.timers.as_ref());
    plugins.push(timer_list);
    push_plugin(&mut plugins, builtins.text.as_ref());
    push_plugin(&mut plugins, builtins.windows.as_ref());
    push_plugin(&mut plugins, builtins.devtools.as_ref());
    push_plugin(&mut plugins, builtins.open_windows.as_ref());
    push_plugin(&mut plugins, builtins.menu_items.as_ref());
    push_plugin(&mut plugins, builtins.emoji.as_ref());
    push_plugin(&mut plugins, builtins.projects.as_ref());
    push_plugin(&mut plugins, builtins.obsidian.as_ref());
    plugins.push(obsidian_tail);
    push_plugin(&mut plugins, builtins.browser_history.as_ref());
    push_plugin(&mut plugins, builtins.bookmarks.as_ref());
    push_plugin(&mut plugins, builtins.browser_tabs.as_ref());
    plugins.push(browsers_tail);
    push_plugin(&mut plugins, builtins.shell.as_ref());
    push_plugin(&mut plugins, builtins.terminals.as_ref());
    push_plugin(&mut plugins, builtins.packages.as_ref());
    plugins.push(op_plugin);
    plugins.push(bw_plugin);
    push_plugin(&mut plugins, builtins.monitor.as_ref());
    push_plugin(&mut plugins, builtins.ip_addresses.as_ref());
    push_plugin(&mut plugins, builtins.public_ip.as_ref());
    push_plugin(&mut plugins, builtins.bluetooth.as_ref());
    push_plugin(&mut plugins, builtins.wifi.as_ref());
    push_plugin(&mut plugins, builtins.store.as_ref());
    push_plugin(&mut plugins, builtins.file_selection.as_ref());
    push_plugin(&mut plugins, builtins.front_tab.as_ref());
    push_plugin(&mut plugins, builtins.now_playing.as_ref());
    push_plugin(&mut plugins, builtins.web_history.as_ref());
    push_plugin(&mut plugins, builtins.screenshots.as_ref());
    push_plugin(&mut plugins, builtins.capture.as_ref());
    builtins.personal.push_plugins(&mut plugins);
    builtins.small_wins.push_plugins(&mut plugins);
    builtins.pack16_a.push_plugins(&mut plugins);
    builtins.pack16_b.push_plugins(&mut plugins);
    builtins.pack16_c.push_plugins(&mut plugins);
    builtins.pack16_d.push_plugins(&mut plugins);
    builtins.pack16_e.push_plugins(&mut plugins);
    builtins.pack16_f.push_plugins(&mut plugins);
    builtins.pack16_g.push_plugins(&mut plugins);
    builtins.pack36_a.push_plugins(&mut plugins);
    builtins.pack36_b.push_plugins(&mut plugins);
    builtins.pack36_c.push_plugins(&mut plugins);
    builtins.pack30_a.push_plugins(&mut plugins);
    builtins.pack36_d.push_plugins(&mut plugins);
    builtins.pack36_e.push_plugins(&mut plugins);
    builtins.pack30_b.push_plugins(&mut plugins);
    builtins.pack36_f.push_plugins(&mut plugins);
    builtins.pack30_c.push_plugins(&mut plugins);
    builtins.pack30_d.push_plugins(&mut plugins);
    push_plugin(&mut plugins, builtins.calendar_plugin.as_ref());
    push_plugin(&mut plugins, builtins.focus_plugin.as_ref());
    plugins
}
