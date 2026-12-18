//! Host-side [`RemoteRpcHandler`] for Flash Sparks remote environments.
//!
//! Enforces strict security boundaries for inbound paired-peer RPCs:
//! - Explicit RPC op allowlist (never allows `project_add`, `project_remove`, `automation_*`,
//!   `project_mcp_trust_approve`, or host `env_*` mutations from remote peers).
//! - Projects must have `remote_exposed == true` and raw host filesystem paths are never returned
//!   in remote discovery responses.
//! - Host-enforced `remote_policy_ceiling` clamps any client-requested approval policy downward.
//! - Remote-originated runs strip `/s/flash` personal-data MCP tools and emit durable milestones
//!   to `agent_remote_outbox` + live encrypted SSE streams.
//! - Peer access checks enforce strict peer ownership by default; when the Host explicitly
//!   enables `share_local_sessions` on a paired peer (T3 Connect own-device mode), that peer may
//!   also view, stream, approve, submit secrets, update, and continue Host-local sessions in
//!   `remote_exposed` projects (never re-exporting third-party proxy threads).

use std::sync::Weak;
use std::sync::atomic::Ordering;

use flash_agents::remote::{OutboxRecord, PeerKeyMaterial, RemoteRpcHandler, RemoteTransportKind};
use flash_agents::{
    AgentEnvironment, AgentError, ApprovalPolicy, DEFAULT_ENVIRONMENT_ID, InteractionMode,
    WorktreeMode, apply_patch,
};
use flash_plugin_host::program::RunStop;
use flash_plugin_host::secret::SecretBytes;
use flash_store::{AgentRemoteOutboxRow, AgentRemoteWriteOp, WriteOp, open_reader};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{environment_to_row, opt_str, require_str, thread_to_row};
use super::ops::StartRunOptions;
use super::{AgentsService, commit_op, emit_agents_changed_force};

/// Host-side handler bridging [`flash_agents::remote::RemoteSparksServer`] into [`AgentsService`].
pub(super) struct AgentsRemoteHostHandler {
    service: Weak<AgentsService>,
}

impl AgentsRemoteHostHandler {
    #[must_use]
    pub(super) fn new(service: Weak<AgentsService>) -> Self {
        Self { service }
    }

    fn upgrade(&self) -> Result<std::sync::Arc<AgentsService>, AgentError> {
        self.service
            .upgrade()
            .ok_or_else(|| AgentError::PolicyDenied {
                reason: "Flash Agents service is shutting down".to_owned(),
            })
    }
}

impl RemoteRpcHandler for AgentsRemoteHostHandler {
    fn handle_rpc(&self, peer_env_id: &str, command: JsonValue) -> Result<JsonValue, AgentError> {
        let svc = self.upgrade()?;
        let op = command
            .get("op")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| AgentError::InvalidInput("missing remote RPC op".to_owned()))?;

        match op {
            "env_capabilities" => Ok(svc.local_capabilities_json_for_peer(Some(peer_env_id))),
            "env_projects_list" => Ok(svc.exposed_projects_for_remote_json()),
            "env_threads_list" => Ok(svc.exposed_threads_for_remote_json(peer_env_id)),
            "thread_create" => svc.handle_remote_thread_create(peer_env_id, &command),
            "thread_get" => {
                let mut val = svc.handle_remote_owned_op(
                    peer_env_id,
                    &command,
                    AgentsService::op_thread_get,
                )?;
                sanitize_remote_thread_response(&mut val);
                Ok(val)
            }
            "thread_update" => svc.handle_remote_thread_update(peer_env_id, &command),
            "thread_delete" => svc.handle_remote_thread_delete(peer_env_id, &command),
            "run_start" => svc.handle_remote_run_start(peer_env_id, &command),
            "run_cancel" => svc.handle_remote_run_cancel(peer_env_id, &command),
            "approval_decide" => svc.handle_remote_approval_decide(peer_env_id, &command),
            "secret_deny" => svc.handle_remote_secret_deny(peer_env_id, &command),
            "diff_summary" => {
                svc.handle_remote_owned_op(peer_env_id, &command, AgentsService::op_diff_summary)
            }
            "diff_file" => {
                svc.handle_remote_owned_op(peer_env_id, &command, AgentsService::op_diff_file)
            }
            "worktree_commit" => {
                svc.handle_remote_mutating_op(peer_env_id, &command, true, |s, cmd| {
                    s.op_worktree_commit(cmd)
                })
            }
            "worktree_discard" => {
                svc.handle_remote_mutating_op(peer_env_id, &command, true, |s, cmd| {
                    s.op_worktree_discard(cmd)
                })
            }
            "worktree_apply_patch" => svc.handle_remote_apply_patch(peer_env_id, &command),
            "pr_status" => {
                svc.handle_remote_owned_op(peer_env_id, &command, AgentsService::op_pr_status)
            }
            "pr_ci_logs" => {
                svc.handle_remote_owned_op(peer_env_id, &command, AgentsService::op_pr_ci_logs)
            }
            "pr_ci_rerun" => {
                svc.handle_remote_mutating_op(peer_env_id, &command, false, |s, cmd| {
                    s.op_pr_ci_rerun(cmd)
                })
            }
            "pr_merge" => svc.handle_remote_mutating_op(peer_env_id, &command, false, |s, cmd| {
                s.op_pr_merge(cmd)
            }),
            "pr_create" => svc.handle_remote_mutating_op(peer_env_id, &command, false, |s, cmd| {
                s.op_pr_create(cmd)
            }),
            "artifact_get" => {
                svc.handle_remote_owned_op(peer_env_id, &command, AgentsService::op_artifact_get)
            }
            "artifact_list" => {
                svc.handle_remote_owned_op(peer_env_id, &command, AgentsService::op_artifact_list)
            }
            _ => Err(AgentError::PolicyDenied {
                reason: "operation is not permitted from remote peers".to_owned(),
            }),
        }
    }

    fn handle_secret(
        &self,
        peer_env_id: &str,
        run_id: &str,
        request_id: &str,
        secret: SecretBytes,
    ) -> Result<bool, AgentError> {
        let svc = self.upgrade()?;
        let (thread_id, gate) = {
            let g = lock(&svc.inner);
            let Some(handle) = g.active_runs.get(run_id) else {
                return Err(AgentError::PolicyDenied {
                    reason: "run is not active on remote host".to_owned(),
                });
            };
            (handle.thread_id.clone(), handle.secret_gate.clone())
        };
        svc.verify_remote_thread_access(peer_env_id, &thread_id)?;
        Ok(gate.submit_secret(request_id, secret))
    }

    fn replay_outbox(&self, peer_env_id: &str, since_seq: i64) -> Vec<OutboxRecord> {
        let Ok(svc) = self.upgrade() else {
            return Vec::new();
        };
        // Flush any buffered SQLite writes before reading so outbox rows are immediately visible.
        let writer = lock(&svc.inner).writer.clone();
        if let Some(w) = writer {
            let (tx, rx) = std::sync::mpsc::channel();
            if w.flush_request(tx).is_ok() {
                let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
            }
        }
        let db_dir = svc.data_dir.join("db");
        let Ok(reader) = open_reader(&db_dir) else {
            return Vec::new();
        };
        let Ok(rows) = reader.load_agent_remote_outbox_after(peer_env_id, since_seq, 2_000) else {
            return Vec::new();
        };
        rows.into_iter()
            .map(|r| OutboxRecord {
                outbox_seq: r.seq,
                kind: r.kind,
                payload: serde_json::from_str(&r.payload_json).unwrap_or_default(),
            })
            .collect()
    }

    fn on_peer_paired(&self, peer: &PeerKeyMaterial, client_name: &str, client_os: &str) {
        let Ok(svc) = self.upgrade() else {
            return;
        };
        if svc.remote_keys.save_peer(peer).is_err() {
            return;
        }
        let now = svc.clock.now_ms();
        let (writer, shared, env_row) = {
            let mut g = lock(&svc.inner);
            let ceiling = g.settings.remote_policy_ceiling;
            let default_share = g.default_share_local_sessions;
            let env = if let Some(existing) =
                g.environments.iter_mut().find(|e| e.id == peer.peer_env_id)
            {
                client_name.clone_into(&mut existing.label);
                client_os.clone_into(&mut existing.os);
                existing.fingerprint_hex = peer.fingerprint_hex();
                "online".clone_into(&mut existing.status);
                if default_share {
                    existing.share_local_sessions = true;
                }
                existing.last_seen_at_ms = Some(now);
                existing.updated_at_ms = now;
                existing.clone()
            } else {
                let fresh = AgentEnvironment {
                    id: peer.peer_env_id.clone(),
                    label: client_name.to_owned(),
                    os: client_os.to_owned(),
                    transport: RemoteTransportKind::TailscaleServe,
                    endpoint_url: String::new(),
                    fingerprint_hex: peer.fingerprint_hex(),
                    status: "online".to_owned(),
                    last_seen_at_ms: Some(now),
                    last_event_seq: 0,
                    remote_max_policy: ceiling,
                    auto_connect: false,
                    share_local_sessions: default_share,
                    created_at_ms: now,
                    updated_at_ms: now,
                };
                g.environments.push(fresh.clone());
                fresh
            };
            (g.writer.clone(), g.shared.clone(), environment_to_row(&env))
        };
        let _ = commit_op(
            writer,
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentPut(env_row)),
        );
        emit_agents_changed_force(shared.as_ref());
    }

    fn on_peer_revoked(&self, peer_env_id: &str) {
        let Ok(svc) = self.upgrade() else {
            return;
        };
        svc.cancel_runs_for_remote_peer(peer_env_id);
        svc.remote_keys.delete_peer(peer_env_id);
        let (writer, shared) = {
            let mut g = lock(&svc.inner);
            g.remote_thread_owners
                .retain(|_, owner| owner != peer_env_id);
            (g.writer.clone(), g.shared.clone())
        };
        let _ = commit_op(
            writer,
            WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxPrune {
                target_peer_id: Some(peer_env_id.to_owned()),
                cutoff_ms: 0,
            }),
        );
        emit_agents_changed_force(shared.as_ref());
    }
}

impl AgentsService {
    /// Returns this machine's local driver/CLI/model capabilities and Host policy ceiling.
    #[must_use]
    pub(super) fn local_capabilities_json(&self) -> JsonValue {
        self.local_capabilities_json_for_peer(None)
    }

    /// Returns local capabilities plus peer-specific T3 Connect session-sharing metadata.
    #[must_use]
    pub(super) fn local_capabilities_json_for_peer(&self, peer_env_id: Option<&str>) -> JsonValue {
        let driver_status: JsonValue = self
            .op_driver_status()
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let (ceiling, ai_service, share_local_sessions, exposed_project_count, shared_thread_count) = {
            let g = lock(&self.inner);
            let share = peer_env_id.is_some_and(|pid| {
                g.environments
                    .iter()
                    .any(|e| e.id == pid && e.status != "revoked" && e.share_local_sessions)
            });
            let exposed_ids: std::collections::HashSet<&str> = g
                .projects
                .iter()
                .filter(|p| p.remote_exposed && p.environment_id == DEFAULT_ENVIRONMENT_ID)
                .map(|p| p.id.as_str())
                .collect();
            let thread_count = if share {
                g.threads
                    .iter()
                    .filter(|t| {
                        t.environment_id == DEFAULT_ENVIRONMENT_ID
                            && !t.archived
                            && exposed_ids.contains(t.project_id.as_str())
                    })
                    .count()
            } else if let Some(pid) = peer_env_id {
                let tag = format!("owner:{pid}");
                g.threads
                    .iter()
                    .filter(|t| {
                        t.environment_id == DEFAULT_ENVIRONMENT_ID
                            && !t.archived
                            && exposed_ids.contains(t.project_id.as_str())
                            && (g.remote_thread_owners.get(&t.id).map(String::as_str) == Some(pid)
                                || t.remote_thread_id.as_deref() == Some(tag.as_str()))
                    })
                    .count()
            } else {
                0
            };
            (
                g.settings.remote_policy_ceiling,
                g.ai.clone(),
                share,
                exposed_ids.len(),
                thread_count,
            )
        };
        let ai_providers = ai_service
            .as_ref()
            .and_then(|ai| ai.state_json().ok())
            .and_then(|s| serde_json::from_str::<JsonValue>(&s).ok())
            .and_then(|v| v.get("providers").cloned())
            .unwrap_or_else(|| json!([]));
        let identity = self.remote_keys.get_or_create_identity().ok();
        json!({
            "environment_id": identity.as_ref().map_or("", |i| i.env_id()),
            "fingerprint_hex": identity.as_ref().map_or("", |i| i.fingerprint_hex()),
            "os": local_os_tag(),
            "host_name": local_machine_name(),
            "protocol_version": flash_agents::remote::REMOTE_PROTOCOL_VERSION,
            "remote_policy_ceiling": ceiling,
            "share_local_sessions": share_local_sessions,
            "exposed_project_count": exposed_project_count,
            "shared_thread_count": shared_thread_count,
            "drivers": driver_status.get("drivers").cloned().unwrap_or_else(|| json!([])),
            "ai_providers": ai_providers,
        })
    }

    /// Lists ONLY `remote_exposed == true` local projects (without leaking host filesystem paths).
    #[must_use]
    pub(super) fn exposed_projects_for_remote_json(&self) -> JsonValue {
        let g = lock(&self.inner);
        let projects: Vec<JsonValue> = g
            .projects
            .iter()
            .filter(|p| {
                p.remote_exposed && p.environment_id == flash_agents::DEFAULT_ENVIRONMENT_ID
            })
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "default_branch": p.default_branch,
                    "git_remote_norm": p.git_remote_norm,
                    "worktree_mode": p.worktree_mode,
                    "default_driver": p.default_driver,
                    "default_model": p.default_model,
                    "updated_at_ms": p.updated_at_ms,
                })
            })
            .collect();
        json!({ "projects": projects })
    }

    /// Persists one durable outbox milestone row and pushes it live over encrypted SSE in strict
    /// monotonic sequence order.
    pub(super) fn emit_remote_outbox_event(
        &self,
        target_peer_id: &str,
        kind: &str,
        payload: JsonValue,
    ) {
        let _emit_guard = lock(&self.outbox_emit_lock);
        let seq = self.next_outbox_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let now = self.clock.now_ms();
        let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
        let row = AgentRemoteOutboxRow {
            seq,
            target_peer_id: target_peer_id.to_owned(),
            kind: kind.to_owned(),
            payload_json,
            created_at: now,
        };
        let writer = lock(&self.inner).writer.clone();
        if let Some(w) = writer {
            w.send(WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxInsert(row)));
        }
        let server_opt = lock(&self.remote_server).clone();
        if let Some(server) = server_opt {
            let record = OutboxRecord {
                outbox_seq: seq,
                kind: kind.to_owned(),
                payload,
            };
            server.publish_event(Some(target_peer_id), &record);
        }
    }

    pub(super) fn cancel_runs_for_remote_peer(&self, peer_env_id: &str) {
        let handles: Vec<_> = {
            let g = lock(&self.inner);
            g.active_runs
                .values()
                .filter(|h| h.origin_peer_env_id.as_deref() == Some(peer_env_id))
                .map(|h| (h.stop.clone(), h.gate.clone(), h.secret_gate.clone()))
                .collect()
        };
        for (stop, gate, secret_gate) in handles {
            stop.stop();
            gate.cancel_all();
            secret_gate.cancel_all();
        }
    }

    fn handle_remote_thread_create(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, AgentError> {
        let project_id = require_str(v, "project_id").map_err(map_core_err)?;
        let effective_ceiling = {
            let g = lock(&self.inner);
            if !g.settings.enabled {
                return Err(AgentError::PolicyDenied {
                    reason: "agents service is disabled on remote host".to_owned(),
                });
            }
            let proj = g
                .projects
                .iter()
                .find(|p| p.id == project_id && p.environment_id == DEFAULT_ENVIRONMENT_ID)
                .ok_or_else(|| AgentError::InvalidInput("unknown remote project_id".to_owned()))?;
            if !proj.remote_exposed {
                return Err(AgentError::PolicyDenied {
                    reason: "target project is not exposed for remote execution".to_owned(),
                });
            }
            let has_git = std::path::Path::new(&proj.root_path).join(".git").exists();
            let mut max_pol = g
                .settings
                .remote_policy_ceiling
                .clamp_ceiling(proj.approval_policy);
            if !has_git && max_pol == ApprovalPolicy::WorkspaceAuto {
                max_pol = ApprovalPolicy::AskOnWrite;
            }
            max_pol
        };

        let mut sanitized = v.clone();
        if let Some(obj) = sanitized.as_object_mut() {
            // Never allow remote peer to bind thread to another environment, run in-place on
            // the Host's live working tree, or exceed Host/project policy ceilings.
            obj.insert(
                "environment_id".to_owned(),
                JsonValue::String(DEFAULT_ENVIRONMENT_ID.to_owned()),
            );
            obj.insert(
                "worktree_mode".to_owned(),
                JsonValue::String(WorktreeMode::Isolated.as_str().to_owned()),
            );
            let requested_mode = opt_str(v, "interaction_mode")
                .and_then(|s| s.parse::<InteractionMode>().ok())
                .unwrap_or(InteractionMode::Default);
            let requested_policy = opt_str(v, "approval_policy")
                .and_then(|s| s.parse::<ApprovalPolicy>().ok())
                .unwrap_or(effective_ceiling);
            let effective = if requested_mode == InteractionMode::Plan {
                ApprovalPolicy::ReadOnly
            } else {
                requested_policy.clamp_ceiling(effective_ceiling)
            };
            obj.insert(
                "approval_policy".to_owned(),
                JsonValue::String(effective.as_str().to_owned()),
            );
        }

        let raw = self.op_thread_create(&sanitized).map_err(map_core_err)?;
        let mut parsed: JsonValue = serde_json::from_str(&raw).map_err(|_| {
            AgentError::InvalidInput("failed parsing created thread JSON".to_owned())
        })?;
        if let Some(tid) = parsed
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
        {
            let (writer, row) = {
                let mut g = lock(&self.inner);
                g.remote_thread_owners
                    .insert(tid.to_owned(), peer_env_id.to_owned());
                let row = g.threads.iter_mut().find(|t| t.id == tid).map(|t| {
                    t.remote_thread_id = Some(format!("owner:{peer_env_id}"));
                    thread_to_row(t)
                });
                (g.writer.clone(), row)
            };
            if let Some(row) = row {
                let _ = commit_op(writer, WriteOp::AgentThreadPut(row));
            }
        }
        sanitize_remote_thread_response(&mut parsed);
        Ok(parsed)
    }

    fn handle_remote_run_start(
        self: &std::sync::Arc<Self>,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, AgentError> {
        let thread_id = require_str(v, "thread_id").map_err(map_core_err)?;
        let prompt = require_str(v, "prompt").map_err(map_core_err)?;
        self.verify_remote_thread_access(peer_env_id, thread_id)?;

        // Re-enforce Host `remote_policy_ceiling` AND current project `approval_policy` before launch.
        let requested_mode = {
            let mut g = lock(&self.inner);
            let ceiling = g.settings.remote_policy_ceiling;
            let req_mode =
                opt_str(v, "interaction_mode").and_then(|s| s.parse::<InteractionMode>().ok());
            let proj_ceiling = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .and_then(|t| g.projects.iter().find(|p| p.id == t.project_id))
                .map_or(ApprovalPolicy::ReadOnly, |proj| {
                    let has_git = std::path::Path::new(&proj.root_path).join(".git").exists();
                    let mut eff = ceiling.clamp_ceiling(proj.approval_policy);
                    if !has_git && eff == ApprovalPolicy::WorkspaceAuto {
                        eff = ApprovalPolicy::AskOnWrite;
                    }
                    eff
                });
            if let Some(t) = g.threads.iter_mut().find(|t| t.id == thread_id) {
                t.approval_policy = t.approval_policy.clamp_ceiling(proj_ceiling);
                if req_mode == Some(InteractionMode::Plan) {
                    t.approval_policy = ApprovalPolicy::ReadOnly;
                }
            }
            req_mode
        };

        let (attachments, runtime_prompt_suffix) =
            super::convert::parse_run_extras(v).map_err(map_core_err)?;
        let run = self
            .start_run_internal(
                thread_id,
                prompt,
                StartRunOptions {
                    provider_override: opt_str(v, "provider").map(str::to_owned),
                    is_automation: false,
                    interaction_mode: requested_mode,
                    reasoning_effort: opt_str(v, "reasoning_effort").and_then(|s| s.parse().ok()),
                    thread_mcp_pinned: Vec::new(),
                    thread_mcp_disabled: Vec::new(),
                    attachments,
                    runtime_prompt_suffix,
                    origin_peer_env_id: Some(peer_env_id.to_owned()),
                },
            )
            .map_err(map_core_err)?;
        Ok(json!({ "run": run }))
    }

    fn handle_remote_run_cancel(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, AgentError> {
        let run_id = require_str(v, "run_id").map_err(map_core_err)?;
        let thread_id = {
            let g = lock(&self.inner);
            g.runs
                .iter()
                .find(|r| r.id == run_id)
                .map(|r| r.thread_id.clone())
        }
        .ok_or_else(|| AgentError::InvalidInput("unknown run_id".to_owned()))?;
        self.verify_remote_thread_access(peer_env_id, &thread_id)?;
        // Never forward raw `v` (which could carry `cascade_children` + another `thread_id`).
        let raw = self
            .op_run_cancel(&json!({ "run_id": run_id }))
            .map_err(map_core_err)?;
        serde_json::from_str(&raw)
            .map_err(|_| AgentError::InvalidInput("failed parsing run_cancel JSON".to_owned()))
    }

    fn handle_remote_approval_decide(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, AgentError> {
        let approval_id = require_str(v, "approval_id").map_err(map_core_err)?;
        let thread_id = {
            let g = lock(&self.inner);
            g.approvals
                .iter()
                .find(|a| a.id == approval_id)
                .map(|a| a.thread_id.clone())
        }
        .ok_or_else(|| AgentError::InvalidInput("unknown approval_id".to_owned()))?;
        self.verify_remote_thread_access(peer_env_id, &thread_id)?;
        let raw = self.op_approval_decide(v).map_err(map_core_err)?;
        serde_json::from_str(&raw)
            .map_err(|_| AgentError::InvalidInput("failed parsing approval_decide JSON".to_owned()))
    }

    fn handle_remote_secret_deny(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, AgentError> {
        let run_id = require_str(v, "run_id").map_err(map_core_err)?;
        let thread_id = {
            let g = lock(&self.inner);
            let handle = g
                .active_runs
                .get(run_id)
                .ok_or_else(|| AgentError::PolicyDenied {
                    reason: "run is not active on remote host".to_owned(),
                })?;
            handle.thread_id.clone()
        };
        self.verify_remote_thread_access(peer_env_id, &thread_id)?;
        let raw = self.op_secret_deny(v).map_err(map_core_err)?;
        serde_json::from_str(&raw)
            .map_err(|_| AgentError::InvalidInput("failed parsing secret_deny JSON".to_owned()))
    }

    fn handle_remote_apply_patch(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, AgentError> {
        let thread_id = require_str(v, "thread_id").map_err(map_core_err)?;
        let patch = require_str(v, "patch").map_err(map_core_err)?;
        self.verify_remote_mutation_allowed(peer_env_id, thread_id, true)?;
        let worktree = {
            let g = lock(&self.inner);
            let t = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .ok_or_else(|| AgentError::InvalidInput("unknown thread_id".to_owned()))?;
            t.worktree_path
                .clone()
                .ok_or_else(|| AgentError::PolicyDenied {
                    reason: "remote patch_bundle requires an isolated worktree".to_owned(),
                })?
        };
        let stop = RunStop::new();
        let wt_path = std::path::Path::new(&worktree);
        apply_patch(wt_path, patch, &stop)?;
        Ok(json!({ "applied": true }))
    }

    fn handle_remote_mutating_op<F>(
        self: &std::sync::Arc<Self>,
        peer_env_id: &str,
        v: &JsonValue,
        require_isolated_wt: bool,
        f: F,
    ) -> Result<JsonValue, AgentError>
    where
        F: FnOnce(&std::sync::Arc<Self>, &JsonValue) -> Result<String, Error>,
    {
        let thread_id = require_str(v, "thread_id").map_err(map_core_err)?;
        self.verify_remote_mutation_allowed(peer_env_id, thread_id, require_isolated_wt)?;
        let raw = f(self, v).map_err(map_core_err)?;
        serde_json::from_str(&raw)
            .map_err(|_| AgentError::InvalidInput("failed parsing remote op JSON".to_owned()))
    }

    pub(super) fn verify_remote_mutation_allowed(
        &self,
        peer_env_id: &str,
        thread_id: &str,
        require_isolated_wt: bool,
    ) -> Result<(), AgentError> {
        self.verify_remote_thread_access(peer_env_id, thread_id)?;
        let g = lock(&self.inner);
        if g.settings.remote_policy_ceiling == ApprovalPolicy::ReadOnly {
            return Err(AgentError::PolicyDenied {
                reason: "remote host policy ceiling is read_only".to_owned(),
            });
        }
        let thread = g
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .ok_or_else(|| AgentError::InvalidInput("unknown thread_id".to_owned()))?;
        if thread.approval_policy == ApprovalPolicy::ReadOnly
            || thread.interaction_mode == InteractionMode::Plan
        {
            return Err(AgentError::PolicyDenied {
                reason: "remote thread is read-only or in plan mode".to_owned(),
            });
        }
        let project_read_only = g
            .projects
            .iter()
            .find(|p| p.id == thread.project_id)
            .is_none_or(|p| p.approval_policy == ApprovalPolicy::ReadOnly);
        if project_read_only {
            return Err(AgentError::PolicyDenied {
                reason: "remote project approval_policy is read_only".to_owned(),
            });
        }
        if require_isolated_wt
            && (thread.worktree_mode != WorktreeMode::Isolated || thread.worktree_path.is_none())
        {
            return Err(AgentError::PolicyDenied {
                reason: "mutating remote workspace ops require an isolated git worktree".to_owned(),
            });
        }
        Ok(())
    }

    fn handle_remote_owned_op<F>(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
        f: F,
    ) -> Result<JsonValue, AgentError>
    where
        F: FnOnce(&Self, &JsonValue) -> Result<String, Error>,
    {
        let thread_id = require_str(v, "thread_id").map_err(map_core_err)?;
        self.verify_remote_thread_access(peer_env_id, thread_id)?;
        let raw = f(self, v).map_err(map_core_err)?;
        serde_json::from_str(&raw)
            .map_err(|_| AgentError::InvalidInput("failed parsing remote op JSON".to_owned()))
    }

    pub(super) fn verify_remote_thread_access(
        &self,
        peer_env_id: &str,
        thread_id: &str,
    ) -> Result<(), AgentError> {
        let g = lock(&self.inner);
        if !g.settings.enabled {
            return Err(AgentError::PolicyDenied {
                reason: "agents service is disabled on remote host".to_owned(),
            });
        }
        let peer_env = g
            .environments
            .iter()
            .find(|e| e.id == peer_env_id && e.status != "revoked");
        let share_local = peer_env.is_some_and(|e| e.share_local_sessions);
        let expected_tag = format!("owner:{peer_env_id}");
        let thread = g
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .ok_or_else(|| AgentError::PolicyDenied {
                reason: "thread does not belong to calling remote peer".to_owned(),
            })?;
        // Never re-export proxy threads belonging to a third remote machine (no multi-hop).
        if thread.environment_id != DEFAULT_ENVIRONMENT_ID {
            return Err(AgentError::PolicyDenied {
                reason: "remote proxy threads cannot be re-exported".to_owned(),
            });
        }
        let owned = g.remote_thread_owners.get(thread_id).map(String::as_str) == Some(peer_env_id)
            || thread.remote_thread_id.as_deref() == Some(expected_tag.as_str());
        if !owned && !share_local {
            return Err(AgentError::PolicyDenied {
                reason: "thread does not belong to calling remote peer".to_owned(),
            });
        }
        let exposed = g.projects.iter().any(|p| {
            p.id == thread.project_id
                && p.environment_id == DEFAULT_ENVIRONMENT_ID
                && p.remote_exposed
        });
        if !exposed {
            return Err(AgentError::PolicyDenied {
                reason: "target project is no longer exposed for remote execution".to_owned(),
            });
        }
        Ok(())
    }
}

/// Strips Host-local filesystem paths and CLI/ACP session tokens from remote thread JSON replies.
pub(super) fn sanitize_remote_thread_response(val: &mut JsonValue) {
    if let Some(thread) = val.get_mut("thread").and_then(JsonValue::as_object_mut) {
        thread.remove("worktree_path");
        thread.remove("driver_sessions");
    }
    if let Some(project) = val.get_mut("project").and_then(JsonValue::as_object_mut) {
        project.remove("root_path");
    }
}

pub(super) fn map_core_err(err: Error) -> AgentError {
    match err {
        Error::InvalidArgument { what } => AgentError::InvalidInput(what.to_owned()),
        Error::NotFound { what } => AgentError::InvalidInput(format!("{what} not found")),
        Error::ShuttingDown => AgentError::PolicyDenied {
            reason: "service shutting down".to_owned(),
        },
        other => AgentError::InvalidInput(other.to_string()),
    }
}

pub(super) fn local_os_tag() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    }
}

pub(super) fn local_machine_name() -> String {
    for key in ["COMPUTERNAME", "HOSTNAME", "HOST"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(64).collect();
            }
        }
    }
    if cfg!(target_os = "macos") {
        "Mac".to_owned()
    } else if cfg!(windows) {
        "Windows PC".to_owned()
    } else {
        "Linux Machine".to_owned()
    }
}
