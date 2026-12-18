//! Host-side T3 Connect helpers: authorized thread listing, remote thread update/delete,
//! per-peer `share_local_sessions` toggle persistence, and durable + ephemeral live SSE fan-out.

use std::collections::HashMap;

use flash_agents::remote::OutboxRecord;
use flash_agents::{
    AgentProject, AgentRun, AgentThread, ApprovalDecision, ApprovalPolicy, DEFAULT_ENVIRONMENT_ID,
    allocate_id,
};
use flash_store::{AgentRemotePendingOpRow, AgentRemoteWriteOp, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::sync::lock;

use super::convert::{environment_to_row, opt_str, require_str};
use super::remote_host::{map_core_err, sanitize_remote_thread_response};
use super::{AgentsService, commit_op, emit_agents_changed_force};

impl AgentsService {
    pub(super) fn remove_pending_remote_op(&self, id: &str) {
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

    /// Persists `share_local_sessions` for an existing paired peer on this Host.
    pub(super) fn set_peer_share_local_sessions(&self, peer_env_id: &str, share: bool) {
        let (writer, shared, updated_row) = {
            let mut g = lock(&self.inner);
            let row = g
                .environments
                .iter_mut()
                .find(|e| e.id == peer_env_id)
                .map(|e| {
                    e.share_local_sessions = share;
                    environment_to_row(e)
                });
            (g.writer.clone(), g.shared.clone(), row)
        };
        if let Some(row) = updated_row {
            let _ = commit_op(
                writer,
                WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentPut(row)),
            );
            emit_agents_changed_force(shared.as_ref());
        }
    }

    /// Lists sanitized Host-local threads authorized for `peer_env_id` (plus exposed projects).
    ///
    /// - Always includes threads owned by `peer_env_id` in `remote_exposed` projects.
    /// - When `peer.share_local_sessions == true`, includes ALL Host-local threads in
    ///   `remote_exposed` projects (never re-exporting proxy threads from a third machine).
    #[must_use]
    pub(super) fn exposed_threads_for_remote_json(&self, peer_env_id: &str) -> JsonValue {
        let g = lock(&self.inner);
        let share_local = g
            .environments
            .iter()
            .any(|e| e.id == peer_env_id && e.status != "revoked" && e.share_local_sessions);
        let exposed_projects: HashMap<&str, &AgentProject> = g
            .projects
            .iter()
            .filter(|p| p.remote_exposed && p.environment_id == DEFAULT_ENVIRONMENT_ID)
            .map(|p| (p.id.as_str(), p))
            .collect();
        let owner_tag = format!("owner:{peer_env_id}");
        let projects_json: Vec<JsonValue> = exposed_projects
            .values()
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
        let mut threads_json: Vec<JsonValue> = g
            .threads
            .iter()
            .filter(|t| {
                if t.environment_id != DEFAULT_ENVIRONMENT_ID {
                    return false;
                }
                if !exposed_projects.contains_key(t.project_id.as_str()) {
                    return false;
                }
                if share_local {
                    return true;
                }
                g.remote_thread_owners.get(&t.id).map(String::as_str) == Some(peer_env_id)
                    || t.remote_thread_id.as_deref() == Some(owner_tag.as_str())
            })
            .map(|t| {
                let latest_run_id = g
                    .runs
                    .iter()
                    .filter(|r| r.thread_id == t.id)
                    .max_by_key(|r| r.started_at_ms)
                    .map(|r| r.id.as_str());
                let pending_approvals = g
                    .approvals
                    .iter()
                    .filter(|a| a.thread_id == t.id && a.decision == ApprovalDecision::Pending)
                    .count();
                let proj = exposed_projects.get(t.project_id.as_str()).copied();
                build_remote_thread_summary_json(t, proj, latest_run_id, pending_approvals)
            })
            .collect();
        threads_json.sort_by(|a, b| {
            let bu = b
                .get("updated_at_ms")
                .and_then(JsonValue::as_i64)
                .unwrap_or(0);
            let au = a
                .get("updated_at_ms")
                .and_then(JsonValue::as_i64)
                .unwrap_or(0);
            bu.cmp(&au)
        });
        json!({
            "share_local_sessions": share_local,
            "projects": projects_json,
            "threads": threads_json,
        })
    }

    /// Computes all paired peers authorized to receive remote events for local `thread_id`.
    /// Never returns peers for remote proxy threads (prevents multi-hop fan-out), unexposed
    /// projects, or revoked/unlinked peers.
    #[must_use]
    pub(super) fn target_peers_for_thread(
        &self,
        thread_id: &str,
        origin_peer_env_id: Option<&str>,
    ) -> Vec<String> {
        let g = lock(&self.inner);
        let is_active_peer = |id: &str| {
            !id.is_empty()
                && g.environments
                    .iter()
                    .any(|e| e.id == id && e.status != "revoked")
        };
        let Some(thread) = g.threads.iter().find(|t| t.id == thread_id) else {
            return origin_peer_env_id
                .filter(|p| is_active_peer(p))
                .map_or_else(Vec::new, |p| vec![p.to_owned()]);
        };
        if thread.environment_id != DEFAULT_ENVIRONMENT_ID {
            return Vec::new();
        }
        let exposed = g.projects.iter().any(|p| {
            p.id == thread.project_id
                && p.environment_id == DEFAULT_ENVIRONMENT_ID
                && p.remote_exposed
        });
        if !exposed {
            return Vec::new();
        }
        let mut peers: Vec<String> = Vec::new();
        let mut push_unique = |id: &str| {
            if is_active_peer(id) && !peers.iter().any(|x| x == id) {
                peers.push(id.to_owned());
            }
        };
        if let Some(origin) = origin_peer_env_id {
            push_unique(origin);
        }
        if let Some(owner) = g.remote_thread_owners.get(thread_id) {
            push_unique(owner);
        }
        if let Some(owner) = thread
            .remote_thread_id
            .as_deref()
            .and_then(|s| s.strip_prefix("owner:"))
        {
            push_unique(owner);
        }
        for env in &g.environments {
            if env.status != "revoked" && env.share_local_sessions {
                push_unique(&env.id);
            }
        }
        peers
    }

    /// Broadcasts one durable outbox milestone to all authorized peers for `thread_id`.
    pub(super) fn broadcast_remote_outbox_for_thread(
        &self,
        thread_id: &str,
        origin_peer_env_id: Option<&str>,
        kind: &str,
        payload: &JsonValue,
    ) {
        for peer in self.target_peers_for_thread(thread_id, origin_peer_env_id) {
            self.emit_remote_outbox_event(&peer, kind, payload.clone());
        }
    }

    /// Broadcasts a `thread_upserted` milestone for a local thread to authorized peers.
    pub(super) fn broadcast_local_thread_upserted(&self, thread_id: &str) {
        let payload = {
            let g = lock(&self.inner);
            let Some(thread) = g
                .threads
                .iter()
                .find(|t| t.id == thread_id && t.environment_id == DEFAULT_ENVIRONMENT_ID)
            else {
                return;
            };
            let proj = g.projects.iter().find(|p| p.id == thread.project_id);
            let latest_run_id = g
                .runs
                .iter()
                .filter(|r| r.thread_id == thread_id)
                .max_by_key(|r| r.started_at_ms)
                .map(|r| r.id.as_str());
            let pending_approvals = g
                .approvals
                .iter()
                .filter(|a| a.thread_id == thread_id && a.decision == ApprovalDecision::Pending)
                .count();
            json!({
                "remote_thread_id": thread.id,
                "thread": build_remote_thread_summary_json(thread, proj, latest_run_id, pending_approvals),
            })
        };
        self.broadcast_remote_outbox_for_thread(thread_id, None, "thread_upserted", &payload);
    }

    /// Broadcasts a `run_started` milestone for a newly started local run to authorized peers.
    pub(super) fn broadcast_local_run_started(&self, run: &AgentRun) {
        self.broadcast_remote_outbox_for_thread(
            &run.thread_id,
            None,
            "run_started",
            &json!({
                "remote_thread_id": run.thread_id,
                "remote_run_id": run.id,
                "driver": run.driver.as_str(),
                "model": run.model,
                "prompt": run.prompt,
                "started_at_ms": run.started_at_ms,
            }),
        );
    }

    /// Broadcasts a `thread_deleted` milestone to pre-computed target peers after local deletion.
    pub(super) fn broadcast_local_thread_deleted(&self, thread_id: &str, peers: &[String]) {
        for peer in peers {
            self.emit_remote_outbox_event(
                peer,
                "thread_deleted",
                json!({ "remote_thread_id": thread_id }),
            );
        }
    }

    /// Publishes an ephemeral (`outbox_seq: 0`) live streaming event over active E2EE SSE
    /// streams without persisting rows into SQLite `agent_remote_outbox`.
    pub(super) fn broadcast_remote_live_for_thread(
        &self,
        thread_id: &str,
        origin_peer_env_id: Option<&str>,
        kind: &str,
        payload: &JsonValue,
    ) {
        let server_opt = lock(&self.remote_server).clone();
        let Some(server) = server_opt else {
            return;
        };
        let peers = self.target_peers_for_thread(thread_id, origin_peer_env_id);
        if peers.is_empty() {
            return;
        }
        let record = OutboxRecord {
            outbox_seq: 0,
            kind: kind.to_owned(),
            payload: payload.clone(),
        };
        for peer in peers {
            server.publish_event(Some(&peer), &record);
        }
    }

    pub(super) fn handle_remote_thread_update(
        &self,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, flash_agents::AgentError> {
        let thread_id = require_str(v, "thread_id").map_err(map_core_err)?;
        self.verify_remote_thread_access(peer_env_id, thread_id)?;
        let (current_mode, effective_ceiling) = {
            let g = lock(&self.inner);
            let thread = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .ok_or_else(|| {
                    flash_agents::AgentError::InvalidInput("unknown thread_id".into())
                })?;
            let proj = g.projects.iter().find(|p| p.id == thread.project_id);
            let ceiling = proj.map_or(ApprovalPolicy::ReadOnly, |p| {
                let has_git = std::path::Path::new(&p.root_path).join(".git").exists();
                let mut eff = g
                    .settings
                    .remote_policy_ceiling
                    .clamp_ceiling(p.approval_policy);
                if !has_git && eff == ApprovalPolicy::WorkspaceAuto {
                    eff = ApprovalPolicy::AskOnWrite;
                }
                eff
            });
            (thread.interaction_mode, ceiling)
        };
        let requested_mode = match opt_str(v, "interaction_mode") {
            Some(raw) => Some(raw.parse::<flash_agents::InteractionMode>().map_err(|_| {
                flash_agents::AgentError::InvalidInput("invalid interaction_mode".into())
            })?),
            None => None,
        };
        let effective_mode = requested_mode.unwrap_or(current_mode);
        let mut sanitized = serde_json::Map::new();
        sanitized.insert(
            "thread_id".to_owned(),
            JsonValue::String(thread_id.to_owned()),
        );
        for key in ["title", "interaction_mode", "reasoning_effort"] {
            if let Some(val) = v.get(key) {
                sanitized.insert(key.to_owned(), val.clone());
            }
        }
        for key in ["pinned", "archived", "unread"] {
            if let Some(val) = v.get(key).and_then(JsonValue::as_bool) {
                sanitized.insert(key.to_owned(), JsonValue::Bool(val));
            }
        }
        if effective_mode == flash_agents::InteractionMode::Plan {
            sanitized.insert(
                "approval_policy".to_owned(),
                JsonValue::String(ApprovalPolicy::ReadOnly.as_str().to_owned()),
            );
        } else if let Some(pol) = opt_str(v, "approval_policy") {
            let parsed = pol.parse::<ApprovalPolicy>().map_err(|_| {
                flash_agents::AgentError::InvalidInput("invalid approval_policy".into())
            })?;
            let clamped = parsed.clamp_ceiling(effective_ceiling);
            sanitized.insert(
                "approval_policy".to_owned(),
                JsonValue::String(clamped.as_str().to_owned()),
            );
        }
        if let Some(driver) = opt_str(v, "driver") {
            let mut sw = json!({ "thread_id": thread_id, "driver": driver });
            if let Some(model) = v.get("model").and_then(JsonValue::as_str)
                && let Some(obj) = sw.as_object_mut()
            {
                obj.insert("model".to_owned(), JsonValue::String(model.to_owned()));
            }
            let _ = self.op_thread_switch_driver(&sw).map_err(map_core_err)?;
        }
        let raw = self
            .op_thread_update(&JsonValue::Object(sanitized))
            .map_err(map_core_err)?;
        let mut parsed: JsonValue = serde_json::from_str(&raw).map_err(|_| {
            flash_agents::AgentError::InvalidInput("failed parsing thread_update JSON".into())
        })?;
        sanitize_remote_thread_response(&mut parsed);
        Ok(parsed)
    }

    pub(super) fn handle_remote_thread_delete(
        self: &std::sync::Arc<Self>,
        peer_env_id: &str,
        v: &JsonValue,
    ) -> Result<JsonValue, flash_agents::AgentError> {
        let thread_id = require_str(v, "thread_id").map_err(map_core_err)?;
        self.verify_remote_mutation_allowed(peer_env_id, thread_id, false)?;
        let force = v.get("force").and_then(JsonValue::as_bool).unwrap_or(false);
        let raw = self
            .op_thread_delete(&json!({ "thread_id": thread_id, "force": force }))
            .map_err(map_core_err)?;
        serde_json::from_str(&raw).map_err(|_| {
            flash_agents::AgentError::InvalidInput("failed parsing thread_delete JSON".into())
        })
    }
}

fn build_remote_thread_summary_json(
    t: &AgentThread,
    proj: Option<&AgentProject>,
    latest_run_id: Option<&str>,
    pending_approvals: usize,
) -> JsonValue {
    json!({
        "id": t.id,
        "project_id": t.project_id,
        "project_name": proj.map_or("Workspace", |p| p.name.as_str()),
        "project": proj.map(|p| json!({
            "id": p.id,
            "name": p.name,
            "default_branch": p.default_branch,
            "git_remote_norm": p.git_remote_norm,
            "worktree_mode": p.worktree_mode,
            "default_driver": p.default_driver,
            "default_model": p.default_model,
            "updated_at_ms": p.updated_at_ms,
        })),
        "parent_thread_id": t.parent_thread_id,
        "role": t.role,
        "title": t.title,
        "status": t.status,
        "driver": t.driver,
        "model": t.model,
        "interaction_mode": t.interaction_mode,
        "reasoning_effort": t.reasoning_effort,
        "worktree_mode": t.worktree_mode,
        "approval_policy": t.approval_policy,
        "branch_name": t.branch_name,
        "linked_pr_url": t.linked_pr_url,
        "unread": t.unread,
        "pinned": t.pinned,
        "archived": t.archived,
        "created_at_ms": t.created_at_ms,
        "updated_at_ms": t.updated_at_ms,
        "latest_run_id": latest_run_id,
        "pending_approvals": pending_approvals,
    })
}

/// Derives a deterministic, path-safe virtual project ID (`[a-z0-9_]` only) from `(env_id, remote_pid)`.
pub(super) fn safe_virtual_project_id(env_id: &str, remote_pid: &str) -> String {
    let clean_env: String = env_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(32)
        .collect();
    let digest = ring::digest::digest(&ring::digest::SHA256, remote_pid.as_bytes());
    let mut hex = String::with_capacity(16);
    for b in &digest.as_ref()[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!("rproj_{clean_env}_{hex}")
}

/// Inserts or merges a Client-initiated proxy thread with any concurrently mirrored SSE thread
/// matching `(environment_id, remote_thread_id)`, preventing duplicate proxy rows.
pub(super) fn upsert_client_proxy_thread_locked(
    g: &mut super::AgentsInner,
    proxy: AgentThread,
) -> AgentThread {
    if let Some(rtid) = proxy.remote_thread_id.as_deref()
        && let Some(existing) = g.threads.iter_mut().find(|t| {
            t.environment_id == proxy.environment_id && t.remote_thread_id.as_deref() == Some(rtid)
        })
    {
        existing.project_id.clone_from(&proxy.project_id);
        if proxy.parent_thread_id.is_some() {
            existing
                .parent_thread_id
                .clone_from(&proxy.parent_thread_id);
        }
        existing.wake_parent |= proxy.wake_parent;
        if !proxy.role.is_empty() {
            existing.role.clone_from(&proxy.role);
        }
        existing.title.clone_from(&proxy.title);
        existing.status = proxy.status;
        existing.driver = proxy.driver;
        existing.model.clone_from(&proxy.model);
        existing.interaction_mode = proxy.interaction_mode;
        existing.reasoning_effort = proxy.reasoning_effort;
        existing.approval_policy = proxy.approval_policy;
        if proxy.branch_name.is_some() {
            existing.branch_name.clone_from(&proxy.branch_name);
        }
        existing.updated_at_ms = existing.updated_at_ms.max(proxy.updated_at_ms);
        return existing.clone();
    }
    g.threads.insert(0, proxy.clone());
    proxy
}

/// Removes `env_id` plus all virtual mirrored projects and their threads, runs, approvals, MCP
/// overrides/trusts, live tails, and parent references from `AgentsInner`.
pub(super) fn cleanup_unlinked_environment_locked(
    g: &mut super::AgentsInner,
    env_id: &str,
) -> Vec<String> {
    if env_id == DEFAULT_ENVIRONMENT_ID {
        return Vec::new();
    }
    let vprojs: Vec<String> = g
        .projects
        .iter()
        .filter(|p| p.environment_id == env_id)
        .map(|p| p.id.clone())
        .collect();
    let vproj_set: std::collections::HashSet<&str> = vprojs.iter().map(String::as_str).collect();
    let removed_threads: std::collections::HashSet<String> = g
        .threads
        .iter()
        .filter(|t| vproj_set.contains(t.project_id.as_str()))
        .map(|t| t.id.clone())
        .collect();
    let removed_runs: std::collections::HashSet<String> = g
        .runs
        .iter()
        .filter(|r| removed_threads.contains(&r.thread_id))
        .map(|r| r.id.clone())
        .collect();
    g.projects.retain(|p| p.environment_id != env_id);
    g.threads.retain(|t| !removed_threads.contains(&t.id));
    for t in &mut g.threads {
        if t.parent_thread_id
            .as_deref()
            .is_some_and(|pid| removed_threads.contains(pid))
        {
            t.parent_thread_id = None;
        }
    }
    g.runs.retain(|r| !removed_threads.contains(&r.thread_id));
    g.approvals
        .retain(|a| !removed_threads.contains(&a.thread_id));
    g.automations
        .retain(|a| !vproj_set.contains(a.project_id.as_str()));
    g.mcp_overrides
        .retain(|o| !vproj_set.contains(o.project_id.as_str()));
    g.mcp_trusts
        .retain(|t| !vproj_set.contains(t.project_id.as_str()));
    for rid in &removed_runs {
        g.live_events.remove(rid);
        g.live_text.remove(rid);
    }
    g.environments.retain(|e| e.id != env_id);
    g.project_links.retain(|l| l.environment_id != env_id);
    g.remote_pending_ops.retain(|p| p.environment_id != env_id);
    g.remote_thread_owners.retain(|_, owner| owner != env_id);
    vprojs
}
