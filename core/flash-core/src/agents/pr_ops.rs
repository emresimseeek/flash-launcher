//! GitHub Pull Request linking, creation, watching, and status inspection (`thread_link_pr`,
//! `thread_watch_pr`, `pr_status`, `pr_create`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_agents::{PrStatusSnapshot, scrubbed_env_keys_from_current};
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
    pub(super) fn op_thread_link_pr(&self, v: &JsonValue) -> Result<String, Error> {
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
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true, "linked_pr_url": updated.linked_pr_url }))
    }

    /// Enables or disables PR CI/review watching for a thread with a linked PR URL.
    pub(super) fn op_thread_watch_pr(&self, v: &JsonValue) -> Result<String, Error> {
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
        let out = run_gh_cmd(
            Path::new(&cwd),
            &[
                "pr",
                "view",
                "--json",
                "state,headRefOid,statusCheckRollup,reviewDecision",
                "--",
                &pr_url,
            ],
            "agents.gh.pr_view",
            &stop,
        );
        if !matches!(out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "gh pr view failed (ensure gh CLI is installed and authenticated)"
                    .to_owned(),
            });
        }
        let parsed: JsonValue =
            serde_json::from_slice(&out.output).map_err(|_| Error::Internal {
                message: "invalid JSON from gh pr view".to_owned(),
            })?;
        let now = self.clock.now_ms();
        let snapshot = parse_gh_pr_snapshot(&pr_url, &parsed, now);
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
    pub(super) fn op_pr_create(&self, v: &JsonValue) -> Result<String, Error> {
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
}

fn is_valid_https_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    !rest.is_empty()
        && !rest.starts_with('/')
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn pr_snapshot_same_state(a: &PrStatusSnapshot, b: &PrStatusSnapshot) -> bool {
    a.url == b.url
        && a.state == b.state
        && a.head_sha == b.head_sha
        && a.checks_state == b.checks_state
        && a.review_decision == b.review_decision
        && a.checks_passed == b.checks_passed
        && a.checks_pending == b.checks_pending
        && a.checks_failed == b.checks_failed
}

fn run_gh_cmd(
    cwd: &Path,
    args: &[&str],
    purpose: &'static str,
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
        capture: Some(Capture::plain(256 * 1024, false)),
        purpose,
        is_secret: false,
    };
    run_program(&spec, stop)
}

fn parse_gh_pr_snapshot(url: &str, v: &JsonValue, now_ms: i64) -> PrStatusSnapshot {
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
    let mut passed = 0_u32;
    let mut pending = 0_u32;
    let mut failed = 0_u32;
    if let Some(rollup) = v.get("statusCheckRollup").and_then(JsonValue::as_array) {
        for item in rollup {
            let conclusion = item
                .get("conclusion")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            let status = item.get("status").and_then(JsonValue::as_str).unwrap_or("");
            if matches!(conclusion, "SUCCESS" | "NEUTRAL" | "SKIPPED") {
                passed = passed.saturating_add(1);
            } else if !conclusion.is_empty() {
                failed = failed.saturating_add(1);
            } else if !status.is_empty() {
                pending = pending.saturating_add(1);
            }
        }
    }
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
        updated_at_ms: now_ms,
    }
}
