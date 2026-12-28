//! Blocking one-shot child execution (`run_once`, `OnceProbe`) backed by [`crate::program::run`],
//! plus `run_compile_once` for `flash-box compile` (which pipes `.wasm` bytes on stdin).

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::api::{ProbeRun, SpawnSpec};
use crate::box_code::{BoxSandboxLevel, compile_confinement, parse_sandbox_level_from_stderr};
use crate::os;
use crate::program::{Capture, RunOutcome, RunSpec, RunStop, run};

const REAP_POLL_MS: u64 = 10;

static CAPTURE_FILES: AtomicU64 = AtomicU64::new(0);

/// Result of [`run_once`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnceRun {
    /// Exit code, or `None` when terminated by a signal, killed at timeout, or killed at output cap.
    pub exit_code: Option<i32>,
    /// True when the child was killed because it exceeded `timeout`.
    pub is_timed_out: bool,
    /// Captured stdout and stderr combined, up to `cap` bytes (lossy UTF-8).
    pub output: String,
    /// True when the child wrote more than `cap` bytes and was killed.
    pub is_truncated: bool,
}

fn read_and_remove_captured(out_path: &Path, cap: usize) -> Option<(String, bool)> {
    let result = File::open(out_path).ok().and_then(|file| {
        let mut bytes = Vec::new();
        let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
        file.take(limit).read_to_end(&mut bytes).ok()?;
        let is_truncated = bytes.len() > cap;
        if is_truncated {
            bytes.truncate(cap);
        }
        Some((String::from_utf8_lossy(&bytes).into_owned(), is_truncated))
    });
    let _ = fs::remove_file(out_path);
    result
}

/// Runs one short-lived child process outside any [`crate::ThreadHost`], blocking the caller until
/// it exits, exceeds `timeout`, or writes past `cap` bytes.
pub fn run_once(spec: &SpawnSpec, timeout: Duration, cap: usize) -> io::Result<OnceRun> {
    let run_spec = RunSpec {
        program: spec.program.clone(),
        args: spec.args.clone(),
        cwd: Some(spec.cwd.clone()),
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline: timeout,
        capture: Some(Capture::plain(cap, true)),
        purpose: "host.once",
        is_secret: false,
    };
    let stop = RunStop::new();
    let result = run(&run_spec, &stop);
    if result.outcome == RunOutcome::NotStarted {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "program failed to start",
        ));
    }
    let exit_code = match result.outcome {
        RunOutcome::Exited(code) => Some(code),
        _ => None,
    };
    Ok(OnceRun {
        exit_code,
        is_timed_out: result.outcome == RunOutcome::TimedOut,
        output: String::from_utf8_lossy(&result.output).into_owned(),
        is_truncated: result.outcome == RunOutcome::OutputCapped,
    })
}

/// Result of [`run_compile_once`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileRun {
    /// Exit code, or `None` when terminated by a signal or killed at timeout.
    pub exit_code: Option<i32>,
    /// True when the child was killed because it exceeded `timeout`.
    pub is_timed_out: bool,
    /// Raw stdout bytes (header line + `.cwasm` payload), up to `stdout_cap`.
    pub stdout: Vec<u8>,
    /// Stderr failure line(s), up to 4 KiB.
    pub stderr: String,
    /// Containment level reported by `flash-box` on stderr, if any.
    pub sandbox_level: BoxSandboxLevel,
}

/// Runs `flash-box compile` in the box helper's confinement, feeding `wasm_bytes` on piped
/// stdin and capturing stdout and stderr into two separate files.
pub fn run_compile_once(
    helper: &Path,
    wasm_bytes: &[u8],
    out_dir: &Path,
    timeout: Duration,
    stdout_cap: usize,
) -> io::Result<CompileRun> {
    use std::io::Write;

    fs::create_dir_all(out_dir)?;
    let n = CAPTURE_FILES.fetch_add(1, Ordering::Relaxed);
    let out_path = out_dir.join(format!("compile-{}-{n}.out", std::process::id()));
    let err_path = out_dir.join(format!("compile-{}-{n}.err", std::process::id()));
    let out_file = File::create(&out_path)?;
    let err_file = File::create(&err_path)?;

    let mut command = Command::new(helper);
    command
        .arg("compile")
        .stdin(Stdio::piped())
        .stdout(out_file)
        .stderr(err_file);
    os::prepare(&mut command);

    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_file(&out_path);
            let _ = fs::remove_file(&err_path);
            return Err(e);
        }
    };
    // The compile parses untrusted wasm, so it gets the box helper's job with a compile's memory cap.
    let target = match os::contain_box(&child, compile_confinement()) {
        Ok(t) => t,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&out_path);
            let _ = fs::remove_file(&err_path);
            return Err(e);
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(wasm_bytes);
        let _ = stdin.flush();
    }

    let deadline = Instant::now() + timeout;
    let poll = Duration::from_millis(REAP_POLL_MS);
    let mut is_timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    is_timed_out = true;
                    let _ = target.kill_tree();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(poll);
            }
            Err(_) => {
                let _ = target.kill_tree();
                let _ = child.wait();
                break None;
            }
        }
    };

    let mut stdout = Vec::new();
    if let Ok(f) = File::open(&out_path) {
        let _ = f
            .take(u64::try_from(stdout_cap).unwrap_or(u64::MAX))
            .read_to_end(&mut stdout);
    }
    let _ = fs::remove_file(&out_path);
    let (stderr, _) = read_and_remove_captured(&err_path, 4096).unwrap_or_default();
    let sandbox_level = parse_sandbox_level_from_stderr(&stderr);
    let exit_code = if is_timed_out {
        None
    } else {
        status.and_then(|s| s.code())
    };
    Ok(CompileRun {
        exit_code,
        is_timed_out,
        stdout,
        stderr,
        sandbox_level,
    })
}

/// [`ProbeRun`] implementation backed by [`crate::program::run`], for the CLI's `node --version`
/// check.
#[derive(Debug, Default, Clone, Copy)]
pub struct OnceProbe;

impl OnceProbe {
    /// Creates a probe backed by the in-memory pipe/socket runner.
    #[must_use]
    pub fn new() -> OnceProbe {
        OnceProbe
    }
}

impl ProbeRun for OnceProbe {
    fn run(&self, program: &Path, args: &[&str], timeout: Duration, cap: usize) -> Option<String> {
        let spec = RunSpec {
            program: program.to_path_buf(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline: timeout,
            capture: Some(Capture::plain(cap, true)),
            purpose: "host.probe",
            is_secret: false,
        };
        let stop = RunStop::new();
        let result = run(&spec, &stop);
        match result.outcome {
            RunOutcome::Exited(_) | RunOutcome::OutputCapped => {
                Some(String::from_utf8_lossy(&result.output).into_owned())
            }
            RunOutcome::Signalled(_)
            | RunOutcome::TimedOut
            | RunOutcome::NotStarted
            | RunOutcome::Cancelled => None,
        }
    }
}
