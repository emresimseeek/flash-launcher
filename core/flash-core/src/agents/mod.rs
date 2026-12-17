//! Core-owned Flash Agents service (`AgentsService`).
//!
//! Coordinates:
//! - Persistent projects, threads, isolated git worktrees, runs, event streams, approvals, and
//!   scheduled automations stored in SQLite (`flash-store`).
//! - Zero background threads at startup; worker threads spawn only on active runs (capped by
//!   `[agents].max_concurrent_runs`) and a single lazy scheduler thread spawns only when `>= 1`
//!   automations are enabled.
//! - Real-time `AgentPresenceSummary` for macOS Menu Bar / opt-in HUD and Windows Island / Top Bar.
//! - Redacted state snapshots and bounded clean shutdown.

mod convert;
mod ops;
mod pr_ops;
mod runner;
mod sparks_ops;
#[cfg(test)]
mod tests;
mod workspace_ops;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use flash_agents::{
    AgentApproval, AgentAutomation, AgentEvent, AgentPresenceSummary, AgentProject, AgentRun,
    AgentThread, ApprovalDecision, ApprovalGate, AutomationScheduler, DriverKind,
    ProjectMcpOverride, ProjectMcpTrust, RunStatus, SecretGate, ThreadStatus, compute_presence,
    evaluate_due_schedule,
};
use flash_plugin_host::program::RunStop;
use flash_store::{
    AgentApprovalRow, AgentAutomationRow, AgentProjectMcpOverrideRow, AgentProjectMcpTrustRow,
    AgentProjectRow, AgentRunRow, AgentThreadRow, WriteOp,
};
use serde_json::{Value as JsonValue, json};
use tracing::warn;

use crate::ai::AiService;
use crate::clock::CoreClock;
use crate::core::mcp::McpService;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{AgentsSettings, SettingsSnapshot};
use crate::sync::lock;
use crate::writer::WriterHandle;

use self::convert::{
    approval_from_row, automation_from_row, automation_to_row, mcp_override_from_row,
    mcp_trust_from_row, project_from_row, run_from_row, run_to_row, thread_from_row, thread_to_row,
    to_json,
};
use self::ops::StartRunOptions;

const DELTA_EMIT_COALESCE_MS: u64 = 30;
const AUTOMATION_GRACE_WINDOW_MS: i64 = 15 * 60 * 1_000;
const SHUTDOWN_JOIN_CAP: Duration = Duration::from_millis(1_800);

pub(super) struct ActiveRunHandle {
    pub(super) thread_id: String,
    pub(super) is_automation: bool,
    pub(super) stop: Arc<RunStop>,
    pub(super) gate: Arc<ApprovalGate>,
    pub(super) secret_gate: Arc<SecretGate>,
    pub(super) worker: Option<JoinHandle<()>>,
}

pub(super) struct AgentsInner {
    pub(super) host_enabled: bool,
    pub(super) shutting_down: bool,
    pub(super) settings: AgentsSettings,
    pub(super) writer: Option<WriterHandle>,
    pub(super) shared: Option<Arc<Shared>>,
    pub(super) ai: Option<Arc<AiService>>,
    pub(super) mcp: Option<Arc<McpService>>,
    pub(super) projects: Vec<AgentProject>,
    pub(super) threads: Vec<AgentThread>,
    pub(super) runs: Vec<AgentRun>,
    pub(super) approvals: Vec<AgentApproval>,
    pub(super) automations: Vec<AgentAutomation>,
    pub(super) mcp_overrides: Vec<ProjectMcpOverride>,
    pub(super) mcp_trusts: Vec<ProjectMcpTrust>,
    pub(super) active_runs: HashMap<String, ActiveRunHandle>,
    pub(super) live_events: HashMap<String, Vec<AgentEvent>>,
    pub(super) live_text: HashMap<String, String>,
    pub(super) pending_handoffs: HashMap<String, DriverKind>,
}

/// Core-owned Flash Agents orchestrator service.
pub struct AgentsService {
    pub(super) data_dir: PathBuf,
    pub(super) clock: Arc<CoreClock>,
    pub(super) inner: Arc<Mutex<AgentsInner>>,
    scheduler: Arc<AutomationScheduler>,
}

impl AgentsService {
    /// Creates an idle `AgentsService` with zero background threads started.
    #[must_use]
    pub fn new(data_dir: PathBuf, clock: Arc<CoreClock>) -> Self {
        Self {
            data_dir,
            clock,
            inner: Arc::new(Mutex::new(AgentsInner {
                host_enabled: true,
                shutting_down: false,
                settings: AgentsSettings::default(),
                writer: None,
                shared: None,
                ai: None,
                mcp: None,
                projects: Vec::new(),
                threads: Vec::new(),
                runs: Vec::new(),
                approvals: Vec::new(),
                automations: Vec::new(),
                mcp_overrides: Vec::new(),
                mcp_trusts: Vec::new(),
                active_runs: HashMap::new(),
                live_events: HashMap::new(),
                live_text: HashMap::new(),
                pending_handoffs: HashMap::new(),
            })),
            scheduler: Arc::new(AutomationScheduler::new()),
        }
    }

    /// Attaches persistence, search notice bus, AI/MCP bridges, settings, and loaded rows.
    ///
    /// Also reconciles any interrupted runs left behind from a prior crash/unclean exit and
    /// schedules one background prune of archived events older than `[agents].retention_days`.
    #[expect(
        clippy::too_many_arguments,
        reason = "single startup wiring entry point called once from Core::start_threads"
    )]
    pub(crate) fn attach(
        self: &Arc<Self>,
        writer: WriterHandle,
        shared: Arc<Shared>,
        ai: Arc<AiService>,
        mcp: Arc<McpService>,
        host_enabled: bool,
        mut settings: AgentsSettings,
        projects: Vec<AgentProjectRow>,
        threads: Vec<AgentThreadRow>,
        runs: Vec<AgentRunRow>,
        approvals: Vec<AgentApprovalRow>,
        automations: Vec<AgentAutomationRow>,
        mcp_overrides: Vec<AgentProjectMcpOverrideRow>,
        mcp_trusts: Vec<AgentProjectMcpTrustRow>,
    ) {
        settings.enabled &= host_enabled;
        let now_ms = self.clock.now_ms();
        let retention_ms = i64::from(settings.retention_days).saturating_mul(86_400_000);
        let cutoff_ms = now_ms.saturating_sub(retention_ms);

        let mut startup_ops = Vec::new();
        let writer_for_startup = writer.clone();
        {
            let mut g = lock(&self.inner);
            g.host_enabled = host_enabled;
            g.shutting_down = false;
            g.writer = Some(writer);
            g.shared = Some(shared);
            g.ai = Some(ai);
            g.mcp = Some(mcp);
            g.settings = settings;
            g.projects = projects.into_iter().map(project_from_row).collect();
            g.threads = threads.into_iter().map(thread_from_row).collect();
            g.runs = runs.into_iter().map(run_from_row).collect();
            g.approvals = approvals.into_iter().map(approval_from_row).collect();
            g.automations = automations
                .into_iter()
                .filter_map(automation_from_row)
                .collect();
            g.mcp_overrides = mcp_overrides
                .into_iter()
                .map(mcp_override_from_row)
                .collect();
            g.mcp_trusts = mcp_trusts.into_iter().map(mcp_trust_from_row).collect();

            if g.threads.iter().any(|t| t.archived) {
                startup_ops.push(WriteOp::AgentEventsPruneArchived { cutoff_ms });
            }

            if g.threads.iter().any(|t| t.archived) {
                startup_ops.push(WriteOp::AgentEventsPruneArchived { cutoff_ms });
            }

            // Reconcile any runs/approvals/threads left non-terminal from an unclean prior exit.
            for run in &mut g.runs {
                if !run.status.is_terminal() {
                    run.status = RunStatus::Interrupted;
                    run.finished_at_ms = Some(now_ms);
                    startup_ops.push(WriteOp::AgentRunPut(run_to_row(run)));
                }
            }
            for approval in &mut g.approvals {
                if approval.decision == ApprovalDecision::Pending {
                    approval.decision = ApprovalDecision::Cancelled;
                    approval.resolved_at_ms = Some(now_ms);
                    startup_ops.push(WriteOp::AgentApprovalResolve {
                        id: approval.id.clone(),
                        decision: ApprovalDecision::Cancelled.as_str().to_owned(),
                        resolved_at: now_ms,
                    });
                }
            }
            for thread in &mut g.threads {
                if matches!(
                    thread.status,
                    ThreadStatus::Running | ThreadStatus::WaitingApproval
                ) {
                    thread.status = ThreadStatus::Idle;
                    thread.updated_at_ms = now_ms;
                    startup_ops.push(WriteOp::AgentThreadPut(thread_to_row(thread)));
                }
            }
        }

        for op in startup_ops {
            writer_for_startup.send(op);
        }
        self.sync_scheduler();
    }

    /// Reacts to live `[agents]` settings changes.
    pub fn on_settings_changed(self: &Arc<Self>, snap: &SettingsSnapshot) {
        let shared = {
            let mut g = lock(&self.inner);
            let mut next = AgentsSettings::from_snapshot(snap);
            next.enabled &= g.host_enabled;
            g.settings = next;
            g.shared.clone()
        };
        self.sync_scheduler();
        emit_agents_changed_force(shared.as_ref());
    }

    /// Returns the path-free, secret-free live ambient presence summary for Island / Top Bar /
    /// macOS Menu Bar and opt-in HUD pill.
    #[must_use]
    pub fn presence_summary(&self) -> AgentPresenceSummary {
        let g = lock(&self.inner);
        compute_presence(&g.threads, &g.approvals)
    }

    /// Returns a redacted top-level JSON snapshot for the Agents workspace, inbox, and ambient
    /// surfaces (never contains API keys, raw session tokens, or full event logs).
    pub fn state_json(&self) -> Result<String, Error> {
        let scheduler_running = self.scheduler.is_running();
        let g = lock(&self.inner);
        let presence = compute_presence(&g.threads, &g.approvals);
        let mut inbox_threads: Vec<&AgentThread> =
            g.threads.iter().filter(|t| !t.archived).collect();
        inbox_threads.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.unread.cmp(&a.unread))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });
        // Redact `driver_sessions` so raw external session tokens never cross the state snapshot.
        let inbox: Vec<JsonValue> = inbox_threads
            .into_iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "project_id": t.project_id,
                    "parent_thread_id": t.parent_thread_id,
                    "environment_id": t.environment_id,
                    "role": t.role,
                    "title": t.title,
                    "status": t.status,
                    "driver": t.driver,
                    "model": t.model,
                    "interaction_mode": t.interaction_mode,
                    "reasoning_effort": t.reasoning_effort,
                    "worktree_mode": t.worktree_mode,
                    "approval_policy": t.approval_policy,
                    "worktree_path": t.worktree_path,
                    "branch_name": t.branch_name,
                    "base_commit": t.base_commit,
                    "has_session": !t.driver_sessions.is_empty(),
                    "linked_pr_url": t.linked_pr_url,
                    "pr_watch_enabled": t.pr_watch_enabled,
                    "pr_last_state_json": t.pr_last_state_json,
                    "unread": t.unread,
                    "pinned": t.pinned,
                    "archived": t.archived,
                    "created_at_ms": t.created_at_ms,
                    "updated_at_ms": t.updated_at_ms,
                })
            })
            .collect();
        let pending_approvals: Vec<&AgentApproval> = g
            .approvals
            .iter()
            .filter(|a| a.decision == ApprovalDecision::Pending)
            .collect();
        let active_run_ids: Vec<&String> = g.active_runs.keys().collect();
        let projects_redacted: Vec<JsonValue> = g
            .projects
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "root_path": p.root_path,
                    "default_branch": p.default_branch,
                    "worktree_mode": p.worktree_mode,
                    "approval_policy": p.approval_policy,
                    "default_driver": p.default_driver,
                    "default_model": p.default_model,
                    "mcp_write_enabled": p.mcp_write_enabled,
                    "environment_id": p.environment_id,
                    "created_at_ms": p.created_at_ms,
                    "updated_at_ms": p.updated_at_ms,
                })
            })
            .collect();

        to_json(&json!({
            "enabled": g.settings.enabled,
            "settings": g.settings,
            "presence": presence,
            "projects": projects_redacted,
            "inbox": inbox,
            "pending_approvals": pending_approvals,
            "active_run_ids": active_run_ids,
            "automations": g.automations,
            "counts": {
                "projects": g.projects.len(),
                "threads": g.threads.iter().filter(|t| !t.archived).count(),
                "archived_threads": g.threads.iter().filter(|t| t.archived).count(),
                "active_runs": g.active_runs.len(),
                "pending_approvals": pending_approvals.len(),
                "enabled_automations": g.automations.iter().filter(|a| a.enabled && a.next_run_at_ms.is_some()).count(),
            },
            "scheduler_running": scheduler_running,
        }))
    }

    /// Dispatches one JSON-encoded Agents command (`{"op": "..."}`) and returns its UTF-8 JSON
    /// reply.
    pub fn handle_command_json(&self, raw: &str) -> Result<String, Error> {
        let v: JsonValue = serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
            what: "agents command json",
        })?;
        let op = v
            .get("op")
            .and_then(JsonValue::as_str)
            .ok_or(Error::InvalidArgument { what: "op" })?;

        match op {
            "state" => self.state_json(),
            "presence_get" => self.op_presence_get(),
            "driver_status" => self.op_driver_status(),

            "project_list" => self.op_project_list(),
            "project_add" => self.op_project_add(&v),
            "project_update" => self.op_project_update(&v),
            "project_remove" => self.op_project_remove(&v),
            "project_memory_get" => self.op_project_memory_get(&v),
            "project_memory_save" => self.op_project_memory_save(&v),
            "project_mcp_status" => self.op_project_mcp_status(&v),
            "project_mcp_override" => self.op_project_mcp_override(&v),
            "project_mcp_trust_approve" => self.op_project_mcp_trust_approve(&v),
            "project_mcp_trust_revoke" => self.op_project_mcp_trust_revoke(&v),

            "thread_list" | "thread_inbox" => self.op_thread_list(&v),
            "thread_get" => self.op_thread_get(&v),
            "thread_create" => self.op_thread_create(&v),
            "thread_update" => self.op_thread_update(&v),
            "thread_switch_driver" => self.op_thread_switch_driver(&v),
            "thread_delete" => self.op_thread_delete(&v),
            "thread_promote_from_chat" => self.op_thread_promote_from_chat(&v),
            "thread_delegate" => self.op_thread_delegate(&v),
            "thread_children" => self.op_thread_children(&v),
            "child_cancel" => self.op_child_cancel(&v),
            "thread_link_pr" => self.op_thread_link_pr(&v),
            "thread_watch_pr" => self.op_thread_watch_pr(&v),
            "pr_status" => self.op_pr_status(&v),
            "pr_create" => self.op_pr_create(&v),

            "run_start" => self.op_run_start(&v),
            "run_cancel" => self.op_run_cancel(&v),
            "run_multi_review" => self.op_run_multi_review(&v),
            "approval_decide" => self.op_approval_decide(&v),
            "secret_submit" => self.op_secret_submit(&v),
            "secret_deny" => self.op_secret_deny(&v),

            "diff_summary" => self.op_diff_summary(&v),
            "diff_file" => self.op_diff_file(&v),
            "worktree_commit" => self.op_worktree_commit(&v),
            "worktree_discard" => self.op_worktree_discard(&v),
            "worktree_apply_patch_check" => self.op_worktree_apply_patch_check(&v),

            "skills_list" => self.op_skills_list(&v),
            "skill_get" => self.op_skill_get(&v),

            "automation_list" => self.op_automation_list(),
            "automation_save" => self.op_automation_save(&v),
            "automation_toggle" => self.op_automation_toggle(&v),
            "automation_delete" => self.op_automation_delete(&v),
            "automation_run_now" => self.op_automation_run_now(&v),

            _ => Err(Error::InvalidArgument {
                what: "unknown agents command op",
            }),
        }
    }

    /// Lists summary records for `/s/flash` MCP `flash_agents_projects_list`.
    #[must_use]
    pub(crate) fn mcp_projects_summary(&self, limit: usize) -> Vec<JsonValue> {
        lock(&self.inner)
            .projects
            .iter()
            .take(limit)
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "default_branch": p.default_branch,
                    "worktree_mode": p.worktree_mode,
                    "default_driver": p.default_driver,
                    "updated_at_ms": p.updated_at_ms,
                })
            })
            .collect()
    }

    /// Lists thread summaries for `/s/flash` MCP `flash_agents_threads_list`.
    #[must_use]
    pub(crate) fn mcp_threads_summary(
        &self,
        project_id: Option<&str>,
        limit: usize,
    ) -> Vec<JsonValue> {
        let g = lock(&self.inner);
        g.threads
            .iter()
            .filter(|t| !t.archived && project_id.is_none_or(|p| t.project_id == p))
            .take(limit)
            .map(|t| {
                json!({
                    "id": t.id,
                    "project_id": t.project_id,
                    "title": t.title,
                    "status": t.status,
                    "driver": t.driver,
                    "unread": t.unread,
                    "pinned": t.pinned,
                    "updated_at_ms": t.updated_at_ms,
                })
            })
            .collect()
    }

    /// Returns one thread's concise summary for `/s/flash` MCP `flash_agents_thread_summary`.
    pub(crate) fn mcp_thread_summary(&self, thread_id: &str) -> Result<JsonValue, Error> {
        let g = lock(&self.inner);
        let thread = g
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .ok_or(Error::NotFound {
                what: "agent thread",
            })?;
        let latest_run = g
            .runs
            .iter()
            .filter(|r| r.thread_id == thread_id)
            .max_by_key(|r| r.started_at_ms);
        let latest_reply = latest_run
            .and_then(|r| g.live_text.get(&r.id))
            .map_or_default(|s| s.chars().take(1200).collect::<String>());
        Ok(json!({
            "id": thread.id,
            "project_id": thread.project_id,
            "title": thread.title,
            "status": thread.status,
            "driver": thread.driver,
            "model": thread.model,
            "unread": thread.unread,
            "latest_run_status": latest_run.map(|r| r.status),
            "latest_reply_excerpt": latest_reply,
        }))
    }

    /// Starts a new thread & run from `/s/flash` MCP `flash_agents_thread_start` (write-gated).
    pub(crate) fn mcp_start_thread(
        &self,
        project_id: &str,
        prompt: &str,
    ) -> Result<JsonValue, Error> {
        self.ensure_run_capacity()?;
        let created_raw = self.op_thread_create(&json!({ "project_id": project_id }))?;
        let created: JsonValue = serde_json::from_str(&created_raw).unwrap_or_default();
        let thread_id = created
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
            .ok_or(Error::Internal {
                message: "creating agent thread".to_owned(),
            })?;
        let run = match self.start_run_internal(thread_id, prompt, StartRunOptions::default()) {
            Ok(r) => r,
            Err(err) => {
                let _ = self.op_thread_delete(&json!({ "thread_id": thread_id, "force": true }));
                return Err(err);
            }
        };
        Ok(json!({
            "thread_id": thread_id,
            "run_id": run.id,
            "status": run.status,
        }))
    }

    /// Spawns a child subagent thread via `/s/flash` MCP `flash_agents_delegate_task`.
    ///
    /// Strips any caller-supplied `approval_policy` and forces non-escalating delegation so an
    /// external agent cannot self-escalate to `FullAccess` over MCP.
    pub(crate) fn mcp_delegate_task(&self, args: &JsonValue) -> Result<JsonValue, Error> {
        let mut sanitized = args.clone();
        if let Some(obj) = sanitized.as_object_mut() {
            obj.remove("approval_policy");
            obj.insert("_from_mcp".to_owned(), JsonValue::Bool(true));
        }
        let raw = self.op_thread_delegate(&sanitized)?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing delegate_task response".to_owned(),
        })
    }

    /// Lists direct children of a thread via `/s/flash` MCP `flash_agents_child_list`.
    pub(crate) fn mcp_child_list(&self, parent_thread_id: &str) -> Result<JsonValue, Error> {
        let raw = self.op_thread_children(&json!({ "parent_thread_id": parent_thread_id }))?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing child_list response".to_owned(),
        })
    }

    /// Cancels a child thread tree via `/s/flash` MCP `flash_agents_child_cancel`.
    pub(crate) fn mcp_child_cancel(&self, child_thread_id: &str) -> Result<JsonValue, Error> {
        let raw = self.op_child_cancel(&json!({ "child_thread_id": child_thread_id }))?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing child_cancel response".to_owned(),
        })
    }

    pub(super) fn ensure_run_capacity(&self) -> Result<(), Error> {
        self.ensure_run_capacity_for(1)
    }

    pub(super) fn ensure_run_capacity_for(&self, needed: usize) -> Result<(), Error> {
        let g = lock(&self.inner);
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
        if g.active_runs.len().saturating_add(needed) > g.settings.max_concurrent_runs {
            return Err(Error::InvalidArgument {
                what: "max_concurrent_runs reached",
            });
        }
        Ok(())
    }

    /// Cancels all active runs, approval gates, and the lazy scheduler during Core shutdown,
    /// waiting up to a bounded cap for active workers to exit.
    pub fn shutdown(&self) {
        self.scheduler.shutdown();
        let handles: Vec<ActiveRunHandle> = {
            let mut g = lock(&self.inner);
            g.shutting_down = true;
            g.active_runs.drain().map(|(_, h)| h).collect()
        };
        for handle in &handles {
            handle.stop.stop();
            handle.gate.cancel_all();
            handle.secret_gate.cancel_all();
        }
        let deadline = Instant::now() + SHUTDOWN_JOIN_CAP;
        for mut handle in handles {
            if let Some(worker) = handle.worker.take() {
                while !worker.is_finished() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if worker.is_finished() {
                    let _ = worker.join();
                } else {
                    warn!(
                        target: "flash::agents",
                        thread_id = %handle.thread_id,
                        "agent worker did not exit within shutdown cap; detaching"
                    );
                }
            }
        }
    }

    /// Synchronizes the lazy `AutomationScheduler` thread with the current enabled automation
    /// count (`0` enabled -> `0` background threads).
    pub(super) fn sync_scheduler(&self) {
        let enabled_count = {
            let g = lock(&self.inner);
            if g.settings.enabled && !g.shutting_down {
                g.automations
                    .iter()
                    .filter(|a| a.enabled && a.next_run_at_ms.is_some())
                    .count()
            } else {
                0
            }
        };
        let weak_inner = Arc::downgrade(&self.inner);
        let clock = Arc::clone(&self.clock);
        let data_dir = self.data_dir.clone();
        self.scheduler.sync_enabled(enabled_count, move || {
            let inner = weak_inner.upgrade()?;
            scheduler_tick(&inner, &clock, &data_dir)
        });
    }

    /// Fires one automation immediately, creating a dedicated thread and starting an automation-
    /// constrained run (`FullAccess` forbidden).
    pub(super) fn fire_automation_by_id(&self, id: &str) -> Result<(String, AgentRun), Error> {
        let now = self.clock.now_ms();
        let auto = {
            let g = lock(&self.inner);
            g.automations
                .iter()
                .find(|a| a.id == id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent automation",
                })?
        };
        self.ensure_run_capacity()?;
        let created_raw = self.op_thread_create(&json!({
            "project_id": auto.project_id,
            "title": auto.name,
            "driver": auto.driver.as_str(),
            "model": auto.model,
            "approval_policy": auto.approval_policy.as_str(),
        }))?;
        let created: JsonValue = serde_json::from_str(&created_raw).unwrap_or_default();
        let thread_id = created
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
            .ok_or(Error::Internal {
                message: "creating automation thread".to_owned(),
            })?
            .to_owned();
        let run = match self.start_run_internal(
            &thread_id,
            &auto.prompt,
            StartRunOptions {
                is_automation: true,
                ..StartRunOptions::default()
            },
        ) {
            Ok(r) => r,
            Err(err) => {
                let _ = self.op_thread_delete(&json!({ "thread_id": thread_id, "force": true }));
                return Err(err);
            }
        };

        let (writer, updated_auto) = {
            let mut g = lock(&self.inner);
            let updated = g.automations.iter_mut().find(|a| a.id == id).map(|slot| {
                slot.last_run_at_ms = Some(now);
                slot.last_thread_id = Some(thread_id.clone());
                slot.updated_at_ms = now;
                slot.clone()
            });
            (g.writer.clone(), updated)
        };
        if let Some(a) = updated_auto
            && let Ok(row) = automation_to_row(&a)
        {
            let _ = commit_op(writer, WriteOp::AgentAutomationPut(row));
        }
        Ok((thread_id, run))
    }
}

fn scheduler_tick(
    inner: &Arc<Mutex<AgentsInner>>,
    clock: &Arc<CoreClock>,
    data_dir: &Path,
) -> Option<Duration> {
    let now_ms = clock.now_ms();
    let (due_ids, next_wait, ops, writer) = {
        let mut g = lock(inner);
        if !g.settings.enabled {
            return None;
        }
        let mut any_enabled = false;
        let mut min_next_ms: Option<i64> = None;
        let mut due_ids = Vec::new();
        let mut ops = Vec::new();

        for auto in &mut g.automations {
            if !auto.enabled {
                continue;
            }
            let Some(scheduled) = auto.next_run_at_ms else {
                continue;
            };
            if scheduled <= now_ms {
                if let Ok((should_fire, next_after)) = evaluate_due_schedule(
                    &auto.schedule,
                    scheduled,
                    now_ms,
                    auto.miss_policy,
                    AUTOMATION_GRACE_WINDOW_MS,
                ) {
                    auto.next_run_at_ms = next_after;
                    if next_after.is_none() {
                        auto.enabled = false;
                    }
                    auto.updated_at_ms = now_ms;
                    if let Ok(row) = automation_to_row(auto) {
                        ops.push(WriteOp::AgentAutomationPut(row));
                    }
                    if should_fire {
                        due_ids.push((
                            auto.id.clone(),
                            auto.project_id.clone(),
                            auto.name.clone(),
                            auto.prompt.clone(),
                            auto.driver,
                            auto.model.clone(),
                            auto.approval_policy,
                        ));
                    }
                    if let Some(n) = next_after {
                        any_enabled = true;
                        min_next_ms = Some(min_next_ms.map_or(n, |cur| cur.min(n)));
                    }
                }
            } else {
                any_enabled = true;
                min_next_ms = Some(min_next_ms.map_or(scheduled, |cur| cur.min(scheduled)));
            }
        }
        let next_wait = any_enabled.then(|| {
            min_next_ms.map_or(Duration::from_secs(60), |target| {
                let delta = target.saturating_sub(now_ms).max(100);
                Duration::from_millis(u64::try_from(delta).unwrap_or(60_000))
            })
        });
        (due_ids, next_wait, ops, g.writer.clone())
    };

    if let Some(w) = writer {
        for op in ops {
            w.send(op);
        }
    }

    // Trigger due automations cleanly through a short-lived facade sharing `inner`.
    if !due_ids.is_empty() {
        let facade = AgentsService {
            data_dir: data_dir.to_path_buf(),
            clock: Arc::clone(clock),
            inner: Arc::clone(inner),
            scheduler: Arc::new(AutomationScheduler::new()),
        };
        for (auto_id, ..) in due_ids {
            if let Err(err) = facade.fire_automation_by_id(&auto_id) {
                warn!(
                    target: "flash::agents",
                    automation_id = %auto_id,
                    kind = ?err.kind(),
                    "scheduled automation failed to start"
                );
            }
        }
    }
    next_wait
}

pub(super) fn emit_agents_changed_force(shared: Option<&Arc<Shared>>) {
    if let Some(s) = shared {
        s.post(Notice::AgentsChanged);
    }
}

pub(super) fn emit_agents_changed_throttled(
    shared: Option<&Arc<Shared>>,
    last_emit_ms: &AtomicU64,
    now_ms: u64,
) {
    let prev = last_emit_ms.load(Ordering::Acquire);
    if now_ms.saturating_sub(prev) >= DELTA_EMIT_COALESCE_MS
        && last_emit_ms
            .compare_exchange(prev, now_ms, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        emit_agents_changed_force(shared);
    }
}

pub(super) fn commit_op(writer: Option<WriterHandle>, op: WriteOp) -> Result<(), Error> {
    if let Some(w) = writer {
        w.commit(vec![op])?;
    }
    Ok(())
}

pub(super) fn commit_ops(writer: Option<WriterHandle>, ops: Vec<WriteOp>) -> Result<(), Error> {
    if let Some(w) = writer
        && !ops.is_empty()
    {
        w.commit(ops)?;
    }
    Ok(())
}
