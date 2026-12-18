//! Flash Sparks T3 Connect — cross-machine full session sync, live ephemeral streaming,
//! virtual remote project mirroring, full remote thread hydration, and transparent remote
//! thread updates/deletion.
//!
//! Security model:
//! - Host peers with `share_local_sessions == true` (opt-in own-device mode) may list, stream,
//!   approve, submit E2EE secrets, update, and continue all Host-local threads in `remote_exposed`
//!   projects.
//! - Proxy threads belonging to a third remote machine (`environment_id != "local"`) are NEVER
//!   re-exported or broadcast (strictly blocks multi-hop chains).
//! - Host filesystem paths (`root_path`, `worktree_path`) and CLI/ACP session tokens
//!   (`driver_sessions`) are stripped before leaving the Host.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use flash_agents::remote::OutboxRecord;
use flash_agents::{
    AgentApproval, AgentEvent, AgentProject, AgentProjectLink, AgentRun, AgentThread,
    ApprovalDecision, ApprovalPolicy, DEFAULT_ENVIRONMENT_ID, DriverKind, InteractionMode,
    ReasoningEffort, RunStatus, ThreadStatus, WorktreeMode, allocate_id,
};
use flash_store::{AgentRemoteWriteOp, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{
    approval_to_row, project_link_to_row, project_to_row, require_str, run_to_row, thread_to_row,
    to_json,
};
pub(super) use super::remote_host_connect::{
    cleanup_unlinked_environment_locked, safe_virtual_project_id,
    upsert_client_proxy_thread_locked,
};
use super::{AgentsService, commit_op, commit_ops, emit_agents_changed_force};

impl AgentsService {
    // -------------------------------------------------------------------------
    // Client-side T3 Connect session mirroring, hydration & transparent proxy
    // -------------------------------------------------------------------------

    /// Ensures a local or virtual mirrored project exists for `(env_id, remote_project_id)`.
    pub(super) fn ensure_mirrored_project_for_remote(
        &self,
        env_id: &str,
        remote_pid: &str,
        remote_name: Option<&str>,
    ) -> Result<AgentProject, Error> {
        let now = self.clock.now_ms();
        let mut ops = Vec::new();
        let (writer, shared, proj) = {
            let mut g = lock(&self.inner);
            let local_pid = resolve_or_create_mirrored_project(
                &mut g,
                env_id,
                remote_pid,
                None,
                remote_name,
                now,
                &mut ops,
            );
            let proj = g
                .projects
                .iter()
                .find(|p| p.id == local_pid)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent project",
                })?;
            (g.writer.clone(), g.shared.clone(), proj)
        };
        commit_ops(writer, ops)?;
        emit_agents_changed_force(shared.as_ref());
        Ok(proj)
    }

    /// Pulls authorized sessions from `environment_id` (`env_threads_list`), reconciles virtual
    /// remote projects and proxy threads into SQLite/memory, and returns sync counts.
    pub(super) fn op_env_sync_sessions(
        self: &Arc<Self>,
        v: &JsonValue,
    ) -> Result<String, Error> {
        let env_id = require_str(v, "environment_id")?;
        if env_id == DEFAULT_ENVIRONMENT_ID {
            return Err(Error::InvalidArgument {
                what: "environment_id must be a remote environment",
            });
        }
        let (synced, removed, share_local) = self.sync_peer_sessions(env_id)?;
        to_json(&json!({
            "environment_id": env_id,
            "share_local_sessions": share_local,
            "synced_threads": synced,
            "removed_threads": removed,
        }))
    }

    /// Reconciles all authorized remote sessions from `env_id` into local proxy threads.
    #[expect(
        clippy::too_many_lines,
        reason = "atomically reconciles mirrored remote projects, links, proxy threads, and safe pruning"
    )]
    pub(super) fn sync_peer_sessions(&self, env_id: &str) -> Result<(usize, usize, bool), Error> {
        let sync_started_ms = self.clock.now_ms();
        let reply = self.remote_call_json(env_id, &json!({ "op": "env_threads_list" }))?;
        let share_local = reply
            .get("share_local_sessions")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let remote_projects = reply
            .get("projects")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let remote_threads = reply
            .get("threads")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();

        let now = self.clock.now_ms();
        let mut ops: Vec<WriteOp> = Vec::new();
        let mut seen_remote_tids: HashSet<String> = HashSet::new();
        let mut synced_count = 0usize;
        let mut removed_count = 0usize;

        let (writer, shared) = {
            let mut g = lock(&self.inner);
            if g.shutting_down {
                return Err(Error::ShuttingDown);
            }
            if !g
                .environments
                .iter()
                .any(|e| e.id == env_id && e.status != "revoked")
            {
                return Err(Error::NotFound {
                    what: "remote environment",
                });
            }

            // 1. Index remote project metadata by remote_project_id.
            let mut rproj_meta: HashMap<String, JsonValue> = HashMap::new();
            for p in &remote_projects {
                if let Some(pid) = p.get("id").and_then(JsonValue::as_str) {
                    rproj_meta.insert(pid.to_owned(), p.clone());
                }
            }

            // 2. Upsert mirrored proxy threads and virtual remote projects as needed.
            for rt in &remote_threads {
                let Some(remote_tid) = rt.get("id").and_then(JsonValue::as_str) else {
                    continue;
                };
                if remote_tid.is_empty() {
                    continue;
                }
                seen_remote_tids.insert(remote_tid.to_owned());
                let host_project_id = rt.get("project_id").and_then(JsonValue::as_str).unwrap_or("");
                let local_pid = resolve_or_create_mirrored_project(
                    &mut g,
                    env_id,
                    host_project_id,
                    rproj_meta.get(host_project_id),
                    rt.get("project_name").and_then(JsonValue::as_str),
                    now,
                    &mut ops,
                );
                upsert_mirrored_proxy_thread(&mut g, env_id, &local_pid, rt, now, &mut ops);
                synced_count += 1;
            }

            // 3. Prune mirrored proxy threads for `env_id` that no longer exist on Host,
            //    skipping threads created concurrently after `sync_started_ms` or with active runs.
            let stale_ids: Vec<String> = g
                .threads
                .iter()
                .filter(|t| {
                    t.environment_id == env_id
                        && t.created_at_ms < sync_started_ms
                        && !matches!(t.status, ThreadStatus::Running | ThreadStatus::WaitingApproval)
                        && !g
                            .runs
                            .iter()
                            .any(|r| r.thread_id == t.id && !r.status.is_terminal())
                        && t.remote_thread_id
                            .as_deref()
                            .is_some_and(|rtid| !seen_remote_tids.contains(rtid))
                })
                .map(|t| t.id.clone())
                .collect();
            for stale_id in stale_ids {
                g.threads.retain(|t| t.id != stale_id);
                let dead_runs: Vec<String> = g
                    .runs
                    .iter()
                    .filter(|r| r.thread_id == stale_id)
                    .map(|r| r.id.clone())
                    .collect();
                for rid in &dead_runs {
                    g.live_events.remove(rid);
                    g.live_text.remove(rid);
                }
                g.runs.retain(|r| r.thread_id != stale_id);
                g.approvals.retain(|a| a.thread_id != stale_id);
                ops.push(WriteOp::AgentThreadDelete { id: stale_id });
                removed_count += 1;
            }

            (g.writer.clone(), g.shared.clone())
        };

        commit_ops(writer, ops)?;
        emit_agents_changed_force(shared.as_ref());
        Ok((synced_count, removed_count, share_local))
    }

    /// Applies T3 Connect session-sync SSE records (`thread_upserted`, `thread_deleted`,
    /// `run_started`, and ephemeral `outbox_seq == 0` `run_live` frames).
    /// Returns `true` if the record kind was handled here.
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches thread upsert/delete, run_started, and ephemeral run_live SSE frames"
    )]
    pub(super) fn apply_connect_sse_record(
        &self,
        env_id: &str,
        rec: &OutboxRecord,
    ) -> bool {
        match rec.kind.as_str() {
            "thread_upserted" => {
                let Some(rt) = rec.payload.get("thread") else {
                    return true;
                };
                let now = self.clock.now_ms();
                let mut ops = Vec::new();
                let (writer, shared) = {
                    let mut g = lock(&self.inner);
                    if !advance_peer_cursor_locked(&mut g, env_id, rec.outbox_seq, now, &mut ops) {
                        return true;
                    }
                    let remote_pid = rt.get("project_id").and_then(JsonValue::as_str).unwrap_or("");
                    let local_pid = resolve_or_create_mirrored_project(
                        &mut g,
                        env_id,
                        remote_pid,
                        rt.get("project"),
                        rt.get("project_name").and_then(JsonValue::as_str),
                        now,
                        &mut ops,
                    );
                    upsert_mirrored_proxy_thread(&mut g, env_id, &local_pid, rt, now, &mut ops);
                    (g.writer.clone(), g.shared.clone())
                };
                let _ = commit_ops(writer, ops);
                emit_agents_changed_force(shared.as_ref());
                true
            }
            "thread_deleted" => {
                let now = self.clock.now_ms();
                let mut ops = Vec::new();
                let (writer, shared) = {
                    let mut g = lock(&self.inner);
                    if !advance_peer_cursor_locked(&mut g, env_id, rec.outbox_seq, now, &mut ops) {
                        return true;
                    }
                    if let Some(rtid) = rec
                        .payload
                        .get("remote_thread_id")
                        .and_then(JsonValue::as_str)
                    {
                        let dead: Vec<String> = g
                            .threads
                            .iter()
                            .filter(|t| {
                                t.environment_id == env_id
                                    && t.remote_thread_id.as_deref() == Some(rtid)
                            })
                            .map(|t| t.id.clone())
                            .collect();
                        for id in dead {
                            g.threads.retain(|t| t.id != id);
                            g.runs.retain(|r| r.thread_id != id);
                            g.approvals.retain(|a| a.thread_id != id);
                            ops.push(WriteOp::AgentThreadDelete { id });
                        }
                    }
                    (g.writer.clone(), g.shared.clone())
                };
                let _ = commit_ops(writer, ops);
                emit_agents_changed_force(shared.as_ref());
                true
            }
            "run_started" => {
                let now = self.clock.now_ms();
                let mut ops = Vec::new();
                let (writer, shared) = {
                    let mut g = lock(&self.inner);
                    if !advance_peer_cursor_locked(&mut g, env_id, rec.outbox_seq, now, &mut ops) {
                        return true;
                    }
                    let Some(host_thread_id) = rec
                        .payload
                        .get("remote_thread_id")
                        .and_then(JsonValue::as_str)
                    else {
                        return true;
                    };
                    let Some(host_run_id) = rec
                        .payload
                        .get("remote_run_id")
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.trim().is_empty())
                    else {
                        return true;
                    };
                    if let Some(idx) = g.threads.iter().position(|t| {
                        t.environment_id == env_id
                            && t.remote_thread_id.as_deref() == Some(host_thread_id)
                    }) {
                        let local_tid = g.threads[idx].id.clone();
                        g.threads[idx].remote_run_id = Some(host_run_id.to_owned());
                        g.threads[idx].status = ThreadStatus::Running;
                        g.threads[idx].updated_at_ms = now;
                        ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));
                        // If a Client-initiated proxy run (or matching run) is already active on
                        // this thread, do not push a duplicate `Running` run row.
                        let has_active_or_same = g.runs.iter().any(|r| {
                            r.thread_id == local_tid
                                && (r.id == host_run_id || !r.status.is_terminal())
                        });
                        if !has_active_or_same {
                            let local_run_pk = if g.runs.iter().any(|r| r.id == host_run_id) {
                                allocate_id("run")
                            } else {
                                host_run_id.to_owned()
                            };
                            let run = AgentRun {
                                id: local_run_pk,
                                thread_id: local_tid,
                                driver: rec
                                    .payload
                                    .get("driver")
                                    .and_then(JsonValue::as_str)
                                    .and_then(|s| s.parse().ok())
                                    .unwrap_or(g.threads[idx].driver),
                                model: rec
                                    .payload
                                    .get("model")
                                    .and_then(JsonValue::as_str)
                                    .map_or_else(|| g.threads[idx].model.clone(), ToOwned::to_owned),
                                interaction_mode: g.threads[idx].interaction_mode,
                                reasoning_effort: g.threads[idx].reasoning_effort,
                                status: RunStatus::Running,
                                prompt: rec
                                    .payload
                                    .get("prompt")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("")
                                    .to_owned(),
                                error_message: None,
                                input_tokens: 0,
                                output_tokens: 0,
                                started_at_ms: rec
                                    .payload
                                    .get("started_at_ms")
                                    .and_then(JsonValue::as_i64)
                                    .unwrap_or(now),
                                finished_at_ms: None,
                            };
                            ops.push(WriteOp::AgentRunPut(run_to_row(&run)));
                            g.runs.push(run);
                        }
                    }
                    (g.writer.clone(), g.shared.clone())
                };
                let _ = commit_ops(writer, ops);
                emit_agents_changed_force(shared.as_ref());
                true
            }
            "run_live" => {
                // Ephemeral (`outbox_seq == 0`) live streaming update — memory only, zero SQLite writes.
                let shared = {
                    let mut g = lock(&self.inner);
                    if g.shutting_down
                        || !g
                            .environments
                            .iter()
                            .any(|e| e.id == env_id && e.status != "revoked")
                    {
                        return true;
                    }
                    let Some(host_thread_id) = rec
                        .payload
                        .get("remote_thread_id")
                        .and_then(JsonValue::as_str)
                    else {
                        return true;
                    };
                    let Some(host_run_id) = rec.payload.get("remote_run_id").and_then(JsonValue::as_str)
                    else {
                        return true;
                    };
                    let Some(idx) = g.threads.iter().position(|t| {
                        t.environment_id == env_id
                            && t.remote_thread_id.as_deref() == Some(host_thread_id)
                    }) else {
                        return true;
                    };
                    if let Some(expected) = g.threads[idx].remote_run_id.as_deref()
                        && expected != host_run_id
                    {
                        return true;
                    }
                    let local_tid = g.threads[idx].id.clone();
                    let target_rid = g
                        .runs
                        .iter()
                        .find(|r| r.id == host_run_id && r.thread_id == local_tid)
                        .or_else(|| {
                            g.runs
                                .iter()
                                .filter(|r| r.thread_id == local_tid && !r.status.is_terminal())
                                .max_by_key(|r| r.started_at_ms)
                        })
                        .or_else(|| {
                            g.runs
                                .iter()
                                .filter(|r| r.thread_id == local_tid)
                                .max_by_key(|r| r.started_at_ms)
                        })
                        .map_or_else(|| host_run_id.to_owned(), |r| r.id.clone());
                    if let Some(live_text) = rec.payload.get("live_text").and_then(JsonValue::as_str)
                    {
                        g.live_text.insert(target_rid.clone(), live_text.to_owned());
                    }
                    if let Some(ev_val) = rec.payload.get("event")
                        && let Ok(ev) = serde_json::from_value::<AgentEvent>(ev_val.clone())
                    {
                        let tail = g.live_events.entry(target_rid).or_default();
                        tail.push(ev);
                        if tail.len() > 200 {
                            let drain = tail.len() - 200;
                            tail.drain(..drain);
                        }
                    }
                    g.shared.clone()
                };
                emit_agents_changed_force(shared.as_ref());
                true
            }
            _ => false,
        }
    }

    /// Hydrates full remote conversation history (`runs`, `events_by_run`, `live_events`,
    /// `live_text`, `approvals`, `diff`) for a remote proxy thread when `sync_remote: true`.
    #[expect(
        clippy::too_many_lines,
        reason = "rewrites remote thread/run/approval IDs to local proxy thread with FK-safe approval sync"
    )]
    pub(super) fn hydrate_remote_thread_get(
        &self,
        thread_id: &str,
        include_diff: bool,
    ) -> Option<String> {
        let (env_id, remote_tid, _) = self.remote_proxy_target(thread_id)?;
        let mut remote = self.remote_proxy_fetch_detail(&env_id, &remote_tid, include_diff)?;

        let now = self.clock.now_ms();
        let mut ops = Vec::new();
        let (local_thread, local_project, writer, shared) = {
            let mut g = lock(&self.inner);
            let idx = g.threads.iter().position(|t| t.id == thread_id)?;
            if let Some(rt) = remote.get("thread") {
                apply_remote_thread_fields(&mut g.threads[idx], rt, now);
            }
            if let Some(runs_arr) = remote.get("runs").and_then(JsonValue::as_array)
                && let Some(latest_id) = runs_arr
                    .iter()
                    .max_by_key(|r| {
                        r.get("started_at_ms")
                            .and_then(JsonValue::as_i64)
                            .unwrap_or(0)
                    })
                    .and_then(|r| r.get("id"))
                    .and_then(JsonValue::as_str)
            {
                g.threads[idx].remote_run_id = Some(latest_id.to_owned());
            }
            ops.push(WriteOp::AgentThreadPut(thread_to_row(&g.threads[idx])));

            // Sync pending remote approvals so Allow/Deny buttons work immediately.
            if let Some(apprs) = remote.get("approvals").and_then(JsonValue::as_array) {
                for a_val in apprs {
                    let Ok(mut appr) = serde_json::from_value::<AgentApproval>(a_val.clone()) else {
                        continue;
                    };
                    if appr.decision != ApprovalDecision::Pending
                        || appr.id.trim().is_empty()
                        || appr.run_id.trim().is_empty()
                    {
                        continue;
                    }
                    if g.approvals
                        .iter()
                        .any(|x| x.id == appr.id && x.thread_id != thread_id)
                    {
                        continue;
                    }
                    thread_id.clone_into(&mut appr.thread_id);
                    // Ensure referenced run row exists on THIS thread (never point FK at another thread's run).
                    let same_thread_run = g
                        .runs
                        .iter()
                        .any(|r| r.id == appr.run_id && r.thread_id == thread_id);
                    if !same_thread_run {
                        let safe_run_id = if g.runs.iter().any(|r| r.id == appr.run_id) {
                            g.runs
                                .iter()
                                .filter(|r| r.thread_id == thread_id)
                                .max_by_key(|r| r.started_at_ms)
                                .map_or_else(|| allocate_id("run"), |r| r.id.clone())
                        } else {
                            appr.run_id.clone()
                        };
                        if !g.runs.iter().any(|r| r.id == safe_run_id) {
                            let synth = AgentRun {
                                id: safe_run_id.clone(),
                                thread_id: thread_id.to_owned(),
                                driver: g.threads[idx].driver,
                                model: g.threads[idx].model.clone(),
                                interaction_mode: g.threads[idx].interaction_mode,
                                reasoning_effort: g.threads[idx].reasoning_effort,
                                status: RunStatus::WaitingApproval,
                                prompt: String::new(),
                                error_message: None,
                                input_tokens: 0,
                                output_tokens: 0,
                                started_at_ms: appr.created_at_ms,
                                finished_at_ms: None,
                            };
                            ops.push(WriteOp::AgentRunPut(run_to_row(&synth)));
                            g.runs.push(synth);
                        }
                        appr.run_id = safe_run_id;
                    }
                    if let Some(slot) = g
                        .approvals
                        .iter_mut()
                        .find(|x| x.id == appr.id && x.thread_id == thread_id)
                    {
                        *slot = appr.clone();
                    } else {
                        g.approvals.push(appr.clone());
                    }
                    ops.push(WriteOp::AgentApprovalPut(approval_to_row(&appr)));
                }
            }

            let t_clone = g.threads[idx].clone();
            let p_clone = g
                .projects
                .iter()
                .find(|p| p.id == t_clone.project_id)
                .cloned();
            (t_clone, p_clone, g.writer.clone(), g.shared.clone())
        };
        let _ = commit_ops(writer, ops);
        emit_agents_changed_force(shared.as_ref());

        // Rewrite remote thread_id -> local proxy thread_id in the returned detail payload.
        if let Some(obj) = remote.as_object_mut() {
            obj.insert("thread".to_owned(), json!(local_thread));
            obj.insert("project".to_owned(), json!(local_project));
            if let Some(runs) = obj.get_mut("runs").and_then(JsonValue::as_array_mut) {
                for r in runs {
                    if let Some(ro) = r.as_object_mut() {
                        ro.insert("thread_id".to_owned(), JsonValue::String(thread_id.to_owned()));
                    }
                }
            }
            if let Some(apprs) = obj.get_mut("approvals").and_then(JsonValue::as_array_mut) {
                for a in apprs {
                    if let Some(ao) = a.as_object_mut() {
                        ao.insert("thread_id".to_owned(), JsonValue::String(thread_id.to_owned()));
                    }
                }
            }
        }
        to_json(&remote).ok()
    }

    /// Forwards `thread_update` (or `thread_switch_driver`) to the owning remote peer when
    /// `thread_id` is a remote proxy thread.
    pub(super) fn try_remote_thread_update(
        &self,
        thread_id: &str,
        v: &JsonValue,
    ) -> Option<Result<String, Error>> {
        let (env_id, remote_tid, _) = self.remote_proxy_target(thread_id)?;
        let mut cmd = v.clone();
        if let Some(obj) = cmd.as_object_mut() {
            obj.insert("op".to_owned(), JsonValue::String("thread_update".to_owned()));
            obj.insert("thread_id".to_owned(), JsonValue::String(remote_tid));
        }
        match self.remote_call_json(&env_id, &cmd) {
            Ok(val) => {
                let now = self.clock.now_ms();
                let (writer, shared, updated) = {
                    let mut g = lock(&self.inner);
                    let Some(t) = g.threads.iter_mut().find(|t| t.id == thread_id) else {
                        return Some(Err(Error::NotFound {
                            what: "agent thread",
                        }));
                    };
                    if let Some(rt) = val.get("thread") {
                        apply_remote_thread_fields(t, rt, now);
                    }
                    if let Some(unread) = v.get("unread").and_then(JsonValue::as_bool) {
                        t.unread = unread;
                    }
                    let u = t.clone();
                    (g.writer.clone(), g.shared.clone(), u)
                };
                let _ = commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&updated)));
                emit_agents_changed_force(shared.as_ref());
                Some(to_json(&json!({ "thread": updated, "remote": true })))
            }
            Err(err) => Some(Err(err)),
        }
    }

    /// Optionally deletes the remote thread on the owning Host when `delete_remote: true`.
    pub(super) fn try_remote_thread_delete_on_host(
        &self,
        thread_id: &str,
        force: bool,
    ) -> Result<(), Error> {
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let _ = self.remote_call_json(
                &env_id,
                &json!({
                    "op": "thread_delete",
                    "thread_id": remote_tid,
                    "force": force,
                }),
            )?;
        }
        Ok(())
    }
}

fn advance_peer_cursor_locked(
    g: &mut super::AgentsInner,
    env_id: &str,
    outbox_seq: i64,
    now: i64,
    ops: &mut Vec<WriteOp>,
) -> bool {
    if g.shutting_down {
        return false;
    }
    let Some(env) = g
        .environments
        .iter_mut()
        .find(|e| e.id == env_id && e.status != "revoked")
    else {
        return false;
    };
    "online".clone_into(&mut env.status);
    env.last_seen_at_ms = Some(now);
    if outbox_seq > 0 && outbox_seq <= env.last_event_seq {
        return false;
    }
    if outbox_seq > env.last_event_seq {
        env.last_event_seq = outbox_seq;
        ops.push(WriteOp::AgentRemote(
            AgentRemoteWriteOp::EnvironmentCursorAdvance {
                id: env_id.to_owned(),
                last_event_seq: outbox_seq,
                last_seen_at: now,
            },
        ));
    }
    true
}

#[expect(
    clippy::too_many_lines,
    reason = "matches explicit links, normalized git remotes, or upserts virtual remote project"
)]
fn resolve_or_create_mirrored_project(
    g: &mut super::AgentsInner,
    env_id: &str,
    remote_pid: &str,
    rproj_meta: Option<&JsonValue>,
    fallback_name: Option<&str>,
    now: i64,
    ops: &mut Vec<WriteOp>,
) -> String {
    // 1. Existing explicit link targeting a local (or already-mirrored) project.
    if !remote_pid.is_empty()
        && let Some(link) = g
            .project_links
            .iter()
            .find(|l| l.environment_id == env_id && l.remote_project_id == remote_pid)
        && g.projects.iter().any(|p| p.id == link.local_project_id)
    {
        return link.local_project_id.clone();
    }

    // 2. Match a local project by normalized git remote URL.
    let remote_git = rproj_meta
        .and_then(|m| m.get("git_remote_norm"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    if let Some(norm) = remote_git
        && let Some(local) = g.projects.iter().find(|p| {
            p.environment_id == DEFAULT_ENVIRONMENT_ID && p.git_remote_norm == norm
        })
    {
        let local_id = local.id.clone();
        if !remote_pid.is_empty() {
            let link = AgentProjectLink {
                local_project_id: local_id.clone(),
                environment_id: env_id.to_owned(),
                remote_project_id: remote_pid.to_owned(),
                updated_at_ms: now,
            };
            g.project_links
                .retain(|l| !(l.local_project_id == local_id && l.environment_id == env_id));
            g.project_links.push(link.clone());
            ops.push(WriteOp::AgentRemote(AgentRemoteWriteOp::ProjectLinkPut(
                project_link_to_row(&link),
            )));
        }
        return local_id;
    }

    // 3. Upsert deterministic, path-safe virtual remote project so remote-only workspaces appear cleanly.
    let suffix = if remote_pid.is_empty() { "default" } else { remote_pid };
    let virtual_id = safe_virtual_project_id(env_id, suffix);
    let name = rproj_meta
        .and_then(|m| m.get("name"))
        .and_then(JsonValue::as_str)
        .or(fallback_name)
        .unwrap_or("Remote Workspace")
        .to_owned();
    let default_branch = rproj_meta
        .and_then(|m| m.get("default_branch"))
        .and_then(JsonValue::as_str)
        .unwrap_or("main")
        .to_owned();
    let default_driver = rproj_meta
        .and_then(|m| m.get("default_driver"))
        .and_then(JsonValue::as_str)
        .and_then(|s| s.parse().ok())
        .unwrap_or(DriverKind::Native);
    let default_model = rproj_meta
        .and_then(|m| m.get("default_model"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_owned();

    if let Some(existing) = g.projects.iter_mut().find(|p| p.id == virtual_id) {
        if existing.name != name || existing.default_branch != default_branch {
            existing.name = name;
            existing.default_branch = default_branch;
            existing.updated_at_ms = now;
            ops.push(WriteOp::AgentProjectPut(project_to_row(existing)));
        }
    } else {
        let virtual_proj = AgentProject {
            id: virtual_id.clone(),
            name,
            root_path: String::new(),
            default_branch,
            worktree_mode: WorktreeMode::Isolated,
            approval_policy: ApprovalPolicy::WorkspaceAuto,
            default_driver,
            default_model,
            mcp_write_enabled: false,
            environment_id: env_id.to_owned(),
            git_remote_norm: remote_git.unwrap_or_default().to_owned(),
            remote_exposed: false,
            created_at_ms: now,
            updated_at_ms: now,
        };
        ops.push(WriteOp::AgentProjectPut(project_to_row(&virtual_proj)));
        g.projects.push(virtual_proj);
    }

    if !remote_pid.is_empty()
        && !g
            .project_links
            .iter()
            .any(|l| l.local_project_id == virtual_id && l.environment_id == env_id)
    {
        let link = AgentProjectLink {
            local_project_id: virtual_id.clone(),
            environment_id: env_id.to_owned(),
            remote_project_id: remote_pid.to_owned(),
            updated_at_ms: now,
        };
        ops.push(WriteOp::AgentRemote(AgentRemoteWriteOp::ProjectLinkPut(
            project_link_to_row(&link),
        )));
        g.project_links.push(link);
    }
    virtual_id
}

fn upsert_mirrored_proxy_thread(
    g: &mut super::AgentsInner,
    env_id: &str,
    local_pid: &str,
    rt: &JsonValue,
    now: i64,
    ops: &mut Vec<WriteOp>,
) {
    let Some(remote_tid) = rt.get("id").and_then(JsonValue::as_str) else {
        return;
    };
    if let Some(existing) = g
        .threads
        .iter_mut()
        .find(|t| t.environment_id == env_id && t.remote_thread_id.as_deref() == Some(remote_tid))
    {
        apply_remote_thread_fields(existing, rt, now);
        ops.push(WriteOp::AgentThreadPut(thread_to_row(existing)));
        return;
    }

    let fresh = AgentThread {
        id: allocate_id("thr"),
        project_id: local_pid.to_owned(),
        parent_thread_id: None,
        environment_id: env_id.to_owned(),
        remote_thread_id: Some(remote_tid.to_owned()),
        remote_run_id: rt
            .get("latest_run_id")
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned),
        wake_parent: false,
        role: rt
            .get("role")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        title: rt
            .get("title")
            .and_then(JsonValue::as_str)
            .unwrap_or("Remote Thread")
            .to_owned(),
        status: rt
            .get("status")
            .and_then(JsonValue::as_str)
            .and_then(|s| s.parse().ok())
            .unwrap_or(ThreadStatus::Idle),
        driver: rt
            .get("driver")
            .and_then(JsonValue::as_str)
            .and_then(|s| s.parse().ok())
            .unwrap_or(DriverKind::Native),
        model: rt
            .get("model")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned(),
        interaction_mode: rt
            .get("interaction_mode")
            .and_then(JsonValue::as_str)
            .and_then(|s| s.parse().ok())
            .unwrap_or(InteractionMode::Default),
        reasoning_effort: rt
            .get("reasoning_effort")
            .and_then(JsonValue::as_str)
            .and_then(|s| s.parse().ok())
            .unwrap_or(ReasoningEffort::Medium),
        worktree_mode: WorktreeMode::Isolated,
        approval_policy: rt
            .get("approval_policy")
            .and_then(JsonValue::as_str)
            .and_then(|s| s.parse().ok())
            .unwrap_or(ApprovalPolicy::WorkspaceAuto),
        worktree_path: None,
        branch_name: rt
            .get("branch_name")
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned),
        base_commit: None,
        driver_sessions: BTreeMap::new(),
        linked_pr_url: rt
            .get("linked_pr_url")
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned),
        pr_watch_enabled: false,
        pr_last_state_json: None,
        unread: rt.get("unread").and_then(JsonValue::as_bool).unwrap_or(false),
        pinned: rt.get("pinned").and_then(JsonValue::as_bool).unwrap_or(false),
        archived: rt
            .get("archived")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        created_at_ms: rt
            .get("created_at_ms")
            .and_then(JsonValue::as_i64)
            .unwrap_or(now),
        updated_at_ms: rt
            .get("updated_at_ms")
            .and_then(JsonValue::as_i64)
            .unwrap_or(now),
    };
    ops.push(WriteOp::AgentThreadPut(thread_to_row(&fresh)));
    g.threads.insert(0, fresh);
}

fn apply_remote_thread_fields(t: &mut AgentThread, rt: &JsonValue, fallback_now: i64) {
    if let Some(title) = rt.get("title").and_then(JsonValue::as_str)
        && !title.is_empty()
    {
        title.clone_into(&mut t.title);
    }
    if let Some(status) = rt
        .get("status")
        .and_then(JsonValue::as_str)
        .and_then(|s| s.parse().ok())
    {
        t.status = status;
    }
    if let Some(driver) = rt
        .get("driver")
        .and_then(JsonValue::as_str)
        .and_then(|s| s.parse().ok())
    {
        t.driver = driver;
    }
    if let Some(model) = rt.get("model").and_then(JsonValue::as_str) {
        model.clone_into(&mut t.model);
    }
    if let Some(mode) = rt
        .get("interaction_mode")
        .and_then(JsonValue::as_str)
        .and_then(|s| s.parse().ok())
    {
        t.interaction_mode = mode;
    }
    if let Some(eff) = rt
        .get("reasoning_effort")
        .and_then(JsonValue::as_str)
        .and_then(|s| s.parse().ok())
    {
        t.reasoning_effort = eff;
    }
    if let Some(pol) = rt
        .get("approval_policy")
        .and_then(JsonValue::as_str)
        .and_then(|s| s.parse().ok())
    {
        t.approval_policy = pol;
    }
    if let Some(branch) = rt.get("branch_name").and_then(JsonValue::as_str) {
        t.branch_name = Some(branch.to_owned());
    }
    if let Some(pr) = rt.get("linked_pr_url") {
        t.linked_pr_url = pr.as_str().map(ToOwned::to_owned);
    }
    if let Some(latest_run_id) = rt.get("latest_run_id").and_then(JsonValue::as_str) {
        t.remote_run_id = Some(latest_run_id.to_owned());
    }
    if let Some(pinned) = rt.get("pinned").and_then(JsonValue::as_bool) {
        t.pinned = pinned;
    }
    if let Some(archived) = rt.get("archived").and_then(JsonValue::as_bool) {
        t.archived = archived;
    }
    if let Some(updated) = rt.get("updated_at_ms").and_then(JsonValue::as_i64) {
        t.updated_at_ms = t.updated_at_ms.max(updated);
    } else {
        t.updated_at_ms = t.updated_at_ms.max(fallback_now);
    }
}
