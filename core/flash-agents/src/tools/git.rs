//! Built-in workspace git inspection and commit tools (`git_status`, `git_diff`, `git_commit`).
//!
//! `git_commit` strictly honors repository hooks and NEVER passes `--no-verify`.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

use crate::runtime::{ToolExecutionContext, ToolOutput};
use crate::workspace::diff::{diff_file, diff_summary};
use crate::workspace::{GIT_META_CAP_BYTES, require_git_ok, run_git, str_args};

/// Executes `git_status()`.
pub(crate) fn exec_git_status(ctx: &ToolExecutionContext<'_>) -> ToolOutput {
    let summary = match diff_summary(ctx.worktree_root, ctx.base_commit, ctx.stop) {
        Ok(s) => s,
        Err(err) => return ToolOutput::err(format!("git_status failed: {err}")),
    };
    if summary.files.is_empty() {
        return ToolOutput::ok("Working tree clean.".to_owned());
    }
    let mut out = format!(
        "{} changed file(s) (+{} / -{}):\n",
        summary.files.len(),
        summary.total_insertions,
        summary.total_deletions
    );
    for entry in &summary.files {
        let _ = writeln!(
            out,
            "- [{:?}] {} (+{} / -{}){}",
            entry.status,
            entry.path,
            entry.insertions,
            entry.deletions,
            if entry.is_binary { " [binary]" } else { "" }
        );
    }
    ToolOutput::ok(out)
}

/// Executes `git_diff(path?)`.
pub(crate) fn exec_git_diff(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    if let Some(rel) = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match diff_file(ctx.worktree_root, rel, ctx.base_commit, ctx.stop) {
            Ok(patch) => {
                if patch.is_binary {
                    ToolOutput::ok(format!("{rel}: binary file changed"))
                } else if patch.patch.is_empty() {
                    ToolOutput::ok(format!("{rel}: no diff"))
                } else {
                    ToolOutput::ok(patch.patch)
                }
            }
            Err(err) => ToolOutput::err(format!("git_diff failed: {err}")),
        }
    } else {
        exec_git_status(ctx)
    }
}

/// Executes `git_commit(message, paths?)` without `--no-verify`.
pub(crate) fn exec_git_commit(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(message) = args.get("message").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `message`".to_owned());
    };
    if message.is_empty() {
        return ToolOutput::err("`message` must not be empty".to_owned());
    }
    if message.len() > 4096 {
        return ToolOutput::err("`message` exceeds 4096 byte limit".to_owned());
    }

    let mut add_args = str_args(&["add"]);
    match args.get("paths") {
        None | Some(Value::Null) => {
            add_args.push(OsString::from("-A"));
        }
        Some(Value::Array(paths_arr)) if paths_arr.is_empty() => {
            add_args.push(OsString::from("-A"));
        }
        Some(Value::Array(paths_arr)) => {
            add_args.push(OsString::from("--"));
            for item in paths_arr {
                let Some(rel) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    return ToolOutput::err(
                        "all `paths` entries must be non-empty strings".to_owned(),
                    );
                };
                if rel.starts_with('-') {
                    return ToolOutput::err("path entries must not start with '-'".to_owned());
                }
                // Validate every path stays inside the active workspace.
                if let Err(err) = ctx.confine.resolve_write(Path::new(rel)) {
                    return ToolOutput::err(format!("cannot stage path: {err}"));
                }
                add_args.push(OsString::from(rel));
            }
        }
        Some(_) => {
            return ToolOutput::err(
                "`paths` must be an array of workspace-relative paths".to_owned(),
            );
        }
    }

    let stage_res = match run_git(
        ctx.worktree_root,
        &add_args,
        GIT_META_CAP_BYTES,
        "agents.tool.git_add",
        ctx.stop,
    ) {
        Ok(res) => res,
        Err(err) => return ToolOutput::err(format!("git add failed: {err}")),
    };
    if let Err(err) = require_git_ok(stage_res, "staging files for commit") {
        return ToolOutput::err(format!("git add failed: {err}"));
    }

    // Never pass `--no-verify`.
    let commit_args = vec![
        OsString::from("commit"),
        OsString::from("-m"),
        OsString::from(message),
    ];
    let commit_res = match run_git(
        ctx.worktree_root,
        &commit_args,
        GIT_META_CAP_BYTES,
        "agents.tool.git_commit",
        ctx.stop,
    ) {
        Ok(res) => res,
        Err(err) => return ToolOutput::err(format!("git commit failed: {err}")),
    };
    let commit_out = match require_git_ok(commit_res, "creating git commit") {
        Ok(bytes) => bytes,
        Err(err) => return ToolOutput::err(format!("git commit failed: {err}")),
    };

    let head_args = str_args(&["rev-parse", "--short", "HEAD"]);
    let sha = run_git(
        ctx.worktree_root,
        &head_args,
        GIT_META_CAP_BYTES,
        "agents.tool.git_head",
        ctx.stop,
    )
    .ok()
    .and_then(|r| require_git_ok(r, "reading HEAD sha").ok())
    .map_or_default(|b| String::from_utf8_lossy(&b).trim().to_owned());

    let summary_line = String::from_utf8_lossy(&commit_out)
        .lines()
        .next()
        .unwrap_or("committed")
        .to_owned();
    if sha.is_empty() {
        ToolOutput::ok_mutated(summary_line)
    } else {
        ToolOutput::ok_mutated(format!("Committed {sha}: {summary_line}"))
    }
}
