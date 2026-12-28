//! OS package manager plugin (Homebrew on macOS; shared catalog model for winget on Windows).
//!
//! Disabled by default via `[packages] enabled = false` so no root rows appear until turned on in
//! Settings > Integrations. Catalog data is loaded on `Scope::Packages` entry in a single runner
//! slot and freed when the scope is left.

pub mod linux;
mod live;
pub mod parse;
mod view;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arc_swap::ArcSwap;
use flash_plugin_host::{Capture, RunOutcome, RunResult, RunSpec};
use flash_search::FoldedQuery;
use tracing::{info, warn};

use crate::abi::{Pick, PluginId, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply};
use crate::plugins::terminals::TerminalResolver;
use crate::program_runs::ProgramRuns;
use crate::programs::{brew_load_env, brew_op_env, default_shell_program, find_system_brew};
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};
use crate::sync::lock;

use live::{LiveOpOutput, PackageOpKind, PendingOp};
use parse::{
    InstalledFact, OutdatedFact, parse_installed_json, parse_name_list, parse_outdated_json,
};
pub use view::{CatalogItem, PackagesCatalog};
use view::{
    PKG_INSTALL_WITH_TERM, PKG_UPGRADE_WITH_TERM, PackagesRootView, PackagesScopeView,
    ROOT_SEARCH_ACTIONS, ROOT_UPGRADE_ACTIONS_WITH_TERM,
};

/// Output cap for `brew formulae` (~40x the ~78 KB typical list).
pub const BREW_FORMULAE_CAP: usize = 4 * 1024 * 1024;
/// Output cap for `brew casks` (~40x the ~108 KB typical list).
pub const BREW_CASKS_CAP: usize = 4 * 1024 * 1024;
/// Output cap for `brew info --json=v2 --installed` (~160x typical 90-package JSON).
pub const BREW_INSTALLED_CAP: usize = 64 * 1024 * 1024;
/// Output cap for `brew outdated --json=v2`.
pub const BREW_OUTDATED_CAP: usize = 4 * 1024 * 1024;
/// Timeout for `brew formulae` and `brew casks`.
pub const BREW_NAMES_TIMEOUT: Duration = Duration::from_secs(30);
/// Timeout for `brew info --installed` and `brew outdated`.
pub const BREW_FACTS_TIMEOUT: Duration = Duration::from_secs(60);
/// Timeout for one install or upgrade operation (30 minutes).
pub const PACKAGE_INSTALL_TIMEOUT: Duration = Duration::from_mins(30);
/// Timeout for Upgrade All (60 minutes).
pub const PACKAGE_UPGRADE_ALL_TIMEOUT: Duration = Duration::from_hours(1);
/// Tail buffer kept for install/upgrade runs so the last output line can be reported without killing on size.
pub const PACKAGE_OUTPUT_TAIL_BYTES: usize = 4 * 1024;

/// `[packages]` settings schema.
pub static PACKAGES_SCHEMA: Schema = Schema {
    section: "packages",
    settings: &[SettingDescriptor {
        key: "enabled",
        kind: SettingKind::Bool,
        default: "false",
        doc: if cfg!(target_os = "linux") {
            "Show pacman packages (and paru/yay AUR helper when installed) in Flash."
        } else {
            "Show Homebrew (macOS) or winget (Windows) in Flash."
        },
        check: None,
        sync: SyncRule::Offer,
    }],
    check: None,
};

#[derive(Default)]
struct LoadState {
    in_flight: bool,
    pending_again: bool,
    scope_gen: u64,
    active_stop: Option<Arc<flash_plugin_host::RunStop>>,
    formulae: Vec<String>,
    casks: Vec<String>,
    installed: Vec<InstalledFact>,
    outdated: Vec<OutdatedFact>,
}

/// Built-in plugin for Homebrew packages.
pub struct PackagesPlugin {
    config_enabled: bool,
    terminals_enabled: bool,
    home_dir: PathBuf,
    switch_on: AtomicBool,
    brew_path: ArcSwap<Option<PathBuf>>,
    brew_override: Mutex<Option<PathBuf>>,
    root_view: ArcSwap<PackagesRootView>,
    catalog: Arc<ArcSwap<PackagesCatalog>>,
    load_state: Arc<Mutex<LoadState>>,
    pending_op: Arc<Mutex<Option<PendingOp>>>,
    live_output: Arc<Mutex<LiveOpOutput>>,
    next_op_id: AtomicU64,
    runs: Arc<ProgramRuns>,
    search: Arc<Shared>,
    terminal_resolver: Option<Arc<TerminalResolver>>,
}

impl PackagesPlugin {
    /// Creates the packages plugin.
    #[must_use]
    pub(crate) fn new(
        config_enabled: bool,
        terminals_enabled: bool,
        home_dir: PathBuf,
        runs: Arc<ProgramRuns>,
        search: Arc<Shared>,
        terminal_resolver: Option<Arc<TerminalResolver>>,
    ) -> Self {
        let brew = if cfg!(target_os = "linux") {
            linux::find_pacman()
        } else {
            find_system_brew()
        };
        let brew_found = brew.is_some();
        Self {
            config_enabled,
            terminals_enabled,
            home_dir,
            switch_on: AtomicBool::new(false),
            brew_path: ArcSwap::from_pointee(brew),
            brew_override: Mutex::new(None),
            root_view: ArcSwap::from_pointee(PackagesRootView::build(false, brew_found)),
            catalog: Arc::new(ArcSwap::from_pointee(PackagesCatalog::empty())),
            load_state: Arc::new(Mutex::new(LoadState::default())),
            pending_op: Arc::new(Mutex::new(None)),
            live_output: Arc::new(Mutex::new(LiveOpOutput::default())),
            next_op_id: AtomicU64::new(1),
            runs,
            search,
            terminal_resolver,
        }
    }

    /// Applies initial `[packages]` settings at core startup.
    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) {
        if let Some(on) = values.get("enabled").and_then(Value::as_bool) {
            self.switch_on.store(on, Ordering::SeqCst);
            self.refresh_brew_path();
        }
    }

    /// Sets a synthetic brew path for fake/test runs so tests work even on machines without Homebrew.
    pub(crate) fn set_fake_brew_path(&self, path: PathBuf) {
        *lock(&self.brew_override) = Some(path.clone());
        self.brew_path.store(Arc::new(Some(path)));
        let active = self.config_enabled && self.switch_on.load(Ordering::Acquire);
        self.root_view
            .store(Arc::new(PackagesRootView::build(active, true)));
    }

    fn refresh_brew_path(&self) {
        let found = lock(&self.brew_override).clone().or_else(|| {
            if cfg!(target_os = "linux") {
                linux::find_pacman()
            } else {
                find_system_brew()
            }
        });
        let brew_found = found.is_some();
        self.brew_path.store(Arc::new(found));
        let active = self.config_enabled && self.switch_on.load(Ordering::Acquire);
        self.root_view
            .store(Arc::new(PackagesRootView::build(active, brew_found)));
    }

    fn can_run_in_terminal(&self) -> bool {
        self.terminals_enabled
            && self
                .terminal_resolver
                .as_ref()
                .is_some_and(|r| r.has_any_for_command())
    }

    fn start_or_coalesce_load(&self) {
        if !self.config_enabled || !self.switch_on.load(Ordering::Acquire) {
            return;
        }
        let Some(brew) = self.brew_path.load().as_ref().clone() else {
            return;
        };
        let names_already_loaded = self.catalog.load().names_loaded;
        let scope_gen = {
            let mut st = lock(&self.load_state);
            if st.in_flight {
                st.pending_again = true;
                return;
            }
            st.in_flight = true;
            st.scope_gen
        };
        self.launch_load_chain(brew, names_already_loaded, scope_gen);
    }

    fn launch_load_chain(&self, brew: PathBuf, facts_only: bool, scope_gen: u64) {
        let load_state = Arc::clone(&self.load_state);
        let catalog = Arc::clone(&self.catalog);
        let search = Arc::clone(&self.search);
        let runs = Arc::clone(&self.runs);

        let started = self.runs.start_chain(move |runner, stop| {
            {
                let mut st = lock(&load_state);
                if st.scope_gen != scope_gen {
                    st.in_flight = false;
                    st.pending_again = false;
                    return;
                }
                st.active_stop = Some(Arc::clone(&stop));
            }
            run_brew_load_chain(
                &brew,
                facts_only,
                scope_gen,
                &runner,
                &stop,
                &load_state,
                &catalog,
                &search,
            );
            let follow_up = {
                let mut st = lock(&load_state);
                st.active_stop = None;
                if st.pending_again {
                    st.pending_again = false;
                    let next_facts_only = !st.formulae.is_empty() || !st.casks.is_empty();
                    Some((next_facts_only, st.scope_gen))
                } else {
                    st.in_flight = false;
                    None
                }
            };
            if let Some((next_facts_only, next_gen)) = follow_up {
                let brew2 = brew.clone();
                let ls2 = Arc::clone(&load_state);
                let cat2 = Arc::clone(&catalog);
                let s2 = Arc::clone(&search);
                if runs
                    .start_chain(move |runner2, stop2| {
                        {
                            let mut st = lock(&ls2);
                            if st.scope_gen != next_gen {
                                st.in_flight = false;
                                st.pending_again = false;
                                return;
                            }
                            st.active_stop = Some(Arc::clone(&stop2));
                        }
                        run_brew_load_chain(
                            &brew2,
                            next_facts_only,
                            next_gen,
                            &runner2,
                            &stop2,
                            &ls2,
                            &cat2,
                            &s2,
                        );
                        let mut st = lock(&ls2);
                        st.active_stop = None;
                        st.in_flight = false;
                        st.pending_again = false;
                    })
                    .is_err()
                {
                    let mut st = lock(&load_state);
                    st.in_flight = false;
                    st.pending_again = false;
                }
            }
        });
        if started.is_err() {
            let mut st = lock(&self.load_state);
            st.in_flight = false;
            st.pending_again = false;
        }
    }

    fn enqueue_op(&self, kind: PackageOpKind, name: String, brew_path: PathBuf) -> Action {
        let mut slot = lock(&self.pending_op);
        if slot.is_some() {
            return Action::None;
        }
        let n = self.next_op_id.fetch_add(1, Ordering::Relaxed);
        let stable_id = format!("op.{n}");
        *slot = Some(PendingOp {
            stable_id: stable_id.clone(),
            kind,
            name,
            brew_path,
        });
        Action::RunProgram(format!("packages:{stable_id}"))
    }

    fn open_in_terminal(&self, brew: &Path, args: &str) -> Result<Action, Error> {
        if !self.terminals_enabled {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let Some(resolver) = &self.terminal_resolver else {
            return Err(Error::NotFound { what: "terminal" });
        };
        let home = self.home_dir.to_string_lossy();
        let cmd = format!("{} {args}", brew.to_string_lossy());
        let shell = default_shell_program();
        resolver
            .open_terminal_with_command(&home, &cmd, &shell)
            .ok_or(Error::NotFound { what: "terminal" })
    }
    fn open_linux_terminal_command(&self, cmd: &str) -> Action {
        let home = self.home_dir.to_string_lossy();
        let shell = default_shell_program();
        self.terminal_resolver
            .as_ref()
            .filter(|_| self.terminals_enabled)
            .and_then(|r| r.open_terminal_with_command(&home, cmd, &shell))
            .unwrap_or_else(|| Action::OpenTerminal(format!("\nwindow\n{home}\n\n{cmd}")))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "load chain passes shared plugin handles"
)]
fn run_brew_load_chain(
    brew: &Path,
    facts_only: bool,
    scope_gen: u64,
    runner: &Arc<dyn crate::program_runs::ProgramRunner>,
    stop: &Arc<flash_plugin_host::RunStop>,
    load_state: &Arc<Mutex<LoadState>>,
    catalog: &Arc<ArcSwap<PackagesCatalog>>,
    search: &Arc<Shared>,
) {
    if cfg!(target_os = "linux") {
        let Some(data) = linux::load_pacman_catalog(brew, runner, stop) else {
            return;
        };
        let mut st = lock(load_state);
        if st.scope_gen != scope_gen {
            return;
        }
        st.formulae = data.repo_names;
        st.casks = data.foreign_names;
        st.installed = data.installed;
        st.outdated = data.outdated;
        let cat = PackagesCatalog::build(
            &st.formulae,
            &st.casks,
            &st.installed,
            &st.outdated,
            true,
            data.gap,
        );
        catalog.store(Arc::new(cat));
        drop(st);
        search.mark_stale();
        return;
    }
    let env = brew_load_env();
    let mut gap: Option<String> = None;

    if !facts_only
        && !load_brew_names(
            brew, &env, scope_gen, runner, stop, load_state, catalog, search, &mut gap,
        )
    {
        return;
    }
    load_brew_facts(
        brew, &env, scope_gen, runner, stop, load_state, catalog, search, gap,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "load phase shares handles from run_brew_load_chain"
)]
fn load_brew_names(
    brew: &Path,
    env: &[(OsString, OsString)],
    scope_gen: u64,
    runner: &Arc<dyn crate::program_runs::ProgramRunner>,
    stop: &Arc<flash_plugin_host::RunStop>,
    load_state: &Arc<Mutex<LoadState>>,
    catalog: &Arc<ArcSwap<PackagesCatalog>>,
    search: &Arc<Shared>,
    gap: &mut Option<String>,
) -> bool {
    let f_res = runner.execute(
        &brew_spec(
            brew,
            &["formulae"],
            BREW_NAMES_TIMEOUT,
            BREW_FORMULAE_CAP,
            "brew_formulae",
            env,
        ),
        stop,
    );
    if stop.is_stopped() {
        return false;
    }
    let (formulae, skipped_f) = if f_res.outcome == RunOutcome::Exited(0) {
        parse_name_list(&f_res.output)
    } else {
        *gap = Some(format!(
            "Could not read formulae: {}",
            short_failure(f_res.outcome)
        ));
        (Vec::new(), 0)
    };

    let c_res = runner.execute(
        &brew_spec(
            brew,
            &["casks"],
            BREW_NAMES_TIMEOUT,
            BREW_CASKS_CAP,
            "brew_casks",
            env,
        ),
        stop,
    );
    if stop.is_stopped() {
        return false;
    }
    let (casks, skipped_c) = if c_res.outcome == RunOutcome::Exited(0) {
        parse_name_list(&c_res.output)
    } else {
        gap.get_or_insert_with(|| {
            format!("Could not read casks: {}", short_failure(c_res.outcome))
        });
        (Vec::new(), 0)
    };
    if skipped_f + skipped_c > 0 {
        warn!(
            target: "flash::core",
            plugin = "packages",
            skipped = skipped_f + skipped_c,
            "homebrew name list skipped invalid lines"
        );
    }
    {
        let mut st = lock(load_state);
        if st.scope_gen != scope_gen {
            return false;
        }
        st.formulae = formulae;
        st.casks = casks;
        let cat = PackagesCatalog::build(
            &st.formulae,
            &st.casks,
            &st.installed,
            &st.outdated,
            false,
            gap.clone(),
        );
        catalog.store(Arc::new(cat));
    }
    search.mark_stale();
    true
}

#[expect(
    clippy::too_many_arguments,
    reason = "load phase shares handles from run_brew_load_chain"
)]
fn load_brew_facts(
    brew: &Path,
    env: &[(OsString, OsString)],
    scope_gen: u64,
    runner: &Arc<dyn crate::program_runs::ProgramRunner>,
    stop: &Arc<flash_plugin_host::RunStop>,
    load_state: &Arc<Mutex<LoadState>>,
    catalog: &Arc<ArcSwap<PackagesCatalog>>,
    search: &Arc<Shared>,
    mut gap: Option<String>,
) {
    let inst_res = runner.execute(
        &brew_spec(
            brew,
            &["info", "--json=v2", "--installed"],
            BREW_FACTS_TIMEOUT,
            BREW_INSTALLED_CAP,
            "brew_installed",
            env,
        ),
        stop,
    );
    if stop.is_stopped() {
        return;
    }
    let installed = if inst_res.outcome == RunOutcome::Exited(0) {
        if let Some(v) = parse_installed_json(&inst_res.output) {
            v
        } else {
            gap.get_or_insert_with(|| "Could not read installed packages".to_owned());
            Vec::new()
        }
    } else {
        gap.get_or_insert_with(|| {
            format!(
                "Could not read installed packages: {}",
                short_failure(inst_res.outcome)
            )
        });
        Vec::new()
    };

    let out_res = runner.execute(
        &brew_spec(
            brew,
            &["outdated", "--json=v2"],
            BREW_FACTS_TIMEOUT,
            BREW_OUTDATED_CAP,
            "brew_outdated",
            env,
        ),
        stop,
    );
    if stop.is_stopped() {
        return;
    }
    let outdated = if out_res.outcome == RunOutcome::Exited(0) {
        if let Some(v) = parse_outdated_json(&out_res.output) {
            v
        } else {
            gap.get_or_insert_with(|| "Could not read outdated packages".to_owned());
            Vec::new()
        }
    } else {
        gap.get_or_insert_with(|| {
            format!(
                "Could not read outdated packages: {}",
                short_failure(out_res.outcome)
            )
        });
        Vec::new()
    };

    let count = {
        let mut st = lock(load_state);
        if st.scope_gen != scope_gen {
            return;
        }
        st.installed = installed;
        st.outdated = outdated;
        let cat = PackagesCatalog::build(
            &st.formulae,
            &st.casks,
            &st.installed,
            &st.outdated,
            true,
            gap,
        );
        let n = cat.items.len();
        catalog.store(Arc::new(cat));
        n
    };
    info!(
        target: "flash::core",
        plugin = "packages",
        rows = count,
        "homebrew catalog published"
    );
    search.mark_stale();
}

fn brew_spec(
    brew: &Path,
    args: &[&str],
    deadline: Duration,
    cap_bytes: usize,
    purpose: &'static str,
    env: &[(OsString, OsString)],
) -> RunSpec {
    RunSpec {
        program: brew.to_path_buf(),
        args: args.iter().map(OsString::from).collect(),
        cwd: None,
        env_add: env.to_vec(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline,
        capture: Some(Capture::plain(cap_bytes, false)),
        purpose,
        is_secret: false,
    }
}

fn short_failure(outcome: RunOutcome) -> String {
    match outcome {
        RunOutcome::Exited(code) => format!("Failed with exit code {code}"),
        RunOutcome::TimedOut => "Timed out".to_owned(),
        RunOutcome::NotStarted => "Could not start: not found".to_owned(),
        _ => "Failed".to_owned(),
    }
}

impl Plugin for PackagesPlugin {
    fn id(&self) -> u16 {
        PluginId::PACKAGES
    }

    fn name(&self) -> &'static str {
        "packages"
    }

    fn scope(&self) -> Scope {
        Scope::Packages
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::Root | Scope::Packages)
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        if !self.config_enabled {
            return false;
        }
        match scope {
            Scope::Packages => true,
            Scope::Root => self.switch_on.load(Ordering::Acquire),
            _ => false,
        }
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&PACKAGES_SCHEMA)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.root_view.load_full()
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::Packages {
            let busy_text = lock(&self.pending_op).as_ref().map(PendingOp::busy_text);
            let (live_lines, done_message) = LiveOpOutput::snapshot(&self.live_output);
            Arc::new(PackagesScopeView {
                switch_on: self.switch_on.load(Ordering::Acquire),
                brew_found: self.brew_path.load().is_some(),
                catalog: self.catalog.load_full(),
                busy_text,
                live_lines,
                done_message,
            })
        } else {
            self.view()
        }
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == "packages"
            && let Some(on) = values.get("enabled").and_then(Value::as_bool)
        {
            self.switch_on.store(on, Ordering::SeqCst);
            self.refresh_brew_path();
            return Ok(Reply::Changed);
        }
        Ok(Reply::None)
    }

    fn scope_entered(&self, scope: Scope) {
        if scope == Scope::Packages {
            self.start_or_coalesce_load();
        }
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::Packages {
            LiveOpOutput::clear_finished(&self.live_output);
            self.catalog.store(Arc::new(PackagesCatalog::empty()));
            let stop = {
                let mut st = lock(&self.load_state);
                st.scope_gen = st.scope_gen.wrapping_add(1);
                st.pending_again = false;
                st.formulae.clear();
                st.casks.clear();
                st.installed.clear();
                st.outdated.clear();
                st.active_stop.take()
            };
            if let Some(stop) = stop {
                stop.stop();
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "dispatches root, status, Linux pacman, and Homebrew install/upgrade actions"
    )]
    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.config_enabled {
            return Err(Error::NotFound { what: "package" });
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if stable_id.starts_with("op.") {
            return Err(Error::NotFound { what: "package" });
        }
        if stable_id == "brew.status" {
            LiveOpOutput::clear_finished(&self.live_output);
            if self.switch_on.load(Ordering::Acquire) && self.brew_path.load().is_some() {
                self.start_or_coalesce_load();
            }
            return Ok(Action::None);
        }
        if stable_id.starts_with("brew.log.") {
            return Ok(Action::None);
        }
        if !self.switch_on.load(Ordering::Acquire) {
            return Err(Error::NotFound { what: "package" });
        }
        let brew = self.brew_path.load().as_ref().clone();
        if stable_id == "brew.search" {
            return if brew.is_some() {
                Ok(Action::ShowList("packages".to_owned()))
            } else if cfg!(target_os = "linux") {
                Ok(Action::ShowMessage("pacman not found.".to_owned()))
            } else {
                Ok(Action::OpenUrl("https://brew.sh".to_owned()))
            };
        }
        if stable_id == "brew.upgrade_all" {
            let Some(brew) = brew else {
                return if cfg!(target_os = "linux") {
                    Ok(Action::ShowMessage("pacman not found.".to_owned()))
                } else {
                    Ok(Action::OpenUrl("https://brew.sh".to_owned()))
                };
            };
            if cfg!(target_os = "linux") {
                let helper = linux::find_aur_helper().map(|(h, _)| h);
                let cmd = linux::build_terminal_command(helper, linux::PacmanOp::UpgradeAll, None)
                    .map_err(|_| Error::InvalidArgument { what: "package" })?;
                return Ok(self.open_linux_terminal_command(&cmd));
            }
            if pick == Pick::Alternate {
                return self.open_in_terminal(&brew, "upgrade");
            }
            return Ok(self.enqueue_op(PackageOpKind::UpgradeAll, String::new(), brew));
        }
        let (is_cask, name) = if let Some(n) = stable_id.strip_prefix("brew.formula.") {
            (false, n)
        } else if let Some(n) = stable_id.strip_prefix("brew.cask.") {
            (true, n)
        } else {
            return Err(Error::NotFound { what: "package" });
        };
        let cat = self.catalog.load();
        let &idx = cat
            .index_by_name
            .get(&(is_cask, name.to_owned()))
            .ok_or(Error::NotFound { what: "package" })?;
        let item = &cat.items[idx];
        let Some(brew) = brew else {
            return if cfg!(target_os = "linux") {
                Ok(Action::ShowMessage("pacman not found.".to_owned()))
            } else {
                Ok(Action::OpenUrl("https://brew.sh".to_owned()))
            };
        };
        if cfg!(target_os = "linux") {
            return Ok(
                match linux::activate_linux_item(
                    &item.name,
                    item.is_installed(),
                    item.is_outdated(),
                    pick,
                )? {
                    linux::LinuxActivate::Terminal(cmd) => self.open_linux_terminal_command(&cmd),
                    linux::LinuxActivate::Details(name) => {
                        Action::FlashCommand(format!("pkg_info:{name}"))
                    }
                },
            );
        }
        if item.is_outdated() {
            if pick == Pick::Alternate {
                let flag = if is_cask { "--cask" } else { "--formula" };
                return self.open_in_terminal(&brew, &format!("upgrade {flag} {}", item.name));
            }
            let op = if is_cask {
                PackageOpKind::UpgradeCask
            } else {
                PackageOpKind::UpgradeFormula
            };
            return Ok(self.enqueue_op(op, item.name.clone(), brew));
        }
        if !item.is_installed() {
            if pick == Pick::Alternate {
                let flag = if is_cask { "--cask" } else { "--formula" };
                return self.open_in_terminal(&brew, &format!("install {flag} {}", item.name));
            }
            let op = if is_cask {
                PackageOpKind::InstallCask
            } else {
                PackageOpKind::InstallFormula
            };
            return Ok(self.enqueue_op(op, item.name.clone(), brew));
        }
        if pick == Pick::Alternate {
            return Ok(Action::None);
        }
        let kind_path = if is_cask { "cask" } else { "formula" };
        Ok(Action::OpenUrl(format!(
            "https://formulae.brew.sh/{kind_path}/{}",
            item.name
        )))
    }

    fn has_program(&self, stable_id: &str) -> bool {
        self.config_enabled && stable_id.starts_with("op.")
    }

    fn program(&self, stable_id: &str) -> Option<RunSpec> {
        if !self.config_enabled || !self.switch_on.load(Ordering::Acquire) {
            return None;
        }
        let op = if stable_id == "brew.upgrade_all" {
            let brew = self.brew_path.load().as_ref().clone()?;
            let mut slot = lock(&self.pending_op);
            if slot.is_some() {
                return None;
            }
            let op = PendingOp {
                stable_id: "brew.upgrade_all".to_owned(),
                kind: PackageOpKind::UpgradeAll,
                name: String::new(),
                brew_path: brew,
            };
            *slot = Some(op.clone());
            op
        } else {
            let slot = lock(&self.pending_op);
            let op = slot.as_ref()?;
            if op.stable_id != stable_id {
                return None;
            }
            op.clone()
        };

        let (args, deadline, purpose) = match op.kind {
            PackageOpKind::InstallFormula => (
                vec![
                    OsString::from("install"),
                    OsString::from("--formula"),
                    OsString::from(&op.name),
                ],
                PACKAGE_INSTALL_TIMEOUT,
                "brew_install",
            ),
            PackageOpKind::InstallCask => (
                vec![
                    OsString::from("install"),
                    OsString::from("--cask"),
                    OsString::from(&op.name),
                ],
                PACKAGE_INSTALL_TIMEOUT,
                "brew_install",
            ),
            PackageOpKind::UpgradeFormula => (
                vec![
                    OsString::from("upgrade"),
                    OsString::from("--formula"),
                    OsString::from(&op.name),
                ],
                PACKAGE_INSTALL_TIMEOUT,
                "brew_upgrade",
            ),
            PackageOpKind::UpgradeCask => (
                vec![
                    OsString::from("upgrade"),
                    OsString::from("--cask"),
                    OsString::from(&op.name),
                ],
                PACKAGE_INSTALL_TIMEOUT,
                "brew_upgrade",
            ),
            PackageOpKind::UpgradeAll => (
                vec![OsString::from("upgrade")],
                PACKAGE_UPGRADE_ALL_TIMEOUT,
                "brew_upgrade_all",
            ),
        };

        let on_chunk = Some(LiveOpOutput::begin(
            &self.live_output,
            op.stable_id.clone(),
            &self.search,
        ));
        Some(RunSpec {
            program: op.brew_path,
            args,
            cwd: None,
            env_add: brew_op_env(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline,
            capture: Some(Capture {
                cap_bytes: PACKAGE_OUTPUT_TAIL_BYTES,
                with_stderr: true,
                tail: true,
                on_chunk,
                secret: false,
                stderr_cap_bytes: None,
            }),
            purpose,
            is_secret: false,
        })
    }

    fn on_program_start_failed(&self, stable_id: &str, _outcome: crate::abi::ProgramOutcome) {
        LiveOpOutput::finish(&self.live_output, stable_id, None);
        let mut slot = lock(&self.pending_op);
        if slot.as_ref().is_some_and(|op| op.stable_id == stable_id) {
            *slot = None;
            drop(slot);
            self.search.mark_stale();
        }
    }

    fn on_program_done(&self, stable_id: &str, result: &RunResult, _duration_ms: u64) -> String {
        let finished = {
            let mut slot = lock(&self.pending_op);
            if slot.as_ref().is_some_and(|op| op.stable_id == stable_id) {
                slot.take()
            } else {
                None
            }
        };
        let Some(op) = finished else {
            return String::new();
        };
        let msg = op.done_message(result);
        LiveOpOutput::finish(&self.live_output, stable_id, Some(msg.clone()));
        self.search.mark_stale();
        msg
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        view::write_row_actions(
            &self.catalog.load(),
            stable_id,
            self.can_run_in_terminal(),
            out,
        );
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&ROOT_SEARCH_ACTIONS, out);
        shortcuts_of(&ROOT_UPGRADE_ACTIONS_WITH_TERM, out);
        shortcuts_of(&PKG_INSTALL_WITH_TERM, out);
        shortcuts_of(&PKG_UPGRADE_WITH_TERM, out);
    }
}
