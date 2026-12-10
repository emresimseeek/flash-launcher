//! Shell command plugin (`> <command>` in root and live output in `Scope::Output`).

pub mod buffer;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use flash_plugin_host::{Capture, ChunkSink, RunResult, RunSpec};
use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier, fold_into};
use flash_store::{MAX_SHELL_HISTORY, ShellHistoryRow, WriteOp};

use crate::abi::{Pick, PluginId, RecordKind, Scope, SettingKind};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::clipboard::age_of;
use crate::plugins::terminals::TerminalResolver;
use crate::program_runs::ProgramRuns;
use crate::programs::{ShellFamily, cut_chars, default_shell_program, shell_argv};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace,
    SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::search::Shared;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};
use crate::sync::lock;
use crate::writer::WriterHandle;

use buffer::{OutputBuffer, OutputSnapshot};

/// Maximum duration for a shell run before the runner kills the process tree (5 minutes).
pub const SHELL_RUN_TIMEOUT: Duration = Duration::from_secs(300);

/// Maximum bytes captured from a shell run before the runner kills the process tree (1 MiB).
pub const SHELL_OUTPUT_CAP: usize = 1024 * 1024;

/// Minimum interval between live output view publishes (10 Hz = 100 ms).
pub const OUTPUT_CHUNK_INTERVAL: Duration = Duration::from_millis(100);

/// Maximum history rows shown below the Run row in root.
pub const HISTORY_ROWS_SHOWN: usize = 8;

/// Maximum characters of the command shown inside `Run “...”`.
const RUN_TITLE_MAX_CHARS: usize = 120;

const SLOT_RUN: u32 = 0;
const SLOT_HINT: u32 = u32::MAX;
const SLOT_STATUS: u32 = 0;

/// `[shell]` settings schema.
pub static SHELL_SCHEMA: Schema = Schema {
    section: "shell",
    settings: &[SettingDescriptor {
        key: "history",
        kind: SettingKind::Bool,
        default: "true",
        doc: "Keep the last 100 commands you ran from Flash. Turning this off deletes them.",
        check: None,
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

const RUN_ACTIONS_WITH_TERMINAL: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(Pick::Primary, ENTER, "Run", "Run")),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Run in Terminal",
        "Run in Terminal",
    )),
];

const RUN_ACTIONS_NO_TERMINAL: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Run",
    "Run",
))];

const COPY_COMMAND: RowAction = RowAction::other(
    RowActionKind::CopyName,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy Command",
);

const STATUS_ACTIONS_WITH_TERMINAL: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Run Again",
        "Run Again",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Run in Terminal",
        "Run in Terminal",
    )),
    ActionSpec::Fixed(COPY_COMMAND),
];

const STATUS_ACTIONS_NO_TERMINAL: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Run Again",
        "Run Again",
    )),
    ActionSpec::Fixed(COPY_COMMAND),
];

const LINE_ACTIONS: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Line",
        "Copy Line",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy All Output",
        "Copy All Output",
    )),
];

struct HistoryEntry {
    id: i64,
    command: String,
    folded: String,
    last_run_at: i64,
}

struct PendingRun {
    stable_id: String,
    command: String,
}

struct LiveOutput {
    active_key: Option<String>,
    buffer: OutputBuffer,
    last_publish: Instant,
}

struct ShellRootView {
    enabled: bool,
    shell_name: String,
    history: Arc<Vec<HistoryEntry>>,
    clock: Arc<CoreClock>,
}

struct ShellOutputView {
    snapshot: Arc<OutputSnapshot>,
}

/// Built-in plugin for `> <command>` root rows and live output in `Scope::Output`.
pub struct ShellPlugin {
    enabled: bool,
    terminals_enabled: bool,
    home_dir: PathBuf,
    shell_program: PathBuf,
    shell_name: String,
    history_enabled: AtomicBool,
    history: ArcSwap<Vec<HistoryEntry>>,
    root_view: ArcSwap<ShellRootView>,
    next_history_id: AtomicU64,
    clock: Arc<CoreClock>,
    writer: OnceLock<WriterHandle>,
    search: Arc<Shared>,
    runs: Arc<ProgramRuns>,
    terminal_resolver: Option<Arc<TerminalResolver>>,
    next_run_id: AtomicU64,
    pending: Mutex<Option<PendingRun>>,
    live_output: Arc<Mutex<LiveOutput>>,
    output_view: Arc<ArcSwap<ShellOutputView>>,
}

impl ShellPlugin {
    /// Creates the shell plugin; call [`Self::attach`] with stored history and the writer before use.
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        terminals_enabled: bool,
        home_dir: PathBuf,
        clock: Arc<CoreClock>,
        search: Arc<Shared>,
        runs: Arc<ProgramRuns>,
        terminal_resolver: Option<Arc<TerminalResolver>>,
    ) -> Self {
        let shell_program = default_shell_program();
        let shell_name = ShellFamily::display_name(&shell_program);
        let now = Instant::now();
        let initial_history = Arc::new(Vec::new());
        let initial_root_view = ShellRootView {
            enabled,
            shell_name: shell_name.clone(),
            history: Arc::clone(&initial_history),
            clock: Arc::clone(&clock),
        };
        Self {
            enabled,
            terminals_enabled,
            home_dir,
            shell_program,
            shell_name,
            history_enabled: AtomicBool::new(true),
            history: ArcSwap::new(initial_history),
            root_view: ArcSwap::from_pointee(initial_root_view),
            next_history_id: AtomicU64::new(1),
            clock,
            writer: OnceLock::new(),
            search,
            runs,
            terminal_resolver,
            next_run_id: AtomicU64::new(1),
            pending: Mutex::new(None),
            live_output: Arc::new(Mutex::new(LiveOutput {
                active_key: None,
                buffer: OutputBuffer::new(String::new()),
                last_publish: now,
            })),
            output_view: Arc::new(ArcSwap::from_pointee(ShellOutputView {
                snapshot: Arc::new(OutputSnapshot::empty()),
            })),
        }
    }

    fn store_history(&self, entries: Vec<HistoryEntry>) {
        let history = Arc::new(entries);
        self.root_view.store(Arc::new(ShellRootView {
            enabled: self.enabled,
            shell_name: self.shell_name.clone(),
            history: Arc::clone(&history),
            clock: Arc::clone(&self.clock),
        }));
        self.history.store(history);
    }

    fn store_output_snapshot(target: &ArcSwap<ShellOutputView>, snapshot: OutputSnapshot) {
        target.store(Arc::new(ShellOutputView {
            snapshot: Arc::new(snapshot),
        }));
    }

    /// Attaches stored history rows and the writer handle at core startup.
    pub(crate) fn attach(&self, initial_history: Vec<ShellHistoryRow>, writer: WriterHandle) {
        let _ = self.writer.set(writer);
        if !self.history_enabled.load(Ordering::Acquire) {
            self.store_history(Vec::new());
            return;
        }
        let max_id = initial_history
            .iter()
            .map(|r| u64::try_from(r.id.max(0)).unwrap_or(0))
            .max()
            .unwrap_or(0);
        self.next_history_id.store(max_id + 1, Ordering::Relaxed);
        let entries: Vec<HistoryEntry> = initial_history
            .into_iter()
            .map(|row| {
                let mut folded = String::new();
                fold_into(&row.command, &mut folded);
                HistoryEntry {
                    id: row.id,
                    command: row.command,
                    folded,
                    last_run_at: row.last_run_at,
                }
            })
            .collect();
        self.store_history(entries);
    }

    /// Applies initial `[shell]` settings at core startup.
    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) {
        if let Some(on) = values.get("history").and_then(Value::as_bool) {
            self.history_enabled.store(on, Ordering::SeqCst);
        }
    }

    /// Deletes all shell history in RAM and queues a disk delete, keeping the setting unchanged.
    pub(crate) fn clear_history(&self) {
        self.store_history(Vec::new());
        if let Some(writer) = self.writer.get() {
            writer.send(WriteOp::ShellHistoryClear);
        }
        self.search.mark_stale();
    }

    /// Stops any live shell run and drops the output buffer.
    pub(crate) fn stop_and_clear_output(&self) {
        let prev_key = {
            let mut live = lock(&self.live_output);
            live.buffer = OutputBuffer::new(String::new());
            live.active_key.take()
        };
        if let Some(key) = prev_key {
            self.runs.cancel(&key);
        }
        *lock(&self.pending) = None;
        Self::store_output_snapshot(&self.output_view, OutputSnapshot::empty());
    }

    fn record_history(&self, command: &str) {
        if !self.history_enabled.load(Ordering::Acquire) || command.is_empty() {
            return;
        }
        let now_ms = self.clock.now_ms();
        let current = self.history.load();
        let mut next: Vec<HistoryEntry> =
            Vec::with_capacity((current.len() + 1).min(MAX_SHELL_HISTORY));
        let existing_id = current.iter().find(|e| e.command == command).map(|e| e.id);
        let id = existing_id.unwrap_or_else(|| {
            i64::try_from(self.next_history_id.fetch_add(1, Ordering::Relaxed)).unwrap_or(i64::MAX)
        });
        let mut folded = String::new();
        fold_into(command, &mut folded);
        next.push(HistoryEntry {
            id,
            command: command.to_owned(),
            folded,
            last_run_at: now_ms,
        });
        for entry in current.iter() {
            if entry.command == command {
                continue;
            }
            if next.len() >= MAX_SHELL_HISTORY {
                break;
            }
            next.push(HistoryEntry {
                id: entry.id,
                command: entry.command.clone(),
                folded: entry.folded.clone(),
                last_run_at: entry.last_run_at,
            });
        }
        self.store_history(next);
        if let Some(writer) = self.writer.get() {
            writer.send(WriteOp::ShellHistoryUpsert {
                command: command.to_owned(),
                last_run_at: now_ms,
            });
        }
    }

    fn start_command(&self, command: &str, pick: Pick) -> Result<Action, Error> {
        if pick == Pick::Alternate {
            if !self.terminals_enabled {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let Some(resolver) = &self.terminal_resolver else {
                return Err(Error::NotFound { what: "terminal" });
            };
            self.record_history(command);
            let home = self.home_dir.to_string_lossy();
            return resolver
                .open_terminal_with_command(&home, command, &self.shell_program)
                .ok_or(Error::NotFound { what: "terminal" });
        }
        if pick != Pick::Primary {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        self.record_history(command);
        let n = self.next_run_id.fetch_add(1, Ordering::Relaxed);
        let stable_id = format!("run.{n}");
        *lock(&self.pending) = Some(PendingRun {
            stable_id: stable_id.clone(),
            command: command.to_owned(),
        });
        Ok(Action::RunWithOutput(format!(
            "shell:{stable_id}\n{command}"
        )))
    }

    fn can_run_in_terminal(&self) -> bool {
        self.terminals_enabled
            && self
                .terminal_resolver
                .as_ref()
                .is_some_and(|r| r.has_any_for_command())
    }
}

/// Extracts the command after a leading `>` (with optional leading whitespace), trimmed at both ends.
#[must_use]
pub fn parse_gt_command(raw: &str) -> Option<&str> {
    let trimmed = raw.trim_start();
    let rest = trimmed.strip_prefix('>')?;
    Some(rest.trim())
}

impl Plugin for ShellPlugin {
    fn id(&self) -> u16 {
        PluginId::SHELL
    }

    fn name(&self) -> &'static str {
        "shell"
    }

    fn scope(&self) -> Scope {
        Scope::Output
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::Root | Scope::Output)
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        if !self.enabled {
            return false;
        }
        match scope {
            Scope::Output => true,
            Scope::Root => folded.text().as_bytes().first() == Some(&b'>'),
            _ => false,
        }
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&SHELL_SCHEMA)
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
        if scope == Scope::Output {
            self.output_view.load_full()
        } else {
            self.view()
        }
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == "shell"
            && let Some(on) = values.get("history").and_then(Value::as_bool)
        {
            let prev = self.history_enabled.swap(on, Ordering::SeqCst);
            if prev && !on {
                self.clear_history();
                return Ok(Reply::Changed);
            }
        }
        Ok(Reply::None)
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "shell" });
        }
        if stable_id == "hint" {
            return Ok(Action::None);
        }
        if arg.is_empty() {
            return Err(Error::NotFound { what: "shell" });
        }
        if stable_id == "run" || stable_id == "status" {
            return self.start_command(arg, pick);
        }
        if let Some(id_str) = stable_id.strip_prefix("history.") {
            let Ok(id) = id_str.parse::<i64>() else {
                return Err(Error::NotFound { what: "shell" });
            };
            let current = self.history.load();
            let Some(entry) = current.iter().find(|e| e.id == id) else {
                return Err(Error::NotFound { what: "shell" });
            };
            return self.start_command(&entry.command, pick);
        }
        if stable_id.starts_with("line.") {
            return match pick {
                Pick::Primary => Ok(Action::CopyText(arg.to_owned())),
                Pick::Alternate => Ok(Action::CopyText(
                    self.output_view.load().snapshot.all_text(),
                )),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound { what: "shell" })
    }

    fn has_program(&self, stable_id: &str) -> bool {
        self.enabled && stable_id.starts_with("run.")
    }

    fn program(&self, stable_id: &str) -> Option<RunSpec> {
        if !self.enabled {
            return None;
        }
        let command = {
            let pending = lock(&self.pending);
            let p = pending.as_ref()?;
            if p.stable_id != stable_id {
                return None;
            }
            p.command.clone()
        };

        let item_key = format!("shell:{stable_id}");
        let prev_key = {
            let mut live = lock(&self.live_output);
            let prev = live.active_key.replace(item_key.clone());
            live.buffer = OutputBuffer::new(command.clone());
            live.last_publish = Instant::now();
            Self::store_output_snapshot(&self.output_view, live.buffer.snapshot());
            prev
        };
        if let Some(prev) = prev_key
            && prev != item_key
        {
            self.runs.cancel(&prev);
        }
        self.search.mark_stale();

        let live_ref = Arc::clone(&self.live_output);
        let snap_ref = Arc::clone(&self.output_view);
        let search_ref = Arc::clone(&self.search);
        let key_for_sink = item_key;
        let sink = ChunkSink::new(move |chunk| {
            let mut live = lock(&live_ref);
            if live.active_key.as_deref() != Some(key_for_sink.as_str()) {
                return;
            }
            live.buffer.push_bytes(chunk);
            if live.last_publish.elapsed() >= OUTPUT_CHUNK_INTERVAL {
                live.last_publish = Instant::now();
                Self::store_output_snapshot(&snap_ref, live.buffer.snapshot());
                search_ref.mark_stale();
            }
        });

        Some(RunSpec {
            program: self.shell_program.clone(),
            args: shell_argv(&self.shell_program, &command),
            cwd: Some(self.home_dir.clone()),
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline: SHELL_RUN_TIMEOUT,
            capture: Some(Capture {
                cap_bytes: SHELL_OUTPUT_CAP,
                with_stderr: true,
                tail: false,
                on_chunk: Some(sink),
                secret: false,
                stderr_cap_bytes: None,
            }),
            purpose: "shell",
            is_secret: false,
        })
    }

    fn on_program_done(&self, stable_id: &str, result: &RunResult, duration_ms: u64) -> String {
        let item_key = format!("shell:{stable_id}");
        let mut live = lock(&self.live_output);
        if live.active_key.as_deref() != Some(item_key.as_str()) {
            return String::new();
        }
        live.buffer.finish(result.outcome, duration_ms);
        Self::store_output_snapshot(&self.output_view, live.buffer.snapshot());
        self.search.mark_stale();
        String::new()
    }

    fn on_program_start_failed(&self, stable_id: &str, outcome: crate::abi::ProgramOutcome) {
        let item_key = format!("shell:{stable_id}");
        let mut live = lock(&self.live_output);
        if live.active_key.as_deref() != Some(item_key.as_str()) {
            return;
        }
        if outcome == crate::abi::ProgramOutcome::Busy {
            live.buffer.mark_busy();
        } else {
            live.buffer
                .finish(flash_plugin_host::RunOutcome::NotStarted, 0);
        }
        live.active_key = None;
        Self::store_output_snapshot(&self.output_view, live.buffer.snapshot());
        self.search.mark_stale();
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::Output {
            self.stop_and_clear_output();
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == "hint" {
            return;
        }
        if stable_id == "status" {
            if self.can_run_in_terminal() {
                out.extend(&STATUS_ACTIONS_WITH_TERMINAL);
            } else {
                out.extend(&STATUS_ACTIONS_NO_TERMINAL);
            }
            return;
        }
        if stable_id.starts_with("line.") {
            out.extend(&LINE_ACTIONS);
            return;
        }
        if self.can_run_in_terminal() {
            out.extend(&RUN_ACTIONS_WITH_TERMINAL);
        } else {
            out.extend(&RUN_ACTIONS_NO_TERMINAL);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&RUN_ACTIONS_WITH_TERMINAL, out);
        shortcuts_of(&STATUS_ACTIONS_WITH_TERMINAL, out);
        shortcuts_of(&LINE_ACTIONS, out);
    }
}

fn pinned_hit(slot: u32, score: u16) -> Hit<'static> {
    Hit {
        plugin: PluginId::SHELL,
        slot,
        key_index: NO_KEY,
        key: "",
        tier: Tier::Pinned,
        score,
        title_len: 0,
        pick: f64::NEG_INFINITY,
        frecency: f64::NEG_INFINITY,
        exactness: 0,
    }
}

impl PluginView for ShellRootView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if !self.enabled {
            return;
        }
        let Some(cmd) = parse_gt_command(q.raw) else {
            return;
        };
        let mut score = u16::MAX;
        let mut emitted = 0usize;
        if !cmd.is_empty() {
            out.push(pinned_hit(SLOT_RUN, score));
            score = score.saturating_sub(1);
            emitted += 1;
        }

        let needle = q.folded.text().strip_prefix('>').unwrap_or("").trim();
        let mut shown_history = 0usize;
        for (idx, entry) in self.history.iter().enumerate() {
            if shown_history >= HISTORY_ROWS_SHOWN {
                break;
            }
            if !cmd.is_empty() && entry.command == cmd {
                continue;
            }
            if !needle.is_empty() && !entry.folded.contains(needle) {
                continue;
            }
            let slot = u32::try_from(idx + 1).unwrap_or(u32::MAX - 1);
            out.push(pinned_hit(slot, score));
            score = score.saturating_sub(1);
            shown_history += 1;
            emitted += 1;
        }

        if emitted == 0 {
            out.push(pinned_hit(SLOT_HINT, u16::MAX));
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot == SLOT_HINT {
            return Some(Row {
                kind: RecordKind::Command,
                title: "Type a command after >",
                subtitle: "",
                icon_key: "shell.run",
                accessory: "",
                stable_id: "hint",
                title_is_key: false,
                arg: "",
            });
        }
        if hit.slot == SLOT_RUN {
            let cmd = parse_gt_command(input.raw)?;
            if cmd.is_empty() {
                return None;
            }
            scratch.title.clear();
            scratch.title.push_str("Run \u{201c}");
            if cmd.chars().count() > RUN_TITLE_MAX_CHARS {
                scratch.title.push_str(&cut_chars(cmd, RUN_TITLE_MAX_CHARS));
                scratch.title.push('\u{2026}');
            } else {
                scratch.title.push_str(cmd);
            }
            scratch.title.push('\u{201d}');
            scratch.arg.clear();
            scratch.arg.push_str(cmd);
            return Some(Row {
                kind: RecordKind::Command,
                title: &scratch.title,
                subtitle: &self.shell_name,
                icon_key: "shell.run",
                accessory: "",
                stable_id: "run",
                title_is_key: false,
                arg: &scratch.arg,
            });
        }
        let idx = usize::try_from(hit.slot.checked_sub(1)?).ok()?;
        let entry = self.history.get(idx)?;
        scratch.stable_id.clear();
        let _ = write!(scratch.stable_id, "history.{}", entry.id);
        scratch.arg.clear();
        let _ = write!(scratch.arg, "{}", entry.id);
        age_of(
            self.clock.now_ms(),
            entry.last_run_at,
            &mut scratch.subtitle,
        );
        scratch.subtitle.insert_str(0, "Ran ");
        Some(Row {
            kind: RecordKind::Command,
            title: &entry.command,
            subtitle: &scratch.subtitle,
            icon_key: "shell.history",
            accessory: "",
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }
}

impl PluginView for ShellOutputView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // Row 0 is always the status row, never filtered out.
        out.push(pinned_hit(SLOT_STATUS, u16::MAX));

        let needle = q.folded.text();
        let count = self.snapshot.line_count();
        let mut folded_buf = String::new();
        let mut score = u16::MAX - 1;
        for i in 0..count {
            if out.cancelled() {
                return;
            }
            let Some(line) = self.snapshot.line(i) else {
                continue;
            };
            if !needle.is_empty() {
                if line.is_empty() {
                    continue;
                }
                folded_buf.clear();
                fold_into(line, &mut folded_buf);
                if !folded_buf.contains(needle) {
                    continue;
                }
            }
            let slot = u32::try_from(i + 1).unwrap_or(u32::MAX);
            out.push(pinned_hit(slot, score));
            score = score.saturating_sub(1);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot == SLOT_STATUS {
            scratch.subtitle.clear();
            scratch
                .subtitle
                .push_str(&self.snapshot.state.subtitle(self.snapshot.is_cut));
            return Some(Row {
                kind: RecordKind::OutputLine,
                title: &self.snapshot.command,
                subtitle: &scratch.subtitle,
                icon_key: "shell.status",
                accessory: "",
                stable_id: "status",
                title_is_key: false,
                arg: &self.snapshot.command,
            });
        }
        let line_idx = usize::try_from(hit.slot.checked_sub(1)?).ok()?;
        let line = self.snapshot.line(line_idx)?;
        scratch.stable_id.clear();
        let _ = write!(scratch.stable_id, "line.{line_idx}");
        Some(Row {
            kind: RecordKind::OutputLine,
            title: line,
            subtitle: "",
            icon_key: "",
            accessory: "",
            stable_id: &scratch.stable_id,
            title_is_key: true,
            arg: line,
        })
    }

    fn marks_atoms_in_title(&self) -> bool {
        true
    }
}
