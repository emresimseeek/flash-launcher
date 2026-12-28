//! Terminals plugin: new tabs/windows for installed terminals, Warp launch configurations,
//! Windows Terminal profiles, and preferred terminal resolution.

pub mod configs;
pub mod jsonc;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, KeySet, Query, Sink, search_keys};
use tracing::warn;

use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::loader::BackgroundLoader;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::programs::build_terminal_command;
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, COPY_NAME, ENTER, PRIMARY_ENTER, RowAction, RowPlace,
    SET_HOTKEY, Shortcut, shortcuts_of,
};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};
use crate::sync::lock;

use configs::{WarpConfig, WtProfile, read_warp_configs, read_wt_profiles};

/// Maximum terminal rows in root (4 terminals * 2 + 64 launch configurations).
pub const MAX_TERMINAL_ROWS: usize = 72;

/// One supported terminal definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalDef {
    /// Setting and action id (`terminal`, `iterm`, `ghostty`, `warp`, `wt`).
    pub id: &'static str,
    /// Bundle id (macOS) or AUMID (Windows) matching `apps`.
    pub app_id: &'static str,
    /// Display name used in titles and subtitles.
    pub name: &'static str,
}

/// Supported macOS terminals.
pub const MAC_TERMINALS: [TerminalDef; 4] = [
    TerminalDef {
        id: "terminal",
        app_id: "com.apple.Terminal",
        name: "Terminal",
    },
    TerminalDef {
        id: "iterm",
        app_id: "com.googlecode.iterm2",
        name: "iTerm",
    },
    TerminalDef {
        id: "ghostty",
        app_id: "com.mitchellh.ghostty",
        name: "Ghostty",
    },
    TerminalDef {
        id: "warp",
        app_id: "dev.warp.Warp-Stable",
        name: "Warp",
    },
];

/// Supported Windows terminals.
pub const WINDOWS_TERMINALS: [TerminalDef; 1] = [TerminalDef {
    id: "wt",
    app_id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
    name: "Windows Terminal",
}];

/// Supported Linux terminals matched by `.desktop` identifier.
pub const LINUX_TERMINALS: [TerminalDef; 7] = [
    TerminalDef {
        id: "kitty",
        app_id: "kitty.desktop",
        name: "kitty",
    },
    TerminalDef {
        id: "ghostty",
        app_id: "com.mitchellh.ghostty.desktop",
        name: "Ghostty",
    },
    TerminalDef {
        id: "foot",
        app_id: "foot.desktop",
        name: "foot",
    },
    TerminalDef {
        id: "alacritty",
        app_id: "Alacritty.desktop",
        name: "Alacritty",
    },
    TerminalDef {
        id: "wezterm",
        app_id: "org.wezfurlong.wezterm.desktop",
        name: "WezTerm",
    },
    TerminalDef {
        id: "konsole",
        app_id: "org.kde.konsole.desktop",
        name: "Konsole",
    },
    TerminalDef {
        id: "gnome-terminal",
        app_id: "org.gnome.Terminal.desktop",
        name: "Terminal",
    },
];

#[cfg(target_os = "macos")]
const THIS_OS_TERMINALS: &[TerminalDef] = &MAC_TERMINALS;
#[cfg(target_os = "linux")]
const THIS_OS_TERMINALS: &[TerminalDef] = &LINUX_TERMINALS;
#[cfg(target_os = "windows")]
const THIS_OS_TERMINALS: &[TerminalDef] = &WINDOWS_TERMINALS;
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
const THIS_OS_TERMINALS: &[TerminalDef] = &MAC_TERMINALS;

#[cfg(target_os = "macos")]
const DEFAULT_PREFERRED: &str = "terminal";
#[cfg(target_os = "linux")]
const DEFAULT_PREFERRED: &str = "kitty";
#[cfg(target_os = "windows")]
const DEFAULT_PREFERRED: &str = "wt";
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
const DEFAULT_PREFERRED: &str = "terminal";

fn check_preferred(value: &Value) -> Result<(), &'static str> {
    let Some(s) = value.as_str() else {
        return Err("must be a string");
    };
    if THIS_OS_TERMINALS.iter().any(|t| t.id == s) {
        Ok(())
    } else {
        #[cfg(target_os = "linux")]
        {
            Err("must be one of kitty, ghostty, foot, alacritty, wezterm, konsole, gnome-terminal")
        }
        #[cfg(target_os = "windows")]
        {
            Err("must be wt")
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            Err("must be one of terminal, iterm, ghostty, warp")
        }
    }
}

#[cfg(target_os = "linux")]
const DEFAULT_PREFERRED_TOML: &str = "\"kitty\"";
#[cfg(target_os = "windows")]
const DEFAULT_PREFERRED_TOML: &str = "\"wt\"";
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
const DEFAULT_PREFERRED_TOML: &str = "\"terminal\"";

/// `[terminals]` settings schema.
pub static TERMINALS_SCHEMA: Schema = Schema {
    section: "terminals",
    settings: &[SettingDescriptor {
        key: "preferred",
        kind: SettingKind::String,
        default: DEFAULT_PREFERRED_TOML,
        doc: if cfg!(target_os = "linux") {
            "The terminal Flash opens for Run in Terminal and Open in Terminal. If it is not installed, Flash uses the system terminal."
        } else {
            "The terminal Flash opens for Run in Terminal and Open in Terminal. If it is not installed, Flash uses Terminal (macOS) or Windows Terminal."
        },
        check: Some(check_preferred),
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

const TAB_ACTIONS: [ActionSpec; 6] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Tab",
        "Open Tab",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::PinToggle,
    ActionSpec::HideIfSuggested,
    ActionSpec::Fixed(COPY_NAME),
];

const WINDOW_ACTIONS: [ActionSpec; 6] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Window",
        "Open Window",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::PinToggle,
    ActionSpec::HideIfSuggested,
    ActionSpec::Fixed(COPY_NAME),
];

const PROFILE_ACTIONS: [ActionSpec; 7] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Tab",
        "Open Tab",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in New Window",
        "Open in New Window",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::PinToggle,
    ActionSpec::HideIfSuggested,
    ActionSpec::Fixed(COPY_NAME),
];

#[derive(Debug, Clone)]
enum TerminalItemKind {
    Tab { terminal_id: &'static str },
    Window { terminal_id: &'static str },
    WarpConfig { url: String },
    WtProfile { profile_name: String },
}

#[derive(Debug, Clone)]
struct TerminalRowItem {
    stable_id: String,
    title: String,
    subtitle: String,
    icon_key: String,
    kind: TerminalItemKind,
}

struct TerminalsView {
    enabled: bool,
    items: Vec<TerminalRowItem>,
    keys: KeySet,
}

impl TerminalsView {
    fn empty(enabled: bool) -> Self {
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        Self {
            enabled,
            items: Vec::new(),
            keys: builder.build(),
        }
    }

    fn build(
        enabled: bool,
        installed: &HashMap<&'static str, String>,
        warp_configs: &[WarpConfig],
        wt_profiles: &[WtProfile],
    ) -> Self {
        let mut items = Vec::new();
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();

        for def in THIS_OS_TERMINALS {
            let Some(icon_key) = installed.get(def.id) else {
                continue;
            };
            if items.len() + 2 > MAX_TERMINAL_ROWS {
                break;
            }
            let tab_title = format!("New {} Tab", def.name);
            let tab_alt_1 = format!("{} Tab", def.name);
            let tab_alt_2 = format!("{} Here", def.name);
            let tab_alts: Vec<&str> = if def.id == "terminal" {
                vec![&tab_alt_1, &tab_alt_2, "Shell"]
            } else {
                vec![&tab_alt_1, &tab_alt_2]
            };
            builder.push_item(&tab_title, &tab_alts);
            items.push(TerminalRowItem {
                stable_id: format!("{}.tab", def.id),
                title: tab_title,
                subtitle: def.name.to_owned(),
                icon_key: icon_key.clone(),
                kind: TerminalItemKind::Tab {
                    terminal_id: def.id,
                },
            });

            let win_title = format!("New {} Window", def.name);
            let win_alt_1 = format!("{} Window", def.name);
            let win_alts: Vec<&str> = if def.id == "terminal" {
                vec![&win_alt_1, &tab_alt_2, "Shell"]
            } else {
                vec![&win_alt_1, &tab_alt_2]
            };
            builder.push_item(&win_title, &win_alts);
            items.push(TerminalRowItem {
                stable_id: format!("{}.window", def.id),
                title: win_title,
                subtitle: def.name.to_owned(),
                icon_key: icon_key.clone(),
                kind: TerminalItemKind::Window {
                    terminal_id: def.id,
                },
            });
        }

        if let Some(warp_icon) = installed.get("warp") {
            for cfg in warp_configs {
                if items.len() >= MAX_TERMINAL_ROWS {
                    break;
                }
                builder.push_item(&cfg.name, &["Warp"]);
                items.push(TerminalRowItem {
                    stable_id: format!("warp.config.{}", cfg.stem),
                    title: cfg.name.clone(),
                    subtitle: "Warp Launch Configuration".to_owned(),
                    icon_key: warp_icon.clone(),
                    kind: TerminalItemKind::WarpConfig {
                        url: cfg.url.clone(),
                    },
                });
            }
        }

        if let Some(wt_icon) = installed.get("wt") {
            for prof in wt_profiles {
                if items.len() >= MAX_TERMINAL_ROWS {
                    break;
                }
                builder.push_item(&prof.name, &["Windows Terminal"]);
                items.push(TerminalRowItem {
                    stable_id: format!("wt.{}", prof.stable_suffix),
                    title: prof.name.clone(),
                    subtitle: "Windows Terminal".to_owned(),
                    icon_key: wt_icon.clone(),
                    kind: TerminalItemKind::WtProfile {
                        profile_name: prof.name.clone(),
                    },
                });
            }
        }

        Self {
            enabled,
            items,
            keys: builder.build(),
        }
    }

    fn row_for(&self, slot: u32, title_is_key: bool) -> Option<Row<'_>> {
        let item = self.items.get(slot as usize)?;
        Some(Row {
            kind: RecordKind::Command,
            title: &item.title,
            subtitle: &item.subtitle,
            icon_key: &item.icon_key,
            accessory: "",
            stable_id: &item.stable_id,
            title_is_key,
            arg: "",
        })
    }
}

impl PluginView for TerminalsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.enabled && !self.items.is_empty() {
            search_keys(&self.keys, PluginId::TERMINALS, q, out);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let title_is_key = hit.key_index == self.keys.title_key(hit.slot);
        self.row_for(hit.slot, title_is_key)
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.items
            .iter()
            .position(|item| item.stable_id == stable_id)
            .and_then(|idx| u32::try_from(idx).ok())
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.row_for(slot, false)
    }
}

struct ResolverState {
    preferred: String,
    installed: HashMap<&'static str, String>,
    warp_configs: Vec<WarpConfig>,
    wt_profiles: Vec<WtProfile>,
}

/// Shared preferred-terminal resolver used by `TerminalsPlugin`, `ShellPlugin`, `PackagesPlugin`,
/// and `Core::terminal_open_action`.
pub struct TerminalResolver {
    state: Mutex<ResolverState>,
}

impl TerminalResolver {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(ResolverState {
                preferred: DEFAULT_PREFERRED.to_owned(),
                installed: HashMap::new(),
                warp_configs: Vec::new(),
                wt_profiles: Vec::new(),
            }),
        }
    }

    /// A resolver that sees this OS's default terminal installed, as after an apps sync.
    #[cfg(test)]
    pub(crate) fn with_default_installed() -> Self {
        let resolver = Self::new();
        lock(&resolver.state)
            .installed
            .insert(DEFAULT_PREFERRED, String::new());
        resolver
    }

    /// Resolves the preferred installed terminal id for opening a folder/window.
    #[must_use]
    pub fn resolve_for_folder(&self) -> Option<&'static str> {
        let state = lock(&self.state);
        resolve_id(&state.preferred, &state.installed, false)
    }

    /// Resolves the preferred installed terminal id for running a command (Warp takes no command,
    /// so it falls back to `terminal` on macOS).
    #[must_use]
    pub fn resolve_for_command(&self) -> Option<&'static str> {
        let state = lock(&self.state);
        resolve_id(&state.preferred, &state.installed, true)
    }

    /// True when at least one terminal can run a command.
    #[must_use]
    pub fn has_any_for_command(&self) -> bool {
        self.resolve_for_command().is_some()
    }

    /// Builds `Action::OpenTerminal` to open `folder` in a new window of the preferred terminal.
    #[must_use]
    pub fn open_terminal_at_folder(&self, folder: &str) -> Option<Action> {
        let id = self.resolve_for_folder()?;
        format_open_terminal(id, "window", folder, "", "").map(Action::OpenTerminal)
    }

    /// Builds `Action::OpenTerminal` to run `command` in `folder` using the preferred command-capable terminal.
    #[must_use]
    pub fn open_terminal_with_command(
        &self,
        folder: &str,
        command: &str,
        login_shell: &Path,
    ) -> Option<Action> {
        let id = self.resolve_for_command()?;
        // The folder is also written into the command line itself (iTerm types it into a session),
        // so it is refused before it is quoted there.
        if !is_safe_terminal_field(folder) {
            return None;
        }
        let cmd_payload = build_terminal_command(id, folder, command, login_shell);
        format_open_terminal(id, "window", folder, "", &cmd_payload).map(Action::OpenTerminal)
    }
}

#[cfg_attr(
    target_os = "macos",
    expect(
        clippy::unnecessary_wraps,
        reason = "Linux and Windows targets return None when no supported terminal is installed"
    )
)]
fn resolve_id(
    preferred: &str,
    installed: &HashMap<&'static str, String>,
    for_command: bool,
) -> Option<&'static str> {
    if let Some(def) = THIS_OS_TERMINALS.iter().find(|t| t.id == preferred)
        && installed.contains_key(def.id)
        && !(for_command && def.id == "warp")
    {
        return Some(def.id);
    }
    if installed.contains_key(DEFAULT_PREFERRED) {
        return Some(DEFAULT_PREFERRED);
    }
    #[cfg(target_os = "linux")]
    {
        for def in THIS_OS_TERMINALS {
            if installed.contains_key(def.id) {
                return Some(def.id);
            }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        None
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        // Terminal.app is always present on macOS even before the first apps_sync.
        Some("terminal")
    }
}

/// True when `text` may stand in a line-separated field of `Action::OpenTerminal`.
///
/// The apps split the payload on LF with the command last, so a line break in an earlier field
/// would move text into the command the terminal runs; other control characters (ESC, ^C, NUL)
/// are refused too because a terminal can act on them when the field is typed into a session.
#[must_use]
pub fn is_safe_terminal_field(text: &str) -> bool {
    crate::action::is_line_field(text)
}

/// Formats the five LF-separated fields of `Action::OpenTerminal`, or `None` when the folder or
/// the profile holds a control character. The command is last and may span lines.
#[must_use]
pub fn format_open_terminal(
    terminal_id: &str,
    kind: &str,
    folder: &str,
    profile: &str,
    command: &str,
) -> Option<String> {
    [terminal_id, kind, folder, profile]
        .iter()
        .all(|field| is_safe_terminal_field(field))
        .then(|| format!("{terminal_id}\n{kind}\n{folder}\n{profile}\n{command}"))
}

/// Built-in plugin listing installed terminal tabs/windows, Warp launch configs, and WT profiles.
pub struct TerminalsPlugin {
    enabled: bool,
    home_dir: PathBuf,
    wt_settings_paths: Vec<PathBuf>,
    resolver: Arc<TerminalResolver>,
    view: Arc<ArcSwap<TerminalsView>>,
    loader: Arc<BackgroundLoader>,
    search: Arc<Shared>,
}

impl TerminalsPlugin {
    /// Creates the terminals plugin and its shared [`TerminalResolver`].
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        home_dir: PathBuf,
        loader: Arc<BackgroundLoader>,
        search: Arc<Shared>,
    ) -> (Self, Arc<TerminalResolver>) {
        let resolver = Arc::new(TerminalResolver::new());
        let wt_settings_paths = default_wt_settings_paths();
        let plugin = Self {
            enabled,
            home_dir,
            wt_settings_paths,
            resolver: Arc::clone(&resolver),
            view: Arc::new(ArcSwap::from_pointee(TerminalsView::empty(enabled))),
            loader,
            search,
        };
        (plugin, resolver)
    }

    /// Applies initial `[terminals]` settings at core startup.
    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) {
        if let Some(Value::String(pref)) = values.get("preferred") {
            lock(&self.resolver.state).preferred.clone_from(pref);
        }
    }

    fn rebuild_view_locked(&self, state: &ResolverState) {
        let next = TerminalsView::build(
            self.enabled,
            &state.installed,
            &state.warp_configs,
            &state.wt_profiles,
        );
        self.view.store(Arc::new(next));
    }

    fn schedule_config_load(&self, has_warp: bool, has_wt: bool) {
        if !self.enabled || (!has_warp && !has_wt) {
            return;
        }
        let warp_dir = self.home_dir.join(".warp").join("launch_configurations");
        let wt_paths = self.wt_settings_paths.clone();
        let resolver = Arc::clone(&self.resolver);
        let view = Arc::clone(&self.view);
        let search = Arc::clone(&self.search);
        let enabled = self.enabled;
        self.loader.schedule(move |is_closing| {
            let warp = if has_warp {
                read_warp_configs(&warp_dir, is_closing)
            } else {
                Vec::new()
            };
            let wt = if has_wt && !is_closing.load(std::sync::atomic::Ordering::Acquire) {
                match read_wt_profiles(&wt_paths) {
                    Ok(Some(profiles)) => Some(profiles),
                    Ok(None) => Some(Vec::new()),
                    Err(offset) => {
                        warn!(
                            target: "flash::core",
                            plugin = "terminals",
                            byte_offset = offset,
                            "windows terminal settings parse failed; keeping previous profiles"
                        );
                        None
                    }
                }
            } else {
                None
            };
            let mut state = lock(&resolver.state);
            state.warp_configs = warp;
            if let Some(profiles) = wt {
                state.wt_profiles = profiles;
            }
            let next = TerminalsView::build(
                enabled,
                &state.installed,
                &state.warp_configs,
                &state.wt_profiles,
            );
            view.store(Arc::new(next));
            search.mark_stale();
        });
    }
}

fn default_wt_settings_paths() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            return vec![
                local
                    .join("Packages")
                    .join("Microsoft.WindowsTerminal_8wekyb3d8bbwe")
                    .join("LocalState")
                    .join("settings.json"),
                local
                    .join("Microsoft")
                    .join("Windows Terminal")
                    .join("settings.json"),
            ];
        }
    }
    Vec::new()
}

fn terminal_def_for_app(app_id: &str) -> Option<&'static TerminalDef> {
    THIS_OS_TERMINALS.iter().find(|t| t.app_id == app_id)
}

impl Plugin for TerminalsPlugin {
    fn id(&self) -> u16 {
        PluginId::TERMINALS
    }

    fn name(&self) -> &'static str {
        "terminals"
    }

    fn scope(&self) -> Scope {
        Scope::Root
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Root
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&TERMINALS_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::AppsSync(apps) => {
                let (has_warp, has_wt) = {
                    let mut state = lock(&self.resolver.state);
                    state.installed.clear();
                    for app in *apps {
                        if let Some(def) = terminal_def_for_app(&app.stable_id) {
                            state.installed.insert(def.id, app.icon_key.clone());
                        }
                    }
                    let has_warp = state.installed.contains_key("warp");
                    let has_wt = state.installed.contains_key("wt");
                    if !has_warp {
                        state.warp_configs.clear();
                    }
                    if !has_wt {
                        state.wt_profiles.clear();
                    }
                    self.rebuild_view_locked(&state);
                    (has_warp, has_wt)
                };
                self.schedule_config_load(has_warp, has_wt);
                Ok(Reply::Changed)
            }
            PluginEvent::AppsChanged { added, removed } => {
                let (changed, has_warp, has_wt) = {
                    let mut state = lock(&self.resolver.state);
                    let mut changed = false;
                    for app in *added {
                        if let Some(def) = terminal_def_for_app(&app.stable_id) {
                            state.installed.insert(def.id, app.icon_key.clone());
                            changed = true;
                        }
                    }
                    for id in *removed {
                        if let Some(def) = terminal_def_for_app(id)
                            && state.installed.remove(def.id).is_some()
                        {
                            changed = true;
                        }
                    }
                    let has_warp = state.installed.contains_key("warp");
                    let has_wt = state.installed.contains_key("wt");
                    if !has_warp {
                        state.warp_configs.clear();
                    }
                    if !has_wt {
                        state.wt_profiles.clear();
                    }
                    if changed {
                        self.rebuild_view_locked(&state);
                    }
                    (changed, has_warp, has_wt)
                };
                if changed {
                    self.schedule_config_load(has_warp, has_wt);
                    Ok(Reply::Changed)
                } else {
                    Ok(Reply::None)
                }
            }
            PluginEvent::SettingsChanged { section, values } if *section == "terminals" => {
                if let Some(Value::String(pref)) = values.get("preferred") {
                    lock(&self.resolver.state).preferred.clone_from(pref);
                }
                Ok(Reply::None)
            }
            _ => Ok(Reply::None),
        }
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "terminal" });
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.view.load();
        let item = view
            .items
            .iter()
            .find(|i| i.stable_id == stable_id)
            .ok_or(Error::NotFound { what: "terminal" })?;
        let home = self.home_dir.to_string_lossy();
        let payload = match &item.kind {
            TerminalItemKind::Tab { terminal_id } => {
                format_open_terminal(terminal_id, "tab", &home, "", "")
            }
            TerminalItemKind::Window { terminal_id } => {
                format_open_terminal(terminal_id, "window", &home, "", "")
            }
            TerminalItemKind::WarpConfig { url } => return Ok(Action::OpenUrl(url.clone())),
            TerminalItemKind::WtProfile { profile_name } => {
                let kind = if pick == Pick::Alternate {
                    "window"
                } else {
                    "tab"
                };
                format_open_terminal("wt", kind, &home, profile_name, "")
            }
        };
        payload
            .map(Action::OpenTerminal)
            .ok_or(Error::InvalidArgument { what: "terminal" })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id.ends_with(".window") || stable_id.starts_with("warp.config.") {
            out.extend(&WINDOW_ACTIONS);
        } else if stable_id.starts_with("wt.") && stable_id != "wt.tab" {
            out.extend(&PROFILE_ACTIONS);
        } else {
            out.extend(&TAB_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&TAB_ACTIONS, out);
        shortcuts_of(&WINDOW_ACTIONS, out);
        shortcuts_of(&PROFILE_ACTIONS, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_terminal_tables_hold_the_same_shape() {
        for def in MAC_TERMINALS
            .iter()
            .chain(LINUX_TERMINALS.iter())
            .chain(WINDOWS_TERMINALS.iter())
        {
            assert_ne!(def.id, "");
            assert_ne!(def.app_id, "");
            assert_ne!(def.name, "");
        }
    }

    #[test]
    fn open_terminal_has_five_fields() {
        let arg = format_open_terminal("terminal", "window", "/tmp", "", "line1\nline2").unwrap();
        let parts: Vec<&str> = arg.splitn(5, '\n').collect();
        assert_eq!(parts, ["terminal", "window", "/tmp", "", "line1\nline2"]);
    }

    #[test]
    fn open_terminal_refuses_a_control_character_in_the_profile() {
        for ch in CONTROL_CHARS {
            let profile = format!("Ubuntu{ch}x");
            assert_eq!(
                format_open_terminal("wt", "tab", absolute_folder(), &profile, ""),
                None,
                "{ch:?}"
            );
        }
    }

    fn absolute_folder() -> &'static str {
        if cfg!(windows) { r"C:\work" } else { "/work" }
    }

    const CONTROL_CHARS: [char; 6] = ['\n', '\r', '\0', '\t', '\u{1b}', '\u{7f}'];

    #[test]
    fn open_terminal_at_folder_keeps_a_plain_folder() {
        let resolver = TerminalResolver::with_default_installed();
        let folder = absolute_folder();
        assert_eq!(
            resolver.open_terminal_at_folder(folder),
            Some(Action::OpenTerminal(format!(
                "{DEFAULT_PREFERRED}\nwindow\n{folder}\n\n"
            )))
        );
    }

    #[test]
    fn open_terminal_at_folder_refuses_a_control_character_in_the_folder() {
        let resolver = TerminalResolver::with_default_installed();
        for ch in CONTROL_CHARS {
            let folder = format!("{}{ch}x", absolute_folder());
            assert_eq!(resolver.open_terminal_at_folder(&folder), None, "{ch:?}");
        }
    }

    #[test]
    fn open_terminal_with_command_refuses_a_control_character_in_the_folder() {
        let resolver = TerminalResolver::with_default_installed();
        let shell = Path::new("/bin/zsh");
        for ch in CONTROL_CHARS {
            let folder = format!("{}{ch}x", absolute_folder());
            assert_eq!(
                resolver.open_terminal_with_command(&folder, "ls", shell),
                None,
                "{ch:?}"
            );
        }
    }

    #[test]
    fn open_terminal_with_command_keeps_line_breaks_in_the_command() {
        let resolver = TerminalResolver::with_default_installed();
        let folder = absolute_folder();
        let Some(Action::OpenTerminal(payload)) =
            resolver.open_terminal_with_command(folder, "echo a\necho b", Path::new("/bin/zsh"))
        else {
            panic!("expected OpenTerminal");
        };
        let parts: Vec<&str> = payload.splitn(5, '\n').collect();
        assert_eq!(parts[..4], [DEFAULT_PREFERRED, "window", folder, ""]);
        assert_eq!(
            parts[4],
            build_terminal_command(
                DEFAULT_PREFERRED,
                folder,
                "echo a\necho b",
                Path::new("/bin/zsh")
            )
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn warp_takes_no_command_and_falls_back() {
        let mut installed = HashMap::new();
        installed.insert("terminal", "icon-t".to_owned());
        installed.insert("warp", "icon-w".to_owned());
        assert_eq!(resolve_id("warp", &installed, false), Some("warp"));
        assert_eq!(resolve_id("warp", &installed, true), Some("terminal"));
    }
}
