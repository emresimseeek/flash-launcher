//! In-memory fakes for the host tests, compiled only with the `test-hooks` feature: a clock the
//! test moves, processes whose pipes the test drives as the plugin, and recording events.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use flash_plugin_protocol::Limits;
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::row::FollowUp;

use crate::api::{
    ActionEnd, FolderCheck, FolderVerdict, HostClock, HostEvents, Kill, ManifestRead,
    NodeDiscovery, NodeFound, PluginRows, ProbeRun, Reap, ScriptOutcome, Spawn, SpawnSpec, Spawned,
    UtcNow,
};
use crate::clock::SystemClock;
use crate::host::ThreadHost;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long a fake waits for something the host should do before the test fails.
pub const PATIENCE: Duration = Duration::from_secs(5);

/// A point a host thread stops at while a test holds it closed.
#[derive(Default)]
pub struct Gate {
    state: Mutex<(bool, usize)>,
    changed: Condvar,
}

impl Gate {
    /// Threads that reach the gate from now on wait there.
    pub fn close(&self) {
        lock(&self.state).0 = true;
    }

    /// Lets every waiting thread on.
    pub fn open(&self) {
        lock(&self.state).0 = false;
        self.changed.notify_all();
    }

    /// Waits up to [`PATIENCE`] for a thread to wait at the gate.
    #[must_use]
    pub fn arrived(&self) -> bool {
        let end = Instant::now() + PATIENCE;
        let mut state = lock(&self.state);
        while state.1 == 0 {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    pub(crate) fn pass(&self) {
        let mut state = lock(&self.state);
        if !state.0 {
            return;
        }
        state.1 += 1;
        self.changed.notify_all();
        while state.0 {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.1 -= 1;
    }
}

/// What the host's threads recorded for tests, and the points tests can hold them at.
#[derive(Default)]
pub struct Hooks {
    blocking: Mutex<Vec<String>>,
    padded: Mutex<HashMap<String, usize>>,
    /// In `respond`, after the reply's kind is read and before it is decoded.
    pub respond: Gate,
    /// In the supervisor, after it gave up `supervisor_running` and before the thread ends.
    pub supervisor_exit: Gate,
    /// The next thread spawns fail while this is above zero.
    pub fail_threads: AtomicUsize,
    /// Supervisors inside their loop.
    pub active_supervisors: AtomicUsize,
}

impl Hooks {
    pub(crate) fn note_blocking_call(&self, what: &str) {
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        lock(&self.blocking).push(format!("{what}@{thread}"));
    }

    pub(crate) fn take_thread_failure(&self) -> bool {
        self.fail_threads
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok()
    }

    pub(crate) fn padded(&self, id: &str, bytes: usize) {
        *lock(&self.padded).entry(id.to_owned()).or_default() += bytes;
    }
}

/// A test's view into a [`ThreadHost`].
pub struct HostView<'a> {
    pub(crate) host: &'a ThreadHost,
}

impl HostView<'_> {
    /// The host's gates and counters.
    #[must_use]
    pub fn gates(&self) -> &Hooks {
        self.host.shared_hooks()
    }

    /// Whether the supervisor runs, and how many other host threads are alive.
    #[must_use]
    pub fn threads(&self) -> (bool, usize) {
        self.host.live_threads()
    }

    /// Every blocking call the host made, as `what@thread name`.
    #[must_use]
    pub fn blocking_calls(&self) -> Vec<String> {
        lock(&self.host.shared_hooks().blocking).clone()
    }

    /// Makes the plugin's writer fill its stdin with LF bytes until a write blocks.
    pub fn pad(&self, plugin: &str) {
        self.host.pad(plugin);
    }

    /// Runs `discovery` with the host's probe runner, whose deadlines the supervisor applies.
    #[must_use]
    pub fn discover(&self, discovery: &dyn NodeDiscovery) -> NodeFound {
        self.host.discover_with(discovery)
    }

    /// True when any live discovery probe has entered its slow poll phase.
    #[must_use]
    pub fn any_probe_in_slow_phase(&self) -> bool {
        self.host.any_probe_in_slow_phase()
    }

    /// Bytes the pad wrote so far.
    #[must_use]
    pub fn padded(&self, plugin: &str) -> usize {
        lock(&self.host.shared_hooks().padded)
            .get(plugin)
            .copied()
            .unwrap_or(0)
    }
}

/// A clock that moves only when the test moves it.
#[derive(Default)]
pub struct FakeClock {
    now: Mutex<Duration>,
    date: Mutex<Option<UtcNow>>,
}

impl FakeClock {
    /// Moves the clock forward.
    pub fn advance(&self, by: Duration) {
        *lock(&self.now) += by;
    }

    /// Sets the UTC date the plugin log sees.
    pub fn set_date(&self, date: UtcNow) {
        *lock(&self.date) = Some(date);
    }
}

impl HostClock for FakeClock {
    fn now(&self) -> Duration {
        *lock(&self.now)
    }

    fn utc_now(&self) -> UtcNow {
        lock(&self.date).unwrap_or(UtcNow {
            year: 2026,
            month: 11,
            day: 29,
            millis: 0,
        })
    }

    fn real_wait(&self, until: Option<Duration>) -> Option<Duration> {
        until.map(|_| Duration::from_millis(1))
    }
}

/// The real monotonic clock with a fixed date, for the real-process tests.
pub struct RealClock {
    system: SystemClock,
    date: UtcNow,
}

impl RealClock {
    /// Starts now; the plugin log sees `date`.
    #[must_use]
    pub fn new(date: UtcNow) -> RealClock {
        RealClock {
            system: SystemClock::new(),
            date,
        }
    }
}

impl HostClock for RealClock {
    fn now(&self) -> Duration {
        self.system.now()
    }

    fn utc_now(&self) -> UtcNow {
        self.date
    }

    fn real_wait(&self, until: Option<Duration>) -> Option<Duration> {
        self.system.real_wait(until)
    }
}

#[derive(Default)]
struct PipeState {
    buf: VecDeque<u8>,
    reader_gone: bool,
    writer_gone: bool,
    stalled: bool,
}

/// A one-way in-memory pipe.
#[derive(Default)]
struct Pipe {
    state: Mutex<PipeState>,
    changed: Condvar,
}

struct PipeWriter(Arc<Pipe>);
struct PipeReader(Arc<Pipe>);

impl Write for PipeWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut state = lock(&self.0.state);
        while state.stalled && !state.reader_gone {
            state = self
                .0
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if state.reader_gone {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        state.buf.extend(bytes);
        self.0.changed.notify_all();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeWriter {
    fn drop(&mut self) {
        lock(&self.0.state).writer_gone = true;
        self.0.changed.notify_all();
    }
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut state = lock(&self.0.state);
        loop {
            if !state.buf.is_empty() {
                let n = out.len().min(state.buf.len());
                for (slot, byte) in out.iter_mut().zip(state.buf.drain(..n)) {
                    *slot = byte;
                }
                return Ok(n);
            }
            if state.writer_gone || state.reader_gone {
                return Ok(0);
            }
            state = self
                .0
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for PipeReader {
    fn drop(&mut self) {
        lock(&self.0.state).reader_gone = true;
        self.0.changed.notify_all();
    }
}

impl Pipe {
    fn close_both(&self) {
        let mut state = lock(&self.state);
        state.reader_gone = true;
        state.writer_gone = true;
        self.changed.notify_all();
    }
}

/// One fake process, driven by the test as the plugin.
pub struct FakeProcess {
    /// What the host wrote to its stdin, split into lines.
    stdin: Arc<Pipe>,
    stdout: Mutex<Option<PipeWriter>>,
    stdout_pipe: Arc<Pipe>,
    stderr: Mutex<Option<PipeWriter>>,
    stderr_pipe: Arc<Pipe>,
    line: Mutex<Vec<u8>>,
    exited: Mutex<bool>,
    exit_changed: Condvar,
    /// Kills the host sent.
    pub kills: AtomicUsize,
    /// Whether the host reaped it.
    pub reaped: AtomicBool,
    /// Whether a kill after the reap was ever sent.
    pub killed_after_reap: AtomicBool,
    /// When true, a kill does not end the process (a leader the reap never returns for).
    pub ignore_kill: AtomicBool,
}

impl FakeProcess {
    /// The next line the host wrote, waiting up to [`PATIENCE`].
    #[must_use]
    pub fn read_line(&self) -> Option<String> {
        self.read_line_within(PATIENCE)
    }

    /// The next line the host wrote, waiting up to `within`.
    #[must_use]
    pub fn read_line_within(&self, within: Duration) -> Option<String> {
        let end = Instant::now() + within;
        let mut line = lock(&self.line);
        loop {
            if let Some(at) = line.iter().position(|b| *b == b'\n') {
                let rest = line.split_off(at + 1);
                let mut whole = std::mem::replace(&mut *line, rest);
                whole.pop();
                return Some(String::from_utf8_lossy(&whole).into_owned());
            }
            let mut state = lock(&self.stdin.state);
            if !state.buf.is_empty() {
                line.extend(state.buf.drain(..));
                continue;
            }
            if state.writer_gone {
                return None;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            state = self
                .stdin
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            drop(state);
        }
    }

    /// The next line the host wrote, parsed as JSON.
    #[must_use]
    pub fn read_json(&self) -> Option<serde_json::Value> {
        self.read_line().and_then(|l| serde_json::from_str(&l).ok())
    }

    /// Writes one line to stdout, as the plugin.
    pub fn write_line(&self, line: &str) {
        if let Some(out) = lock(&self.stdout).as_mut() {
            let _ = out.write_all(line.as_bytes());
            let _ = out.write_all(b"\n");
        }
    }

    /// Writes raw bytes to stdout.
    pub fn write_raw(&self, bytes: &[u8]) {
        if let Some(out) = lock(&self.stdout).as_mut() {
            let _ = out.write_all(bytes);
        }
    }

    /// Writes raw bytes to stderr.
    pub fn write_stderr(&self, bytes: &[u8]) {
        if let Some(err) = lock(&self.stderr).as_mut() {
            let _ = err.write_all(bytes);
        }
    }

    /// Makes every write of the host into its stdin block until the process dies.
    pub fn stall_stdin(&self) {
        lock(&self.stdin.state).stalled = true;
    }

    /// Exits: stdout and stderr close, stdin writes fail, the reap returns.
    pub fn exit(&self) {
        lock(&self.stdout).take();
        lock(&self.stderr).take();
        self.stdout_pipe.close_both();
        self.stderr_pipe.close_both();
        self.stdin.close_both();
        *lock(&self.exited) = true;
        self.exit_changed.notify_all();
    }

    /// Whether the host reaped it.
    #[must_use]
    pub fn was_reaped(&self) -> bool {
        self.reaped.load(Ordering::Acquire)
    }
}

struct FakeKill(Arc<FakeProcess>);

impl Kill for FakeKill {
    fn kill(&self) -> io::Result<()> {
        if self.0.reaped.load(Ordering::Acquire) {
            self.0.killed_after_reap.store(true, Ordering::Release);
        }
        self.0.kills.fetch_add(1, Ordering::AcqRel);
        if !self.0.ignore_kill.load(Ordering::Acquire) {
            self.0.exit();
        }
        Ok(())
    }
}

struct FakeReap(Arc<FakeProcess>);

impl Reap for FakeReap {
    fn wait(&mut self) -> io::Result<()> {
        let mut exited = lock(&self.0.exited);
        while !*exited {
            exited = self
                .0
                .exit_changed
                .wait(exited)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.0.reaped.store(true, Ordering::Release);
        Ok(())
    }
}

/// Spawns [`FakeProcess`]es and hands each to the test.
#[derive(Default)]
pub struct FakeSpawn {
    spawned: Mutex<VecDeque<Arc<FakeProcess>>>,
    all: Mutex<Vec<(SpawnSpec, Arc<FakeProcess>)>>,
    changed: Condvar,
    /// The next spawns fail while this is above zero.
    pub fail_next: AtomicUsize,
    /// Spawns so far.
    pub count: AtomicU64,
    /// When true, new processes never answer a kill.
    pub ignore_kills: AtomicBool,
    /// Inside `spawn`, before the process exists.
    pub hold: Gate,
}

impl FakeSpawn {
    /// The next process the host spawned, waiting up to [`PATIENCE`].
    #[must_use]
    pub fn next(&self) -> Option<Arc<FakeProcess>> {
        self.next_within(PATIENCE)
    }

    /// The next process the host spawned, waiting up to `within`.
    #[must_use]
    pub fn next_within(&self, within: Duration) -> Option<Arc<FakeProcess>> {
        let end = Instant::now() + within;
        let mut spawned = lock(&self.spawned);
        loop {
            if let Some(process) = spawned.pop_front() {
                return Some(process);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            spawned = self
                .changed
                .wait_timeout(spawned, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Every spec spawned so far.
    #[must_use]
    pub fn specs(&self) -> Vec<SpawnSpec> {
        lock(&self.all).iter().map(|(s, _)| s.clone()).collect()
    }
}

impl Spawn for FakeSpawn {
    fn spawn(&self, spec: &SpawnSpec) -> io::Result<Spawned> {
        self.hold.pass();
        if self
            .fail_next
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(io::Error::other("fake spawn failure"));
        }
        self.count.fetch_add(1, Ordering::AcqRel);
        let stdin = Arc::new(Pipe::default());
        let stdout = Arc::new(Pipe::default());
        let stderr = Arc::new(Pipe::default());
        let process = Arc::new(FakeProcess {
            stdin: Arc::clone(&stdin),
            stdout: Mutex::new(Some(PipeWriter(Arc::clone(&stdout)))),
            stdout_pipe: Arc::clone(&stdout),
            stderr: Mutex::new(Some(PipeWriter(Arc::clone(&stderr)))),
            stderr_pipe: Arc::clone(&stderr),
            line: Mutex::new(Vec::new()),
            exited: Mutex::new(false),
            exit_changed: Condvar::new(),
            kills: AtomicUsize::new(0),
            reaped: AtomicBool::new(false),
            killed_after_reap: AtomicBool::new(false),
            ignore_kill: AtomicBool::new(self.ignore_kills.load(Ordering::Acquire)),
        });
        lock(&self.all).push((spec.clone(), Arc::clone(&process)));
        lock(&self.spawned).push_back(Arc::clone(&process));
        self.changed.notify_all();
        Ok(Spawned {
            stdin: Box::new(PipeWriter(stdin)),
            stdout: Box::new(PipeReader(stdout)),
            stderr: Box::new(PipeReader(stderr)),
            kill: Box::new(FakeKill(Arc::clone(&process))),
            reap: Box::new(FakeReap(process)),
        })
    }
}

/// A folder check with a fixed answer, which can be made to block until released.
pub struct FixedFolders {
    /// The answer.
    pub verdict: Mutex<FolderVerdict>,
    gate: Mutex<bool>,
    opened: Condvar,
    /// Threads that ran a check, by name.
    pub threads: Mutex<Vec<String>>,
}

impl FixedFolders {
    /// Every check answers `verdict`.
    #[must_use]
    pub fn new(verdict: FolderVerdict) -> FixedFolders {
        FixedFolders {
            verdict: Mutex::new(verdict),
            gate: Mutex::new(true),
            opened: Condvar::new(),
            threads: Mutex::new(Vec::new()),
        }
    }

    /// Makes every check block until [`FixedFolders::release`].
    pub fn hold(&self) {
        *lock(&self.gate) = false;
    }

    /// Lets held checks return.
    pub fn release(&self) {
        *lock(&self.gate) = true;
        self.opened.notify_all();
    }
}

impl FolderCheck for FixedFolders {
    fn check(&self, _folder: &Path, _pin: &str) -> FolderVerdict {
        lock(&self.threads).push(std::thread::current().name().unwrap_or("?").to_owned());
        let mut open = lock(&self.gate);
        while !*open {
            open = self
                .opened
                .wait(open)
                .unwrap_or_else(PoisonError::into_inner);
        }
        lock(&self.verdict).clone()
    }
}

/// A manifest reader that answers the same manifest for every folder.
pub struct FixedManifests(pub Mutex<Result<Manifest, String>>);

impl ManifestRead for FixedManifests {
    fn read(&self, _folder: &Path) -> Result<Manifest, String> {
        lock(&self.0).clone()
    }
}

/// Node discovery with scripted answers; the last one repeats.
pub struct ScriptedNode {
    answers: Mutex<VecDeque<NodeFound>>,
    /// Discoveries so far, with their thread names.
    pub calls: Mutex<Vec<String>>,
}

impl ScriptedNode {
    /// Answers `answers` in order, repeating the last.
    #[must_use]
    pub fn new(answers: Vec<NodeFound>) -> ScriptedNode {
        ScriptedNode {
            answers: Mutex::new(answers.into()),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// A fixed absolute Node path.
    #[must_use]
    pub fn at(path: PathBuf) -> ScriptedNode {
        ScriptedNode::new(vec![NodeFound::Found(path)])
    }
}

impl NodeDiscovery for ScriptedNode {
    fn discover(&self, _probe: &dyn ProbeRun, _limits: &Limits) -> NodeFound {
        lock(&self.calls).push(std::thread::current().name().unwrap_or("?").to_owned());
        let mut answers = lock(&self.answers);
        if answers.len() > 1 {
            answers.pop_front().unwrap_or(NodeFound::NoNode)
        } else {
            answers.front().cloned().unwrap_or(NodeFound::NoNode)
        }
    }
}

/// One event the host sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `rows`.
    Rows(String, Arc<PluginRows>),
    /// `follow_up`.
    FollowUp(String, Option<FollowUp>, bool),
    /// `manifest`.
    Manifest(String),
    /// `states_changed`.
    StatesChanged,
    /// `reaped`.
    Reaped(String),
}

/// One end-signal or script event kept separately so `Recorder::events()` stays unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtraEvent {
    /// `query_failed`.
    QueryFailed(String, u64),
    /// `action_done`.
    ActionDone(String, ActionEnd),
    /// `script_finished`.
    ScriptFinished(String, String, ScriptOutcome),
    /// `secrets_wanted`.
    SecretsWanted(String),
}

/// Records every event, and can run a callback inside `rows` (to call back into the host).
#[derive(Default)]
pub struct Recorder {
    events: Mutex<Vec<Event>>,
    extra: Mutex<Vec<ExtraEvent>>,
    changed: Condvar,
    /// Runs inside every `rows` call.
    #[expect(clippy::type_complexity, reason = "a test callback slot")]
    pub on_rows: Mutex<Option<Box<dyn Fn(&str) + Send + Sync>>>,
    /// Runs inside every `script_finished` call.
    #[expect(clippy::type_complexity, reason = "a test callback slot")]
    pub on_script_finished: Mutex<Option<Box<dyn Fn(&str, &str) + Send + Sync>>>,
}

impl Recorder {
    fn push(&self, event: Event) {
        lock(&self.events).push(event);
        self.changed.notify_all();
    }

    /// Every event so far.
    #[must_use]
    pub fn events(&self) -> Vec<Event> {
        lock(&self.events).clone()
    }

    /// Waits up to [`PATIENCE`] for an event `matches` accepts and returns it.
    #[must_use]
    pub fn wait_for(&self, matches: impl Fn(&Event) -> bool) -> Option<Event> {
        let end = Instant::now() + PATIENCE;
        let mut events = lock(&self.events);
        loop {
            if let Some(found) = events.iter().find(|e| matches(e)) {
                return Some(found.clone());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            events = self
                .changed
                .wait_timeout(events, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Every end-signal and script event so far.
    #[must_use]
    pub fn extra_events(&self) -> Vec<ExtraEvent> {
        lock(&self.extra).clone()
    }

    /// Waits up to [`PATIENCE`] for an extra event `matches` accepts.
    #[must_use]
    pub fn wait_for_extra(&self, matches: impl Fn(&ExtraEvent) -> bool) -> Option<ExtraEvent> {
        let end = Instant::now() + PATIENCE;
        let mut extra = lock(&self.extra);
        loop {
            if let Some(found) = extra.iter().find(|e| matches(e)) {
                return Some(found.clone());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            extra = self
                .changed
                .wait_timeout(extra, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// The rows events so far.
    #[must_use]
    pub fn rows(&self) -> Vec<Arc<PluginRows>> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Rows(_, rows) => Some(rows),
                _ => None,
            })
            .collect()
    }
}

impl HostEvents for Recorder {
    fn rows(&self, plugin: &str, rows: Arc<PluginRows>) {
        if let Some(callback) = lock(&self.on_rows).as_ref() {
            callback(plugin);
        }
        self.push(Event::Rows(plugin.to_owned(), rows));
    }

    fn follow_up(&self, plugin: &str, follow_up: Option<FollowUp>, refresh: bool) {
        self.push(Event::FollowUp(plugin.to_owned(), follow_up, refresh));
    }

    fn manifest(&self, plugin: &str, _manifest: Arc<Manifest>) {
        self.push(Event::Manifest(plugin.to_owned()));
    }

    fn states_changed(&self) {
        self.push(Event::StatesChanged);
    }

    fn reaped(&self, plugin: &str) {
        self.push(Event::Reaped(plugin.to_owned()));
    }

    fn query_failed(&self, plugin: &str, query_no: u64) {
        lock(&self.extra).push(ExtraEvent::QueryFailed(plugin.to_owned(), query_no));
        self.changed.notify_all();
    }

    fn action_done(&self, plugin: &str, end: ActionEnd) {
        lock(&self.extra).push(ExtraEvent::ActionDone(plugin.to_owned(), end));
        self.changed.notify_all();
    }

    fn script_finished(&self, plugin: &str, file: &str, outcome: ScriptOutcome) {
        if let Some(callback) = lock(&self.on_script_finished).as_ref() {
            callback(plugin, file);
        }
        lock(&self.extra).push(ExtraEvent::ScriptFinished(
            plugin.to_owned(),
            file.to_owned(),
            outcome,
        ));
        self.changed.notify_all();
    }

    fn secrets_wanted(&self, plugin: &str) {
        lock(&self.extra).push(ExtraEvent::SecretsWanted(plugin.to_owned()));
        self.changed.notify_all();
    }
}
