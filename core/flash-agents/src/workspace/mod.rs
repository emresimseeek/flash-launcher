//! Git worktree isolation, bounded diff inspection, and layered agent memory helpers.

pub mod diff;
pub mod memory;
pub mod worktree;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use flash_plugin_host::discovery::{MACOS_GIT_FALLBACKS, MACOS_GIT_SHIM};
use flash_plugin_host::program::{Capture, RunOutcome, RunResult, RunSpec, RunStop, run};
use tracing::debug;

use crate::AgentError;
use crate::policy::scrubbed_env_keys_from_current;

/// Default wall-clock timeout for short-lived local git workspace commands.
pub(crate) const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Default capture limit for small git metadata commands (`rev-parse`, `status`, `numstat`).
pub(crate) const GIT_META_CAP_BYTES: usize = 2 * 1024 * 1024;

/// Locates a usable `git` binary without triggering the macOS developer-tools install shim.
pub(crate) fn resolve_git_binary() -> Result<PathBuf, AgentError> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(git_exe_name());
            if cfg!(target_os = "macos") && candidate == Path::new(MACOS_GIT_SHIM) {
                continue;
            }
            if is_executable_file(&candidate) {
                return Ok(candidate);
            }
        }
    }

    if cfg!(target_os = "macos") {
        for fallback in [
            "/opt/homebrew/bin/git",
            "/usr/local/bin/git",
            MACOS_GIT_FALLBACKS[0],
            MACOS_GIT_FALLBACKS[1],
        ] {
            let path = PathBuf::from(fallback);
            if is_executable_file(&path) {
                return Ok(path);
            }
        }
    } else if cfg!(windows)
        && let Some(pf) = std::env::var_os("ProgramFiles")
    {
        let candidate = PathBuf::from(pf).join("Git").join("cmd").join("git.exe");
        if is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }

    Err(AgentError::GitNotFound)
}

const fn git_exe_name() -> &'static str {
    if cfg!(windows) { "git.exe" } else { "git" }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Runs `git` with argv-only arguments, scrubbed environment, and bounded stdout capture.
///
/// Logs only static `purpose`, exit/outcome code, duration, and byte counts — never paths,
/// arguments, diffs, or command output.
pub(crate) fn run_git(
    cwd: &Path,
    args: &[OsString],
    cap_bytes: usize,
    purpose: &'static str,
    stop: &RunStop,
) -> Result<RunResult, AgentError> {
    let git = resolve_git_binary()?;
    let started = Instant::now();
    let spec = RunSpec {
        program: git,
        args: args.to_vec(),
        cwd: Some(cwd.to_path_buf()),
        env_add: vec![
            (OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0")),
            (OsString::from("LC_ALL"), OsString::from("C")),
        ],
        env_secret: Vec::new(),
        env_remove: scrubbed_env_keys_from_current(),
        deadline: GIT_TIMEOUT,
        capture: Some(Capture::plain(cap_bytes, false)),
        purpose,
        is_secret: false,
    };

    let result = run(&spec, stop);
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    debug!(
        target: "flash::agents",
        purpose,
        outcome = ?result.outcome,
        output_bytes = result.output.len(),
        duration_ms,
        "git command finished"
    );

    if result.outcome == RunOutcome::NotStarted {
        return Err(AgentError::GitNotFound);
    }
    Ok(result)
}

/// Converts a slice of `&str` arguments into `Vec<OsString>`.
pub(crate) fn str_args(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

/// Helper to push an `&OsStr` onto an argv vector.
pub(crate) fn push_os(args: &mut Vec<OsString>, value: &OsStr) {
    args.push(value.to_os_string());
}

/// Requires exit code `0` from a `RunResult`, converting other outcomes into [`AgentError::GitFailed`].
pub(crate) fn require_git_ok(
    result: RunResult,
    context: &'static str,
) -> Result<Vec<u8>, AgentError> {
    match result.outcome {
        RunOutcome::Exited(0) => Ok(result.output),
        RunOutcome::Exited(code) => Err(AgentError::GitFailed {
            context,
            code: Some(code),
        }),
        _ => Err(AgentError::GitFailed {
            context,
            code: None,
        }),
    }
}
