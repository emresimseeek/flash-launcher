//! Core-managed short-lived program runs: concurrency limit, one run per item key, cancellation,
//! ordered shutdown, and the fake runner seam used by tests and the test hook.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use flash_plugin_host::{RunOutcome, RunResult, RunSpec, RunStop};
use tracing::info;

use crate::abi::{ProgramDone, ProgramOutcome};
use crate::core::Workers;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::sync::lock;

/// Maximum concurrent app-initiated program runs; a fifth is refused as `Busy`.
pub const MAX_RUNNING_PROGRAMS: usize = 4;

/// Seam that executes one [`RunSpec`]. Production uses `flash_plugin_host::run`; tests and the
/// Apple Shortcuts test hook swap in a deterministic in-memory runner.
pub trait ProgramRunner: Send + Sync {
    /// Runs `spec` until completion, deadline, output cap, or `stop`.
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult;
}

/// Real OS runner backed by `flash_plugin_host::run`.
pub struct OsProgramRunner;

impl ProgramRunner for OsProgramRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        flash_plugin_host::run(spec, stop)
    }
}

/// Canned runner used by `flash_test_set_apple_shortcuts_fake`: serves the configured list bytes
/// without starting `/usr/bin/shortcuts`, exits 0 for the first listed identifier, and exits 1 for
/// any other identifier.
pub struct CannedAppleShortcutsRunner {
    list_bytes: Vec<u8>,
    first_id: Option<String>,
}

impl CannedAppleShortcutsRunner {
    /// Builds a canned runner from raw `shortcuts list --show-identifiers` bytes.
    #[must_use]
    pub fn new(list_bytes: Vec<u8>) -> Self {
        let parsed = crate::plugins::apple_shortcuts::parse_list(&list_bytes);
        let first_id = parsed.items.first().map(|item| item.id.clone());
        Self {
            list_bytes,
            first_id,
        }
    }
}

impl ProgramRunner for CannedAppleShortcutsRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        if stop.is_stopped() {
            return RunResult::empty(RunOutcome::Cancelled);
        }
        if spec.purpose == "apple_shortcuts.list" {
            return RunResult::plain(RunOutcome::Exited(0), self.list_bytes.clone());
        }
        let id = spec.args.get(1).and_then(|arg| arg.to_str());
        let code = i32::from(!(id.is_some() && id == self.first_id.as_deref()));
        RunResult::empty(RunOutcome::Exited(code))
    }
}

/// Canned runner for shell commands used by `flash_test_set_shell_fake`: streams `output` to
/// `on_chunk` (if set) and returns `Exited(exit_code)` without starting any OS process.
#[derive(Clone)]
pub struct CannedShellRunner {
    output: Vec<u8>,
    exit_code: i32,
}

impl CannedShellRunner {
    /// Builds a canned shell runner.
    #[must_use]
    pub fn new(output: Vec<u8>, exit_code: i32) -> Self {
        Self { output, exit_code }
    }
}

impl ProgramRunner for CannedShellRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        if stop.is_stopped() {
            return RunResult::empty(RunOutcome::Cancelled);
        }
        if let Some(capture) = &spec.capture
            && let Some(sink) = &capture.on_chunk
            && !self.output.is_empty()
        {
            sink.call(&self.output);
        }
        RunResult::plain(RunOutcome::Exited(self.exit_code), self.output.clone())
    }
}

/// Canned runner for Homebrew catalog loads and operations used by `flash_test_set_packages_fake`.
#[derive(Clone)]
pub struct CannedPackagesRunner {
    formulae: Vec<u8>,
    casks: Vec<u8>,
    installed: Vec<u8>,
    outdated: Vec<u8>,
    op_exit_code: i32,
    op_output: Vec<u8>,
}

impl CannedPackagesRunner {
    /// Builds a canned packages runner from synthetic load payloads.
    #[must_use]
    pub fn new(
        formulae: Vec<u8>,
        casks: Vec<u8>,
        installed: Vec<u8>,
        outdated: Vec<u8>,
        op_exit_code: i32,
        op_output: Vec<u8>,
    ) -> Self {
        Self {
            formulae,
            casks,
            installed,
            outdated,
            op_exit_code,
            op_output,
        }
    }
}

impl ProgramRunner for CannedPackagesRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        if stop.is_stopped() {
            return RunResult::empty(RunOutcome::Cancelled);
        }
        match spec.purpose {
            "brew_formulae" => RunResult::plain(RunOutcome::Exited(0), self.formulae.clone()),
            "brew_casks" => RunResult::plain(RunOutcome::Exited(0), self.casks.clone()),
            "brew_installed" => RunResult::plain(RunOutcome::Exited(0), self.installed.clone()),
            "brew_outdated" => RunResult::plain(RunOutcome::Exited(0), self.outdated.clone()),
            _ => RunResult::plain(
                RunOutcome::Exited(self.op_exit_code),
                self.op_output.clone(),
            ),
        }
    }
}

/// Canned runner for Screen Capture used by `flash_test_set_capture_fake`.
#[derive(Clone)]
pub struct CannedCaptureRunner {
    png: Vec<u8>,
}

impl CannedCaptureRunner {
    /// Builds a canned capture runner; empty bytes simulate Esc (`EXITED 1`) on `capture:text`.
    #[must_use]
    pub fn new(png: Vec<u8>) -> Self {
        Self { png }
    }
}

impl ProgramRunner for CannedCaptureRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        if stop.is_stopped() {
            return RunResult::empty(RunOutcome::Cancelled);
        }
        if spec.purpose == "capture.text" {
            if self.png.is_empty() {
                return RunResult::plain(RunOutcome::Exited(1), Vec::new());
            }
            if let Some(path) = spec.args.last().map(std::path::PathBuf::from) {
                if let Some(parent) = path.parent()
                    && std::fs::create_dir_all(parent).is_err()
                {
                    return RunResult::empty(RunOutcome::NotStarted);
                }
                if std::fs::write(&path, &self.png).is_err() {
                    return RunResult::empty(RunOutcome::NotStarted);
                }
            } else {
                return RunResult::empty(RunOutcome::NotStarted);
            }
        }
        RunResult::plain(RunOutcome::Exited(0), Vec::new())
    }
}

type RecordedDockerCalls = Arc<Mutex<Vec<(String, Vec<String>)>>>;

/// Canned runner for Local Docker Control used by tests so Docker tests never touch a live daemon.
#[derive(Clone)]
pub struct CannedDockerRunner {
    ps_output: Vec<u8>,
    ps_outcome: RunOutcome,
    logs_output: Vec<u8>,
    op_exit_code: i32,
    op_output: Vec<u8>,
    calls: RecordedDockerCalls,
}

#[cfg(test)]
impl CannedDockerRunner {
    /// Builds a canned Docker runner returning `ps_output` for `docker.ps` and `logs_output` for
    /// `docker.logs`.
    #[must_use]
    pub fn new(ps_output: Vec<u8>, logs_output: Vec<u8>, op_exit_code: i32) -> Self {
        Self {
            ps_output,
            ps_outcome: RunOutcome::Exited(0),
            logs_output,
            op_exit_code,
            op_output: Vec::new(),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Builds a canned Docker runner whose `docker.ps` fails with `outcome` and `error_output`.
    #[must_use]
    pub fn unavailable(outcome: RunOutcome, error_output: Vec<u8>) -> Self {
        Self {
            ps_output: error_output,
            ps_outcome: outcome,
            logs_output: Vec::new(),
            op_exit_code: 1,
            op_output: Vec::new(),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Returns a snapshot of `(purpose, args)` recorded by this runner.
    #[must_use]
    pub fn recorded_calls(&self) -> Vec<(String, Vec<String>)> {
        lock(&self.calls).clone()
    }
}

impl ProgramRunner for CannedDockerRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        if stop.is_stopped() {
            return RunResult::empty(RunOutcome::Cancelled);
        }
        let args: Vec<String> = spec
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        lock(&self.calls).push((spec.purpose.to_owned(), args));
        match spec.purpose {
            "docker.ps" => RunResult::plain(self.ps_outcome, self.ps_output.clone()),
            "docker.logs" => RunResult::plain(RunOutcome::Exited(0), self.logs_output.clone()),
            _ => RunResult::plain(
                RunOutcome::Exited(self.op_exit_code),
                self.op_output.clone(),
            ),
        }
    }
}

struct CompositeFakeRunner {
    fallback: Arc<dyn ProgramRunner>,
    apple_shortcuts: Option<Arc<CannedAppleShortcutsRunner>>,
    shell: Option<Arc<CannedShellRunner>>,
    packages: Option<Arc<CannedPackagesRunner>>,
    capture: Option<Arc<CannedCaptureRunner>>,
    docker: Option<Arc<CannedDockerRunner>>,
}

impl ProgramRunner for CompositeFakeRunner {
    fn execute(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        if spec.purpose.starts_with("apple_shortcuts.")
            && let Some(r) = &self.apple_shortcuts
        {
            return r.execute(spec, stop);
        }
        if spec.purpose == "shell"
            && let Some(r) = &self.shell
        {
            return r.execute(spec, stop);
        }
        if spec.purpose.starts_with("brew_")
            && let Some(r) = &self.packages
        {
            return r.execute(spec, stop);
        }
        if spec.purpose.starts_with("capture.")
            && let Some(r) = &self.capture
        {
            return r.execute(spec, stop);
        }
        if spec.purpose.starts_with("docker.")
            && let Some(r) = &self.docker
        {
            return r.execute(spec, stop);
        }
        self.fallback.execute(spec, stop)
    }
}

struct LiveRuns {
    by_key: HashMap<String, Arc<RunStop>>,
    list_stops: Vec<Arc<RunStop>>,
    runner: Arc<dyn ProgramRunner>,
    fakes: FakeSlots,
    list_started: bool,
}

#[derive(Default)]
struct FakeSlots {
    apple_shortcuts: Option<Arc<CannedAppleShortcutsRunner>>,
    shell: Option<Arc<CannedShellRunner>>,
    packages: Option<Arc<CannedPackagesRunner>>,
    capture: Option<Arc<CannedCaptureRunner>>,
    docker: Option<Arc<CannedDockerRunner>>,
}

impl FakeSlots {
    fn build(&self, fallback: Arc<dyn ProgramRunner>) -> Arc<dyn ProgramRunner> {
        Arc::new(CompositeFakeRunner {
            fallback,
            apple_shortcuts: self.apple_shortcuts.clone(),
            shell: self.shell.clone(),
            packages: self.packages.clone(),
            capture: self.capture.clone(),
            docker: self.docker.clone(),
        })
    }
}

/// Inputs for starting a core-managed program run with completion and rejection hooks.
pub(crate) struct ProgramStart<'a, B, F, G> {
    pub(crate) plugin: u16,
    pub(crate) item_key: &'a str,
    pub(crate) spec: RunSpec,
    pub(crate) is_already_running: B,
    pub(crate) on_done: F,
    pub(crate) on_start_failed: G,
}

/// Coordinates all core-managed program runs for one [`crate::Core`].
pub(crate) struct ProgramRuns {
    core_id: u64,
    next_id: AtomicU64,
    is_closing: Arc<AtomicBool>,
    workers: Arc<Mutex<Workers>>,
    search: Arc<Shared>,
    live: Mutex<LiveRuns>,
}

impl ProgramRuns {
    pub(crate) fn new(
        core_id: u64,
        is_closing: Arc<AtomicBool>,
        workers: Arc<Mutex<Workers>>,
        search: Arc<Shared>,
        runner: Arc<dyn ProgramRunner>,
    ) -> Self {
        Self {
            core_id,
            next_id: AtomicU64::new(1),
            is_closing,
            workers,
            search,
            live: Mutex::new(LiveRuns {
                by_key: HashMap::new(),
                list_stops: Vec::new(),
                runner,
                fakes: FakeSlots::default(),
                list_started: false,
            }),
        }
    }

    pub(crate) fn set_apple_shortcuts_fake(
        &self,
        fake: Arc<CannedAppleShortcutsRunner>,
    ) -> Result<(), Error> {
        let mut live = lock(&self.live);
        if live.list_started {
            return Err(Error::InvalidArgument {
                what: "apple_shortcuts_fake",
            });
        }
        live.fakes.apple_shortcuts = Some(fake);
        live.runner = live.fakes.build(Arc::new(OsProgramRunner));
        Ok(())
    }

    pub(crate) fn set_shell_fake(&self, fake: Arc<CannedShellRunner>) {
        let mut live = lock(&self.live);
        live.fakes.shell = Some(fake);
        live.runner = live.fakes.build(Arc::new(OsProgramRunner));
    }

    pub(crate) fn set_packages_fake(&self, fake: Arc<CannedPackagesRunner>) {
        let mut live = lock(&self.live);
        live.fakes.packages = Some(fake);
        live.runner = live.fakes.build(Arc::new(OsProgramRunner));
    }

    pub(crate) fn set_capture_fake(&self, fake: Arc<CannedCaptureRunner>) {
        let mut live = lock(&self.live);
        live.fakes.capture = Some(fake);
        live.runner = live.fakes.build(Arc::new(OsProgramRunner));
    }

    #[cfg(test)]
    pub(crate) fn set_docker_fake(&self, fake: Arc<CannedDockerRunner>) {
        let mut live = lock(&self.live);
        live.fakes.docker = Some(fake);
        live.runner = live.fakes.build(Arc::new(OsProgramRunner));
    }

    #[cfg(test)]
    pub(crate) fn set_runner_before_list(
        &self,
        runner: Arc<dyn ProgramRunner>,
    ) -> Result<(), Error> {
        let mut live = lock(&self.live);
        if live.list_started {
            return Err(Error::InvalidArgument {
                what: "apple_shortcuts_fake",
            });
        }
        live.runner = runner;
        Ok(())
    }

    pub(crate) fn is_running(&self, item_key: &str) -> bool {
        lock(&self.live).by_key.contains_key(item_key)
    }

    pub(crate) fn cancel(&self, item_key: &str) {
        let stop = lock(&self.live).by_key.get(item_key).cloned();
        if let Some(stop) = stop {
            stop.stop();
        }
    }

    pub(crate) fn stop_all(&self) {
        let stops: Vec<Arc<RunStop>> = {
            let live = lock(&self.live);
            live.by_key
                .values()
                .chain(live.list_stops.iter())
                .cloned()
                .collect()
        };
        for stop in stops {
            stop.stop();
        }
    }

    pub(crate) fn start_with_done<B, F, G>(
        self: &Arc<Self>,
        req: ProgramStart<'_, B, F, G>,
    ) -> Result<u64, Error>
    where
        B: FnOnce() -> bool,
        F: FnOnce(&RunResult, u64) -> String + Send + 'static,
        G: FnOnce(ProgramOutcome),
    {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let ProgramStart {
            plugin,
            item_key,
            spec,
            is_already_running,
            on_done,
            on_start_failed,
        } = req;
        let run_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (runner, stop, immediate) = {
            let mut live = lock(&self.live);
            if live.by_key.contains_key(item_key) || is_already_running() {
                (None, None, Some(ProgramOutcome::AlreadyRunning))
            } else if live.by_key.len() >= MAX_RUNNING_PROGRAMS {
                (None, None, Some(ProgramOutcome::Busy))
            } else {
                let stop = Arc::new(RunStop::new());
                live.by_key.insert(item_key.to_owned(), Arc::clone(&stop));
                (Some(Arc::clone(&live.runner)), Some(stop), None)
            }
        };

        if let Some(outcome) = immediate {
            on_start_failed(outcome);
            self.finish_immediate(plugin, run_id, spec.purpose, outcome);
            return Ok(run_id);
        }

        let Some((runner, stop)) = runner.zip(stop) else {
            return Err(Error::Internal {
                message: "program runner state missing".into(),
            });
        };

        let runs = Arc::clone(self);
        let key_for_thread = item_key.to_owned();
        let spawn = self.spawn_worker("flash-program", move || {
            let started = Instant::now();
            let result = runner.execute(&spec, &stop);
            let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let (outcome, exit_code) = map_outcome(result.outcome);
            // Run `on_done` before freeing the key slot so follow-up handoffs (e.g., enqueueing
            // `capture:text` for OCR) leave no gap where a duplicate start could slip through.
            let message = if runs.is_closing.load(Ordering::Acquire) {
                String::new()
            } else {
                on_done(&result, duration_ms)
            };
            {
                let mut live = lock(&runs.live);
                live.by_key.remove(&key_for_thread);
            }
            if spec.is_secret {
                info!(
                    target: "flash::core",
                    core_id = runs.core_id,
                    purpose = spec.purpose,
                    outcome = outcome_label(outcome),
                    exit_code,
                    duration_ms,
                    "program run finished"
                );
            } else {
                info!(
                    target: "flash::core",
                    core_id = runs.core_id,
                    purpose = spec.purpose,
                    outcome = outcome_label(outcome),
                    exit_code,
                    duration_ms,
                    bytes = result.output.len(),
                    "program run finished"
                );
            }
            if !runs.is_closing.load(Ordering::Acquire) {
                runs.search.post(Notice::ProgramDone(ProgramDone {
                    outcome,
                    run_id,
                    plugin,
                    exit_code,
                    message,
                }));
            }
        });

        if let Err(err) = spawn {
            lock(&self.live).by_key.remove(item_key);
            on_start_failed(ProgramOutcome::NotStarted);
            return Err(err);
        }
        Ok(run_id)
    }

    fn finish_immediate(
        &self,
        plugin: u16,
        run_id: u64,
        purpose: &'static str,
        outcome: ProgramOutcome,
    ) {
        info!(
            target: "flash::core",
            core_id = self.core_id,
            purpose,
            outcome = outcome_label(outcome),
            exit_code = 0,
            duration_ms = 0u64,
            bytes = 0usize,
            "program run finished"
        );
        if !self.is_closing.load(Ordering::Acquire) {
            self.search.post(Notice::ProgramDone(ProgramDone {
                outcome,
                run_id,
                plugin,
                exit_code: 0,
                message: String::new(),
            }));
        }
    }

    pub(crate) fn start_chain<F>(self: &Arc<Self>, body: F) -> Result<(), Error>
    where
        F: FnOnce(Arc<dyn ProgramRunner>, Arc<RunStop>) + Send + 'static,
    {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let (runner, stop) = {
            let mut live = lock(&self.live);
            let stop = Arc::new(RunStop::new());
            live.list_stops.push(Arc::clone(&stop));
            (Arc::clone(&live.runner), stop)
        };
        let runs = Arc::clone(self);
        let stop_for_cleanup = Arc::clone(&stop);
        let spawn = self.spawn_worker("flash-program-list", move || {
            body(runner, Arc::clone(&stop));
            let mut live = lock(&runs.live);
            live.list_stops.retain(|s| !Arc::ptr_eq(s, &stop));
        });
        if let Err(err) = spawn {
            lock(&self.live)
                .list_stops
                .retain(|s| !Arc::ptr_eq(s, &stop_for_cleanup));
            return Err(err);
        }
        Ok(())
    }

    pub(crate) fn start_list<F>(self: &Arc<Self>, spec: RunSpec, on_done: F) -> Result<(), Error>
    where
        F: FnOnce(RunResult) + Send + 'static,
    {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let (runner, stop) = {
            let mut live = lock(&self.live);
            live.list_started = true;
            let stop = Arc::new(RunStop::new());
            live.list_stops.push(Arc::clone(&stop));
            (Arc::clone(&live.runner), stop)
        };
        let runs = Arc::clone(self);
        let stop_for_cleanup = Arc::clone(&stop);
        let spawn = self.spawn_worker("flash-program-list", move || {
            let started = Instant::now();
            let result = runner.execute(&spec, &stop);
            let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            {
                let mut live = lock(&runs.live);
                live.list_stops.retain(|s| !Arc::ptr_eq(s, &stop));
            }
            let (outcome, exit_code) = map_outcome(result.outcome);
            if spec.is_secret {
                info!(
                    target: "flash::core",
                    core_id = runs.core_id,
                    purpose = spec.purpose,
                    outcome = outcome_label(outcome),
                    exit_code,
                    duration_ms,
                    "program run finished"
                );
            } else {
                info!(
                    target: "flash::core",
                    core_id = runs.core_id,
                    purpose = spec.purpose,
                    outcome = outcome_label(outcome),
                    exit_code,
                    duration_ms,
                    bytes = result.output.len(),
                    "program run finished"
                );
            }
            if !runs.is_closing.load(Ordering::Acquire) {
                on_done(result);
            }
        });

        if let Err(err) = spawn {
            lock(&self.live)
                .list_stops
                .retain(|s| !Arc::ptr_eq(s, &stop_for_cleanup));
            return Err(err);
        }
        Ok(())
    }

    pub(crate) fn next_run_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Shutdown sets the closing flag before `stop_all` takes this lock, so a stop that arrives
    /// after `stop_all` has collected its list is stopped here instead of running unwatched.
    pub(crate) fn register_stop(&self, stop: &Arc<RunStop>) {
        let is_closing = {
            let mut live = lock(&self.live);
            live.list_stops.push(Arc::clone(stop));
            self.is_closing.load(Ordering::Acquire)
        };
        if is_closing {
            stop.stop();
        }
    }

    pub(crate) fn unregister_stop(&self, stop: &Arc<RunStop>) {
        lock(&self.live)
            .list_stops
            .retain(|s| !Arc::ptr_eq(s, stop));
    }

    pub(crate) fn execute_sync(&self, spec: &RunSpec, stop: &RunStop) -> RunResult {
        let runner = Arc::clone(&lock(&self.live).runner);
        let started = Instant::now();
        let result = runner.execute(spec, stop);
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let (outcome, exit_code) = map_outcome(result.outcome);
        if spec.is_secret {
            info!(
                target: "flash::core",
                core_id = self.core_id,
                purpose = spec.purpose,
                outcome = outcome_label(outcome),
                exit_code,
                duration_ms,
                "program run finished"
            );
        } else {
            info!(
                target: "flash::core",
                core_id = self.core_id,
                purpose = spec.purpose,
                outcome = outcome_label(outcome),
                exit_code,
                duration_ms,
                bytes = result.output.len(),
                "program run finished"
            );
        }
        result
    }

    pub(crate) fn spawn_task<F>(&self, name: &str, body: F) -> Result<(), Error>
    where
        F: FnOnce() + Send + 'static,
    {
        self.spawn_worker(name, body)
    }

    fn spawn_worker<F>(&self, name: &str, body: F) -> Result<(), Error>
    where
        F: FnOnce() + Send + 'static,
    {
        let mut workers = lock(&self.workers);
        if workers.is_closing {
            return Err(Error::ShuttingDown);
        }
        let handle = thread::Builder::new()
            .name(name.to_owned())
            .spawn(body)
            .map_err(|source| Error::Io {
                context: "starting a program runner thread",
                source,
            })?;
        workers.handles.retain(|w| !w.is_finished());
        workers.handles.push(handle);
        Ok(())
    }
}

fn map_outcome(outcome: RunOutcome) -> (ProgramOutcome, i32) {
    match outcome {
        RunOutcome::Exited(code) => (ProgramOutcome::Exited, code),
        RunOutcome::Signalled(sig) => (ProgramOutcome::Signalled, sig),
        RunOutcome::TimedOut => (ProgramOutcome::TimedOut, 0),
        RunOutcome::OutputCapped => (ProgramOutcome::OutputCapped, 0),
        RunOutcome::NotStarted => (ProgramOutcome::NotStarted, 0),
        RunOutcome::Cancelled => (ProgramOutcome::Cancelled, 0),
    }
}

fn outcome_label(outcome: ProgramOutcome) -> &'static str {
    match outcome {
        ProgramOutcome::Exited => "exited",
        ProgramOutcome::Signalled => "signalled",
        ProgramOutcome::TimedOut => "timed_out",
        ProgramOutcome::NotStarted => "not_started",
        ProgramOutcome::Busy => "busy",
        ProgramOutcome::AlreadyRunning => "already_running",
        ProgramOutcome::Cancelled => "cancelled",
        ProgramOutcome::OutputCapped => "output_capped",
    }
}
