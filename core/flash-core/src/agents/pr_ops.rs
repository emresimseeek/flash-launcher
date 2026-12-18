//! GitHub Pull Request linking, creation, watching, and status inspection (`thread_link_pr`,
//! `thread_watch_pr`, `pr_status`, `pr_create`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flash_agents::{
    ApprovalPolicy, InteractionMode, MAX_PR_FAILED_CHECKS, PrStatusSnapshot,
    scrubbed_env_keys_from_current,
};
use flash_plugin_host::program::{Capture, RunOutcome, RunSpec, RunStop, run as run_program};
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{opt_str, require_str, thread_to_row, to_json};
use super::{AgentsService, commit_op, emit_agents_changed_force};

const GH_CLI_TIMEOUT: Duration = Duration::from_secs(30);

impl AgentsService {
    /// Links (or unlinks when `url` is empty) a GitHub Pull Request URL to a thread.
    pub(super) fn op_thread_link_pr(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let url_opt = opt_str(v, "url").map(str::to_owned);
        if let Some(ref url) = url_opt
            && !is_valid_https_url(url)
        {
            return Err(Error::InvalidArgument {
                what: "url must be an https:// pull request URL",
            });
        }
        let now = self.clock.now_ms();
        let (writer, shared, updated) = {
            let mut g = lock(&self.inner);
            let thread =
                g.threads
                    .iter_mut()
                    .find(|t| t.id == thread_id)
                    .ok_or(Error::NotFound {
                        what: "agent thread",
                    })?;
            let url_changed = thread.linked_pr_url != url_opt;
            thread.linked_pr_url = url_opt;
            if url_changed {
                thread.pr_last_state_json = None;
            }
            if thread.linked_pr_url.is_none() {
                thread.pr_watch_enabled = false;
            }
            thread.updated_at_ms = now;
            let updated = thread.clone();
            (g.writer.clone(), g.shared.clone(), updated)
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&updated)))?;
        self.pr_watcher.clear_thread_sig(thread_id);
        self.sync_pr_watcher();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true, "linked_pr_url": updated.linked_pr_url }))
    }

    /// Enables or disables PR CI/review watching for a thread with a linked PR URL.
    pub(super) fn op_thread_watch_pr(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let enabled = v
            .get("enabled")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "enabled" })?;
        let now = self.clock.now_ms();
        let (writer, shared, updated) = {
            let mut g = lock(&self.inner);
            let thread =
                g.threads
                    .iter_mut()
                    .find(|t| t.id == thread_id)
                    .ok_or(Error::NotFound {
                        what: "agent thread",
                    })?;
            if enabled && thread.linked_pr_url.is_none() {
                return Err(Error::InvalidArgument {
                    what: "thread has no linked PR URL",
                });
            }
            thread.pr_watch_enabled = enabled;
            thread.updated_at_ms = now;
            let updated = thread.clone();
            (g.writer.clone(), g.shared.clone(), updated)
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&updated)))?;
        if !enabled {
            self.pr_watcher.clear_thread_sig(thread_id);
        }
        self.sync_pr_watcher();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true, "pr_watch_enabled": updated.pr_watch_enabled }))
    }

    /// Queries the live status of a thread's linked PR via `gh pr view` (argv-only).
    pub(super) fn op_pr_status(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let res = self.remote_call_json(
                &env_id,
                &json!({ "op": "pr_status", "thread_id": remote_tid }),
            )?;
            return to_json(&res);
        }
        let (pr_url, cwd) = {
            let g = lock(&self.inner);
            let thread = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .ok_or(Error::NotFound {
                    what: "agent thread",
                })?;
            let url = thread.linked_pr_url.clone().ok_or(Error::NotFound {
                what: "linked pull request",
            })?;
            let project_root = g
                .projects
                .iter()
                .find(|p| p.id == thread.project_id)
                .map(|p| p.root_path.clone());
            let cwd = thread
                .worktree_path
                .clone()
                .or(project_root)
                .ok_or(Error::NotFound {
                    what: "agent workspace",
                })?;
            (url, cwd)
        };

        let stop = RunStop::new();
        let now = self.clock.now_ms();
        let snapshot = fetch_pr_snapshot_via_gh(Path::new(&cwd), &pr_url, now, &stop)?;
        let snapshot_json = serde_json::to_string(&snapshot).unwrap_or_default();

        let (writer, shared, updated) = {
            let mut g = lock(&self.inner);
            let thread =
                g.threads
                    .iter_mut()
                    .find(|t| t.id == thread_id)
                    .ok_or(Error::NotFound {
                        what: "agent thread",
                    })?;
            let prev_snap = thread
                .pr_last_state_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<PrStatusSnapshot>(s).ok());
            let changed = prev_snap.is_none_or(|p| !pr_snapshot_same_state(&p, &snapshot));
            thread.pr_last_state_json = Some(snapshot_json);
            if changed {
                thread.updated_at_ms = now;
            }
            let updated = thread.clone();
            (g.writer.clone(), g.shared.clone(), updated)
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&updated)))?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "pr": snapshot }))
    }

    /// Creates a GitHub Pull Request for a thread's worktree branch via `gh pr create` and links it.
    pub(super) fn op_pr_create(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let mut forwarded = v.clone();
            if let Some(obj) = forwarded.as_object_mut() {
                obj.insert("op".to_owned(), json!("pr_create"));
                obj.insert("thread_id".to_owned(), json!(remote_tid));
            }
            let res = self.remote_call_json(&env_id, &forwarded)?;
            if let Some(url) = res.get("url").and_then(JsonValue::as_str) {
                let _ = self.op_thread_link_pr(&json!({ "thread_id": thread_id, "url": url }));
            }
            return to_json(&res);
        }
        let title = require_str(v, "title")?;
        let body = v
            .get("body")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned();
        let draft = v.get("draft").and_then(JsonValue::as_bool).unwrap_or(false);
        let base_opt = opt_str(v, "base").map(str::to_owned);

        let (cwd, default_branch) = {
            let g = lock(&self.inner);
            let thread = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .ok_or(Error::NotFound {
                    what: "agent thread",
                })?;
            let project = g.projects.iter().find(|p| p.id == thread.project_id);
            let cwd = thread
                .worktree_path
                .clone()
                .or_else(|| project.map(|p| p.root_path.clone()))
                .ok_or(Error::NotFound {
                    what: "agent workspace",
                })?;
            let base = base_opt
                .or_else(|| project.map(|p| p.default_branch.clone()))
                .unwrap_or_else(|| "main".to_owned());
            (cwd, base)
        };

        if default_branch.starts_with('-')
            || default_branch
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(Error::InvalidArgument {
                what: "invalid base branch name",
            });
        }
        let base_arg = format!("--base={default_branch}");
        let title_arg = format!("--title={title}");
        let body_arg = format!("--body={body}");
        let mut args: Vec<&str> = vec!["pr", "create", &base_arg, &title_arg, &body_arg];
        if draft {
            args.push("--draft");
        }
        let stop = RunStop::new();
        let out = run_gh_cmd(Path::new(&cwd), &args, "agents.gh.pr_create", &stop);
        if !matches!(out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "gh pr create failed".to_owned(),
            });
        }
        let url = String::from_utf8_lossy(&out.output)
            .lines()
            .find(|l| l.trim().starts_with("https://"))
            .map(|l| l.trim().to_owned())
            .ok_or(Error::Internal {
                message: "gh pr create did not return a pull request URL".to_owned(),
            })?;
        let _ = self.op_thread_link_pr(&json!({ "thread_id": thread_id, "url": url }))?;
        to_json(&json!({ "ok": true, "url": url }))
    }

    /// Reads bounded failed GitHub Actions CI logs (up to 64 KiB) for a thread's linked PR.
    pub(super) fn op_pr_ci_logs(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let mut forwarded = json!({ "op": "pr_ci_logs", "thread_id": remote_tid });
            if let Some(rid) = opt_str(v, "run_id") {
                forwarded["run_id"] = json!(rid);
            }
            return to_json(&self.remote_call_json(&env_id, &forwarded)?);
        }
        let (pr_url, cwd) = self.load_pr_target(thread_id, false)?;
        let stop = RunStop::new();
        let run_id = match opt_str(v, "run_id") {
            Some(raw) => validate_gh_run_id(raw)?.to_owned(),
            None => find_latest_ci_run_id(Path::new(&cwd), &pr_url, &stop)?,
        };
        let out = run_gh_cmd_capped(
            Path::new(&cwd),
            &["run", "view", &run_id, "--log-failed"],
            "agents.gh.run_logs",
            64 * 1024,
            &stop,
        );
        if !matches!(out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "gh run view --log-failed failed".to_owned(),
            });
        }
        let logs = String::from_utf8_lossy(&out.output).into_owned();
        to_json(&json!({ "run_id": run_id, "logs": logs }))
    }

    /// Re-runs failed or full GitHub Actions CI checks for a thread's linked PR.
    pub(super) fn op_pr_ci_rerun(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let mut forwarded = v.clone();
            if let Some(obj) = forwarded.as_object_mut() {
                obj.insert("op".to_owned(), json!("pr_ci_rerun"));
                obj.insert("thread_id".to_owned(), json!(remote_tid));
            }
            return to_json(&self.remote_call_json(&env_id, &forwarded)?);
        }
        let (pr_url, cwd) = self.load_pr_target(thread_id, true)?;
        let failed_only = v
            .get("failed_only")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true);
        let stop = RunStop::new();
        let run_id = match opt_str(v, "run_id") {
            Some(raw) => validate_gh_run_id(raw)?.to_owned(),
            None => find_latest_ci_run_id(Path::new(&cwd), &pr_url, &stop)?,
        };
        let mut args = vec!["run", "rerun", &run_id];
        if failed_only {
            args.push("--failed");
        }
        let out = run_gh_cmd(Path::new(&cwd), &args, "agents.gh.run_rerun", &stop);
        if !matches!(out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "gh run rerun failed".to_owned(),
            });
        }
        to_json(&json!({ "ok": true, "run_id": run_id, "failed_only": failed_only }))
    }

    /// Merges a thread's linked GitHub PR (blocked in `Plan` / `ReadOnly`) and disables watch.
    pub(super) fn op_pr_merge(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let mut forwarded = v.clone();
            if let Some(obj) = forwarded.as_object_mut() {
                obj.insert("op".to_owned(), json!("pr_merge"));
                obj.insert("thread_id".to_owned(), json!(remote_tid));
            }
            let res = self.remote_call_json(&env_id, &forwarded)?;
            let _ = self.op_thread_watch_pr(&json!({ "thread_id": thread_id, "enabled": false }));
            return to_json(&res);
        }
        let (pr_url, cwd) = self.load_pr_target(thread_id, true)?;
        let method = opt_str(v, "method").unwrap_or("squash");
        let method_flag = match method {
            "squash" => "--squash",
            "merge" => "--merge",
            "rebase" => "--rebase",
            _ => {
                return Err(Error::InvalidArgument {
                    what: "method (expected squash, merge, or rebase)",
                });
            }
        };
        let sha_flag = match opt_str(v, "expected_head_sha") {
            Some(sha) => {
                if !(7..=40).contains(&sha.len())
                    || !sha
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(Error::InvalidArgument {
                        what: "expected_head_sha must be 7..=40 lowercase hex chars",
                    });
                }
                Some(format!("--match-head-commit={sha}"))
            }
            None => None,
        };
        let mut args: Vec<&str> = vec!["pr", "merge", method_flag];
        if let Some(ref flag) = sha_flag {
            args.push(flag);
        }
        args.push("--");
        args.push(&pr_url);
        let stop = RunStop::new();
        let out = run_gh_cmd(Path::new(&cwd), &args, "agents.gh.pr_merge", &stop);
        if !matches!(out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "gh pr merge failed".to_owned(),
            });
        }
        let now = self.clock.now_ms();
        let (writer, shared, updated_row) = {
            let mut g = lock(&self.inner);
            let row = g.threads.iter_mut().find(|t| t.id == thread_id).map(|t| {
                t.pr_watch_enabled = false;
                t.updated_at_ms = now;
                thread_to_row(t)
            });
            (g.writer.clone(), g.shared.clone(), row)
        };
        if let Some(row) = updated_row {
            let _ = commit_op(writer, WriteOp::AgentThreadPut(row));
        }
        self.pr_watcher.clear_thread_sig(thread_id);
        self.sync_pr_watcher();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true, "method": method, "url": pr_url }))
    }

    fn load_pr_target(
        &self,
        thread_id: &str,
        require_write: bool,
    ) -> Result<(String, String), Error> {
        let g = lock(&self.inner);
        let thread = g
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .ok_or(Error::NotFound {
                what: "agent thread",
            })?;
        if require_write
            && (thread.interaction_mode == InteractionMode::Plan
                || thread.approval_policy == ApprovalPolicy::ReadOnly)
        {
            return Err(Error::InvalidArgument {
                what: "PR mutations are blocked in plan or read_only mode",
            });
        }
        let url = thread.linked_pr_url.clone().ok_or(Error::NotFound {
            what: "linked pull request",
        })?;
        let project_root = g
            .projects
            .iter()
            .find(|p| p.id == thread.project_id)
            .map(|p| p.root_path.clone());
        let cwd = thread
            .worktree_path
            .clone()
            .or(project_root)
            .ok_or(Error::NotFound {
                what: "agent workspace",
            })?;
        Ok((url, cwd))
    }
}

pub(super) fn fetch_pr_snapshot_via_gh(
    cwd: &Path,
    pr_url: &str,
    now_ms: i64,
    stop: &RunStop,
) -> Result<PrStatusSnapshot, Error> {
    let out = run_gh_cmd(
        cwd,
        &[
            "pr",
            "view",
            "--json",
            "state,headRefOid,statusCheckRollup,reviewDecision,mergeable,reviews,comments",
            "--",
            pr_url,
        ],
        "agents.gh.pr_view",
        stop,
    );
    if !matches!(out.outcome, RunOutcome::Exited(0)) {
        return Err(Error::Internal {
            message: "gh pr view failed (ensure gh CLI is installed and authenticated)".to_owned(),
        });
    }
    let parsed: JsonValue = serde_json::from_slice(&out.output).map_err(|_| Error::Internal {
        message: "invalid JSON from gh pr view".to_owned(),
    })?;
    Ok(parse_gh_pr_snapshot(pr_url, &parsed, now_ms))
}

fn validate_gh_run_id(raw: &str) -> Result<&str, Error> {
    if raw.is_empty() || raw.len() > 24 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::InvalidArgument {
            what: "run_id must contain only ASCII digits (1..=24)",
        });
    }
    Ok(raw)
}

fn find_latest_ci_run_id(cwd: &Path, pr_url: &str, stop: &RunStop) -> Result<String, Error> {
    let pr_out = run_gh_cmd(
        cwd,
        &["pr", "view", "--json", "headRefOid", "--", pr_url],
        "agents.gh.pr_head_sha",
        stop,
    );
    let head_sha = if matches!(pr_out.outcome, RunOutcome::Exited(0)) {
        serde_json::from_slice::<JsonValue>(&pr_out.output)
            .ok()
            .and_then(|v| {
                v.get("headRefOid")
                    .and_then(JsonValue::as_str)
                    .filter(|s| {
                        (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .map(str::to_owned)
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    let mut args = vec![
        "run",
        "list",
        "--json",
        "databaseId,status,conclusion,headSha",
        "--limit",
        "10",
    ];
    let commit_flag = (!head_sha.is_empty()).then(|| format!("--commit={head_sha}"));
    if let Some(ref f) = commit_flag {
        args.push(f);
    }
    let list_out = run_gh_cmd(cwd, &args, "agents.gh.run_list", stop);
    if !matches!(list_out.outcome, RunOutcome::Exited(0)) {
        return Err(Error::Internal {
            message: "gh run list failed".to_owned(),
        });
    }
    let runs: Vec<JsonValue> =
        serde_json::from_slice(&list_out.output).map_err(|_| Error::Internal {
            message: "invalid JSON from gh run list".to_owned(),
        })?;
    let pick = runs
        .iter()
        .find(|r| {
            r.get("conclusion")
                .and_then(JsonValue::as_str)
                .is_some_and(|c| !matches!(c, "" | "success" | "neutral" | "skipped"))
        })
        .or_else(|| runs.first());
    pick.and_then(|r| r.get("databaseId"))
        .and_then(JsonValue::as_u64)
        .map(|id| id.to_string())
        .ok_or(Error::NotFound {
            what: "github actions run",
        })
}

fn is_valid_https_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    !rest.is_empty()
        && !rest.starts_with('/')
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub(super) fn pr_snapshot_same_state(a: &PrStatusSnapshot, b: &PrStatusSnapshot) -> bool {
    a.url == b.url
        && a.state == b.state
        && a.head_sha == b.head_sha
        && a.checks_state == b.checks_state
        && a.review_decision == b.review_decision
        && a.checks_passed == b.checks_passed
        && a.checks_pending == b.checks_pending
        && a.checks_failed == b.checks_failed
        && a.mergeable == b.mergeable
        && a.failed_checks == b.failed_checks
        && a.review_comment_count == b.review_comment_count
}

fn run_gh_cmd(
    cwd: &Path,
    args: &[&str],
    purpose: &'static str,
    stop: &RunStop,
) -> flash_plugin_host::program::RunResult {
    run_gh_cmd_capped(cwd, args, purpose, 256 * 1024, stop)
}

fn run_gh_cmd_capped(
    cwd: &Path,
    args: &[&str],
    purpose: &'static str,
    max_bytes: usize,
    stop: &RunStop,
) -> flash_plugin_host::program::RunResult {
    let spec = RunSpec {
        program: PathBuf::from("gh"),
        args: args.iter().map(OsString::from).collect(),
        cwd: Some(cwd.to_path_buf()),
        env_add: vec![
            (OsString::from("GH_PROMPT_DISABLED"), OsString::from("1")),
            (OsString::from("NO_COLOR"), OsString::from("1")),
        ],
        env_secret: Vec::new(),
        env_remove: scrubbed_env_keys_from_current(),
        deadline: GH_CLI_TIMEOUT,
        capture: Some(Capture::plain(max_bytes, false)),
        purpose,
        is_secret: false,
    };
    run_program(&spec, stop)
}

pub(super) fn parse_gh_pr_snapshot(url: &str, v: &JsonValue, now_ms: i64) -> PrStatusSnapshot {
    let state = v
        .get("state")
        .and_then(JsonValue::as_str)
        .unwrap_or("UNKNOWN")
        .to_owned();
    let head_sha = v
        .get("headRefOid")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_owned();
    let review_decision = v
        .get("reviewDecision")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_owned();
    let mergeable = v
        .get("mergeable")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    let mut passed = 0_u32;
    let mut pending = 0_u32;
    let mut failed = 0_u32;
    let mut failed_checks = Vec::new();
    if let Some(rollup) = v.get("statusCheckRollup").and_then(JsonValue::as_array) {
        for item in rollup {
            let conclusion = item
                .get("conclusion")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            let status = item.get("status").and_then(JsonValue::as_str).unwrap_or("");
            let ctx_state = item.get("state").and_then(JsonValue::as_str).unwrap_or("");
            if matches!(conclusion, "SUCCESS" | "NEUTRAL" | "SKIPPED")
                || (conclusion.is_empty() && ctx_state == "SUCCESS")
            {
                passed = passed.saturating_add(1);
            } else if !conclusion.is_empty() || matches!(ctx_state, "FAILURE" | "ERROR") {
                failed = failed.saturating_add(1);
                if failed_checks.len() < MAX_PR_FAILED_CHECKS
                    && let Some(name) = item
                        .get("name")
                        .or_else(|| item.get("context"))
                        .and_then(JsonValue::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                {
                    failed_checks.push(name.to_owned());
                }
            } else if !status.is_empty() || matches!(ctx_state, "PENDING" | "EXPECTED") {
                pending = pending.saturating_add(1);
            }
        }
    }
    let reviews_len = v
        .get("reviews")
        .and_then(JsonValue::as_array)
        .map_or(0, Vec::len);
    let comments_len = v
        .get("comments")
        .and_then(JsonValue::as_array)
        .map_or(0, Vec::len);
    let review_comment_count =
        u32::try_from(reviews_len.saturating_add(comments_len)).unwrap_or(u32::MAX);
    let checks_state = if failed > 0 {
        "failure"
    } else if pending > 0 {
        "pending"
    } else if passed > 0 {
        "success"
    } else {
        "none"
    }
    .to_owned();
    PrStatusSnapshot {
        url: url.to_owned(),
        state,
        head_sha,
        checks_state,
        review_decision,
        checks_passed: passed,
        checks_pending: pending,
        checks_failed: failed,
        mergeable,
        failed_checks,
        review_comment_count,
        updated_at_ms: now_ms,
    }
}
