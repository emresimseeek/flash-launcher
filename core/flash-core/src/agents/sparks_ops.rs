//! Full-scale Flash Sparks JSON command handlers:
//! - Unified MCP scope & SHA-256 repo `.mcp.json` trust gate (`project_mcp_*`)
//! - Subagent delegation & child lifecycle (`thread_delegate`, `thread_children`, `child_cancel`)
//! - Zero-persistence `request_secret` Secret Card delivery (`secret_submit`, `secret_deny`)
//! - Parallel multi-model `/review` orchestration (`run_multi_review`)

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use flash_agents::{
    AgentEvent, AgentThread, ApprovalDecision, ApprovalPolicy, DEFAULT_ENVIRONMENT_ID, DriverKind,
    InteractionMode, MAX_SUBAGENT_DEPTH, ProjectMcpOverride, ProjectMcpTrust,
    REPO_MCP_CONFIG_REL_PATH, ReasoningEffort, SubagentIsolation, ThreadStatus, WorktreeMode,
    allocate_id, create_worktree, inspect_repo_mcp_manifest, is_valid_mcp_server_name,
    remove_worktree, resolve_effective_mcp_plan,
};
use flash_plugin_host::program::RunStop;
use flash_plugin_host::secret::SecretBytes;
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{
    map_agent_err, mcp_override_to_row, mcp_trust_to_row, opt_str, require_str, thread_to_row,
    to_json, truncate_title,
};
use super::remote_sync::RemoteDelegateParams;
use super::workspace_ops::compute_thread_diff_summary_pub;
use super::{AgentsService, commit_op, emit_agents_changed_force};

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
        let manifest = if root_path.trim().is_empty() {
            None
        } else {
            inspect_repo_mcp_manifest(Path::new(&root_path)).map_err(|e| map_agent_err(&e))?
        };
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
                .find(|p| {
                    p.id == project_id
                        && p.environment_id == DEFAULT_ENVIRONMENT_ID
                        && !p.root_path.trim().is_empty()
                })
                .map(|p| p.root_path.clone())
                .ok_or(Error::NotFound {
                    what: "local agent project",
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
    pub(super) fn op_thread_delegate(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let parent_thread_id = require_str(v, "parent_thread_id")?;
        let prompt = require_str(v, "prompt")?;
        let role = opt_str(v, "role").unwrap_or("Subagent").to_owned();
        let isolation = opt_str(v, "isolation")
            .and_then(|s| s.parse::<SubagentIsolation>().ok())
            .unwrap_or(SubagentIsolation::Shared);
        let wake_parent_opt = v.get("wake_parent").and_then(JsonValue::as_bool);

        self.ensure_run_capacity()?;
        let (parent, project, depth, parent_is_automation) = {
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
            let parent_auto = g
                .active_runs
                .values()
                .any(|h| h.thread_id == parent_thread_id && h.is_automation);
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
            (parent, project, d, parent_auto)
        };
        if depth >= MAX_SUBAGENT_DEPTH {
            return Err(Error::InvalidArgument {
                what: "maximum subagent nesting depth reached",
            });
        }

        let from_mcp = v
            .get("_from_mcp")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let driver = opt_str(v, "driver")
            .and_then(|s| s.parse::<DriverKind>().ok())
            .unwrap_or(parent.driver);
        let model = opt_str(v, "model").map_or_else(|| parent.model.clone(), str::to_owned);
        let requested_mode = opt_str(v, "interaction_mode")
            .and_then(|s| s.parse::<InteractionMode>().ok())
            .unwrap_or(parent.interaction_mode);
        let interaction_mode = if parent.interaction_mode == InteractionMode::Plan {
            InteractionMode::Plan
        } else {
            requested_mode
        };
        let reasoning_effort = opt_str(v, "reasoning_effort")
            .and_then(|s| s.parse::<ReasoningEffort>().ok())
            .unwrap_or(parent.reasoning_effort);
        let requested_policy = opt_str(v, "approval_policy")
            .and_then(|s| s.parse::<ApprovalPolicy>().ok())
            .unwrap_or(parent.approval_policy);
        let approval_policy = clamp_child_policy(
            requested_policy,
            parent.approval_policy,
            interaction_mode,
            parent_is_automation || from_mcp,
        );
        let target_env_id = opt_str(v, "environment_id")
            .unwrap_or(parent.environment_id.as_str())
            .to_owned();
        if target_env_id != DEFAULT_ENVIRONMENT_ID {
            return self.remote_delegate_child(RemoteDelegateParams {
                parent_thread_id: parent_thread_id.to_owned(),
                local_project_id: project.id,
                environment_id: target_env_id,
                remote_project_id: opt_str(v, "remote_project_id").map(str::to_owned),
                role,
                prompt: prompt.to_owned(),
                driver,
                model,
                interaction_mode,
                reasoning_effort,
                approval_policy,
                wake_parent: wake_parent_opt.unwrap_or(true),
                patch_bundle: opt_str(v, "patch_bundle").map(str::to_owned),
            });
        }
        let wake_parent = wake_parent_opt.unwrap_or(false);
        let title = opt_str(v, "title").map_or_else(
            || truncate_title(&format!("[{role}] {prompt}")),
            truncate_title,
        );

        if project.environment_id != DEFAULT_ENVIRONMENT_ID || project.root_path.trim().is_empty() {
            return Err(Error::InvalidArgument {
                what: "local delegation requires a local workspace project",
            });
        }
        let child_id = allocate_id("thr");
        let mut created_dedicated_wt: Option<String> = None;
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
                    let wt_str = info.worktree_path.to_string_lossy().into_owned();
                    created_dedicated_wt = Some(wt_str.clone());
                    (
                        Some(wt_str),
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
            remote_thread_id: None,
            remote_run_id: None,
            wake_parent,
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
            if !g.threads.iter().any(|t| t.id == parent_thread_id) {
                drop(g);
                if let Some(ref wt) = created_dedicated_wt {
                    let stop = RunStop::new();
                    let _ =
                        remove_worktree(Path::new(&project.root_path), Path::new(wt), true, &stop);
                }
                return Err(Error::NotFound {
                    what: "parent agent thread",
                });
            }
            g.threads.insert(0, child.clone());
            (g.writer.clone(), g.shared.clone())
        };
        if let Err(err) = commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&child))) {
            lock(&self.inner).threads.retain(|t| t.id != child_id);
            if let Some(ref wt) = created_dedicated_wt {
                let stop = RunStop::new();
                let _ = remove_worktree(Path::new(&project.root_path), Path::new(wt), true, &stop);
            }
            return Err(err);
        }

        let run = match self.start_run_internal(
            &child_id,
            prompt,
            super::ops::StartRunOptions {
                provider_override: opt_str(v, "provider").map(str::to_owned),
                is_automation: parent_is_automation,
                origin_peer_env_id: None,
                interaction_mode: Some(interaction_mode),
                reasoning_effort: Some(reasoning_effort),
                thread_mcp_pinned: Vec::new(),
                thread_mcp_disabled: Vec::new(),
                attachments: Vec::new(),
                runtime_prompt_suffix: String::new(),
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
        let (targets, remote_tids) = {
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
            let local_targets: Vec<_> = g
                .active_runs
                .values()
                .filter(|h| ids.iter().any(|id| id == &h.thread_id))
                .map(|h| {
                    (
                        Arc::clone(&h.stop),
                        Arc::clone(&h.gate),
                        Arc::clone(&h.secret_gate),
                    )
                })
                .collect();
            let remotes: Vec<String> = g
                .threads
                .iter()
                .filter(|t| {
                    ids.iter().any(|id| id == &t.id)
                        && t.environment_id != DEFAULT_ENVIRONMENT_ID
                        && t.remote_run_id.is_some()
                })
                .map(|t| t.id.clone())
                .collect();
            (local_targets, remotes)
        };
        let mut count = targets.len();
        for (stop, gate, secret_gate) in targets {
            stop.stop();
            gate.cancel_all();
            secret_gate.cancel_all();
        }
        for rtid in remote_tids {
            if self.try_remote_run_cancel(None, Some(&rtid)).is_some() {
                count += 1;
            }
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
        let secret = SecretBytes::from_vec(raw_secret.as_bytes().to_vec());
        if let Some(remote_res) = self.try_remote_secret_submit(run_id, request_id, &secret) {
            let delivered = remote_res?;
            return to_json(&json!({ "ok": delivered, "remote": true }));
        }
        let gate = {
            let g = lock(&self.inner);
            g.active_runs
                .get(run_id)
                .map(|h| Arc::clone(&h.secret_gate))
        };
        let delivered = gate.is_some_and(|sg| sg.submit_secret(request_id, secret));
        to_json(&json!({ "ok": delivered }))
    }

    /// Declines a pending `request_secret` Secret Card prompt without supplying a value.
    pub(super) fn op_secret_deny(&self, v: &JsonValue) -> Result<String, Error> {
        let run_id = require_str(v, "run_id")?;
        let request_id = require_str(v, "request_id")?;
        if let Some(remote_res) = self.try_remote_secret_deny(run_id, request_id) {
            let denied = remote_res?;
            return to_json(&json!({ "ok": denied, "remote": true }));
        }
        let gate = {
            let g = lock(&self.inner);
            g.active_runs
                .get(run_id)
                .map(|h| Arc::clone(&h.secret_gate))
        };
        let denied = gate.is_some_and(|sg| sg.deny(request_id));
        to_json(&json!({ "ok": denied }))
    }

    /// Spawns 1..=3 parallel read-only child review runs (one per requested driver/model) against
    /// the thread's current workspace diff.
    pub(super) fn op_run_multi_review(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let reviewers = v
            .get("reviewers")
            .and_then(JsonValue::as_array)
            .filter(|a| !a.is_empty() && a.len() <= MAX_MULTI_REVIEWERS)
            .ok_or(Error::InvalidArgument {
                what: "reviewers (1..=3 items)",
            })?;

        self.ensure_run_capacity_for(reviewers.len())?;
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
        let mut launched_ids: Vec<String> = Vec::new();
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

            let res_raw = match self.op_thread_delegate(&json!({
                "parent_thread_id": thread_id,
                "prompt": review_prompt,
                "role": label,
                "driver": driver,
                "model": model,
                "isolation": "shared",
                "interaction_mode": "plan",
                "approval_policy": "read_only",
                "reasoning_effort": "high",
            })) {
                Ok(raw) => raw,
                Err(err) => {
                    for cid in launched_ids {
                        let _ = self.op_thread_delete(&json!({ "thread_id": cid, "force": true }));
                    }
                    return Err(err);
                }
            };
            let res: JsonValue = serde_json::from_str(&res_raw).unwrap_or_default();
            if let Some(cid) = res["child_thread_id"].as_str() {
                launched_ids.push(cid.to_owned());
            }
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

const fn policy_rank(policy: ApprovalPolicy) -> u8 {
    match policy {
        ApprovalPolicy::ReadOnly => 0,
        ApprovalPolicy::AskOnWrite => 1,
        ApprovalPolicy::WorkspaceAuto => 2,
        ApprovalPolicy::FullAccess => 3,
    }
}

fn clamp_child_policy(
    requested: ApprovalPolicy,
    parent: ApprovalPolicy,
    mode: InteractionMode,
    forbid_full_access: bool,
) -> ApprovalPolicy {
    if mode == InteractionMode::Plan {
        return ApprovalPolicy::ReadOnly;
    }
    let mut eff = if policy_rank(requested) <= policy_rank(parent) {
        requested
    } else {
        parent
    };
    if forbid_full_access && eff == ApprovalPolicy::FullAccess {
        eff = ApprovalPolicy::WorkspaceAuto;
    }
    eff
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

impl AgentsService {
    pub(super) fn rollback_failed_run_start(
        &self,
        run_id: &str,
        prev_thread: AgentThread,
        switched_from: Option<DriverKind>,
    ) {
        let mut g = lock(&self.inner);
        g.active_runs.remove(run_id);
        g.runs.retain(|r| r.id != run_id);
        if let Some(slot) = g.threads.iter_mut().find(|t| t.id == prev_thread.id) {
            *slot = prev_thread.clone();
        }
        if let Some(prev_driver) = switched_from {
            g.pending_handoffs.insert(prev_thread.id, prev_driver);
        }
    }

    pub(super) fn op_approval_decide(&self, v: &JsonValue) -> Result<String, Error> {
        let approval_id = require_str(v, "approval_id")?;
        let decision = require_str(v, "decision")?
            .parse::<ApprovalDecision>()
            .map_err(|_| Error::InvalidArgument { what: "decision" })?;
        if matches!(decision, ApprovalDecision::Pending) {
            return Err(Error::InvalidArgument { what: "decision" });
        }
        if let Some(res) = self.try_remote_approval_decide(approval_id, decision) {
            return res;
        }
        let now = self.clock.now_ms();
        let (effective, gate, writer, shared) =
            {
                let mut g = lock(&self.inner);
                let approval = g.approvals.iter_mut().find(|a| a.id == approval_id).ok_or(
                    Error::NotFound {
                        what: "agent approval",
                    },
                )?;
                if approval.decision != ApprovalDecision::Pending {
                    return Err(Error::InvalidArgument {
                        what: "approval already resolved",
                    });
                }
                let effective =
                    if decision == ApprovalDecision::AllowThread && !approval.can_allow_thread {
                        ApprovalDecision::AllowOnce
                    } else {
                        decision
                    };
                approval.decision = effective;
                approval.resolved_at_ms = Some(now);
                let run_id = approval.run_id.clone();
                let gate = g.active_runs.get(&run_id).map(|h| Arc::clone(&h.gate));
                (effective, gate, g.writer.clone(), g.shared.clone())
            };
        let resolved_live = gate.is_some_and(|g| g.resolve(approval_id, effective));
        commit_op(
            writer,
            WriteOp::AgentApprovalResolve {
                id: approval_id.to_owned(),
                decision: effective.as_str().to_owned(),
                resolved_at: now,
            },
        )?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({
            "ok": true,
            "approval_id": approval_id,
            "resolved_live": resolved_live,
        }))
    }
}
