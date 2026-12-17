//! Contained shell command execution via `flash-plugin-host::program::run` with environment
//! scrubbing, deadline bounds, and cancellation support.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use flash_plugin_host::program::{Capture, RunOutcome, RunSpec, run};
use serde_json::Value;

use crate::model::ApprovalRisk;
use crate::policy::scrubbed_env_keys_from_current;
use crate::runtime::{ToolExecutionContext, ToolOutput};
use crate::truncate_utf8_bytes;

const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 60;
const MAX_SHELL_TIMEOUT_SECS: u64 = 300;
const SHELL_CAPTURE_CAP_BYTES: usize = 64 * 1024;

/// Executes `run_shell(command, timeout_secs?)` inside `ctx.worktree_root`.
pub(crate) fn exec_run_shell(
    ctx: &ToolExecutionContext<'_>,
    args: &Value,
    risk: ApprovalRisk,
) -> ToolOutput {
    let Some(command) = args.get("command").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `command`".to_owned());
    };
    if command.is_empty() {
        return ToolOutput::err("`command` must not be empty".to_owned());
    }

    let timeout_secs = args
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_SHELL_TIMEOUT_SECS)
        .clamp(1, MAX_SHELL_TIMEOUT_SECS);

    let (program, shell_args) = platform_shell(command);
    let spec = RunSpec {
        program,
        args: shell_args,
        cwd: Some(ctx.worktree_root.to_path_buf()),
        env_add: vec![
            (OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0")),
            (OsString::from("CI"), OsString::from("1")),
        ],
        env_secret: Vec::new(),
        env_remove: scrubbed_env_keys_from_current(),
        deadline: Duration::from_secs(timeout_secs),
        capture: Some(Capture::plain(SHELL_CAPTURE_CAP_BYTES, true)),
        purpose: "agents.tool.run_shell",
        is_secret: false,
    };

    let result = run(&spec, ctx.stop);
    let raw_text = String::from_utf8_lossy(&result.output);
    let (bounded, trimmed) = truncate_utf8_bytes(&raw_text, SHELL_CAPTURE_CAP_BYTES);
    let mutated = risk != ApprovalRisk::Read;

    let mut out = String::new();
    match result.outcome {
        RunOutcome::Exited(code) => {
            let _ = writeln!(out, "exit_code: {code}");
            if !bounded.is_empty() {
                out.push_str(bounded);
            }
            if trimmed {
                out.push_str("\n... (output truncated)");
            }
            ToolOutput {
                content: out,
                is_error: code != 0,
                mutated_workspace: mutated,
            }
        }
        RunOutcome::TimedOut => ToolOutput {
            content: format!("command timed out after {timeout_secs}s\n{bounded}"),
            is_error: true,
            mutated_workspace: mutated,
        },
        RunOutcome::OutputCapped => ToolOutput {
            content: format!(
                "command terminated after exceeding {SHELL_CAPTURE_CAP_BYTES} byte output cap\n{bounded}"
            ),
            is_error: true,
            mutated_workspace: mutated,
        },
        RunOutcome::Cancelled => ToolOutput::err("command cancelled".to_owned()),
        RunOutcome::Signalled(sig) => ToolOutput {
            content: format!("command terminated by signal {sig}\n{bounded}"),
            is_error: true,
            mutated_workspace: mutated,
        },
        RunOutcome::NotStarted => ToolOutput::err("failed to spawn platform shell".to_owned()),
    }
}

#[cfg(unix)]
fn platform_shell(command: &str) -> (PathBuf, Vec<OsString>) {
    (
        PathBuf::from("/bin/sh"),
        vec![OsString::from("-c"), OsString::from(command)],
    )
}

#[cfg(windows)]
fn platform_shell(command: &str) -> (PathBuf, Vec<OsString>) {
    let comspec = std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("cmd.exe"));
    (comspec, vec![OsString::from("/C"), OsString::from(command)])
}
