//! What flash-core sees of the host ([`ProcessHost`], [`HostEvents`]) and what the host is given
//! ([`Spawn`], [`HostClock`], [`FolderCheck`], [`ManifestRead`], [`NodeDiscovery`]).

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flash_plugin_protocol::Limits;
use flash_plugin_protocol::commands::CommandTrigger;
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::menu::{CheckedMenuBar, InputSource, MenuReason};
use flash_plugin_protocol::row::{FollowUp, Rows};
use flash_plugin_protocol::system_caps::EnvInfo;
use serde_json::{Map, Value};

/// Whether an installed plugin runs locally (Node/exec) or inside the sandboxed WASM box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstalledKind {
    /// Local process plugin (`runtime: "node"` or `exec`).
    #[default]
    Local,
    /// WebAssembly box package (`plugin.wasm` run inside `flash-box`).
    Box,
}

/// One installed plugin as flash-core knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    /// The manifest id, `author/name`.
    pub id: String,
    /// The plugin folder, absolute.
    pub folder: PathBuf,
    /// The pinned folder hash the folder check compares against.
    pub pin: String,
    /// The manifest the core read last.
    pub manifest: Arc<Manifest>,
    /// False while the user turned it off.
    pub enabled: bool,
    /// Local process or sandboxed box package.
    pub kind: InstalledKind,
    /// Effective settings sent in `start.settings` (defaults, stored values, and provided secrets).
    pub settings: Arc<Map<String, Value>>,
    /// True when this folder was created by Create Plugin (`[plugins] dev`).
    pub is_dev: bool,
    /// True when the user enabled this plugin's menu-bar / tray item (`[plugins] menu_bar`).
    pub menu_bar_on: bool,
}

/// Invoke-time selection or clipboard input held for one plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInput {
    /// Monotonic generation bumped on every set/clear.
    pub generation: u64,
    /// Where the text came from.
    pub source: InputSource,
    /// UTF-8 text (up to 256 KiB), shared via `Arc<str>` with zero per-keystroke copies.
    pub text: Arc<str>,
    /// True when the app knows the source element cannot take a paste.
    pub not_editable: bool,
}

/// What the host needs to know about the core it runs in.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent host opt-in feature flags"
)]
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// The core's data folder; the host writes under `plugins/` and `logs/plugins/` only.
    pub data_root: PathBuf,
    /// Flash's build version, sent in `start`.
    pub flash_version: String,
    /// Every wait and rate.
    pub limits: Limits,
    /// Absolute path to the `flash-box` helper executable; `None` means box plugins read `NoBox`.
    pub box_helper: Option<PathBuf>,
    /// True when the embedding app opted into answering `PLUGIN_SECRETS_WANTED` requests.
    pub secrets_enabled: bool,
    /// True when the embedding app opted into plugin views (layouts, pages, forms).
    pub views_enabled: bool,
    /// True when the embedding app opted into plugin menu-bar / tray items.
    pub menu_bar_enabled: bool,
    /// True when the embedding app opted into M5 multi-command plugins & background intervals.
    pub commands_enabled: bool,
    /// True when the embedding app opted into M6 rich UI surfaces (split view, toasts, HUD, V3 actions).
    pub rich_ui_enabled: bool,
}

/// Live toast or floating HUD notification emitted by a plugin (`api >= 1.12`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginToast {
    /// Optional client id so subsequent updates replace an existing toast in place.
    pub id: String,
    /// Style tag (`0 = Success`, `1 = Failure`, `2 = Animated`).
    pub style: u32,
    /// True for a brief floating HUD (shown even when the panel is hidden); false for in-launcher toast.
    pub is_hud: bool,
    /// Short heading.
    pub title: String,
    /// Optional secondary line (toasts only).
    pub message: String,
    /// Optional semantic token icon name.
    pub icon: String,
}

/// Extra parameters for rich plugin queries (commands, inline args, header filter, pagination cursor, dynamic view).
#[derive(Debug, Clone, Default)]
pub struct RichQuery<'a> {
    /// Optional declared command id (`api >= 1.11`).
    pub command: Option<&'a str>,
    /// Optional positional inline arguments (`api >= 1.11`).
    pub args: Vec<String>,
    /// Optional selected filter dropdown value (`api >= 1.12`).
    pub filter: Option<&'a str>,
    /// Optional cursor token for pagination (`api >= 1.12`).
    pub cursor: Option<&'a str>,
    /// Optional dynamic `Page::List` view id (`api >= 1.12`).
    pub view: Option<&'a str>,
    /// The core found that the scope's current reply asked for multiline input (`api >= 1.14`),
    /// so the text may keep up to `QUERY_TEXT_MULTILINE_BYTES` instead of `QUERY_TEXT_BYTES`.
    pub multiline: bool,
}

/// A plugin's state as far as the host decides it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostState {
    /// Runs when needed.
    Ready,
    /// Turned off.
    Off,
    /// Stopped after repeated crashes until it is turned on again or Flash restarts.
    Crashed,
    /// Its folder no longer matches the pinned hash.
    Changed,
    /// Its plugin.json, re-read before a spawn, is refused; holds the field.
    Invalid(String),
    /// A node plugin and no Node.js was found.
    NoNode,
    /// Node.js older than 24.12; holds the version found.
    OldNode(String),
    /// exec names no program for this OS.
    NoBuildForOs,
    /// A box plugin whose `.wasm` is queued for compilation or compiling now.
    Preparing,
    /// The `flash-box` helper is missing or unavailable on this machine.
    NoBox,
    /// A Create Plugin dev folder failed to start in developer mode; holds the error's first line.
    StartFailed(String),
}

/// One plugin's state for the core's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginStatus {
    /// The plugin id.
    pub id: String,
    /// Its state.
    pub state: HostState,
    /// A process of it is alive now.
    pub running: bool,
}

/// A reply's rows, with the query they answered.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PluginRows {
    /// The query number the rows answered.
    pub query_no: u64,
    /// The text they answered.
    pub text: String,
    /// The checked rows; empty after a query failed twice.
    pub rows: Rows,
}

/// One installed script folder as flash-core knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledScripts {
    /// The folder id, `scripts/<slug>`.
    pub id: String,
    /// The script folder, absolute.
    pub folder: PathBuf,
    /// The pinned folder hash the folder check compares against.
    pub pin: String,
    /// False while the user turned it off.
    pub enabled: bool,
}

/// How an accepted `run` action ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionEnd {
    /// The plugin answered with a timely result (with or without `then`/`refresh`).
    Replied,
    /// An error reply, a reply in the grace, a timeout kill, a crash, or a dropped waiting run.
    Failed,
}

/// Why a script command failed to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptNotStarted {
    /// The script file or interpreter was not found.
    Missing,
    /// Permission denied when spawning.
    Permission,
    /// The OS runner refused to escape the argument safely.
    UnsafeArgument,
    /// Any other spawn or header failure.
    Other,
}

/// Result of a one-shot script command run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptOutcome {
    /// The process exited with `code` and kept `last_line` from stdout (at most 4 KiB).
    Exited {
        /// Exit status code (or -1 when terminated by a signal).
        code: i32,
        /// The last non-empty stdout line, raw bytes lossy-converted to UTF-8.
        last_line: String,
    },
    /// Killed after exceeding `Limits::script_run`.
    TimedOut,
    /// The folder hash no longer matched its pin.
    Changed,
    /// The script could not be started.
    NotStarted(ScriptNotStarted),
    /// This command is already running, or the host hit its concurrent script cap.
    Busy,
}

/// Calls from the host into the core. Never made while a host lock is held, so a handler may call
/// back into the host; none follows `begin_stop`.
pub trait HostEvents: Send + Sync {
    /// A fresh reply for the plugin's wanted text.
    fn rows(&self, plugin: &str, rows: Arc<PluginRows>);
    /// An intermediate progress snapshot from `ctx.update` while a query is still running.
    fn update_rows(&self, plugin: &str, rows: Arc<PluginRows>) {
        self.rows(plugin, rows);
    }
    /// A `run` action's valid follow-up, and whether the plugin asked for its rows again.
    fn follow_up(&self, plugin: &str, follow_up: Option<FollowUp>, refresh: bool);
    /// A spawn read a plugin.json that differs from the installed one.
    fn manifest(&self, plugin: &str, manifest: Arc<Manifest>);
    /// A state or the running flag changed.
    fn states_changed(&self);
    /// A process of the plugin was reaped, or a dropped plugin that never ran is gone.
    fn reaped(&self, plugin: &str);
    /// Fired just before the empty `rows` snapshot when a query failed twice.
    fn query_failed(&self, _plugin: &str, _query_no: u64) {}
    /// Fired once per accepted `run` action, after `follow_up` if one fired.
    fn action_done(&self, _plugin: &str, _end: ActionEnd) {}
    /// Fired once per `run_script` call when the script finishes or is refused.
    fn script_finished(&self, _plugin: &str, _file: &str, _outcome: ScriptOutcome) {}
    /// Fired on a prep thread right before spawning a plugin that declares secrets, asking the app
    /// to supply them via `flash_plugin_secret_provide`.
    fn secrets_wanted(&self, _plugin: &str) {}
    /// A `run` action's optional single-line status message.
    fn action_message(&self, _plugin: &str, _message: String) {}
    /// A `submit` reply (or failure when `Err`).
    fn submit_done(
        &self,
        _plugin: &str,
        _outcome: Result<flash_plugin_protocol::decode::SubmitOutcome, ()>,
    ) {
    }
    /// A `suggest` reply for a recipients field.
    fn suggest_done(
        &self,
        _plugin: &str,
        _view: &str,
        _field: &str,
        _items: Vec<flash_plugin_protocol::message::SuggestItem>,
    ) {
    }
    /// A checked `menuBar` reply for `plugin`.
    fn menu(&self, _plugin: &str, _menu: Arc<CheckedMenuBar>) {}
    /// Fired when a `menuBar` refresh failed after its single retry.
    fn menu_failed(&self, _plugin: &str) {}
    /// A menu-origin `run` action's valid follow-up, and whether the plugin asked for a menu refresh.
    fn menu_follow_up(&self, _plugin: &str, _follow_up: Option<FollowUp>, _refresh: bool) {}
    /// A live toast or floating HUD notification emitted by `plugin` (`api >= 1.12`).
    fn plugin_toast(&self, _plugin: &str, _toast: PluginToast) {}
}

/// The seam flash-core sees. A tokio or poll host would be a second implementation.
pub trait ProcessHost: Send + Sync {
    /// Replaces the installed set; dropped, disabled and re-pinned plugins are stopped.
    fn set_installed(&self, installed: Vec<Installed>);
    /// Replaces the installed script folders; dropped, disabled and re-pinned folders stop running.
    fn set_scripts(&self, _scripts: Vec<InstalledScripts>) {}
    /// The core wants rows for `text` under `query_no`; never blocks.
    fn want(&self, plugin: &str, query_no: u64, text: &str);
    /// The core wants rows for a declared `command` (or plugin root when `None`) with optional inline
    /// `args`; never blocks.
    fn want_command(
        &self,
        plugin: &str,
        command: Option<&str>,
        query_no: u64,
        text: &str,
        args: Vec<String>,
    ) {
        let _ = (command, args);
        self.want(plugin, query_no, text);
    }
    /// The core wants rows with rich UI query options (`filter`, `cursor`, dynamic `view`); never blocks.
    fn want_rich(&self, plugin: &str, query_no: u64, text: &str, opts: RichQuery<'_>) {
        self.want_command(plugin, opts.command, query_no, text, opts.args);
    }
    /// Starts the plugin's process in the background if it is not running; never blocks.
    fn prewarm(&self, plugin: &str);
    /// Performs a row's `run` action; never blocks.
    fn run(&self, plugin: &str, row: &str, action: &str, data: Option<Value>);
    /// Performs a page or page-row's `run` action with an optional page `view` id; never blocks.
    fn run_in_view(
        &self,
        plugin: &str,
        view: Option<&str>,
        row: &str,
        action: &str,
        data: Option<Value>,
    ) {
        let _ = view;
        self.run(plugin, row, action, data);
    }
    /// Performs a row or view action scoped to an optional declared `command`; never blocks.
    fn run_in_command(
        &self,
        plugin: &str,
        command: Option<&str>,
        view: Option<&str>,
        row: &str,
        action: &str,
        data: Option<Value>,
    ) {
        let _ = command;
        self.run_in_view(plugin, view, row, action, data);
    }
    /// Invokes a `noView` or scheduled plugin command (`Request::Command`); never blocks.
    fn run_command(
        &self,
        _plugin: &str,
        _command: &str,
        _args: Vec<String>,
        _trigger: CommandTrigger,
    ) {
    }
    /// Submits validated form values for `view`; never blocks.
    fn submit(
        &self,
        _plugin: &str,
        _view: &str,
        _values: flash_plugin_protocol::pages::FormValues,
    ) {
    }
    /// Requests recipient suggestions for `(view, field, text)`; never blocks.
    fn suggest(&self, _plugin: &str, _view: &str, _field: &str, _text: &str) {}
    /// Runs a one-shot script command on a prep thread; never blocks.
    fn run_script(&self, _plugin: &str, _file: &str, _argument: Option<&str>) {}
    /// Runs a one-shot script command with up to 3 positional arguments; never blocks.
    fn run_script_args(&self, plugin: &str, file: &str, arguments: &[String]) {
        self.run_script(plugin, file, arguments.first().map(String::as_str));
    }
    /// Sends the wanted text again under `query_no`, past the same-text rule.
    fn refresh(&self, plugin: &str, query_no: u64);
    /// Turns a plugin on (clearing a crash-disable) or off.
    fn set_enabled(&self, plugin: &str, enabled: bool);
    /// The developer-mode switch of the plugin log: a store, no lock, no I/O.
    fn set_plugin_output(&self, on: bool);
    /// Registers an issued OAuth access token to mask from `plugin`'s developer-mode log.
    fn mask_log_token(&self, _plugin: &str, _token: &str) {}
    /// Updates a plugin's effective settings (and secret values for log masking). If the plugin is
    /// running, forwards `settingsChanged` when it declared support or stops it gracefully so the
    /// next query starts with the new values.
    fn settings_changed(
        &self,
        _plugin: &str,
        _settings: Arc<Map<String, Value>>,
        _secret_values: Vec<String>,
    ) {
    }
    /// Delivers a complete secrets answer for `plugin`, waking any prep thread waiting on it.
    fn secrets_provided(
        &self,
        _plugin: &str,
        _settings: Arc<Map<String, Value>>,
        _secret_values: Vec<String>,
        _needs_setup: bool,
    ) {
    }
    /// Requests a fresh `menuBar` answer for `plugin` with `reason`; never blocks.
    fn menu_refresh(&self, _plugin: &str, _reason: MenuReason) {}
    /// Performs a menu-bar item's `run` action; never blocks.
    fn run_menu_action(&self, _plugin: &str, _action: &str, _data: Option<Value>) {}
    /// Updates or clears invoke-time input for `plugin`; never blocks.
    fn set_input(&self, _plugin: &str, _input: Option<Arc<PluginInput>>) {}
    /// Updates the host environment (`theme`, `locale`, `timezone`, `hourCycle`) and forwards
    /// `envChanged` to running plugins; never blocks.
    fn set_env(&self, _env: EnvInfo) {}
    /// Returns true when `plugin` currently has an active user interaction (scope query, row/menu
    /// action, or form submit) rather than only a background `menuBar` poll.
    fn is_interactive(&self, _plugin: &str) -> bool {
        true
    }
    /// Holds or releases `plugin` during a dev re-pin so no prep spawns against a changing pin.
    fn hold(&self, _plugin: &str, _held: bool) {}
    /// Resets `plugin`'s crash window and clears `StartFailed`/`Crashed` after a dev re-pin.
    fn reset_crashes(&self, _plugin: &str) {}
    /// Every installed plugin's state, in installed order.
    fn states(&self) -> Vec<PluginStatus>;
    /// Starts the stop: nothing spawns after it and no event follows it; never blocks.
    fn begin_stop(&self);
    /// Ends the stop within `within`: waits for every plugin, kills what is left, detaches threads
    /// that are not done.
    fn finish_stop(&self, within: Duration);
}

/// The UTC date and time of day, for the plugin log only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcNow {
    /// Year.
    pub year: i32,
    /// Month, 1-12.
    pub month: u32,
    /// Day, 1-31.
    pub day: u32,
    /// Milliseconds since midnight.
    pub millis: u32,
}

/// Monotonic time for every deadline, plus the UTC date for the plugin log.
pub trait HostClock: Send + Sync {
    /// Time since an arbitrary start; never goes back.
    fn now(&self) -> Duration;
    /// The UTC date and time of day.
    fn utc_now(&self) -> UtcNow;
    /// How long to really block while waiting for `until` (in [`HostClock::now`]'s time), `None`
    /// for "until woken". A fake clock returns a short slice and lets the caller re-check.
    fn real_wait(&self, until: Option<Duration>) -> Option<Duration>;
}

/// What to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnSpec {
    /// The program, absolute.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<OsString>,
    /// Its working directory.
    pub cwd: PathBuf,
}

/// What the OS holds a box helper to beyond the containment every plugin gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxConfinement {
    /// The most memory the helper process may commit, in bytes.
    pub process_memory_bytes: usize,
}

/// Ends a process tree; one non-blocking call.
pub trait Kill: Send + Sync {
    /// Sends the kill; a tree that is already gone is fine.
    fn kill(&self) -> io::Result<()>;
}

/// Reaps a process.
pub trait Reap: Send {
    /// Blocks until the process exited and is reaped.
    fn wait(&mut self) -> io::Result<()>;

    /// Blocks until the process exited and returns its exit code (`None` when ended by signal).
    fn wait_code(&mut self) -> io::Result<Option<i32>> {
        self.wait().map(|()| Some(0))
    }
}

/// A started process: its pipes, its tree kill and its reap.
pub struct Spawned {
    /// The write end of its stdin.
    pub stdin: Box<dyn Write + Send>,
    /// The read end of its stdout.
    pub stdout: Box<dyn Read + Send>,
    /// The read end of its stderr.
    pub stderr: Box<dyn Read + Send>,
    /// Ends it and every descendant in its group or job.
    pub kill: Box<dyn Kill>,
    /// Reaps it.
    pub reap: Box<dyn Reap>,
}

/// Starts plugin processes: the OS, or in-memory fakes in tests.
pub trait Spawn: Send + Sync {
    /// Starts `spec` with piped stdio, contained so one kill ends its tree.
    fn spawn(&self, spec: &SpawnSpec) -> io::Result<Spawned>;

    /// Starts a one-shot script process with null stdin and piped stdout/stderr.
    fn spawn_script(&self, spec: &SpawnSpec) -> io::Result<Spawned> {
        self.spawn(spec)
    }

    /// Starts the box helper as [`Spawn::spawn`] does, held to `confinement` where the OS has a
    /// per-process control for it.
    fn spawn_box(&self, spec: &SpawnSpec, confinement: BoxConfinement) -> io::Result<Spawned> {
        let _ = confinement;
        self.spawn(spec)
    }
}

/// Whether a plugin folder still matches its pinned hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderVerdict {
    /// It matches.
    Matches,
    /// It differs, or the pin is empty.
    Changed,
    /// It cannot be hashed (a link that leaves it, too large); holds the reason.
    Invalid(String),
}

/// The folder hash check, implemented by flash-core with the hash and its cache.
pub trait FolderCheck: Send + Sync {
    /// Compares `folder` with `pin`; may block on I/O, and runs only on prep threads.
    fn check(&self, folder: &Path, pin: &str) -> FolderVerdict;
}

/// Reads a plugin.json; may block on I/O, and runs only on prep threads.
pub trait ManifestRead: Send + Sync {
    /// The checked manifest, or the refusal naming the field.
    fn read(&self, folder: &Path) -> Result<Manifest, String>;
}

/// What Node discovery found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeFound {
    /// Node.js 24.12 or newer at this absolute path.
    Found(PathBuf),
    /// None found.
    NoNode,
    /// Too old; holds the version.
    OldNode(String),
}

/// Runs a short-lived probe child (the login shell, `node --version`) with its output in a file and
/// its deadline in the supervisor.
pub trait ProbeRun {
    /// Runs `program args` with stdin from the null device, kills it at `timeout`, and returns at
    /// most `cap` bytes of its stdout and stderr; `None` when it could not start or was killed.
    fn run(&self, program: &Path, args: &[&str], timeout: Duration, cap: usize) -> Option<String>;
}

/// Finds Node.js; runs only on prep threads.
pub trait NodeDiscovery: Send + Sync {
    /// Looks for Node.js, using `probe` for every child it starts.
    fn discover(&self, probe: &dyn ProbeRun, limits: &Limits) -> NodeFound;
}
