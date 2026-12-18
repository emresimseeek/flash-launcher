//! Coordinator-side remote peer client cache, background SSE subscriber loop, durable outbox
//! event application, parent auto-wakeup, offline cancel queue flush, and transparent remote
//! proxy helpers.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use flash_agents::remote::{
    OutboxRecord, PeerHttpClient, RemoteClientConfig, RemoteSseEvent, RemoteSseSubscriber,
};
use flash_agents::{
    AgentApproval, AgentEvent, AgentProjectLink, AgentRun, AgentThread, ApprovalDecision,
    ApprovalPolicy, ApprovalRisk, DriverKind, InteractionMode, ReasoningEffort, RunStatus,
    ThreadStatus, ToolSource, WorktreeMode, allocate_id,
};
use flash_store::{AgentRemotePendingOpRow, AgentRemoteWriteOp, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{
    approval_to_row, event_to_row, map_agent_err, project_link_to_row, run_to_row, thread_to_row,
    to_json, truncate_title,
};
use super::{AgentsService, commit_op, commit_ops, emit_agents_changed_force};

enum RemoteCallFailure {
    Transport(Error),
    RemoteRejected(Error),
}

/// Cached RPC client bound to one `(environment_id, endpoint_url)`.
pub(super) struct CachedPeerClient {
    pub(super) endpoint_url: String,
    pub(super) client: Arc<PeerHttpClient>,
}

/// Parameters for spawning a remote delegated child thread on a paired peer.
pub(super) struct RemoteDelegateParams {
    pub(super) parent_thread_id: String,
    pub(super) local_project_id: String,
    pub(super) environment_id: String,
    pub(super) remote_project_id: Option<String>,
    pub(super) role: String,
    pub(super) prompt: String,
    pub(super) driver: DriverKind,
    pub(super) model: String,
    pub(super) interaction_mode: InteractionMode,
    pub(super) reasoning_effort: ReasoningEffort,
    pub(super) approval_policy: ApprovalPolicy,
    pub(super) wake_parent: bool,
    pub(super) patch_bundle: Option<String>,
}

impl AgentsService {
    /// Returns (or creates and caches) an authenticated E2EE [`PeerHttpClient`] for `env_id`.
    pub(super) fn peer_client(&self, env_id: &str) -> Result<Arc<PeerHttpClient>, Error> {
        let endpoint_url = {
            let g = lock(&self.inner);
            let env = g
                .environments
                .iter()
                .find(|e| e.id == env_id)
                .ok_or(Error::NotFound {
                    what: "remote environment",
                })?;
            if env.endpoint_url.trim().is_empty() {
                return Err(Error::InvalidArgument {
                    what: "remote environment has no configured endpoint_url",
                });
            }
            env.endpoint_url.clone()
        };

        {
            let cache = lock(&self.remote_clients);
            if let Some(entry) = cache.get(env_id)
                && entry.endpoint_url == endpoint_url
            {
                return Ok(Arc::clone(&entry.client));
            }
        }

        let identity = self.remote_keys.get_or_create_identity()?;
        let peer = self.remote_keys.load_peer(env_id)?.ok_or(Error::NotFound {
            what: "paired peer secret key",
        })?;
        let client = Arc::new(
            PeerHttpClient::new(RemoteClientConfig {
                endpoint_url: endpoint_url.clone(),
                local_identity: identity,
                peer,
            })
            .map_err(|e| map_agent_err(&e))?,
        );
        lock(&self.remote_clients).insert(
            env_id.to_owned(),
            CachedPeerClient {
                endpoint_url,
                client: Arc::clone(&client),
            },
        );
        Ok(client)
    }

    /// Sends one authenticated E2EE JSON RPC to `env_id` and returns its decrypted `result`.
    pub(super) fn remote_call_json(
        &self,
        env_id: &str,
        command: &JsonValue,
    ) -> Result<JsonValue, Error> {
        self.remote_call_json_classified(env_id, command)
            .map_err(|e| match e {
                RemoteCallFailure::Transport(err) | RemoteCallFailure::RemoteRejected(err) => err,
            })
    }

    fn remote_call_json_classified(
        &self,
        env_id: &str,
        command: &JsonValue,
    ) -> Result<JsonValue, RemoteCallFailure> {
        let client = self
            .peer_client(env_id)
            .map_err(RemoteCallFailure::Transport)?;
        let reply = client
            .call_rpc(command)
            .map_err(|e| RemoteCallFailure::Transport(map_agent_err(&e)))?;
        let now = self.clock.now_ms();
        {
            let mut g = lock(&self.inner);
            if let Some(env) = g.environments.iter_mut().find(|e| e.id == env_id) {
                "online".clone_into(&mut env.status);
                env.last_seen_at_ms = Some(now);
            }
        }
        if reply.ok {
            Ok(reply.result)
        } else {
            Err(RemoteCallFailure::RemoteRejected(Error::Internal {
                message: reply
                    .error
                    .unwrap_or_else(|| "remote command failed".to_owned()),
            }))
        }
    }

    /// Starts a background encrypted SSE subscriber for `env_id` if eligible and not already running.
    pub(super) fn ensure_peer_subscriber(self: &Arc<Self>, env_id: &str) {
        if lock(&self.remote_subscribers).contains_key(env_id) {
            return;
        }
        let env_opt = {
            let g = lock(&self.inner);
            if g.shutting_down {
                return;
            }
            g.environments
                .iter()
                .find(|e| e.id == env_id && e.auto_connect && !e.endpoint_url.trim().is_empty())
                .cloned()
        };
        let Some(env) = env_opt else {
            return;
        };
        let Ok(identity) = self.remote_keys.get_or_create_identity() else {
            return;
        };
        let Ok(Some(peer)) = self.remote_keys.load_peer(env_id) else {
            return;
        };
        let expected_url = env.endpoint_url.clone();
        let weak: Weak<Self> = Arc::downgrade(self);
        let env_id_owned = env_id.to_owned();
        let Ok(mut sub) = RemoteSseSubscriber::start(
            RemoteClientConfig {
                endpoint_url: env.endpoint_url,
                local_identity: identity,
                peer,
            },
            env.last_event_seq,
            move |ev| {
                let Some(svc) = weak.upgrade() else {
                    return;
                };
                match ev {
                    RemoteSseEvent::Connected => svc.on_peer_sse_connected(&env_id_owned),
                    RemoteSseEvent::Disconnected { .. } => {
                        svc.on_peer_sse_disconnected(&env_id_owned);
                    }
                    RemoteSseEvent::Record(rec) => {
                        svc.apply_remote_outbox_record(&env_id_owned, &rec);
                    }
                }
            },
        ) else {
            return;
        };
        let keep = {
            let g = lock(&self.inner);
            let mut subs = lock(&self.remote_subscribers);
            let still_eligible = g
                .environments
                .iter()
                .any(|e| e.id == env_id && e.auto_connect && e.endpoint_url == expected_url);
            if g.shutting_down || !still_eligible || subs.contains_key(env_id) {
                false
            } else {
                subs.insert(env_id.to_owned(), sub);
                return;
            }
        };
        if !keep {
            sub.stop_and_join();
        }
    }

    /// Stops and drops the SSE subscriber and cached RPC client for `env_id`.
    pub(super) fn disconnect_peer_client(&self, env_id: &str) {
        lock(&self.remote_clients).remove(env_id);
        let sub = lock(&self.remote_subscribers).remove(env_id);
        if let Some(mut s) = sub {
            s.stop_and_join();
        }
    }

    fn on_peer_sse_connected(self: &Arc<Self>, env_id: &str) {
        let now = self.clock.now_ms();
        let (shared, pending_ops) = {
            let mut g = lock(&self.inner);
            if let Some(env) = g.environments.iter_mut().find(|e| e.id == env_id) {
                "online".clone_into(&mut env.status);
                env.last_seen_at_ms = Some(now);
            }
            let ops: Vec<AgentRemotePendingOpRow> = g
                .remote_pending_ops
                .iter()
                .filter(|p| p.environment_id == env_id)
                .cloned()
                .collect();
            (g.shared.clone(), ops)
        };
        emit_agents_changed_force(shared.as_ref());

        // Offload blocking RPC flush + T3 Connect session sync to a short-lived background helper
        // thread so the SSE reader thread never blocks `stop_and_join()` or stream consumption.
        let weak: Weak<Self> = Arc::downgrade(self);
        let env_owned = env_id.to_owned();
        let _ = std::thread::Builder::new()
            .name("flash-sparks-sync".to_owned())
            .spawn(move || {
                let Some(svc) = weak.upgrade() else {
                    return;
                };
                for pending in pending_ops {
                    if lock(&svc.inner).shutting_down {
                        return;
                    }
                    let Ok(cmd) = serde_json::from_str::<JsonValue>(&pending.payload_json) else {
                        svc.remove_pending_remote_op(&pending.id);
                        continue;
                    };
                    match svc.remote_call_json_classified(&env_owned, &cmd) {
                        Ok(_) | Err(RemoteCallFailure::RemoteRejected(_)) => {
                            svc.remove_pending_remote_op(&pending.id);
                        }
                        Err(RemoteCallFailure::Transport(_)) => {}
                    }
                }
                if !lock(&svc.inner).shutting_down {
                    let _ = svc.sync_peer_sessions(&env_owned);
                }
            });
    }

    fn on_peer_sse_disconnected(&self, env_id: &str) {
        let shared = {
            let mut g = lock(&self.inner);
            if let Some(env) = g.environments.iter_mut().find(|e| e.id == env_id)
                && env.status != "revoked"
            {
                "offline".clone_into(&mut env.status);
            }
            g.shared.clone()
        };
        emit_agents_changed_force(shared.as_ref());
    }

    fn remove_pending_remote_op(&self, id: &str) {
        let writer = {
            let mut g = lock(&self.inner);
            g.remote_pending_ops.retain(|p| p.id != id);
            g.writer.clone()
        };
        let _ = commit_op(
            writer,
            WriteOp::AgentRemote(AgentRemoteWriteOp::PendingOpDelete { id: id.to_owned() }),
        );
    }

    pub(super) fn enqueue_pending_remote_op(
        &self,
        env_id: &str,
        op_kind: &str,
        payload: &JsonValue,
    ) {
        let row = AgentRemotePendingOpRow {
            id: allocate_id("rop"),
            environment_id: env_id.to_owned(),
            op_kind: op_kind.to_owned(),
            payload_json: serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_owned()),
            created_at: self.clock.now_ms(),
        };
        let writer = {
            let mut g = lock(&self.inner);
            g.remote_pending_ops.push(row.clone());
            g.writer.clone()
        };
        let _ = commit_op(
            writer,
            WriteOp::AgentRemote(AgentRemoteWriteOp::PendingOpPut(row)),
        );
    }

    /// Applies one decrypted remote outbox milestone to the local proxy thread/run/approval state
    /// and optionally wakes an idle parent thread on `ChildCompleted`.
    #[expect(
        clippy::too_many_lines,
        reason = "handles atomic milestone reconciliation across proxy threads, approvals, secrets, and parent wakeup"
    )]
    pub(super) fn apply_remote_outbox_record(self: &Arc<Self>, env_id: &str, rec: &OutboxRecord) {
        if self.apply_connect_sse_record(env_id, rec) {
            return;
        }
        let now = self.clock.now_ms();
        let mut ops: Vec<WriteOp> = Vec::new();
        let mut wake_parent_request: Option<(String, String)> = None;

        let (writer, shared) = {
            let mut g = lock(&self.inner);
            if let Some(env) = g.environments.iter_mut().find(|e| e.id == env_id) {
                "online".clone_into(&mut env.status);
                env.last_seen_at_ms = Some(now);
                // Deduplicate already-applied outbox records on SSE replay/reconnect.
                if rec.outbox_seq > 0 && rec.outbox_seq <= env.last_event_seq {
                    return;
                }
                if rec.outbox_seq > env.last_event_seq {
                    env.last_event_seq = rec.outbox_seq;
                    ops.push(WriteOp::AgentRemote(
                        AgentRemoteWriteOp::EnvironmentCursorAdvance {
                            id: env_id.to_owned(),
                            last_event_seq: rec.outbox_seq,
                            last_seen_at: now,
                        },
                    ));
                }
            }

            let remote_tid = rec
                .payload
                .get("remote_thread_id")
                .and_then(JsonValue::as_str);
            let rec_remote_rid = rec.payload.get("remote_run_id").and_then(JsonValue::as_str);
            let proxy_idx = remote_tid.and_then(|rtid| {
                g.threads.iter().position(|t| {
                    t.environment_id == env_id && t.remote_thread_id.as_deref() == Some(rtid)
                })
            });

            if let Some(idx) = proxy_idx {
                if g.threads[idx].remote_run_id.is_none()
                    && let Some(rrid) = rec_remote_rid
                {
                    g.threads[idx].remote_run_id = Some(rrid.to_owned());
                }
                let local_tid = g.threads[idx].id.clone();
                let local_run_id = rec_remote_rid
                    .and_then(|rrid| {
                        g.runs
                            .iter()
                            .find(|r| r.id == rrid && r.thread_id == local_tid)
                            .map(|r| r.id.clone())
                    })
                    .or_else(|| {
                        g.runs
                            .iter()
                            .filter(|r| r.thread_id == local_tid && !r.status.is_terminal())
                            .max_by_key(|r| r.started_at_ms)
                            .map(|r| r.id.clone())
                    })
                    .or_else(|| {
                        g.runs
                            .iter()
                            .filter(|r| r.thread_id == local_tid)
                            .max_by_key(|r| r.started_at_ms)
                            .map(|r| r.id.clone())
                    });

                match rec.kind.as_str() {
                    "approval_requested" => {
                        if let Some(aid) =
                            rec.payload.get("approval_id").and_then(JsonValue::as_str)
                            && !g
                                .approvals
                                .iter()
                                .any(|a| a.id == aid && a.thread_id != local_tid)
                        {
                            // Ensure a real proxy `AgentRun` row exists so FK `agent_approvals.run_id`
                            // never violates `REFERENCES agent_runs(id)` on handoff threads.
                            let run_id = if let Some(existing_rid) = local_run_id.clone() {
                                existing_rid
                            } else {
                                let synth_id = allocate_id("run");
                                let synth = AgentRun {
                                    id: synth_id.clone(),
                                    thread_id: local_tid.clone(),
                                    driver: g.threads[idx].driver,
                                    model: g.threads[idx].model.clone(),
                                    interaction_mode: g.threads[idx].interaction_mode,
                                    reasoning_effort: g.threads[idx].reasoning_effort,
                                    status: RunStatus::WaitingApproval,
                                    prompt: String::new(),
                                    error_message: None,
                                    input_tokens: 0,
                                    output_tokens: 0,
                                    started_at_ms: now,
                                    finished_at_ms: None,
                                };
                                ops.push(WriteOp::AgentRunPut(run_to_row(&synth)));
                                g.runs.push(synth);
                                synth_id
                            };
                            let approval = AgentApproval {
                                id: aid.to_owned(),
                                run_id,
                                thread_id: local_tid.clone(),
                                call_id: rec
                                    .payload
                                    .get("call_id")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("")
                                    .to_owned(),
                                tool_name: rec
                                    .payload
                                    .get("tool_name")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("tool")
                                    .to_owned(),
                                source: rec
                                    .payload
                                    .get("source")
                                    .and_then(JsonValue::as_str)
                                    .and_then(|s| s.parse::<ToolSource>().ok())
                                    .unwrap_or(ToolSource::Builtin),
                                risk: rec
                                    .payload
                                    .get("risk")
                                    .and_then(JsonValue::as_str)
                                    .and_then(|s| s.parse::<ApprovalRisk>().ok())
                                    .unwrap_or(ApprovalRisk::ShellExec),
                                summary: rec
                                    .payload
                                    .get("summary")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("Remote tool approval required")
                                    .to_owned(),
                                arguments_json: rec
                                    .payload
                                    .get("arguments_json")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("{}")
                                    .to_owned(),
                                can_allow_thread: rec
                                    .payload
                                    .get("can_allow_thread")
                                    .and_then(JsonValue::as_bool)
                                    .unwrap_or(false),
                                decision: ApprovalDecision::Pending,
                                created_at_ms: now,
                                resolved_at_ms: None,
                            };
                            if let Some(existing) = g
                                .approvals
                                .iter_mut()
                                .find(|a| a.id == aid && a.thread_id == local_tid)
                            {
                                *existing = approval.clone();
                            } else {
                                g.approvals.push(approval.clone());
                            }
                            ops.push(WriteOp::AgentApprovalPut(approval_to_row(&approval)));
                            g.threads[idx].status = ThreadStatus::WaitingApproval;
                            g.threads[idx].updated_at_ms = now;
                            ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));
                        }
                    }
                    "approval_resolved" => {
                        if let Some(aid) =
                            rec.payload.get("approval_id").and_then(JsonValue::as_str)
                            && let Some(dec) = rec
                                .payload
                                .get("decision")
                                .and_then(JsonValue::as_str)
                                .and_then(|s| s.parse::<ApprovalDecision>().ok())
                            && let Some(a) = g
                                .approvals
                                .iter_mut()
                                .find(|a| a.id == aid && a.thread_id == local_tid)
                        {
                            a.decision = dec;
                            a.resolved_at_ms = Some(now);
                            ops.push(WriteOp::AgentApprovalResolve {
                                id: aid.to_owned(),
                                decision: dec.as_str().to_owned(),
                                resolved_at: now,
                            });
                        }
                        if g.threads[idx].status == ThreadStatus::WaitingApproval {
                            g.threads[idx].status = ThreadStatus::Running;
                            g.threads[idx].updated_at_ms = now;
                            ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));
                        }
                    }
                    "secret_requested" => {
                        if let Some(rid) = local_run_id.as_ref()
                            && let Ok(mut ev) = serde_json::from_value::<AgentEvent>(
                                rec.payload.get("event").cloned().unwrap_or_default(),
                            )
                        {
                            rewrite_secret_event_run_id(&mut ev, rid);
                            g.live_events.entry(rid.clone()).or_default().push(ev);
                        }
                        g.threads[idx].status = ThreadStatus::WaitingApproval;
                        g.threads[idx].updated_at_ms = now;
                        ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));
                    }
                    "secret_resolved" => {
                        if let Some(rid) = local_run_id.as_ref()
                            && let Ok(mut ev) = serde_json::from_value::<AgentEvent>(
                                rec.payload.get("event").cloned().unwrap_or_default(),
                            )
                        {
                            rewrite_secret_event_run_id(&mut ev, rid);
                            g.live_events.entry(rid.clone()).or_default().push(ev);
                        }
                        if g.threads[idx].status == ThreadStatus::WaitingApproval {
                            g.threads[idx].status = ThreadStatus::Running;
                            g.threads[idx].updated_at_ms = now;
                            ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));
                        }
                    }
                    "run_terminal" | "run_interrupted" => {
                        // Ignore stale terminal events belonging to an older remote run.
                        if let (Some(expected_rrid), Some(actual_rrid)) =
                            (g.threads[idx].remote_run_id.as_deref(), rec_remote_rid)
                            && expected_rrid != actual_rrid
                        {
                            // Cursor already advanced above; skip clobbering active newer run.
                        } else {
                            let status = rec
                                .payload
                                .get("status")
                                .and_then(JsonValue::as_str)
                                .and_then(|s| s.parse::<RunStatus>().ok())
                                .unwrap_or(if rec.kind == "run_interrupted" {
                                    RunStatus::Interrupted
                                } else {
                                    RunStatus::Completed
                                });
                            let summary_text = rec
                                .payload
                                .get("summary")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let error_msg = rec
                                .payload
                                .get("error_message")
                                .and_then(JsonValue::as_str)
                                .map(ToOwned::to_owned);

                            if let Some(rid) = local_run_id.as_ref() {
                                if !summary_text.is_empty() {
                                    g.live_text.insert(rid.clone(), summary_text.clone());
                                }
                                if let Some(run) = g.runs.iter_mut().find(|r| r.id == *rid) {
                                    run.status = status;
                                    run.error_message = error_msg;
                                    run.finished_at_ms = Some(now);
                                    ops.push(WriteOp::AgentRunPut(run_to_row(run)));
                                }
                            }

                            // Cancel any lingering pending approvals on this proxy thread.
                            for appr in &mut g.approvals {
                                if appr.thread_id == local_tid
                                    && appr.decision == ApprovalDecision::Pending
                                {
                                    appr.decision = ApprovalDecision::Cancelled;
                                    appr.resolved_at_ms = Some(now);
                                    ops.push(WriteOp::AgentApprovalResolve {
                                        id: appr.id.clone(),
                                        decision: ApprovalDecision::Cancelled.as_str().to_owned(),
                                        resolved_at: now,
                                    });
                                }
                            }

                            g.threads[idx].status = match status {
                                RunStatus::Completed => ThreadStatus::Completed,
                                RunStatus::Failed => ThreadStatus::Failed,
                                _ => ThreadStatus::Idle,
                            };
                            g.threads[idx].unread = true;
                            g.threads[idx].updated_at_ms = now;
                            let parent_id = g.threads[idx].parent_thread_id.clone();
                            let child_role = g.threads[idx].role.clone();
                            let should_wake =
                                g.threads[idx].wake_parent && g.settings.remote_auto_wake_parent;
                            ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));

                            // Emit `ChildCompleted` onto parent thread and optionally auto-wake idle parent.
                            if let Some(pid) = parent_id {
                                let child_run_id =
                                    local_run_id.unwrap_or_else(|| "remote_run".to_owned());
                                let ev = AgentEvent::ChildCompleted {
                                    parent_thread_id: pid.clone(),
                                    child_thread_id: local_tid.clone(),
                                    child_run_id,
                                    role: child_role.clone(),
                                    status,
                                    summary: summary_text.chars().take(1_000).collect(),
                                };
                                if let Some(prid) = g
                                    .runs
                                    .iter()
                                    .filter(|r| r.thread_id == pid)
                                    .max_by_key(|r| r.started_at_ms)
                                    .map(|r| r.id.clone())
                                {
                                    g.live_events
                                        .entry(prid.clone())
                                        .or_default()
                                        .push(ev.clone());
                                    if let Some(row) = event_to_row(&prid, &pid, now, &ev, now) {
                                        ops.push(WriteOp::AgentEventPut(row));
                                    }
                                }
                                let (parent_archived, parent_remote_busy) = if let Some(parent) =
                                    g.threads.iter_mut().find(|t| t.id == pid)
                                {
                                    parent.unread = true;
                                    parent.updated_at_ms = now;
                                    ops.push(WriteOp::AgentThreadPut(thread_to_row(parent)));
                                    let rbusy = parent.environment_id
                                        != flash_agents::DEFAULT_ENVIRONMENT_ID
                                        && matches!(
                                            parent.status,
                                            ThreadStatus::Running | ThreadStatus::WaitingApproval
                                        );
                                    (parent.archived, rbusy)
                                } else {
                                    (true, true)
                                };
                                let parent_local_busy =
                                    g.active_runs.values().any(|h| h.thread_id == pid);
                                if should_wake
                                    && status != RunStatus::Cancelled
                                    && !parent_archived
                                    && !parent_remote_busy
                                    && !parent_local_busy
                                {
                                    let env_label = g
                                        .environments
                                        .iter()
                                        .find(|e| e.id == env_id)
                                        .map_or("remote machine", |e| e.label.as_str());
                                    let prompt = format!(
                                        "Remote child thread ({child_role} on {env_label}, id {local_tid}) finished with status {}.\n\nSummary:\n{}",
                                        status.as_str(),
                                        summary_text.chars().take(2_000).collect::<String>()
                                    );
                                    wake_parent_request = Some((pid, prompt));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            (g.writer.clone(), g.shared.clone())
        };

        if let Some(w) = writer {
            for op in ops {
                w.send(op);
            }
        }
        emit_agents_changed_force(shared.as_ref());

        if let Some((parent_id, wake_prompt)) = wake_parent_request {
            self.dispatch_parent_wakeup(&parent_id, &wake_prompt);
        }
    }

    /// Resolves the remote project ID corresponding to `local_project_id` on `env_id`:
    /// 1. Explicit `explicit_remote_project_id`
    /// 2. Persisted `agent_project_links` mapping
    /// 3. Automatic match by normalized `git_remote_norm` via remote `env_projects_list`
    pub(super) fn resolve_remote_project_id(
        &self,
        local_project_id: &str,
        env_id: &str,
        explicit_remote_project_id: Option<&str>,
    ) -> Result<String, Error> {
        if let Some(explicit) = explicit_remote_project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Ok(explicit.to_owned());
        }
        let (linked, git_remote_norm) = {
            let g = lock(&self.inner);
            let linked = g
                .project_links
                .iter()
                .find(|l| l.local_project_id == local_project_id && l.environment_id == env_id)
                .map(|l| l.remote_project_id.clone());
            let norm = g
                .projects
                .iter()
                .find(|p| p.id == local_project_id)
                .map_or_default(|p| p.git_remote_norm.clone());
            (linked, norm)
        };
        if let Some(rpid) = linked {
            return Ok(rpid);
        }
        if !git_remote_norm.is_empty() {
            let remote_list =
                self.remote_call_json(env_id, &json!({ "op": "env_projects_list" }))?;
            if let Some(arr) = remote_list.get("projects").and_then(JsonValue::as_array) {
                for item in arr {
                    let norm = item
                        .get("git_remote_norm")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("");
                    if !norm.is_empty()
                        && norm == git_remote_norm
                        && let Some(rpid) = item.get("id").and_then(JsonValue::as_str)
                    {
                        let link = AgentProjectLink {
                            local_project_id: local_project_id.to_owned(),
                            environment_id: env_id.to_owned(),
                            remote_project_id: rpid.to_owned(),
                            updated_at_ms: self.clock.now_ms(),
                        };
                        let writer = {
                            let mut g = lock(&self.inner);
                            g.project_links.retain(|l| {
                                !(l.local_project_id == link.local_project_id
                                    && l.environment_id == link.environment_id)
                            });
                            g.project_links.push(link.clone());
                            g.writer.clone()
                        };
                        let _ = commit_op(
                            writer,
                            WriteOp::AgentRemote(AgentRemoteWriteOp::ProjectLinkPut(
                                project_link_to_row(&link),
                            )),
                        );
                        return Ok(rpid.to_owned());
                    }
                }
            }
        }
        Err(Error::InvalidArgument {
            what: "no remote project mapping found; link the project or pass remote_project_id",
        })
    }

    /// Creates a remote thread on `params.environment_id`, optionally applies `patch_bundle`,
    /// starts the remote run, persists a local proxy thread/run, and ensures SSE sync is active.
    #[expect(
        clippy::too_many_lines,
        reason = "creates remote thread, optionally applies patch, persists local proxy, subscribes SSE, and starts run"
    )]
    pub(super) fn remote_delegate_child(
        self: &Arc<Self>,
        params: RemoteDelegateParams,
    ) -> Result<String, Error> {
        let env_ceiling = {
            let g = lock(&self.inner);
            let env = g
                .environments
                .iter()
                .find(|e| e.id == params.environment_id)
                .ok_or(Error::NotFound {
                    what: "remote environment",
                })?;
            env.remote_max_policy
        };
        let remote_project_id = self.resolve_remote_project_id(
            &params.local_project_id,
            &params.environment_id,
            params.remote_project_id.as_deref(),
        )?;
        let effective_policy = if params.interaction_mode == InteractionMode::Plan {
            ApprovalPolicy::ReadOnly
        } else {
            params.approval_policy.clamp_ceiling(env_ceiling)
        };

        let created = self.remote_call_json(
            &params.environment_id,
            &json!({
                "op": "thread_create",
                "project_id": remote_project_id,
                "title": truncate_title(&params.prompt),
                "driver": params.driver.as_str(),
                "model": params.model,
                "interaction_mode": params.interaction_mode.as_str(),
                "reasoning_effort": params.reasoning_effort.as_str(),
                "worktree_mode": WorktreeMode::Isolated.as_str(),
                "approval_policy": effective_policy.as_str(),
            }),
        )?;
        let remote_tid = created
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
            .ok_or(Error::Internal {
                message: "remote host did not return thread.id".to_owned(),
            })?
            .to_owned();
        let remote_branch = created
            .get("thread")
            .and_then(|t| t.get("branch_name"))
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned);

        if let Some(patch) = params
            .patch_bundle
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            self.remote_call_json(
                &params.environment_id,
                &json!({
                    "op": "worktree_apply_patch",
                    "thread_id": remote_tid,
                    "patch": patch,
                }),
            )?;
        }

        // Persist local proxy thread BEFORE starting the remote run so early SSE events always match it!
        let now = self.clock.now_ms();
        let proxy_thread_id = allocate_id("th");
        let proxy_run_id = allocate_id("run");
        let proxy_thread = AgentThread {
            id: proxy_thread_id.clone(),
            project_id: params.local_project_id,
            parent_thread_id: Some(params.parent_thread_id.clone()),
            environment_id: params.environment_id.clone(),
            remote_thread_id: Some(remote_tid.clone()),
            remote_run_id: None,
            wake_parent: params.wake_parent,
            role: params.role.clone(),
            title: truncate_title(&params.prompt),
            status: ThreadStatus::Running,
            driver: params.driver,
            model: params.model.clone(),
            interaction_mode: params.interaction_mode,
            reasoning_effort: params.reasoning_effort,
            worktree_mode: WorktreeMode::Isolated,
            approval_policy: effective_policy,
            worktree_path: None,
            branch_name: remote_branch,
            base_commit: None,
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
        let mut proxy_run = AgentRun {
            id: proxy_run_id.clone(),
            thread_id: proxy_thread_id.clone(),
            driver: params.driver,
            model: params.model,
            interaction_mode: params.interaction_mode,
            reasoning_effort: params.reasoning_effort,
            status: RunStatus::Running,
            prompt: params.prompt.clone(),
            error_message: None,
            input_tokens: 0,
            output_tokens: 0,
            started_at_ms: now,
            finished_at_ms: None,
        };

        let (writer, shared, saved_proxy) = {
            let mut g = lock(&self.inner);
            let saved = super::remote_connect::upsert_client_proxy_thread_locked(&mut g, proxy_thread);
            proxy_run.thread_id.clone_from(&saved.id);
            g.runs.insert(0, proxy_run.clone());
            (g.writer.clone(), g.shared.clone(), saved)
        };
        let proxy_thread = saved_proxy;
        let proxy_thread_id = proxy_thread.id.clone();
        commit_ops(
            writer.clone(),
            vec![
                WriteOp::AgentThreadPut(thread_to_row(&proxy_thread)),
                WriteOp::AgentRunPut(run_to_row(&proxy_run)),
            ],
        )?;

        self.ensure_peer_subscriber(&params.environment_id);

        let started = match self.remote_call_json(
            &params.environment_id,
            &json!({
                "op": "run_start",
                "thread_id": remote_tid,
                "prompt": params.prompt,
                "interaction_mode": params.interaction_mode.as_str(),
                "reasoning_effort": params.reasoning_effort.as_str(),
            }),
        ) {
            Ok(val) => val,
            Err(err) => {
                self.rollback_failed_proxy_run(&proxy_thread_id, &proxy_run_id, &err);
                return Err(err);
            }
        };
        let remote_run_id = started
            .get("run")
            .and_then(|r| r.get("id"))
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned);

        let updated_thread = {
            let mut g = lock(&self.inner);
            if let Some(t) = g.threads.iter_mut().find(|t| t.id == proxy_thread_id) {
                t.remote_run_id.clone_from(&remote_run_id);
                Some(t.clone())
            } else {
                None
            }
        };
        if let Some(t) = updated_thread.as_ref() {
            let _ = commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(t)));
        }
        proxy_run.status = RunStatus::Running;
        emit_agents_changed_force(shared.as_ref());

        to_json(&json!({
            "child_thread_id": proxy_thread_id,
            "child_run_id": proxy_run.id,
            "thread": updated_thread.unwrap_or(proxy_thread),
            "run": proxy_run,
            "remote_thread_id": remote_tid,
            "remote_run_id": remote_run_id,
        }))
    }
}

fn rewrite_secret_event_run_id(ev: &mut AgentEvent, local_run_id: &str) {
    match ev {
        AgentEvent::SecretRequested { run_id, .. } | AgentEvent::SecretResolved { run_id, .. } => {
            local_run_id.clone_into(run_id);
        }
        _ => {}
    }
}
