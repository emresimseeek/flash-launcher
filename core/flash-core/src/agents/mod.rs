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

mod artifact_ops;
mod convert;
mod mcp_helpers;
mod ops;
#[cfg(test)]
mod parity_tests;
mod pr_ops;
mod pr_watcher;
mod preview_ops;
mod remote_connect;
mod remote_host;
mod remote_host_connect;
mod remote_keys;
mod remote_ops;
mod remote_proxy;
mod remote_sync;
#[cfg(test)]
mod remote_tests;
mod runner;
mod sparks_ops;
#[cfg(test)]
mod tests;
mod workspace_ops;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use flash_agents::remote::{
    PairingClientPending, RemoteSparksServer, RemoteSseSubscriber, RemoteTransportKind,
};
use flash_agents::{
    AgentApproval, AgentAutomation, AgentEnvironment, AgentEvent, AgentPresenceSummary,
    AgentProject, AgentProjectLink, AgentRun, AgentThread, ApprovalDecision, ApprovalGate,
    AutomationScheduler, DEFAULT_ENVIRONMENT_ID, DriverKind, ProjectMcpOverride, ProjectMcpTrust,
    RunStatus, SecretGate, ThreadStatus, compute_presence, evaluate_due_schedule,
};
use flash_plugin_host::program::RunStop;
use flash_store::{
    AgentApprovalRow, AgentAutomationRow, AgentEnvironmentRow, AgentProjectLinkRow,
    AgentProjectMcpOverrideRow, AgentProjectMcpTrustRow, AgentProjectRow, AgentRemoteOutboxRow,
    AgentRemotePendingOpRow, AgentRemoteWriteOp, AgentRunRow, AgentThreadRow, WriteOp,
};
use serde_json::{Value as JsonValue, json};
use tracing::warn;

use crate::ai::AiService;
use crate::clock::CoreClock;
use crate::cloud::HostServices;
use crate::cloud::gated_host::GatedHost;
use crate::core::mcp::McpService;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{AgentsSettings, SettingsSnapshot};
use crate::sync::lock;
use crate::writer::WriterHandle;

use self::convert::{
    approval_from_row, automation_from_row, automation_to_row, environment_from_row,
    mcp_override_from_row, mcp_trust_from_row, project_from_row, project_link_from_row,
    run_from_row, run_to_row, thread_from_row, thread_to_row, to_json,
};
use self::ops::StartRunOptions;
use self::remote_keys::RemoteKeyStore;
use self::remote_sync::CachedPeerClient;

const DELTA_EMIT_COALESCE_MS: u64 = 30;
const AUTOMATION_GRACE_WINDOW_MS: i64 = 15 * 60 * 1_000;
const SHUTDOWN_JOIN_CAP: Duration = Duration::from_millis(1_800);

pub(super) struct PendingClientPairEntry {
    pub(super) endpoint_url: String,
    pub(super) transport: RemoteTransportKind,
    pub(super) label_override: Option<String>,
    pub(super) pending: PairingClientPending,
}

pub(super) struct ActiveRunHandle {
    pub(super) thread_id: String,
    pub(super) is_automation: bool,
    pub(super) origin_peer_env_id: Option<String>,
    pub(super) stop: Arc<RunStop>,
    pub(super) gate: Arc<ApprovalGate>,
    pub(super) secret_gate: Arc<SecretGate>,
    pub(super) worker: Option<JoinHandle<()>>,
}

pub(super) struct AgentsInner {
    pub(super) host_enabled: bool,
    pub(super) shutting_down: bool,
    pub(super) default_share_local_sessions: bool,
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
    pub(super) environments: Vec<AgentEnvironment>,
    pub(super) project_links: Vec<AgentProjectLink>,
    pub(super) remote_pending_ops: Vec<AgentRemotePendingOpRow>,
    pub(super) remote_thread_owners: HashMap<String, String>,
    pub(super) tailscale_serve_url: Option<String>,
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
    pub(in crate::agents) pr_watcher: Arc<pr_watcher::PrWatcher>,
    pub(in crate::agents) preview_hub: Arc<preview_ops::BrowserPreviewHub>,
    pub(in crate::agents) artifact_store: Arc<artifact_ops::ArtifactStore>,
    pub(in crate::agents) remote_keys: RemoteKeyStore,
    pub(super) remote_server: Mutex<Option<Arc<RemoteSparksServer>>>,
    pub(in crate::agents) remote_clients: Mutex<HashMap<String, CachedPeerClient>>,
    pub(super) remote_subscribers: Mutex<HashMap<String, RemoteSseSubscriber>>,
    pub(super) pending_client_pairs: Mutex<HashMap<String, PendingClientPairEntry>>,
    pub(super) outbox_emit_lock: Mutex<()>,
    pub(super) next_outbox_seq: AtomicI64,
}

/// Loaded SQLite rows passed into [`AgentsService::attach`] at startup.
#[derive(Default)]
pub(crate) struct AgentsLoadedRows {
    pub(crate) projects: Vec<AgentProjectRow>,
    pub(crate) threads: Vec<AgentThreadRow>,
    pub(crate) runs: Vec<AgentRunRow>,
    pub(crate) approvals: Vec<AgentApprovalRow>,
    pub(crate) automations: Vec<AgentAutomationRow>,
    pub(crate) mcp_overrides: Vec<AgentProjectMcpOverrideRow>,
    pub(crate) mcp_trusts: Vec<AgentProjectMcpTrustRow>,
    pub(crate) environments: Vec<AgentEnvironmentRow>,
    pub(crate) project_links: Vec<AgentProjectLinkRow>,
    pub(crate) pending_ops: Vec<AgentRemotePendingOpRow>,
    pub(crate) max_outbox_seq: i64,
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
                default_share_local_sessions: false,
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
                environments: Vec::new(),
                project_links: Vec::new(),
                remote_pending_ops: Vec::new(),
                remote_thread_owners: HashMap::new(),
                tailscale_serve_url: None,
                active_runs: HashMap::new(),
                live_events: HashMap::new(),
                live_text: HashMap::new(),
                pending_handoffs: HashMap::new(),
            })),
            scheduler: Arc::new(AutomationScheduler::new()),
            pr_watcher: Arc::new(pr_watcher::PrWatcher::new()),
            preview_hub: Arc::new(preview_ops::BrowserPreviewHub::new()),
            artifact_store: Arc::new(artifact_ops::ArtifactStore::new()),
            remote_keys: RemoteKeyStore::new(),
            remote_server: Mutex::new(None),
            remote_clients: Mutex::new(HashMap::new()),
            remote_subscribers: Mutex::new(HashMap::new()),
            pending_client_pairs: Mutex::new(HashMap::new()),
            outbox_emit_lock: Mutex::new(()),
            next_outbox_seq: AtomicI64::new(0),
        }
    }

    /// Attaches persistence, search notice bus, AI/MCP bridges, OS keystore (`GatedHost`),
    /// settings, and loaded rows.
    ///
    /// Zero background threads spawn and zero OS keychain calls occur when no automations are
    /// enabled, no remote environments are linked, and `remote_daemon_enabled` is false.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "single startup wiring entry point called once from Core::start_threads"
    )]
    pub(crate) fn attach(
        self: &Arc<Self>,
        writer: WriterHandle,
        shared: Arc<Shared>,
        ai: Arc<AiService>,
        mcp: Arc<McpService>,
        host_services: Option<Arc<dyn HostServices>>,
        host_enabled: bool,
        mut settings: AgentsSettings,
        loaded: AgentsLoadedRows,
    ) {
        settings.enabled &= host_enabled;
        self.remote_keys
            .attach_host(host_services.map(|h| Arc::new(GatedHost::new(h))));
        self.next_outbox_seq
            .store(loaded.max_outbox_seq, Ordering::Release);

        let now_ms = self.clock.now_ms();
        let retention_ms = i64::from(settings.retention_days).saturating_mul(86_400_000);
        let cutoff_ms = now_ms.saturating_sub(retention_ms);

        let mut startup_ops = Vec::new();
        let writer_for_startup = writer.clone();
        let (start_daemon_port, auto_connect_envs) = {
            let mut g = lock(&self.inner);
            g.host_enabled = host_enabled;
            g.shutting_down = false;
            g.writer = Some(writer);
            g.shared = Some(shared);
            g.ai = Some(ai);
            g.mcp = Some(mcp);
            g.settings = settings.clone();
            g.projects = loaded.projects.into_iter().map(project_from_row).collect();
            g.threads = loaded.threads.into_iter().map(thread_from_row).collect();
            g.runs = loaded.runs.into_iter().map(run_from_row).collect();
            g.approvals = loaded
                .approvals
                .into_iter()
                .map(approval_from_row)
                .collect();
            g.automations = loaded
                .automations
                .into_iter()
                .filter_map(automation_from_row)
                .collect();
            g.mcp_overrides = loaded
                .mcp_overrides
                .into_iter()
                .map(mcp_override_from_row)
                .collect();
            g.mcp_trusts = loaded
                .mcp_trusts
                .into_iter()
                .map(mcp_trust_from_row)
                .collect();
            g.environments = loaded
                .environments
                .into_iter()
                .map(environment_from_row)
                .collect();
            g.project_links = loaded
                .project_links
                .into_iter()
                .map(project_link_from_row)
                .collect();
            g.remote_pending_ops = loaded.pending_ops;

            // Restore persistent remote thread ownership markers (`owner:<peer_env_id>`).
            let owners: Vec<(String, String)> = g
                .threads
                .iter()
                .filter_map(|t| {
                    t.remote_thread_id
                        .as_deref()
                        .and_then(|s| s.strip_prefix("owner:"))
                        .map(|peer| (t.id.clone(), peer.to_owned()))
                })
                .collect();
            g.remote_thread_owners.clear();
            g.remote_thread_owners.extend(owners);

            if g.threads.iter().any(|t| t.archived) {
                startup_ops.push(WriteOp::AgentEventsPruneArchived { cutoff_ms });
            }

            // Reconcile any *local* runs/approvals/threads left non-terminal from an unclean prior
            // exit, skipping Coordinator-side remote proxy threads (which may still be actively
            // running or awaiting approval on the remote Host and will reconcile via SSE replay).
            let proxy_thread_ids: HashSet<String> = g
                .threads
                .iter()
                .filter(|t| t.environment_id != DEFAULT_ENVIRONMENT_ID)
                .map(|t| t.id.clone())
                .collect();
            let mut interrupted_remote: Vec<(String, String, String)> = Vec::new();
            {
                let AgentsInner {
                    runs,
                    remote_thread_owners,
                    ..
                } = &mut *g;
                for run in runs.iter_mut() {
                    if !run.status.is_terminal() && !proxy_thread_ids.contains(&run.thread_id) {
                        run.status = RunStatus::Interrupted;
                        run.finished_at_ms = Some(now_ms);
                        startup_ops.push(WriteOp::AgentRunPut(run_to_row(run)));
                        if let Some(peer) = remote_thread_owners.get(&run.thread_id) {
                            interrupted_remote.push((
                                peer.clone(),
                                run.thread_id.clone(),
                                run.id.clone(),
                            ));
                        }
                    }
                }
            }
            for (peer_id, rtid, rrid) in interrupted_remote {
                let seq = self.next_outbox_seq.fetch_add(1, Ordering::AcqRel) + 1;
                startup_ops.push(WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxInsert(
                    AgentRemoteOutboxRow {
                        seq,
                        target_peer_id: peer_id,
                        kind: "run_interrupted".to_owned(),
                        payload_json: json!({
                            "remote_thread_id": rtid,
                            "remote_run_id": rrid,
                            "status": "interrupted",
                            "summary": "Remote host restarted while run was in progress.",
                        })
                        .to_string(),
                        created_at: now_ms,
                    },
                )));
            }
            for approval in &mut g.approvals {
                if approval.decision == ApprovalDecision::Pending
                    && !proxy_thread_ids.contains(&approval.thread_id)
                {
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
                ) && !proxy_thread_ids.contains(&thread.id)
                {
                    thread.status = ThreadStatus::Idle;
                    thread.updated_at_ms = now_ms;
                    startup_ops.push(WriteOp::AgentThreadPut(thread_to_row(thread)));
                }
            }

            let daemon_port = (settings.enabled && settings.remote_daemon_enabled)
                .then_some(settings.remote_daemon_port);
            let auto_envs: Vec<String> = if settings.enabled {
                g.environments
                    .iter()
                    .filter(|e| e.auto_connect && !e.endpoint_url.trim().is_empty())
                    .map(|e| e.id.clone())
                    .collect()
            } else {
                Vec::new()
            };
            (daemon_port, auto_envs)
        };

        for op in startup_ops {
            writer_for_startup.send(op);
        }
        self.sync_scheduler();
        self.sync_pr_watcher();
        if let Some(port) = start_daemon_port {
            let _ = self.start_remote_host_daemon(port);
        }
        for env_id in auto_connect_envs {
            self.ensure_peer_subscriber(&env_id);
        }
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
        self.sync_pr_watcher();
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
    #[expect(
        clippy::too_many_lines,
        reason = "assembles unified JSON state snapshot across local and remote Sparks domains"
    )]
    pub fn state_json(&self) -> Result<String, Error> {
        let (remote_host_running, pending_pair_approvals) = {
            let guard = lock(&self.remote_server);
            if let Some(srv) = guard.as_ref() {
                (true, srv.pending_pair_approvals())
            } else {
                (false, Vec::new())
            }
        };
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
                    "remote_thread_id": t.remote_thread_id,
                    "remote_run_id": t.remote_run_id,
                    "wake_parent": t.wake_parent,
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
        let mut active_run_ids: Vec<String> = g.active_runs.keys().cloned().collect();
        for t in &g.threads {
            if t.environment_id != DEFAULT_ENVIRONMENT_ID
                && matches!(
                    t.status,
                    ThreadStatus::Running | ThreadStatus::WaitingApproval
                )
            {
                if let Some(rrid) = t.remote_run_id.as_deref()
                    && !active_run_ids.iter().any(|x| x == rrid)
                {
                    active_run_ids.push(rrid.to_owned());
                }
                if let Some(latest) = g
                    .runs
                    .iter()
                    .filter(|r| r.thread_id == t.id && !r.status.is_terminal())
                    .max_by_key(|r| r.started_at_ms)
                    && !active_run_ids.iter().any(|x| x == &latest.id)
                {
                    active_run_ids.push(latest.id.clone());
                }
            }
        }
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
                    "git_remote_norm": p.git_remote_norm,
                    "remote_exposed": p.remote_exposed,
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
            "environments": g.environments,
            "project_links": g.project_links,
            "remote_host_running": remote_host_running,
            "tailscale_serve_url": g.tailscale_serve_url,
            "pending_pair_approvals": pending_pair_approvals,
            "pending_preview_requests": self.preview_hub.pending_requests_json(None),
            "counts": {
                "projects": g.projects.len(),
                "threads": g.threads.iter().filter(|t| !t.archived).count(),
                "archived_threads": g.threads.iter().filter(|t| t.archived).count(),
                "active_runs": g.active_runs.len(),
                "pending_approvals": pending_approvals.len(),
                "enabled_automations": g.automations.iter().filter(|a| a.enabled && a.next_run_at_ms.is_some()).count(),
            },
            "scheduler_running": scheduler_running,
            "pr_watcher_running": self.pr_watcher.is_running(),
        }))
    }

    /// Dispatches one JSON-encoded Agents command (`{"op": "..."}`) and returns its UTF-8 JSON
    /// reply.
    pub fn handle_command_json(self: &Arc<Self>, raw: &str) -> Result<String, Error> {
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
            "project_link_remote" => self.op_project_link_remote(&v),

            "thread_list" | "thread_inbox" => self.op_thread_list(&v),
            "thread_get" => self.op_thread_get(&v),
            "thread_create" => self.op_thread_create_routed(&v),
            "thread_update" => self.op_thread_update(&v),
            "thread_switch_driver" => self.op_thread_switch_driver(&v),
            "thread_delete" => self.op_thread_delete(&v),
            "thread_promote_from_chat" => self.op_thread_promote_from_chat(&v),
            "thread_delegate" => self.op_thread_delegate(&v),
            "thread_handoff" => self.op_thread_handoff(&v),
            "thread_children" => self.op_thread_children(&v),
            "child_cancel" => self.op_child_cancel(&v),
            "thread_link_pr" => self.op_thread_link_pr(&v),
            "thread_watch_pr" => self.op_thread_watch_pr(&v),
            "pr_status" => self.op_pr_status(&v),
            "pr_create" => self.op_pr_create(&v),
            "pr_ci_logs" => self.op_pr_ci_logs(&v),
            "pr_ci_rerun" => self.op_pr_ci_rerun(&v),
            "pr_merge" => self.op_pr_merge(&v),

            "html_render" => self.op_html_render(&v),
            "artifact_get" => self.op_artifact_get(&v),
            "artifact_list" => self.op_artifact_list(&v),

            "preview_attach" => self.op_preview_attach(&v),
            "preview_poll" => self.op_preview_poll(&v),
            "preview_reply" => self.op_preview_reply(&v),
            "preview_command" => self.op_preview_command(&v),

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

            "env_host_status" => self.op_env_host_status(),
            "env_host_start" => self.op_env_host_start(&v),
            "env_host_stop" => self.op_env_host_stop(),
            "env_tailscale_probe" => Self::op_env_tailscale_probe(),
            "env_tailscale_serve_enable" => self.op_env_tailscale_serve_enable(&v),
            "env_tailscale_serve_disable" => self.op_env_tailscale_serve_disable(&v),
            "env_pair_window_open" => self.op_env_pair_window_open(),
            "env_pair_flash_link" => self.op_env_pair_flash_link(&v),
            "env_pair_approve" => self.op_env_pair_approve(&v),
            "env_pair_reject" => self.op_env_pair_reject(&v),
            "env_pair_begin" => self.op_env_pair_begin(&v),
            "env_pair_poll" => self.op_env_pair_poll(&v),
            "env_pair_link" => self.op_env_pair_link(&v),
            "env_list" => self.op_env_list(),
            "env_ping" => self.op_env_ping(&v),
            "env_update" => self.op_env_update(&v),
            "env_unlink" => self.op_env_unlink(&v),
            "env_capabilities" => self.op_env_capabilities(&v),
            "env_projects_list" => self.op_env_projects_list(&v),
            "env_sync_sessions" => self.op_env_sync_sessions(&v),

            _ => Err(Error::InvalidArgument {
                what: "unknown agents command op",
            }),
        }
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

    /// Cancels all active runs, approval gates, remote server/subscribers, OS keystore gate, and
    /// the lazy scheduler during Core shutdown, waiting up to a bounded cap for workers to exit.
    pub fn shutdown(&self) {
        // Flip `shutting_down` FIRST so concurrent SSE wakeups, remote starts, or subscriber
        // spawns cannot race past teardown and leak background threads.
        let handles: Vec<ActiveRunHandle> = {
            let mut g = lock(&self.inner);
            g.shutting_down = true;
            g.active_runs.drain().map(|(_, h)| h).collect()
        };
        self.scheduler.shutdown();
        self.pr_watcher.shutdown();
        self.preview_hub.shutdown();
        self.artifact_store.clear();
        self.stop_remote_host_daemon();
        let subs: Vec<RemoteSseSubscriber> = lock(&self.remote_subscribers)
            .drain()
            .map(|(_, s)| s)
            .collect();
        for mut sub in subs {
            sub.stop_and_join();
        }
        lock(&self.remote_clients).clear();
        lock(&self.pending_client_pairs).clear();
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
        // Drain any in-flight Keychain/DPAPI FFI callback before Core frees host callbacks.
        self.remote_keys.close_and_drain();
    }

    /// Synchronizes the lazy `AutomationScheduler` thread with the current enabled automation
    /// count (`0` enabled -> `0` background threads).
    pub(super) fn sync_scheduler(self: &Arc<Self>) {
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
        let weak_svc = Arc::downgrade(self);
        self.scheduler.sync_enabled(enabled_count, move || {
            let svc = weak_svc.upgrade()?;
            scheduler_tick(&svc)
        });
    }

    /// Fires one automation immediately, creating a dedicated thread and starting an automation-
    /// constrained run (`FullAccess` forbidden).
    pub(super) fn fire_automation_by_id(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<(String, AgentRun), Error> {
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

fn scheduler_tick(svc: &Arc<AgentsService>) -> Option<Duration> {
    let now_ms = svc.clock.now_ms();
    let (due_ids, next_wait, ops, writer) = {
        let mut g = lock(&svc.inner);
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

    // Trigger due automations directly through the live `AgentsService`.
    for (auto_id, ..) in due_ids {
        if let Err(err) = svc.fire_automation_by_id(&auto_id) {
            warn!(
                target: "flash::agents",
                automation_id = %auto_id,
                kind = ?err.kind(),
                "scheduled automation failed to start"
            );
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
