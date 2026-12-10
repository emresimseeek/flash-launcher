//! Helper builders extracted from `core::start` to keep start-up wiring compact.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::start::RuntimeParts;
use super::{CoreConfig, EventSink, NEXT_CORE_ID, Workers};
use crate::clock::CoreClock;
use crate::devtools::random::RandomStream;
use crate::loader::BackgroundLoader;
use crate::plugin::Plugin;
use crate::plugins::apple_shortcuts::AppleShortcutsPlugin;
use crate::plugins::audio::AudioDevicesPlugin;
use crate::plugins::commands::CommandsPlugin;
use crate::plugins::devtools::DevToolsPlugin;
use crate::plugins::emoji::EmojiPlugin;
use crate::plugins::menu_items::MenuItemsPlugin;
use crate::plugins::obsidian::{ObsidianPlugin, ObsidianTailPlugin};
use crate::plugins::open_windows::OpenWindowsPlugin;
use crate::plugins::packages::PackagesPlugin;
use crate::plugins::passwords::{PasswordPlugin, Passwords, Provider};
use crate::plugins::processes::ProcessesPlugin;
use crate::plugins::projects::{IntegrationPresence, ProjectsPlugin};
use crate::plugins::settings_panes::SettingsPanesPlugin;
use crate::plugins::shell::ShellPlugin;
use crate::plugins::terminals::{TerminalResolver, TerminalsPlugin};
use crate::plugins::text::TextPlugin;
use crate::plugins::timers::{TimerListPlugin, TimersPlugin, state::TimerState};
use crate::plugins::windows::WindowsPlugin;
use crate::program_runs::{OsProgramRunner, ProgramRuns};
use crate::search::Shared;
use crate::settings::SettingsService;
use crate::text_input::TextInputHolder;

pub(super) fn push_plugin<T: Plugin + 'static>(
    out: &mut Vec<Arc<dyn Plugin>>,
    slot: Option<&Arc<T>>,
) {
    if let Some(plugin) = slot {
        out.push(Arc::clone(plugin) as Arc<dyn Plugin>);
    }
}

pub(super) fn new_runtime_parts() -> RuntimeParts {
    let core_id = NEXT_CORE_ID.fetch_add(1, Ordering::Relaxed);
    let search = Shared::new();
    let workers = Arc::new(Mutex::new(Workers::default()));
    let is_closing = Arc::new(AtomicBool::new(false));
    let program_runs = Arc::new(ProgramRuns::new(
        core_id,
        Arc::clone(&is_closing),
        Arc::clone(&workers),
        Arc::clone(&search),
        Arc::new(OsProgramRunner),
    ));
    RuntimeParts {
        core_id,
        search,
        workers,
        is_closing,
        program_runs,
    }
}

pub(super) struct SystemPlugins {
    pub(super) settings_panes: Arc<SettingsPanesPlugin>,
    pub(super) apple_shortcuts: Arc<AppleShortcutsPlugin>,
    pub(super) processes: Arc<ProcessesPlugin>,
    pub(super) audio: Arc<AudioDevicesPlugin>,
    pub(super) timer_state: Arc<TimerState>,
    pub(super) timers: Arc<TimersPlugin>,
    pub(super) timer_list: Arc<TimerListPlugin>,
    pub(super) text: Arc<TextPlugin>,
    pub(super) windows: Arc<WindowsPlugin>,
    pub(super) devtools: Arc<DevToolsPlugin>,
    pub(super) open_windows: Arc<OpenWindowsPlugin>,
    pub(super) menu_items: Arc<MenuItemsPlugin>,
    pub(super) emoji: Arc<EmojiPlugin>,
}

pub(super) fn build_system_plugins(
    config: &CoreConfig,
    runtime: &RuntimeParts,
    clock: &Arc<CoreClock>,
    text_input: &Arc<TextInputHolder>,
    random: Option<Arc<RandomStream>>,
) -> SystemPlugins {
    let timer_state = Arc::new(TimerState::new(Arc::clone(clock)));
    let timers = Arc::new(TimersPlugin::new(Arc::clone(&timer_state), config.timers));
    let timer_list = Arc::new(TimerListPlugin::new(Arc::clone(&timer_state)));
    SystemPlugins {
        settings_panes: Arc::new(SettingsPanesPlugin::new(config.settings_panes)),
        apple_shortcuts: Arc::new(AppleShortcutsPlugin::new(
            config.apple_shortcuts,
            Arc::clone(&runtime.program_runs),
        )),
        processes: Arc::new(ProcessesPlugin::new()),
        audio: Arc::new(AudioDevicesPlugin::new()),
        timer_state,
        timers,
        timer_list,
        text: Arc::new(TextPlugin::with_features(
            Arc::clone(text_input),
            config.selected_text,
            config.dev_tools,
            config.qr_codes,
            Arc::clone(clock),
        )),
        windows: Arc::new(WindowsPlugin::new(config.windows, config.window_layouts)),
        devtools: Arc::new(DevToolsPlugin::new(random)),
        open_windows: Arc::new(OpenWindowsPlugin::new(config.open_windows)),
        menu_items: Arc::new(MenuItemsPlugin::new()),
        emoji: Arc::new(EmojiPlugin::new(config.emoji)),
    }
}

pub(super) fn default_home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_default(PathBuf::from)
}

pub(super) fn build_shell_packages_plugins(
    config: &CoreConfig,
    runtime: &RuntimeParts,
    clock: &Arc<CoreClock>,
) -> (
    Arc<ShellPlugin>,
    Arc<TerminalsPlugin>,
    Arc<TerminalResolver>,
    Arc<PackagesPlugin>,
) {
    let home_dir = config.home_dir.clone().unwrap_or_else(default_home_dir);
    let loader = Arc::new(BackgroundLoader::new(
        Arc::clone(&runtime.is_closing),
        Arc::clone(&runtime.workers),
    ));
    let (terminals, terminal_resolver) = TerminalsPlugin::new(
        config.terminals,
        home_dir.clone(),
        loader,
        Arc::clone(&runtime.search),
    );
    let terminals = Arc::new(terminals);
    let shell = Arc::new(ShellPlugin::new(
        config.shell,
        config.terminals,
        home_dir.clone(),
        Arc::clone(clock),
        Arc::clone(&runtime.search),
        Arc::clone(&runtime.program_runs),
        Some(Arc::clone(&terminal_resolver)),
    ));
    let packages = Arc::new(PackagesPlugin::new(
        config.packages,
        config.terminals,
        home_dir,
        Arc::clone(&runtime.program_runs),
        Arc::clone(&runtime.search),
        Some(Arc::clone(&terminal_resolver)),
    ));
    (shell, terminals, terminal_resolver, packages)
}

pub(super) fn build_password_plugins(
    config: &CoreConfig,
    runtime: &RuntimeParts,
    clock: &Arc<CoreClock>,
) -> (Arc<Passwords>, Arc<PasswordPlugin>, Arc<PasswordPlugin>) {
    let passwords = Arc::new(Passwords::new(
        runtime.core_id,
        Arc::clone(clock),
        Arc::clone(&runtime.is_closing),
        Arc::clone(&runtime.search),
        Arc::clone(&runtime.program_runs),
        config.onepassword,
        config.bitwarden,
    ));
    let op_plugin = Arc::new(PasswordPlugin::new(
        Provider::OnePassword,
        Arc::clone(&passwords),
    ));
    let bw_plugin = Arc::new(PasswordPlugin::new(
        Provider::Bitwarden,
        Arc::clone(&passwords),
    ));
    (passwords, op_plugin, bw_plugin)
}

pub(super) fn build_integration_plugins(
    config: &CoreConfig,
    runtime: &RuntimeParts,
    presence: &Arc<IntegrationPresence>,
    commands: &Arc<CommandsPlugin>,
) -> (
    Arc<ProjectsPlugin>,
    Arc<ObsidianPlugin>,
    Arc<ObsidianTailPlugin>,
) {
    let on_presence_changed: Arc<dyn Fn() + Send + Sync> = {
        let cmds = Arc::clone(commands);
        Arc::new(move || cmds.rebuild_view())
    };
    let projects = Arc::new(ProjectsPlugin::new(
        config.integrations,
        config.home_dir.clone(),
        Arc::clone(&runtime.is_closing),
        Arc::clone(&runtime.search),
        Arc::clone(presence),
        Arc::clone(&on_presence_changed),
    ));
    let (obsidian_raw, loaded_vaults) = ObsidianPlugin::new(
        config.integrations,
        config.home_dir.clone(),
        Arc::clone(&runtime.is_closing),
        Arc::clone(&runtime.search),
        Arc::clone(presence),
        on_presence_changed,
    );
    (
        projects,
        Arc::new(obsidian_raw),
        Arc::new(ObsidianTailPlugin::new(config.integrations, loaded_vaults)),
    )
}

fn start_cloud_service(
    host_services: Option<&Arc<dyn crate::cloud::HostServices>>,
    data_dir: &Path,
    clock: &Arc<CoreClock>,
    events: Option<EventSink>,
    settings: &SettingsService,
) -> Option<Arc<crate::cloud::CloudService>> {
    let host = host_services?;
    let (developer_mode, dev_origin, proxy_setting) = settings.cloud_settings();
    let service = Arc::new(crate::cloud::CloudService::new(
        crate::cloud::CloudServiceConfig {
            data_dir: data_dir.to_path_buf(),
            clock: Arc::clone(clock),
            events,
            host: Arc::clone(host),
            transport: Arc::new(crate::cloud::api::RealCloudTransportFactory::new(env!(
                "CARGO_PKG_VERSION"
            ))),
            developer_mode,
            dev_origin,
            proxy_setting,
        },
    ));
    settings.set_cloud(Arc::clone(&service));
    Some(service)
}

fn build_sync_shared(
    enabled: bool,
    has_cloud: bool,
    settings: &SettingsService,
) -> Option<Arc<crate::sync_engine::SyncShared>> {
    (enabled && has_cloud).then(|| {
        Arc::new(crate::sync_engine::SyncShared::new(
            settings.sync_settings(),
        ))
    })
}

pub(super) fn init_cloud_and_sync(
    config: &CoreConfig,
    clock: &Arc<CoreClock>,
    settings: &Arc<SettingsService>,
) -> (
    Option<Arc<crate::cloud::CloudService>>,
    Option<Arc<crate::sync_engine::SyncShared>>,
) {
    let cloud = start_cloud_service(
        config.host_services.as_ref(),
        &config.data_dir,
        clock,
        config.events.clone(),
        settings,
    );
    let sync = build_sync_shared(config.sync, cloud.is_some(), settings);
    (cloud, sync)
}

pub(super) fn attach_rates_settings(
    rates: Option<&Arc<crate::rates::RatesService>>,
    settings: &SettingsService,
) {
    if let Some(rates) = rates {
        let (_, _, proxy_setting) = settings.cloud_settings();
        rates.set_proxy_setting(proxy_setting);
        settings.set_rates(Arc::clone(rates));
    }
}

impl super::Core {
    pub(super) fn plugin_of<'a>(
        &'a self,
        item_key: &'a str,
    ) -> Result<(&'a Arc<dyn crate::plugin::Plugin>, &'a str), crate::error::Error> {
        let (name, stable_id) =
            item_key
                .split_once(':')
                .ok_or_else(|| crate::error::Error::Internal {
                    message: "item key without a plugin prefix".to_owned(),
                })?;
        let plugin = self
            .plugins
            .iter()
            .find(|p| p.name() == name)
            .ok_or(crate::error::Error::NotFound { what: "plugin" })?;
        Ok((plugin, stable_id))
    }

    pub(super) fn may_learn(&self, plugin: &dyn crate::plugin::Plugin) -> bool {
        plugin.learns() && self.settings.snapshot().core().learning
    }
}
