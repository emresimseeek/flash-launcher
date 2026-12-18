//! JSON command handlers for Flash Agents (`project_*`, `thread_*`, `run_*`, `approval_*`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_agents::{
    AgentEvent, AgentProject, AgentRun, AgentThread, ApprovalDecision, ApprovalGate,
    ApprovalPolicy, DEFAULT_ENVIRONMENT_ID, DriverKind, InteractionMode, ReasoningEffort,
    RunStatus, SecretGate, ThreadStatus, WorktreeMode, allocate_id, create_worktree,
    remove_worktree,
};
use flash_plugin_host::program::RunStop;
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{
    map_agent_err, opt_str, project_to_row, require_str, run_to_row, thread_to_row, to_json,
    truncate_title,
};
use super::runner::{RunLaunch, build_prior_history, spawn_run_worker};
use super::workspace_ops::{detect_git_branch, detect_git_remote_norm};
use super::{AgentsService, commit_op, commit_ops, emit_agents_changed_force};

/// Optional per-run launch overrides passed to [`AgentsService::start_run_internal`].
#[derive(Default)]
pub(super) struct StartRunOptions {
    pub(super) provider_override: Option<String>,
    pub(super) is_automation: bool,
    pub(super) origin_peer_env_id: Option<String>,
    pub(super) interaction_mode: Option<InteractionMode>,
    pub(super) reasoning_effort: Option<ReasoningEffort>,
    pub(super) thread_mcp_pinned: Vec<String>,
    pub(super) thread_mcp_disabled: Vec<String>,
}

impl AgentsService {
    pub(super) fn op_project_list(&self) -> Result<String, Error> {
        let projects = lock(&self.inner).projects.clone();
        to_json(&json!({ "projects": projects }))
    }

    pub(super) fn op_project_add(&self, v: &JsonValue) -> Result<String, Error> {
        let root_raw = require_str(v, "root_path")?;
        let root_path = Path::new(root_raw);
        let canonical = std::fs::canonicalize(root_path).map_err(|source| Error::Io {
            context: "resolving project root path",
            source,
        })?;
        if !canonical.is_dir() {
            return Err(Error::InvalidArgument {
                what: "project root_path must be a directory",
            });
        }
        let canonical_str = canonical.to_string_lossy().into_owned();
        let default_name = canonical.file_name().map_or_else(
            || "Workspace".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let name = opt_str(v, "name").unwrap_or(&default_name).to_owned();
        let default_branch = opt_str(v, "default_branch")
            .map(str::to_owned)
            .or_else(|| detect_git_branch(&canonical))
            .unwrap_or_else(|| "main".to_owned());
        let git_remote_norm = detect_git_remote_norm(&canonical);
        let remote_exposed = v
            .get("remote_exposed")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true);

        let now = self.clock.now_ms();
        let (writer, shared, project) = {
            let mut g = lock(&self.inner);
            if let Some(existing) = g.projects.iter().find(|p| p.root_path == canonical_str) {
                return to_json(&json!({ "project": existing, "existing": true }));
            }
            let worktree_mode = opt_str(v, "worktree_mode")
                .and_then(|s| s.parse::<WorktreeMode>().ok())
                .unwrap_or(g.settings.default_worktree_mode);
            let approval_policy = opt_str(v, "approval_policy")
                .and_then(|s| s.parse::<ApprovalPolicy>().ok())
                .unwrap_or_else(|| ApprovalPolicy::default_for_worktree_mode(worktree_mode));
            let default_driver = opt_str(v, "default_driver")
                .and_then(|s| s.parse::<DriverKind>().ok())
                .unwrap_or(g.settings.default_driver);
            let default_model = opt_str(v, "default_model")
                .map_or_else(|| g.settings.default_model.clone(), str::to_owned);
            let mcp_write_enabled = v
                .get("mcp_write_enabled")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let environment_id = opt_str(v, "environment_id")
                .unwrap_or(DEFAULT_ENVIRONMENT_ID)
                .to_owned();
            let project = AgentProject {
                id: allocate_id("proj"),
                name,
                root_path: canonical_str,
                default_branch,
                worktree_mode,
                approval_policy,
                default_driver,
                default_model,
                mcp_write_enabled,
                environment_id,
                git_remote_norm,
                remote_exposed,
                created_at_ms: now,
                updated_at_ms: now,
            };
            g.projects.insert(0, project.clone());
            (g.writer.clone(), g.shared.clone(), project)
        };
        commit_op(writer, WriteOp::AgentProjectPut(project_to_row(&project)))?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "project": project, "existing": false }))
    }

    pub(super) fn op_project_update(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let now = self.clock.now_ms();
        let (writer, shared, updated) = {
            let mut g = lock(&self.inner);
            let proj = g
                .projects
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or(Error::NotFound {
                    what: "agent project",
                })?;
            if let Some(name) = opt_str(v, "name") {
                name.clone_into(&mut proj.name);
            }
            if let Some(branch) = opt_str(v, "default_branch") {
                branch.clone_into(&mut proj.default_branch);
            }
            if let Some(mode) = opt_str(v, "worktree_mode") {
                proj.worktree_mode =
                    mode.parse::<WorktreeMode>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "worktree_mode",
                        })?;
            }
            if let Some(pol) = opt_str(v, "approval_policy") {
                proj.approval_policy =
                    pol.parse::<ApprovalPolicy>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "approval_policy",
                        })?;
            }
            if let Some(drv) = opt_str(v, "default_driver") {
                proj.default_driver =
                    drv.parse::<DriverKind>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "default_driver",
                        })?;
            }
            if let Some(model) = v.get("default_model").and_then(JsonValue::as_str) {
                model.trim().clone_into(&mut proj.default_model);
            }
            if let Some(mw) = v.get("mcp_write_enabled").and_then(JsonValue::as_bool) {
                proj.mcp_write_enabled = mw;
            }
            if let Some(re) = v.get("remote_exposed").and_then(JsonValue::as_bool) {
                proj.remote_exposed = re;
            }
            proj.updated_at_ms = now;
            let updated = proj.clone();
            (g.writer.clone(), g.shared.clone(), updated)
        };
        commit_op(writer, WriteOp::AgentProjectPut(project_to_row(&updated)))?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "project": updated }))
    }

    pub(super) fn op_project_remove(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let (writer, shared, active_stops) = {
            let mut g = lock(&self.inner);
            let existed = g.projects.iter().any(|p| p.id == id);
            if !existed {
                return Err(Error::NotFound {
                    what: "agent project",
                });
            }
            let thread_ids: Vec<String> = g
                .threads
                .iter()
                .filter(|t| t.project_id == id)
                .map(|t| t.id.clone())
                .collect();
            let stops: Vec<(Arc<RunStop>, Arc<ApprovalGate>, Arc<SecretGate>)> = g
                .active_runs
                .values()
                .filter(|h| thread_ids.contains(&h.thread_id))
                .map(|h| {
                    (
                        Arc::clone(&h.stop),
                        Arc::clone(&h.gate),
                        Arc::clone(&h.secret_gate),
                    )
                })
                .collect();
            g.projects.retain(|p| p.id != id);
            g.threads.retain(|t| t.project_id != id);
            g.runs.retain(|r| !thread_ids.contains(&r.thread_id));
            g.approvals.retain(|a| !thread_ids.contains(&a.thread_id));
            g.automations.retain(|a| a.project_id != id);
            g.mcp_overrides.retain(|o| o.project_id != id);
            g.mcp_trusts.retain(|t| t.project_id != id);
            (g.writer.clone(), g.shared.clone(), stops)
        };
        for (stop, gate, secret_gate) in active_stops {
            stop.stop();
            gate.cancel_all();
            secret_gate.cancel_all();
        }
        commit_op(writer, WriteOp::AgentProjectDelete { id: id.to_owned() })?;
        self.sync_scheduler();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_thread_list(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = opt_str(v, "project_id");
        let include_archived = v
            .get("include_archived")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let threads: Vec<AgentThread> = {
            let g = lock(&self.inner);
            let mut list: Vec<AgentThread> = g
                .threads
                .iter()
                .filter(|t| {
                    (include_archived || !t.archived)
                        && project_id.is_none_or(|p| t.project_id == p)
                })
                .cloned()
                .collect();
            list.sort_by(|a, b| {
                b.pinned
                    .cmp(&a.pinned)
                    .then_with(|| b.unread.cmp(&a.unread))
                    .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            });
            list
        };
        to_json(&json!({ "threads": threads }))
    }

    pub(super) fn op_thread_get(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let include_diff = v
            .get("include_diff")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let (thread, project, runs, approvals, live_events, live_text) = {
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
            let mut runs: Vec<AgentRun> = g
                .runs
                .iter()
                .filter(|r| r.thread_id == thread_id)
                .cloned()
                .collect();
            runs.sort_by_key(|r| r.started_at_ms);
            let approvals: Vec<_> = g
                .approvals
                .iter()
                .filter(|a| a.thread_id == thread_id)
                .cloned()
                .collect();
            let mut events_map = serde_json::Map::new();
            let mut text_map = serde_json::Map::new();
            for r in &runs {
                if let Some(ev) = g.live_events.get(&r.id) {
                    events_map.insert(r.id.clone(), json!(ev));
                }
                if let Some(txt) = g.live_text.get(&r.id) {
                    text_map.insert(r.id.clone(), json!(txt));
                }
            }
            (thread, project, runs, approvals, events_map, text_map)
        };

        let persisted_events = self.load_persisted_events_for_runs(&runs);
        let diff = if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            self.remote_proxy_fetch_detail(&env_id, &remote_tid, include_diff)
                .and_then(|r| r.get("diff").cloned())
                .filter(|d| !d.is_null())
        } else if include_diff {
            Self::compute_thread_diff_summary(&thread, project.as_ref())
                .ok()
                .and_then(|d| serde_json::to_value(d).ok())
        } else {
            None
        };

        to_json(&json!({
            "thread": thread,
            "project": project,
            "runs": runs,
            "approvals": approvals,
            "events_by_run": persisted_events,
            "live_events": live_events,
            "live_text": live_text,
            "diff": diff,
        }))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validates project, optionally creates worktree, resolves effective policy, persists thread"
    )]
    pub(super) fn op_thread_create(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        let project = {
            let g = lock(&self.inner);
            g.projects
                .iter()
                .find(|p| p.id == project_id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent project",
                })?
        };
        let requested_mode =
            opt_str(v, "worktree_mode").and_then(|s| s.parse::<WorktreeMode>().ok());
        let worktree_mode = requested_mode.unwrap_or(project.worktree_mode);
        let driver = opt_str(v, "driver")
            .and_then(|s| s.parse::<DriverKind>().ok())
            .unwrap_or(project.default_driver);
        let model =
            opt_str(v, "model").map_or_else(|| project.default_model.clone(), str::to_owned);
        let title = opt_str(v, "title").map_or_else(|| "New Thread".to_owned(), truncate_title);

        let thread_id = allocate_id("thr");
        let (worktree_path, branch_name, base_commit, effective_mode) = if worktree_mode
            == WorktreeMode::Isolated
            && Path::new(&project.root_path).join(".git").exists()
        {
            let stop = RunStop::new();
            match create_worktree(
                Path::new(&project.root_path),
                &self.data_dir,
                &project.id,
                &thread_id,
                None,
                &stop,
            ) {
                Ok(info) => (
                    Some(info.worktree_path.to_string_lossy().into_owned()),
                    Some(info.branch_name),
                    Some(info.base_commit),
                    WorktreeMode::Isolated,
                ),
                Err(err) => return Err(map_agent_err(&err)),
            }
        } else {
            (None, None, None, WorktreeMode::InPlace)
        };

        // Resolve default approval policy AFTER effective_mode so non-git Isolated -> InPlace
        // degradation clamps WorkspaceAuto down to AskOnWrite and explicit project policies
        // (e.g. ReadOnly) are never silently escalated.
        let approval_policy = opt_str(v, "approval_policy")
            .and_then(|s| s.parse::<ApprovalPolicy>().ok())
            .unwrap_or_else(|| {
                if project.approval_policy == ApprovalPolicy::ReadOnly {
                    ApprovalPolicy::ReadOnly
                } else if requested_mode.is_some_and(|m| m != project.worktree_mode)
                    && effective_mode != project.worktree_mode
                {
                    ApprovalPolicy::default_for_worktree_mode(effective_mode)
                } else if worktree_mode == WorktreeMode::Isolated
                    && effective_mode == WorktreeMode::InPlace
                    && project.approval_policy == ApprovalPolicy::WorkspaceAuto
                {
                    ApprovalPolicy::AskOnWrite
                } else {
                    project.approval_policy
                }
            });

        let interaction_mode = opt_str(v, "interaction_mode")
            .and_then(|s| s.parse::<InteractionMode>().ok())
            .unwrap_or(InteractionMode::Default);
        let reasoning_effort = opt_str(v, "reasoning_effort")
            .and_then(|s| s.parse::<ReasoningEffort>().ok())
            .unwrap_or(ReasoningEffort::Medium);
        let now = self.clock.now_ms();
        let thread = AgentThread {
            id: thread_id,
            project_id: project.id,
            parent_thread_id: None,
            environment_id: project.environment_id,
            remote_thread_id: None,
            remote_run_id: None,
            wake_parent: v
                .get("wake_parent")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
            role: String::new(),
            title,
            status: ThreadStatus::Idle,
            driver,
            model,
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
            g.threads.insert(0, thread.clone());
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&thread)))?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "thread": thread }))
    }

    pub(super) fn op_thread_update(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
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
            if let Some(title) = opt_str(v, "title") {
                thread.title = truncate_title(title);
            }
            if let Some(pinned) = v.get("pinned").and_then(JsonValue::as_bool) {
                thread.pinned = pinned;
            }
            if let Some(archived) = v.get("archived").and_then(JsonValue::as_bool) {
                thread.archived = archived;
            }
            if let Some(unread) = v.get("unread").and_then(JsonValue::as_bool) {
                thread.unread = unread;
            }
            if let Some(pol) = opt_str(v, "approval_policy") {
                thread.approval_policy =
                    pol.parse::<ApprovalPolicy>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "approval_policy",
                        })?;
            }
            if let Some(mode) = opt_str(v, "interaction_mode") {
                thread.interaction_mode =
                    mode.parse::<InteractionMode>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "interaction_mode",
                        })?;
            }
            if let Some(eff) = opt_str(v, "reasoning_effort") {
                thread.reasoning_effort =
                    eff.parse::<ReasoningEffort>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "reasoning_effort",
                        })?;
            }
            thread.updated_at_ms = now;
            let updated = thread.clone();
            (g.writer.clone(), g.shared.clone(), updated)
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&updated)))?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "thread": updated }))
    }

    pub(super) fn op_thread_switch_driver(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let next_driver = require_str(v, "driver")?
            .parse::<DriverKind>()
            .map_err(|_| Error::InvalidArgument { what: "driver" })?;
        let next_model = v
            .get("model")
            .and_then(JsonValue::as_str)
            .map(|s| s.trim().to_owned());
        let now = self.clock.now_ms();
        let (writer, shared, updated, prev_driver) = {
            let mut g = lock(&self.inner);
            let thread =
                g.threads
                    .iter_mut()
                    .find(|t| t.id == thread_id)
                    .ok_or(Error::NotFound {
                        what: "agent thread",
                    })?;
            let prev = thread.driver;
            thread.driver = next_driver;
            if let Some(m) = next_model {
                thread.model = m;
            }
            thread.updated_at_ms = now;
            let updated = thread.clone();
            if prev != next_driver {
                g.pending_handoffs.insert(updated.id.clone(), prev);
            }
            (g.writer.clone(), g.shared.clone(), updated, prev)
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&updated)))?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({
            "thread": updated,
            "previous_driver": prev_driver,
            "driver": next_driver,
        }))
    }

    pub(super) fn op_thread_delete(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let force = v.get("force").and_then(JsonValue::as_bool).unwrap_or(false);
        let (thread, project, active_stop, worktree_shared) = {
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
            let active = g
                .active_runs
                .values()
                .find(|h| h.thread_id == thread_id)
                .map(|h| {
                    (
                        Arc::clone(&h.stop),
                        Arc::clone(&h.gate),
                        Arc::clone(&h.secret_gate),
                    )
                });
            let shared_wt = thread.worktree_path.as_deref().is_some_and(|wt| {
                g.threads
                    .iter()
                    .any(|t| t.id != thread_id && t.worktree_path.as_deref() == Some(wt))
            });
            (thread, project, active, shared_wt)
        };
        if let Some((stop, gate, secret_gate)) = active_stop {
            stop.stop();
            gate.cancel_all();
            secret_gate.cancel_all();
        }
        if !worktree_shared
            && thread.worktree_mode == WorktreeMode::Isolated
            && let (Some(wt), Some(proj)) = (thread.worktree_path.as_deref(), project.as_ref())
            && Path::new(wt).exists()
        {
            let stop = RunStop::new();
            remove_worktree(Path::new(&proj.root_path), Path::new(wt), force, &stop)
                .map_err(|e| map_agent_err(&e))?;
        }
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.threads.retain(|t| t.id != thread_id);
            for child in &mut g.threads {
                if child.parent_thread_id.as_deref() == Some(thread_id) {
                    child.parent_thread_id = None;
                }
            }
            g.runs.retain(|r| r.thread_id != thread_id);
            g.approvals.retain(|a| a.thread_id != thread_id);
            g.pending_handoffs.remove(thread_id);
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(
            writer,
            WriteOp::AgentThreadDelete {
                id: thread_id.to_owned(),
            },
        )?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_run_start(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let prompt = require_str(v, "prompt")?;
        let interaction_mode = opt_str(v, "interaction_mode")
            .map(|s| {
                s.parse::<InteractionMode>()
                    .map_err(|_| Error::InvalidArgument {
                        what: "interaction_mode",
                    })
            })
            .transpose()?;
        let reasoning_effort = opt_str(v, "reasoning_effort")
            .map(|s| {
                s.parse::<ReasoningEffort>()
                    .map_err(|_| Error::InvalidArgument {
                        what: "reasoning_effort",
                    })
            })
            .transpose()?;
        if self.remote_proxy_target(thread_id).is_some() {
            return self.remote_proxy_run_start(
                thread_id,
                prompt,
                interaction_mode,
                reasoning_effort,
            );
        }
        let read_str_vec = |key: &str| -> Vec<String> {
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
        };
        let opts = StartRunOptions {
            provider_override: opt_str(v, "provider").map(str::to_owned),
            is_automation: false,
            origin_peer_env_id: None,
            interaction_mode,
            reasoning_effort,
            thread_mcp_pinned: read_str_vec("mcp_pinned"),
            thread_mcp_disabled: read_str_vec("mcp_disabled"),
        };
        let run = self.start_run_internal(thread_id, prompt, opts)?;
        to_json(&json!({ "run": run }))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "atomically validates limits, reserves active_runs slot, persists, and spawns or rolls back"
    )]
    pub(super) fn start_run_internal(
        self: &Arc<Self>,
        thread_id: &str,
        prompt: &str,
        launch_opts: StartRunOptions,
    ) -> Result<AgentRun, Error> {
        let now = self.clock.now_ms();
        let (launch, writer, shared, ai, mcp, write_ops, prev_thread) = {
            let mut g = lock(&self.inner);
            if g.shutting_down {
                return Err(Error::InvalidArgument {
                    what: "agents service is shutting down",
                });
            }
            if !g.settings.enabled {
                return Err(Error::InvalidArgument {
                    what: "agents feature is disabled",
                });
            }
            if g.active_runs.len() >= g.settings.max_concurrent_runs {
                return Err(Error::InvalidArgument {
                    what: "max_concurrent_runs reached",
                });
            }
            if g.active_runs.values().any(|h| h.thread_id == thread_id) {
                return Err(Error::InvalidArgument {
                    what: "thread already has an active run",
                });
            }
            let thread_idx =
                g.threads
                    .iter()
                    .position(|t| t.id == thread_id)
                    .ok_or(Error::NotFound {
                        what: "agent thread",
                    })?;
            let project = g
                .projects
                .iter()
                .find(|p| p.id == g.threads[thread_idx].project_id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent project",
                })?;

            let (prior_history, handoff_turns) =
                build_prior_history(&g.runs, &g.live_text, thread_id);
            let switched_from = g.pending_handoffs.remove(thread_id);

            let prev_thread = g.threads[thread_idx].clone();
            let thread = &mut g.threads[thread_idx];
            if thread.title == "New Thread" {
                thread.title = truncate_title(prompt);
            }
            thread.status = ThreadStatus::Running;
            thread.unread = false;
            thread.updated_at_ms = now;
            let resume_session_id = thread.driver_sessions.get(&thread.driver).cloned();

            let worktree_root = thread
                .worktree_path
                .as_deref()
                .map_or_else(|| PathBuf::from(&project.root_path), PathBuf::from);
            let interaction_mode = launch_opts
                .interaction_mode
                .unwrap_or(thread.interaction_mode);
            let reasoning_effort = launch_opts
                .reasoning_effort
                .unwrap_or(thread.reasoning_effort);
            let run = AgentRun {
                id: allocate_id("run"),
                thread_id: thread.id.clone(),
                driver: thread.driver,
                model: thread.model.clone(),
                interaction_mode,
                reasoning_effort,
                status: RunStatus::Running,
                prompt: prompt.to_owned(),
                error_message: None,
                input_tokens: 0,
                output_tokens: 0,
                started_at_ms: now,
                finished_at_ms: None,
            };

            let write_ops = vec![
                WriteOp::AgentThreadPut(thread_to_row(thread)),
                WriteOp::AgentRunPut(run_to_row(&run)),
            ];
            let base_commit = thread.base_commit.clone();
            let policy = if interaction_mode == InteractionMode::Plan {
                ApprovalPolicy::ReadOnly
            } else {
                thread.approval_policy
            };
            let stop = Arc::new(RunStop::new());
            let gate = Arc::new(ApprovalGate::new());
            let secret_gate = Arc::new(SecretGate::new());

            // Reserve `active_runs` atomically before dropping lock so concurrent `run_start`
            // cannot bypass `max_concurrent_runs` and fast worker exits never leave zombies.
            g.active_runs.insert(
                run.id.clone(),
                super::ActiveRunHandle {
                    thread_id: run.thread_id.clone(),
                    is_automation: launch_opts.is_automation,
                    origin_peer_env_id: launch_opts.origin_peer_env_id.clone(),
                    stop: Arc::clone(&stop),
                    gate: Arc::clone(&gate),
                    secret_gate: Arc::clone(&secret_gate),
                    worker: None,
                },
            );
            g.runs.push(run.clone());
            let mcp_overrides: Vec<_> = g
                .mcp_overrides
                .iter()
                .filter(|o| o.project_id == project.id)
                .cloned()
                .collect();
            let mcp_trusts: Vec<_> = g
                .mcp_trusts
                .iter()
                .filter(|t| t.project_id == project.id)
                .cloned()
                .collect();

            let launch = RunLaunch {
                run,
                project_id: project.id,
                project_root: PathBuf::from(&project.root_path),
                worktree_root,
                data_dir: self.data_dir.clone(),
                base_commit,
                policy,
                interaction_mode,
                reasoning_effort,
                is_automation: launch_opts.is_automation,
                origin_peer_env_id: launch_opts.origin_peer_env_id,
                provider_override: launch_opts.provider_override,
                resume_session_id,
                prior_history,
                handoff_turns,
                switched_from,
                mcp_write_enabled: project.mcp_write_enabled,
                mcp_overrides,
                mcp_trusts,
                thread_mcp_pinned: launch_opts.thread_mcp_pinned,
                thread_mcp_disabled: launch_opts.thread_mcp_disabled,
                settings: g.settings.clone(),
                stop,
                gate,
            };
            (
                launch,
                g.writer.clone(),
                g.shared.clone(),
                g.ai.clone(),
                g.mcp.clone(),
                write_ops,
                prev_thread,
            )
        };

        let run_copy = launch.run.clone();
        if let Err(err) = commit_ops(writer, write_ops) {
            self.rollback_failed_run_start(&run_copy.id, prev_thread, launch.switched_from);
            return Err(err);
        }
        if let Err(err) = spawn_run_worker(
            Arc::downgrade(self),
            &self.inner,
            &self.clock,
            ai,
            mcp,
            launch,
        ) {
            self.rollback_failed_run_start(&run_copy.id, prev_thread, None);
            return Err(err);
        }
        emit_agents_changed_force(shared.as_ref());
        Ok(run_copy)
    }

    fn rollback_failed_run_start(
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

    pub(super) fn op_run_cancel(&self, v: &JsonValue) -> Result<String, Error> {
        let run_id = opt_str(v, "run_id");
        let thread_id = opt_str(v, "thread_id");
        let cascade = v
            .get("cascade_children")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        if cascade && let Some(tid) = thread_id {
            let count = self.cancel_thread_tree(tid);
            return to_json(&json!({ "ok": count > 0, "cancelled_runs": count }));
        }
        if let Some(res) = self.try_remote_run_cancel(run_id, thread_id) {
            return res;
        }
        let target = {
            let g = lock(&self.inner);
            if let Some(rid) = run_id {
                g.active_runs.get(rid).map(|h| {
                    (
                        rid.to_owned(),
                        Arc::clone(&h.stop),
                        Arc::clone(&h.gate),
                        Arc::clone(&h.secret_gate),
                    )
                })
            } else if let Some(tid) = thread_id {
                g.active_runs
                    .iter()
                    .find(|(_, h)| h.thread_id == tid)
                    .map(|(rid, h)| {
                        (
                            rid.clone(),
                            Arc::clone(&h.stop),
                            Arc::clone(&h.gate),
                            Arc::clone(&h.secret_gate),
                        )
                    })
            } else {
                return Err(Error::InvalidArgument {
                    what: "run_id or thread_id",
                });
            }
        };
        if let Some((rid, stop, gate, secret_gate)) = target {
            stop.stop();
            gate.cancel_all();
            secret_gate.cancel_all();
            to_json(&json!({ "ok": true, "run_id": rid }))
        } else {
            to_json(&json!({ "ok": false }))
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

    fn load_persisted_events_for_runs(&self, runs: &[AgentRun]) -> JsonValue {
        let Ok(reader) = flash_store::open_reader(&crate::core::db_dir(&self.data_dir)) else {
            return json!({});
        };
        let mut map = serde_json::Map::new();
        for run in runs {
            if let Ok(rows) = reader.load_agent_events(&run.id) {
                let parsed: Vec<AgentEvent> = rows
                    .iter()
                    .filter_map(|r| serde_json::from_str::<AgentEvent>(&r.payload_json).ok())
                    .collect();
                map.insert(run.id.clone(), json!(parsed));
            }
        }
        JsonValue::Object(map)
    }
}
