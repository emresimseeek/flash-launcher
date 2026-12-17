//! Full-scale Flash Sparks JSON command handlers:
//! - Unified MCP scope & SHA-256 repo `.mcp.json` trust gate (`project_mcp_*`)
//! - Subagent delegation & child lifecycle (`thread_delegate`, `thread_children`, `child_cancel`)
//! - Zero-persistence `request_secret` Secret Card delivery (`secret_submit`, `secret_deny`)
//! - Pull Request linking, creation & status checks (`thread_link_pr`, `thread_watch_pr`,
//!   `pr_status`, `pr_create`)
//! - Parallel multi-model `/review` orchestration (`run_multi_review`)

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_agents::{
    AgentEvent, AgentThread, ApprovalPolicy, DriverKind, InteractionMode, MAX_SUBAGENT_DEPTH,
    PrStatusSnapshot, ProjectMcpOverride, ProjectMcpTrust, REPO_MCP_CONFIG_REL_PATH,
    ReasoningEffort, SubagentIsolation, ThreadStatus, WorktreeMode, allocate_id, create_worktree,
    inspect_repo_mcp_manifest, is_valid_mcp_server_name, resolve_effective_mcp_plan,
    scrubbed_env_keys_from_current,
};
use flash_plugin_host::program::{Capture, RunOutcome, RunSpec, RunStop, run as run_program};
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{
    map_agent_err, mcp_override_to_row, mcp_trust_to_row, opt_str, require_str, thread_to_row,
    to_json, truncate_title,
};
use super::workspace_ops::compute_thread_diff_summary_pub;
use super::{AgentsService, commit_op, emit_agents_changed_force};

const GH_CLI_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_MULTI_REVIEWERS: usize = 3;

impl AgentsService {
    /// Computes effective MCP servers + repo `.mcp.json` trust state for `project_id`.
    pub(super) fn op_project_mcp_status(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        let thread_pinned = string_array_arg(v, "thread_pinned");
        let thread_disabled = string_array_arg(v, "thread_disabled");
        let (root_path, global_servers, overrides, trusts) = {
            let g = lock(&self.inner);
            let project =
                g.projects
                    .iter()
                    .find(|p| p.id == project_id)
                    .ok_or(Error::NotFound {
                        what: "agent project",
                    })?;
            let global = g
                .mcp
                .as_ref()
                .map_or_else(Vec::new, |m| m.enabled_server_names());
            let overrides: Vec<ProjectMcpOverride> = g
                .mcp_overrides
                .iter()
                .filter(|o| o.project_id == project_id)
                .cloned()
                .collect();
            let trusts: Vec<ProjectMcpTrust> = g
                .mcp_trusts
                .iter()
                .filter(|t| t.project_id == project_id)
                .cloned()
                .collect();
            (project.root_path.clone(), global, overrides, trusts)
        };
        let manifest =
            inspect_repo_mcp_manifest(Path::new(&root_path)).map_err(|e| map_agent_err(&e))?;
        let plan = resolve_effective_mcp_plan(
            &global_servers,
            manifest,
            &trusts,
            &overrides,
            &thread_pinned,
            &thread_disabled,
        );
        to_json(&json!({
            "project_id": project_id,
            "global_enabled_servers": global_servers,
            "overrides": overrides,
            "active_servers": plan.active_servers,
            "repo_manifest_trusted": plan.repo_manifest_trusted,
            "untrusted_manifest": plan.untrusted_manifest,
        }))
    }

    /// Sets or resets a per-project MCP server enable/disable override.
    pub(super) fn op_project_mcp_override(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        let server_name = require_str(v, "server_name")?;
        if !is_valid_mcp_server_name(server_name) {
            return Err(Error::InvalidArgument {
                what: "server_name",
            });
        }
        let reset = v.get("reset").and_then(JsonValue::as_bool).unwrap_or(false);
        let now = self.clock.now_ms();
        let (writer, shared, op) = {
            let mut g = lock(&self.inner);
            if !g.projects.iter().any(|p| p.id == project_id) {
                return Err(Error::NotFound {
                    what: "agent project",
                });
            }
            if reset {
                g.mcp_overrides
                    .retain(|o| !(o.project_id == project_id && o.server_name == server_name));
                (
                    g.writer.clone(),
                    g.shared.clone(),
                    WriteOp::AgentProjectMcpOverrideDelete {
                        project_id: project_id.to_owned(),
                        server_name: server_name.to_owned(),
                    },
                )
            } else {
                let enabled = v
                    .get("enabled")
                    .and_then(JsonValue::as_bool)
                    .ok_or(Error::InvalidArgument { what: "enabled" })?;
                let record = ProjectMcpOverride {
                    project_id: project_id.to_owned(),
                    server_name: server_name.to_owned(),
                    enabled,
                    updated_at_ms: now,
                };
                if let Some(slot) = g
                    .mcp_overrides
                    .iter_mut()
                    .find(|o| o.project_id == project_id && o.server_name == server_name)
                {
                    *slot = record.clone();
                } else {
                    g.mcp_overrides.push(record.clone());
                }
                (
                    g.writer.clone(),
                    g.shared.clone(),
                    WriteOp::AgentProjectMcpOverridePut(mcp_override_to_row(&record)),
                )
            }
        };
        commit_op(writer, op)?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    /// Approves the current SHA-256 digest of `<project_root>/.mcp.json` after explicit user review.
    pub(super) fn op_project_mcp_trust_approve(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        let expected_sha = require_str(v, "sha256_hex")?;
        let root_path = {
            let g = lock(&self.inner);
            g.projects
                .iter()
                .find(|p| p.id == project_id)
                .map(|p| p.root_path.clone())
                .ok_or(Error::NotFound {
                    what: "agent project",
                })?
        };
        let manifest = inspect_repo_mcp_manifest(Path::new(&root_path))
            .map_err(|e| map_agent_err(&e))?
            .ok_or(Error::NotFound { what: ".mcp.json" })?;
        if !manifest.sha256_hex.eq_ignore_ascii_case(expected_sha) {
            return Err(Error::InvalidArgument {
                what: "sha256_hex does not match current .mcp.json",
            });
        }
        let now = self.clock.now_ms();
        let record = ProjectMcpTrust {
            project_id: project_id.to_owned(),
            config_rel_path: REPO_MCP_CONFIG_REL_PATH.to_owned(),
            sha256_hex: manifest.sha256_hex,
            approved_at_ms: now,
        };
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            if let Some(slot) = g.mcp_trusts.iter_mut().find(|t| {
                t.project_id == project_id && t.config_rel_path == REPO_MCP_CONFIG_REL_PATH
            }) {
                *slot = record.clone();
            } else {
                g.mcp_trusts.push(record.clone());
            }
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(
            writer,
            WriteOp::AgentProjectMcpTrustPut(mcp_trust_to_row(&record)),
        )?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true, "trust": record }))
    }

    /// Revokes stored trust for `<project_root>/.mcp.json`.
    pub(super) fn op_project_mcp_trust_revoke(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.mcp_trusts.retain(|t| {
                !(t.project_id == project_id && t.config_rel_path == REPO_MCP_CONFIG_REL_PATH)
            });
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(
            writer,
            WriteOp::AgentProjectMcpTrustDelete {
                project_id: project_id.to_owned(),
                config_rel_path: REPO_MCP_CONFIG_REL_PATH.to_owned(),
            },
        )?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    /// Spawns a child subagent thread under `parent_thread_id` (enforcing `MAX_SUBAGENT_DEPTH`)
    /// and starts its run immediately.
    #[expect(
        clippy::too_many_lines,
        reason = "enforces nesting depth, isolates worktree, persists child thread, starts run, and records ChildSpawned"
    )]
    pub(super) fn op_thread_delegate(&self, v: &JsonValue) -> Result<String, Error> {
        let parent_thread_id = require_str(v, "parent_thread_id")?;
        let prompt = require_str(v, "prompt")?;
        let role = opt_str(v, "role").unwrap_or("Subagent").to_owned();
        let isolation = opt_str(v, "isolation")
            .and_then(|s| s.parse::<SubagentIsolation>().ok())
            .unwrap_or(SubagentIsolation::Shared);

        self.ensure_run_capacity()?;
        let (parent, project, depth) = {
            let g = lock(&self.inner);
            let parent = g
                .threads
                .iter()
                .find(|t| t.id == parent_thread_id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "parent agent thread",
                })?;
            let project = g
                .projects
                .iter()
                .find(|p| p.id == parent.project_id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent project",
                })?;
            let mut d = 0_u8;
            let mut cur = parent.parent_thread_id.as_deref();
            while let Some(pid) = cur {
                d = d.saturating_add(1);
                if d >= MAX_SUBAGENT_DEPTH {
                    break;
                }
                cur = g
                    .threads
                    .iter()
                    .find(|t| t.id == pid)
                    .and_then(|t| t.parent_thread_id.as_deref());
            }
            (parent, project, d)
        };
        if depth >= MAX_SUBAGENT_DEPTH {
            return Err(Error::InvalidArgument {
                what: "maximum subagent nesting depth reached",
            });
        }

        let driver = opt_str(v, "driver")
            .and_then(|s| s.parse::<DriverKind>().ok())
            .unwrap_or(parent.driver);
        let model = opt_str(v, "model").map_or_else(|| parent.model.clone(), str::to_owned);
        let interaction_mode = opt_str(v, "interaction_mode")
            .and_then(|s| s.parse::<InteractionMode>().ok())
            .unwrap_or(parent.interaction_mode);
        let reasoning_effort = opt_str(v, "reasoning_effort")
            .and_then(|s| s.parse::<ReasoningEffort>().ok())
            .unwrap_or(parent.reasoning_effort);
        let approval_policy = opt_str(v, "approval_policy")
            .and_then(|s| s.parse::<ApprovalPolicy>().ok())
            .unwrap_or(if interaction_mode == InteractionMode::Plan {
                ApprovalPolicy::ReadOnly
            } else {
                parent.approval_policy
            });
        let title = opt_str(v, "title").map_or_else(
            || truncate_title(&format!("[{role}] {prompt}")),
            truncate_title,
        );

        let child_id = allocate_id("thr");
        let (worktree_path, branch_name, base_commit, effective_mode) = match isolation {
            SubagentIsolation::Shared => (
                parent.worktree_path.clone(),
                parent.branch_name.clone(),
                parent.base_commit.clone(),
                parent.worktree_mode,
            ),
            SubagentIsolation::Worktree => {
                let source_root = parent
                    .worktree_path
                    .as_deref()
                    .unwrap_or(&project.root_path);
                if Path::new(&project.root_path).join(".git").exists() {
                    let stop = RunStop::new();
                    let info = create_worktree(
                        Path::new(source_root),
                        &self.data_dir,
                        &project.id,
                        &child_id,
                        None,
                        &stop,
                    )
                    .map_err(|e| map_agent_err(&e))?;
                    (
                        Some(info.worktree_path.to_string_lossy().into_owned()),
                        Some(info.branch_name),
                        Some(info.base_commit),
                        WorktreeMode::Isolated,
                    )
                } else {
                    (None, None, None, WorktreeMode::InPlace)
                }
            }
        };

        let now = self.clock.now_ms();
        let child = AgentThread {
            id: child_id.clone(),
            project_id: project.id,
            parent_thread_id: Some(parent_thread_id.to_owned()),
            environment_id: parent.environment_id,
            role: role.clone(),
            title,
            status: ThreadStatus::Idle,
            driver,
            model: model.clone(),
            interaction_mode,
            reasoning_effort,
            worktree_mode: effective_mode,
            approval_policy,
            worktree_path,
            branch_name,
            base_commit,
            driver_sessions: BTreeMap::new(),
            linked_pr_url: None,
            pr_watch_enabled: false,
            pr_last_state_json: None,
            unread: false,
            pinned: false,
            archived: false,
            created_at_ms: now,
            updated_at_ms: now,
        };

        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.threads.insert(0, child.clone());
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&child)))?;

        let run = match self.start_run_internal(
            &child_id,
            prompt,
            super::ops::StartRunOptions {
                provider_override: opt_str(v, "provider").map(str::to_owned),
                is_automation: false,
                interaction_mode: Some(interaction_mode),
                reasoning_effort: Some(reasoning_effort),
                thread_mcp_pinned: Vec::new(),
                thread_mcp_disabled: Vec::new(),
            },
        ) {
            Ok(r) => r,
            Err(err) => {
                let _ = self.op_thread_delete(&json!({ "thread_id": child_id, "force": true }));
                return Err(err);
            }
        };

        // Record `ChildSpawned` on the parent thread's live event tail if parent has an active run.
        {
            let mut g = lock(&self.inner);
            if let Some(parent_run_id) = g
                .active_runs
                .iter()
                .find(|(_, h)| h.thread_id == parent_thread_id)
                .map(|(rid, _)| rid.clone())
            {
                g.live_events
                    .entry(parent_run_id.clone())
                    .or_default()
                    .push(AgentEvent::ChildSpawned {
                        run_id: parent_run_id,
                        child_thread_id: child_id.clone(),
                        child_run_id: run.id.clone(),
                        role,
                        driver,
                        model,
                    });
            }
        }
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({
            "child_thread_id": child_id,
            "child_run_id": run.id,
            "thread": child,
            "run": run,
        }))
    }

    /// Lists all direct child threads of `parent_thread_id` with latest status and summary excerpt.
    pub(super) fn op_thread_children(&self, v: &JsonValue) -> Result<String, Error> {
        let parent_thread_id = require_str(v, "parent_thread_id")?;
        let g = lock(&self.inner);
        let children: Vec<JsonValue> = g
            .threads
            .iter()
            .filter(|t| t.parent_thread_id.as_deref() == Some(parent_thread_id))
            .map(|t| {
                let latest_run = g
                    .runs
                    .iter()
                    .filter(|r| r.thread_id == t.id)
                    .max_by_key(|r| r.started_at_ms);
                let excerpt = latest_run
                    .and_then(|r| g.live_text.get(&r.id))
                    .map_or_default(|s| s.chars().take(1_200).collect::<String>());
                json!({
                    "id": t.id,
                    "role": t.role,
                    "title": t.title,
                    "status": t.status,
                    "driver": t.driver,
                    "model": t.model,
                    "interaction_mode": t.interaction_mode,
                    "reasoning_effort": t.reasoning_effort,
                    "latest_run_id": latest_run.map(|r| &r.id),
                    "latest_run_status": latest_run.map(|r| r.status),
                    "summary_excerpt": excerpt,
                    "updated_at_ms": t.updated_at_ms,
                })
            })
            .collect();
        to_json(&json!({ "children": children }))
    }

    /// Cancels an active child thread and any active descendants recursively.
    pub(super) fn op_child_cancel(&self, v: &JsonValue) -> Result<String, Error> {
        let child_id = require_str(v, "child_thread_id")?;
        let cancelled_runs = self.cancel_thread_tree(child_id);
        to_json(&json!({ "ok": true, "cancelled_runs": cancelled_runs }))
    }

    /// Cancels active runs on `thread_id` and all descendant child threads recursively.
    pub(super) fn cancel_thread_tree(&self, thread_id: &str) -> usize {
        let targets: Vec<(
            std::sync::Arc<RunStop>,
            std::sync::Arc<flash_agents::ApprovalGate>,
            std::sync::Arc<flash_agents::SecretGate>,
        )> = {
            let g = lock(&self.inner);
            let mut ids = vec![thread_id.to_owned()];
            let mut idx = 0;
            while idx < ids.len() {
                let cur = ids[idx].clone();
                idx += 1;
                for t in &g.threads {
                    if t.parent_thread_id.as_deref() == Some(cur.as_str()) {
                        ids.push(t.id.clone());
                    }
                }
            }
            g.active_runs
                .values()
                .filter(|h| ids.iter().any(|id| id == &h.thread_id))
                .map(|h| {
                    (
                        std::sync::Arc::clone(&h.stop),
                        std::sync::Arc::clone(&h.gate),
                        std::sync::Arc::clone(&h.secret_gate),
                    )
                })
                .collect()
        };
        let count = targets.len();
        for (stop, gate, secret_gate) in targets {
            stop.stop();
            gate.cancel_all();
            secret_gate.cancel_all();
        }
        count
    }

    /// Delivers a private user secret strictly in-memory to an active run's `SecretGate` (never
    /// persisted to SQLite, logs, or chat history).
    pub(super) fn op_secret_submit(&self, v: &JsonValue) -> Result<String, Error> {
        let run_id = require_str(v, "run_id")?;
        let request_id = require_str(v, "request_id")?;
        let raw_secret = v
            .get("value")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "value" })?;
        let gate = {
            let g = lock(&self.inner);
            g.active_runs
                .get(run_id)
                .map(|h| std::sync::Arc::clone(&h.secret_gate))
        };
        let delivered =
            gate.is_some_and(|sg| sg.submit(request_id, raw_secret.as_bytes().to_vec()));
        to_json(&json!({ "ok": delivered }))
    }

    /// Declines a pending `request_secret` Secret Card prompt without supplying a value.
    pub(super) fn op_secret_deny(&self, v: &JsonValue) -> Result<String, Error> {
        let run_id = require_str(v, "run_id")?;
        let request_id = require_str(v, "request_id")?;
        let gate = {
            let g = lock(&self.inner);
            g.active_runs
                .get(run_id)
                .map(|h| std::sync::Arc::clone(&h.secret_gate))
        };
        let denied = gate.is_some_and(|sg| sg.deny(request_id));
        to_json(&json!({ "ok": denied }))
    }

    /// Links (or unlinks when `url` is empty) a GitHub Pull Request URL to a thread.
    pub(super) fn op_thread_link_pr(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let url_opt = opt_str(v, "url").map(str::to_owned);
        if let Some(ref url) = url_opt
            && (!url.starts_with("https://") || url.contains(char::is_whitespace))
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
            thread.linked_pr_url = url_opt;
            if thread.linked_pr_url.is_none() {
                thread.pr_watch_enabled = false;
                thread.pr_last_state_json = None;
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
                &pr_url,
                "--json",
                "state,headRefOid,statusCheckRollup,reviewDecision",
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
            let changed = thread.pr_last_state_json.as_deref() != Some(snapshot_json.as_str());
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

        let mut args: Vec<&str> = vec![
            "pr",
            "create",
            "--base",
            &default_branch,
            "--title",
            title,
            "--body",
            &body,
        ];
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

    /// Spawns 1..=3 parallel read-only child review runs (one per requested driver/model) against
    /// the thread's current workspace diff.
    pub(super) fn op_run_multi_review(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let reviewers = v
            .get("reviewers")
            .and_then(JsonValue::as_array)
            .filter(|a| !a.is_empty() && a.len() <= MAX_MULTI_REVIEWERS)
            .ok_or(Error::InvalidArgument {
                what: "reviewers (1..=3 items)",
            })?;

        let (thread, project) = {
            let g = lock(&self.inner);
            let thread = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent thread",
                })?;
            let project = g
                .projects
                .iter()
                .find(|p| p.id == thread.project_id)
                .cloned();
            (thread, project)
        };
        let diff = compute_thread_diff_summary_pub(&thread, project.as_ref()).ok();
        let changed_files: Vec<String> = diff
            .as_ref()
            .map_or_default(|d| d.files.iter().map(|f| f.path.clone()).take(40).collect());
        let review_prompt = format!(
            "Perform a strict bug-only security and correctness code review of the current workspace changes.\n\
             Changed files: {}\n\
             Return concise findings with severity (critical/high/medium/low), file:line, failure scenario, and minimal fix, or VERDICT: CLEAN.",
            if changed_files.is_empty() {
                "(inspect git diff)".to_owned()
            } else {
                changed_files.join(", ")
            }
        );

        let mut launched = Vec::new();
        for (idx, item) in reviewers.iter().enumerate() {
            let driver = item
                .get("driver")
                .and_then(JsonValue::as_str)
                .unwrap_or(thread.driver.as_str());
            let model = item
                .get("model")
                .and_then(JsonValue::as_str)
                .unwrap_or(&thread.model);
            let label = item
                .get("label")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .map_or_else(|| format!("Review #{}", idx + 1), str::to_owned);

            let res_raw = self.op_thread_delegate(&json!({
                "parent_thread_id": thread_id,
                "prompt": review_prompt,
                "role": label,
                "driver": driver,
                "model": model,
                "isolation": "shared",
                "interaction_mode": "plan",
                "approval_policy": "read_only",
                "reasoning_effort": "high",
            }))?;
            let res: JsonValue = serde_json::from_str(&res_raw).unwrap_or_default();
            launched.push(json!({
                "child_thread_id": res["child_thread_id"],
                "child_run_id": res["child_run_id"],
                "role": label,
                "driver": driver,
                "model": model,
            }));
        }
        to_json(&json!({ "review_threads": launched }))
    }
}

fn string_array_arg(v: &JsonValue, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(JsonValue::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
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
