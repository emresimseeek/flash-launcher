//! Blocking one-shot program runner with containment, deadline, stop signal, and capped capture.
//!
//! Shared by discovery probes, CLI checks, and core-managed short-lived programs. Every blocking
//! step is bounded so callers can join the runner thread during shutdown without detaching.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::os::{self, KillTarget};
use crate::secret::SecretBytes;

/// Initial poll interval so fast commands finish promptly.
pub const RUN_POLL_FAST: Duration = Duration::from_millis(10);
/// Slower poll interval for long-running commands to keep idle wakeups low.
pub const RUN_POLL_SLOW: Duration = Duration::from_millis(250);
/// Duration of the fast poll phase before switching to the slow interval.
pub const RUN_FAST_PHASE: Duration = Duration::from_millis(500);
/// Maximum time spent draining remaining output after exit or kill.
pub const DRAIN_DEADLINE: Duration = Duration::from_millis(100);
/// Upper bound for a stopped run thread to finish after cancellation.
pub const SHUTDOWN_RUN_WAIT: Duration = Duration::from_millis(500);

const READ_BUF_BYTES: usize = 4096;

type ChunkCallback = dyn Fn(&[u8]) + Send + Sync;

/// Callback invoked on the runner thread as each output chunk is read.
#[derive(Clone)]
pub struct ChunkSink(Arc<ChunkCallback>);

impl ChunkSink {
    /// Wraps a thread-safe chunk callback.
    #[must_use]
    pub fn new(f: impl Fn(&[u8]) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// Delivers `chunk` to the sink.
    pub fn call(&self, chunk: &[u8]) {
        (self.0)(chunk);
    }
}

impl fmt::Debug for ChunkSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChunkSink(..)")
    }
}

/// Output capture policy for a program run.
#[derive(Debug, Clone)]
pub struct Capture {
    /// Maximum stdout bytes kept; exceeding this kills the process tree unless `tail` is true.
    pub cap_bytes: usize,
    /// When true (and `stderr_cap_bytes` is `None`), stderr is merged into stdout.
    pub with_stderr: bool,
    /// When true, keeps only the last `cap_bytes` bytes instead of killing the process tree.
    pub tail: bool,
    /// Optional streaming callback invoked as each chunk is read (unused for secret captures).
    pub on_chunk: Option<ChunkSink>,
    /// When true, stdout is captured into a pre-allocated [`SecretBytes`] that never reallocates
    /// and is wiped on drop.
    pub secret: bool,
    /// When `Some(cap)`, stderr is captured separately into a [`SecretBytes`] of at most `cap`
    /// bytes; bytes past `cap` are drained and dropped without killing the child.
    pub stderr_cap_bytes: Option<usize>,
}

impl Capture {
    /// Standard non-secret capture, optionally merging stderr into stdout.
    #[must_use]
    pub const fn plain(cap_bytes: usize, with_stderr: bool) -> Self {
        Self {
            cap_bytes,
            with_stderr,
            tail: false,
            on_chunk: None,
            secret: false,
            stderr_cap_bytes: None,
        }
    }

    /// Secret stdout capture with separate capped stderr capture.
    #[must_use]
    pub const fn secret(cap_bytes: usize, stderr_cap_bytes: usize) -> Self {
        Self {
            cap_bytes,
            with_stderr: false,
            tail: false,
            on_chunk: None,
            secret: true,
            stderr_cap_bytes: Some(stderr_cap_bytes),
        }
    }
}

/// Specification for one program execution.
pub struct RunSpec {
    /// Absolute path to the executable.
    pub program: PathBuf,
    /// Argument list passed directly without a shell.
    pub args: Vec<OsString>,
    /// Optional working directory; inherits Flash's cwd when `None`.
    pub cwd: Option<PathBuf>,
    /// Extra non-secret environment variables applied to the child.
    pub env_add: Vec<(OsString, OsString)>,
    /// Extra secret environment variables applied after `env_add`, redacted in `Debug`.
    pub env_secret: Vec<(OsString, SecretBytes)>,
    /// Environment variables removed from the child's inherited environment.
    pub env_remove: Vec<OsString>,
    /// Monotonic wall-time limit for the run.
    pub deadline: Duration,
    /// Output capture settings, or `None` to discard stdout and stderr.
    pub capture: Option<Capture>,
    /// Static purpose label for structured logging.
    pub purpose: &'static str,
    /// When true, callers omit byte counts from run logs because output length is sensitive.
    pub is_secret: bool,
}

impl fmt::Debug for RunSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secret_keys: Vec<&OsString> = self.env_secret.iter().map(|(k, _)| k).collect();
        f.debug_struct("RunSpec")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("cwd", &self.cwd)
            .field("env_add", &self.env_add)
            .field("env_secret_keys", &secret_keys)
            .field("env_remove", &self.env_remove)
            .field("deadline", &self.deadline)
            .field("capture", &self.capture)
            .field("purpose", &self.purpose)
            .field("is_secret", &self.is_secret)
            .finish()
    }
}

/// Terminal outcome of a program run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// Exited normally with this status code.
    Exited(i32),
    /// Ended on Unix by a signal Flash did not send.
    Signalled(i32),
    /// Killed after exceeding its deadline.
    TimedOut,
    /// Killed because captured output exceeded `cap_bytes`.
    OutputCapped,
    /// Failed to start or contain the process.
    NotStarted,
    /// Stopped through its [`RunStop`] handle.
    Cancelled,
}

/// Result of [`run`].
#[derive(Debug)]
pub struct RunResult {
    /// How the run ended.
    pub outcome: RunOutcome,
    /// Non-secret captured stdout bytes, at most `cap_bytes`.
    pub output: Vec<u8>,
    /// Secret captured stdout bytes (when `Capture::secret` is true), wiped on drop.
    pub secret_output: SecretBytes,
    /// Separately captured stderr bytes (when `Capture::stderr_cap_bytes` is `Some`), wiped on drop.
    pub stderr: SecretBytes,
    /// Count of stderr bytes dropped past `stderr_cap_bytes`.
    pub stderr_dropped_bytes: usize,
}

impl RunResult {
    /// Builds a result with empty output buffers.
    #[must_use]
    pub fn empty(outcome: RunOutcome) -> Self {
        Self {
            outcome,
            output: Vec::new(),
            secret_output: SecretBytes::default(),
            stderr: SecretBytes::default(),
            stderr_dropped_bytes: 0,
        }
    }

    /// Builds a non-secret result with captured stdout bytes.
    #[must_use]
    pub fn plain(outcome: RunOutcome, output: Vec<u8>) -> Self {
        Self {
            outcome,
            output,
            secret_output: SecretBytes::default(),
            stderr: SecretBytes::default(),
            stderr_dropped_bytes: 0,
        }
    }

    /// Builds a secret result with wiped stdout and stderr buffers.
    #[must_use]
    pub fn secret(outcome: RunOutcome, secret_output: SecretBytes, stderr: SecretBytes) -> Self {
        Self {
            outcome,
            output: Vec::new(),
            secret_output,
            stderr,
            stderr_dropped_bytes: 0,
        }
    }
}

struct StopState {
    reaped: bool,
    target: Option<KillTarget>,
    thread: Option<Thread>,
}

/// Shared cancellation handle for one [`run`] call.
pub struct RunStop {
    stopped: AtomicBool,
    in_slow_phase: AtomicBool,
    state: Mutex<StopState>,
}

impl Default for RunStop {
    fn default() -> Self {
        Self::new()
    }
}

impl RunStop {
    /// Creates an active stop handle.
    #[must_use]
    pub fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            in_slow_phase: AtomicBool::new(false),
            state: Mutex::new(StopState {
                reaped: false,
                target: None,
                thread: None,
            }),
        }
    }

    /// True once [`Self::stop`] has been called.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Returns the underlying cancellation flag for cooperative streaming clients.
    #[must_use]
    pub const fn cancel_flag(&self) -> &AtomicBool {
        &self.stopped
    }

    /// True once the run has entered its slow poll phase.
    #[cfg(feature = "test-hooks")]
    #[must_use]
    pub fn is_in_slow_phase(&self) -> bool {
        self.in_slow_phase.load(Ordering::Acquire)
    }

    /// Cancels the run immediately: kills the process tree if not yet reaped and wakes the runner.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        let state = lock(&self.state);
        if !state.reaped
            && let Some(target) = &state.target
        {
            let _ = target.kill_tree();
        }
        if let Some(thread) = &state.thread {
            thread.unpark();
        }
    }

    fn attach(&self, target: KillTarget) -> bool {
        let mut state = lock(&self.state);
        state.reaped = false;
        self.in_slow_phase.store(false, Ordering::Release);
        state.thread = Some(thread::current());
        if self.stopped.load(Ordering::Acquire) {
            let _ = target.kill_tree();
            state.target = Some(target);
            return false;
        }
        state.target = Some(target);
        true
    }

    fn try_wait(&self, child: &mut Child) -> io::Result<Option<ExitStatus>> {
        let mut state = lock(&self.state);
        let result = child.try_wait();
        if matches!(result, Ok(Some(_)) | Err(_)) {
            state.reaped = true;
            #[cfg(windows)]
            if let Some(target) = &state.target {
                // Terminate any remaining helper in the Job Object after the leader exits.
                let _ = target.kill_tree();
            }
        }
        result
    }

    fn kill_and_reap(&self, child: &mut Child) {
        let mut state = lock(&self.state);
        if !state.reaped {
            if let Some(target) = &state.target {
                let _ = target.kill_tree();
            }
            let _ = child.wait();
            state.reaped = true;
        }
    }

    fn mark_slow_phase(&self) {
        self.in_slow_phase.store(true, Ordering::Release);
    }

    fn detach(&self) {
        let mut state = lock(&self.state);
        state.target = None;
        state.thread = None;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn poll_interval(started: Instant, stop: &RunStop) -> Duration {
    if started.elapsed() >= RUN_FAST_PHASE {
        stop.mark_slow_phase();
        RUN_POLL_SLOW
    } else {
        RUN_POLL_FAST
    }
}

fn outcome_from_status(status: ExitStatus, stop: &RunStop) -> RunOutcome {
    if stop.is_stopped() {
        return RunOutcome::Cancelled;
    }
    if let Some(code) = status.code() {
        return RunOutcome::Exited(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return RunOutcome::Signalled(sig);
        }
    }
    RunOutcome::Exited(-1)
}

fn spawn_with_stdio(
    spec: &RunSpec,
    stdout: Stdio,
    stderr: Stdio,
) -> io::Result<(Child, KillTarget)> {
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    if let Some(dir) = &spec.cwd {
        command.current_dir(dir);
    }
    for key in &spec.env_remove {
        command.env_remove(key);
    }
    for (key, value) in &spec.env_add {
        command.env(key, value);
    }
    for (key, secret) in &spec.env_secret {
        let Ok(text) = std::str::from_utf8(secret.as_bytes()) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "secret env value is not UTF-8",
            ));
        };
        command.env(key, text);
    }
    os::prepare(&mut command);

    let mut child = command.spawn()?;
    match os::contain(&child) {
        Ok(target) => Ok((child, target)),
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(err)
        }
    }
}

/// Safe handle owning process-tree containment (Unix process group / Windows Job Object).
pub struct ProcessTree {
    target: KillTarget,
}

impl ProcessTree {
    /// Terminates the spawned process and all descendants in its process group or Job Object.
    pub fn kill_tree(&self) -> io::Result<()> {
        self.target.kill_tree()
    }
}

/// Spawns `command` inside an isolated Unix process group or Windows Job Object with kill-on-close,
/// guarding piped `stdin` against `SIGPIPE` on macOS.
pub fn spawn_contained(command: &mut Command) -> io::Result<(Child, ProcessTree)> {
    os::prepare(command);
    let mut child = command.spawn()?;
    match os::contain(&child) {
        Ok(target) => {
            if let Some(stdin) = child.stdin.as_ref()
                && let Err(err) = os::guard_sigpipe(stdin)
            {
                let _ = target.kill_tree();
                let _ = child.kill();
                let _ = child.wait();
                return Err(err);
            }
            Ok((child, ProcessTree { target }))
        }
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(err)
        }
    }
}

fn wait_no_capture(
    child: &mut Child,
    stop: &RunStop,
    started: Instant,
    deadline: Instant,
) -> RunOutcome {
    loop {
        if stop.is_stopped() {
            stop.kill_and_reap(child);
            return RunOutcome::Cancelled;
        }
        match stop.try_wait(child) {
            Ok(Some(status)) => return outcome_from_status(status, stop),
            Ok(None) => {}
            Err(_) => {
                stop.kill_and_reap(child);
                return RunOutcome::Exited(-1);
            }
        }
        let now = Instant::now();
        if now >= deadline {
            stop.kill_and_reap(child);
            return RunOutcome::TimedOut;
        }
        let wait_for = poll_interval(started, stop).min(deadline.saturating_duration_since(now));
        thread::park_timeout(wait_for);
    }
}

/// Runs a short-lived program to completion, deadline, output cap, or stop signal.
#[must_use]
pub fn run(spec: &RunSpec, stop: &RunStop) -> RunResult {
    if stop.is_stopped() {
        return RunResult::empty(RunOutcome::Cancelled);
    }
    let started = Instant::now();
    let deadline = started + spec.deadline;
    let result = match &spec.capture {
        None => run_without_capture(spec, stop, started, deadline),
        Some(capture) => run_with_capture(spec, capture, stop, started, deadline),
    };
    stop.detach();
    result
}

fn run_without_capture(
    spec: &RunSpec,
    stop: &RunStop,
    started: Instant,
    deadline: Instant,
) -> RunResult {
    let Ok((mut child, target)) = spawn_with_stdio(spec, Stdio::null(), Stdio::null()) else {
        return RunResult::empty(RunOutcome::NotStarted);
    };
    if !stop.attach(target) {
        stop.kill_and_reap(&mut child);
        return RunResult::empty(RunOutcome::Cancelled);
    }
    let outcome = wait_no_capture(&mut child, stop, started, deadline);
    RunResult::empty(outcome)
}

struct CaptureBuffers {
    plain: Vec<u8>,
    secret: SecretBytes,
    stderr: SecretBytes,
    stderr_dropped: usize,
    is_secret: bool,
    tail: bool,
    on_chunk: Option<ChunkSink>,
    cap_bytes: usize,
    stderr_cap: usize,
}

impl CaptureBuffers {
    fn new(capture: &Capture) -> Self {
        Self {
            plain: Vec::new(),
            secret: if capture.secret {
                SecretBytes::with_capacity(capture.cap_bytes)
            } else {
                SecretBytes::default()
            },
            stderr: match capture.stderr_cap_bytes {
                Some(cap) => SecretBytes::with_capacity(cap),
                None => SecretBytes::default(),
            },
            stderr_dropped: 0,
            is_secret: capture.secret,
            tail: capture.tail,
            on_chunk: if capture.secret {
                None
            } else {
                capture.on_chunk.clone()
            },
            cap_bytes: capture.cap_bytes,
            stderr_cap: capture.stderr_cap_bytes.unwrap_or(0),
        }
    }

    fn push_stdout(&mut self, chunk: &[u8]) -> bool {
        if let Some(sink) = &self.on_chunk {
            sink.call(chunk);
        }
        if self.is_secret {
            self.secret.push_capped(chunk, self.cap_bytes)
        } else if self.tail {
            append_tail(&mut self.plain, chunk, self.cap_bytes);
            false
        } else {
            append_capped(&mut self.plain, chunk, self.cap_bytes)
        }
    }

    fn push_stderr(&mut self, chunk: &[u8]) {
        let remaining = self.stderr_cap.saturating_sub(self.stderr.len());
        if chunk.len() > remaining {
            if remaining > 0 {
                let _ = self
                    .stderr
                    .push_capped(&chunk[..remaining], self.stderr_cap);
            }
            self.stderr_dropped += chunk.len() - remaining;
        } else {
            let _ = self.stderr.push_capped(chunk, self.stderr_cap);
        }
    }

    fn into_result(self, outcome: RunOutcome) -> RunResult {
        RunResult {
            outcome,
            output: self.plain,
            secret_output: self.secret,
            stderr: self.stderr,
            stderr_dropped_bytes: self.stderr_dropped,
        }
    }
}

#[cfg(unix)]
fn run_with_capture(
    spec: &RunSpec,
    capture: &Capture,
    stop: &RunStop,
    started: Instant,
    deadline: Instant,
) -> RunResult {
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;

    // Pre-allocate before spawn so secret captures never reallocate.
    let buffers = CaptureBuffers::new(capture);
    let Ok((mut reader, writer)) = UnixStream::pair() else {
        return RunResult::empty(RunOutcome::NotStarted);
    };
    let (stderr_stdio, mut stderr_reader) = if capture.stderr_cap_bytes.is_some() {
        let Ok((err_r, err_w)) = UnixStream::pair() else {
            return RunResult::empty(RunOutcome::NotStarted);
        };
        if err_r.set_nonblocking(true).is_err() {
            return RunResult::empty(RunOutcome::NotStarted);
        }
        (Stdio::from(OwnedFd::from(err_w)), Some(err_r))
    } else if capture.with_stderr {
        let Ok(cloned) = writer.try_clone() else {
            return RunResult::empty(RunOutcome::NotStarted);
        };
        (Stdio::from(OwnedFd::from(cloned)), None)
    } else {
        (Stdio::null(), None)
    };
    let stdout = Stdio::from(OwnedFd::from(writer));

    let Ok((mut child, target)) = spawn_with_stdio(spec, stdout, stderr_stdio) else {
        return RunResult::empty(RunOutcome::NotStarted);
    };
    if !stop.attach(target) {
        stop.kill_and_reap(&mut child);
        return RunResult::empty(RunOutcome::Cancelled);
    }

    unix_capture_loop(
        &mut child,
        &mut reader,
        stderr_reader.as_mut(),
        buffers,
        stop,
        started,
        deadline,
    )
}

/// Stack read buffer wiped on drop so secret stdout/stderr chunks leave no stack residue.
struct WipeBuf([u8; READ_BUF_BYTES]);

impl WipeBuf {
    const fn new() -> Self {
        Self([0u8; READ_BUF_BYTES])
    }
}

impl Drop for WipeBuf {
    fn drop(&mut self) {
        crate::os::wipe(&mut self.0);
    }
}

#[cfg(unix)]
fn unix_drain_stderr_nonblocking(
    reader: &mut std::os::unix::net::UnixStream,
    buffers: &mut CaptureBuffers,
    stderr_eof: &mut bool,
) {
    if *stderr_eof {
        return;
    }
    let mut buf = WipeBuf::new();
    loop {
        match reader.read(&mut buf.0) {
            Ok(0) => {
                *stderr_eof = true;
                return;
            }
            Ok(n) => buffers.push_stderr(&buf.0[..n]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => return,
            Err(_) => {
                *stderr_eof = true;
                return;
            }
        }
    }
}

#[cfg(unix)]
fn unix_capture_loop(
    child: &mut Child,
    reader: &mut std::os::unix::net::UnixStream,
    mut stderr_reader: Option<&mut std::os::unix::net::UnixStream>,
    mut buffers: CaptureBuffers,
    stop: &RunStop,
    started: Instant,
    deadline: Instant,
) -> RunResult {
    let mut buf = WipeBuf::new();
    let mut eof = false;
    let mut stderr_eof = stderr_reader.is_none();

    loop {
        if let Some(err_r) = stderr_reader.as_deref_mut() {
            unix_drain_stderr_nonblocking(err_r, &mut buffers, &mut stderr_eof);
        }
        if stop.is_stopped() {
            stop.kill_and_reap(child);
            let _ = unix_drain_both(reader, stderr_reader, &mut buffers, eof, stderr_eof);
            return buffers.into_result(RunOutcome::Cancelled);
        }
        match stop.try_wait(child) {
            Ok(Some(status)) => {
                let capped = unix_drain_both(reader, stderr_reader, &mut buffers, eof, stderr_eof);
                let outcome = if capped {
                    RunOutcome::OutputCapped
                } else {
                    outcome_from_status(status, stop)
                };
                return buffers.into_result(outcome);
            }
            Ok(None) => {}
            Err(_) => {
                stop.kill_and_reap(child);
                return buffers.into_result(RunOutcome::Exited(-1));
            }
        }
        let now = Instant::now();
        if now >= deadline {
            stop.kill_and_reap(child);
            let _ = unix_drain_both(reader, stderr_reader, &mut buffers, eof, stderr_eof);
            return buffers.into_result(RunOutcome::TimedOut);
        }
        let wait_for = poll_interval(started, stop)
            .min(deadline.saturating_duration_since(now))
            .max(Duration::from_millis(1));
        if eof {
            thread::park_timeout(wait_for);
            continue;
        }
        let _ = reader.set_read_timeout(Some(wait_for));
        match reader.read(&mut buf.0) {
            Ok(0) => eof = true,
            Ok(n) => {
                if buffers.push_stdout(&buf.0[..n]) {
                    stop.kill_and_reap(child);
                    return buffers.into_result(RunOutcome::OutputCapped);
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => eof = true,
        }
    }
}

#[cfg(unix)]
fn unix_drain_both(
    reader: &mut std::os::unix::net::UnixStream,
    mut stderr_reader: Option<&mut std::os::unix::net::UnixStream>,
    buffers: &mut CaptureBuffers,
    stdout_eof: bool,
    mut stderr_eof: bool,
) -> bool {
    let capped = if stdout_eof {
        false
    } else {
        unix_drain(
            reader,
            stderr_reader.as_deref_mut(),
            buffers,
            &mut stderr_eof,
        )
    };
    if let Some(err_r) = stderr_reader {
        unix_drain_stderr_nonblocking(err_r, buffers, &mut stderr_eof);
    }
    capped
}

#[cfg(unix)]
fn unix_drain(
    reader: &mut std::os::unix::net::UnixStream,
    mut stderr_reader: Option<&mut std::os::unix::net::UnixStream>,
    buffers: &mut CaptureBuffers,
    stderr_eof: &mut bool,
) -> bool {
    let drain_end = Instant::now() + DRAIN_DEADLINE;
    let mut buf = WipeBuf::new();
    loop {
        if let Some(err_r) = stderr_reader.as_deref_mut() {
            unix_drain_stderr_nonblocking(err_r, buffers, stderr_eof);
        }
        let now = Instant::now();
        if now >= drain_end {
            return false;
        }
        let remaining = drain_end
            .saturating_duration_since(now)
            .max(Duration::from_millis(1));
        let _ = reader.set_read_timeout(Some(remaining));
        match reader.read(&mut buf.0) {
            Ok(0) => return false,
            Ok(n) => {
                if buffers.push_stdout(&buf.0[..n]) {
                    return true;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

#[cfg(windows)]
fn run_with_capture(
    spec: &RunSpec,
    capture: &Capture,
    stop: &RunStop,
    started: Instant,
    deadline: Instant,
) -> RunResult {
    use std::sync::Arc;

    let buffers = CaptureBuffers::new(capture);
    let Ok((reader, writer)) = io::pipe() else {
        return RunResult::empty(RunOutcome::NotStarted);
    };
    let (stderr_stdio, stderr_pipe_reader) = if capture.stderr_cap_bytes.is_some() {
        let Ok((err_r, err_w)) = io::pipe() else {
            return RunResult::empty(RunOutcome::NotStarted);
        };
        (Stdio::from(err_w), Some(err_r))
    } else if capture.with_stderr {
        let Ok(cloned) = writer.try_clone() else {
            return RunResult::empty(RunOutcome::NotStarted);
        };
        (Stdio::from(cloned), None)
    } else {
        (Stdio::null(), None)
    };
    let stdout = Stdio::from(writer);

    let Ok((mut child, target)) = spawn_with_stdio(spec, stdout, stderr_stdio) else {
        return RunResult::empty(RunOutcome::NotStarted);
    };
    if !stop.attach(target) {
        stop.kill_and_reap(&mut child);
        return RunResult::empty(RunOutcome::Cancelled);
    }

    let state = Arc::new(Mutex::new(WindowsCapture {
        buffers,
        capped: false,
    }));
    let stdout_handle = spawn_windows_stdout_reader(reader, Arc::clone(&state), thread::current());
    let stderr_handle =
        stderr_pipe_reader.map(|err_r| spawn_windows_stderr_reader(err_r, Arc::clone(&state)));

    let outcome = wait_windows_capture(&mut child, &state, stop, started, deadline);
    let _ = stdout_handle.join();
    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }
    let mut guard = lock(&state);
    let final_outcome = if guard.capped && matches!(outcome, RunOutcome::Exited(_)) {
        RunOutcome::OutputCapped
    } else {
        outcome
    };
    let empty = CaptureBuffers::new(&Capture::plain(0, false));
    let taken = std::mem::replace(&mut guard.buffers, empty);
    taken.into_result(final_outcome)
}

#[cfg(windows)]
fn spawn_windows_stdout_reader(
    mut reader: io::PipeReader,
    state: std::sync::Arc<Mutex<WindowsCapture>>,
    runner_thread: Thread,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = WipeBuf::new();
        loop {
            match reader.read(&mut buf.0) {
                Ok(0) => break,
                Ok(n) => {
                    let capped = {
                        let mut guard = lock(&state);
                        if guard.buffers.push_stdout(&buf.0[..n]) {
                            guard.capped = true;
                            true
                        } else {
                            false
                        }
                    };
                    if capped {
                        runner_thread.unpark();
                        break;
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        runner_thread.unpark();
    })
}

#[cfg(windows)]
fn spawn_windows_stderr_reader(
    mut reader: io::PipeReader,
    state: std::sync::Arc<Mutex<WindowsCapture>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = WipeBuf::new();
        loop {
            match reader.read(&mut buf.0) {
                Ok(0) => break,
                Ok(n) => lock(&state).buffers.push_stderr(&buf.0[..n]),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    })
}

#[cfg(windows)]
fn wait_windows_capture(
    child: &mut Child,
    state: &Mutex<WindowsCapture>,
    stop: &RunStop,
    started: Instant,
    deadline: Instant,
) -> RunOutcome {
    loop {
        if lock(state).capped {
            stop.kill_and_reap(child);
            return RunOutcome::OutputCapped;
        }
        if stop.is_stopped() {
            stop.kill_and_reap(child);
            return RunOutcome::Cancelled;
        }
        match stop.try_wait(child) {
            Ok(Some(status)) => return outcome_from_status(status, stop),
            Ok(None) => {}
            Err(_) => {
                stop.kill_and_reap(child);
                return RunOutcome::Exited(-1);
            }
        }
        let now = Instant::now();
        if now >= deadline {
            stop.kill_and_reap(child);
            return RunOutcome::TimedOut;
        }
        let wait_for = poll_interval(started, stop).min(deadline.saturating_duration_since(now));
        thread::park_timeout(wait_for);
    }
}

#[cfg(windows)]
struct WindowsCapture {
    buffers: CaptureBuffers,
    capped: bool,
}

fn append_tail(output: &mut Vec<u8>, chunk: &[u8], cap_bytes: usize) {
    if cap_bytes == 0 {
        return;
    }
    if chunk.len() >= cap_bytes {
        output.clear();
        output.extend_from_slice(&chunk[chunk.len() - cap_bytes..]);
        return;
    }
    let total = output.len() + chunk.len();
    if total > cap_bytes {
        output.drain(..total - cap_bytes);
    }
    output.extend_from_slice(chunk);
}

fn append_capped(output: &mut Vec<u8>, chunk: &[u8], cap_bytes: usize) -> bool {
    let remaining = cap_bytes.saturating_sub(output.len());
    if chunk.len() > remaining {
        output.extend_from_slice(&chunk[..remaining]);
        true
    } else {
        output.extend_from_slice(chunk);
        false
    }
}
