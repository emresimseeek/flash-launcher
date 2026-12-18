//! Remote proxy forwarding helpers for threads, runs, approvals, and secrets hosted on a linked
//! peer machine.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use flash_agents::{
    AgentRun, AgentThread, ApprovalDecision, ApprovalPolicy, DEFAULT_ENVIRONMENT_ID, DriverKind,
    InteractionMode, ReasoningEffort, RunStatus, ThreadStatus, WorktreeMode, allocate_id,
    scrubbed_env_keys_from_current,
};
use flash_plugin_host::program::{Capture, RunOutcome, RunSpec, RunStop, run as run_program};
use flash_plugin_host::secret::SecretBytes;
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{map_agent_err, opt_str, run_to_row, thread_to_row, to_json, truncate_title};
use super::ops::StartRunOptions;
use super::{AgentsService, commit_op, commit_ops, emit_agents_changed_force};

impl AgentsService {
    /// Routes `thread_create` to a paired remote host when `environment_id` names a remote peer
    /// OR when `project_id` points to a mirrored remote virtual project.
    pub(super) fn op_thread_create_routed(
        self: &Arc<Self>,
        v: &JsonValue,
    ) -> Result<String, Error> {
        if let Some(env_id) =
            opt_str(v, "environment_id").filter(|e| !e.is_empty() && *e != DEFAULT_ENVIRONMENT_ID)
        {
            return self.remote_proxy_thread_create(env_id, v);
        }
        if let Some(pid) = opt_str(v, "project_id") {
            let proj_env = lock(&self.inner)
                .projects
                .iter()
                .find(|p| p.id == pid)
                .map(|p| p.environment_id.clone());
            if let Some(env_id) = proj_env.filter(|e| e != DEFAULT_ENVIRONMENT_ID) {
                return self.remote_proxy_thread_create(&env_id, v);
            }
        }
        self.op_thread_create(v)
    }

    fn load_remote_create_context(
        &self,
        project_id: &str,
        env_id: &str,
    ) -> Result<(flash_agents::AgentProject, ApprovalPolicy), Error> {
        let g = lock(&self.inner);
        if g.shutting_down {
            return Err(Error::ShuttingDown);
        }
        let project = g
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .cloned()
            .ok_or(Error::NotFound {
                what: "agent project",
            })?;
        let env = g
            .environments
            .iter()
            .find(|e| e.id == env_id && e.status != "revoked")
            .ok_or(Error::NotFound {
                what: "remote environment",
            })?;
        Ok((project, env.remote_max_policy))
    }

    /// Creates a new root thread on a paired remote machine and persists a local proxy thread.
    /// Supports both local-linked projects (`project_id`) AND remote-only projects
    /// (`remote_project_id` without a local workspace, automatically mirroring a virtual project).
    #[expect(
        clippy::too_many_lines,
        reason = "resolves local or remote-only project context, creates remote thread, and persists proxy"
    )]
    fn remote_proxy_thread_create(
        self: &Arc<Self>,
        env_id: &str,
        v: &JsonValue,
    ) -> Result<String, Error> {
        let explicit_remote_pid = opt_str(v, "remote_project_id");
        let (project, env_ceiling, remote_project_id) = if let Some(pid) = opt_str(v, "project_id")
        {
            let (project, ceiling) = self.load_remote_create_context(pid, env_id)?;
            let rpid = self.resolve_remote_project_id(&project.id, env_id, explicit_remote_pid)?;
            (project, ceiling, rpid)
        } else if let Some(rpid) = explicit_remote_pid {
            let ceiling = {
                let g = lock(&self.inner);
                if g.shutting_down {
                    return Err(Error::ShuttingDown);
                }
                g.environments
                    .iter()
                    .find(|e| e.id == env_id && e.status != "revoked")
                    .ok_or(Error::NotFound {
                        what: "remote environment",
                    })?
                    .remote_max_policy
            };
            let proj = self.ensure_mirrored_project_for_remote(
                env_id,
                rpid,
                opt_str(v, "remote_project_name"),
            )?;
            (proj, ceiling, rpid.to_owned())
        } else {
            return Err(Error::InvalidArgument {
                what: "project_id or remote_project_id",
            });
        };
        let driver = opt_str(v, "driver")
            .and_then(|s| s.parse::<DriverKind>().ok())
            .unwrap_or(project.default_driver);
        let model =
            opt_str(v, "model").map_or_else(|| project.default_model.clone(), str::to_owned);
        let title = opt_str(v, "title").map_or_else(|| "New Thread".to_owned(), truncate_title);
        let interaction_mode = opt_str(v, "interaction_mode")
            .and_then(|s| s.parse::<InteractionMode>().ok())
            .unwrap_or(InteractionMode::Default);
        let reasoning_effort = opt_str(v, "reasoning_effort")
            .and_then(|s| s.parse::<ReasoningEffort>().ok())
            .unwrap_or(ReasoningEffort::Medium);
        let requested_policy = opt_str(v, "approval_policy")
            .and_then(|s| s.parse::<ApprovalPolicy>().ok())
            .unwrap_or(project.approval_policy);
        let effective_policy = if interaction_mode == InteractionMode::Plan {
            ApprovalPolicy::ReadOnly
        } else {
            requested_policy.clamp_ceiling(env_ceiling)
        };

        let created = self.remote_call_json(
            env_id,
            &json!({
                "op": "thread_create",
                "project_id": remote_project_id,
                "title": title,
                "driver": driver.as_str(),
                "model": model,
                "interaction_mode": interaction_mode.as_str(),
                "reasoning_effort": reasoning_effort.as_str(),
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
        let host_policy = created
            .get("thread")
            .and_then(|t| t.get("approval_policy"))
            .and_then(JsonValue::as_str)
            .and_then(|s| s.parse::<ApprovalPolicy>().ok())
            .map_or(effective_policy, |p| p.clamp_ceiling(effective_policy));

        let proxy = Self::make_remote_proxy_thread(
            project.id,
            env_id.to_owned(),
            remote_tid,
            remote_branch,
            title,
            driver,
            model,
            interaction_mode,
            reasoning_effort,
            host_policy,
            self.clock.now_ms(),
        );
        let (writer, shared, saved_proxy) = {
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
            let saved = super::remote_connect::upsert_client_proxy_thread_locked(&mut g, proxy);
            (g.writer.clone(), g.shared.clone(), saved)
        };
        commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&saved_proxy)))?;
        self.ensure_peer_subscriber(env_id);
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "thread": saved_proxy }))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "constructs an AgentThread proxy record from validated remote creation fields"
    )]
    fn make_remote_proxy_thread(
        project_id: String,
        environment_id: String,
        remote_thread_id: String,
        branch_name: Option<String>,
        title: String,
        driver: DriverKind,
        model: String,
        interaction_mode: InteractionMode,
        reasoning_effort: ReasoningEffort,
        approval_policy: ApprovalPolicy,
        now_ms: i64,
    ) -> AgentThread {
        AgentThread {
            id: allocate_id("thr"),
            project_id,
            parent_thread_id: None,
            environment_id,
            remote_thread_id: Some(remote_thread_id),
            remote_run_id: None,
            wake_parent: false,
            role: String::new(),
            title,
            status: ThreadStatus::Idle,
            driver,
            model,
            interaction_mode,
            reasoning_effort,
            worktree_mode: WorktreeMode::Isolated,
            approval_policy,
            worktree_path: None,
            branch_name,
            base_commit: None,
            driver_sessions: BTreeMap::new(),
            linked_pr_url: None,
            pr_watch_enabled: false,
            pr_last_state_json: None,
            unread: false,
            pinned: false,
            archived: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        }
    }

    /// Returns `(environment_id, remote_thread_id, remote_run_id)` if `thread_id` is a remote proxy.
    pub(super) fn remote_proxy_target(
        &self,
        thread_id: &str,
    ) -> Option<(String, String, Option<String>)> {
        let g = lock(&self.inner);
        let t = g.threads.iter().find(|t| t.id == thread_id)?;
        if t.environment_id == DEFAULT_ENVIRONMENT_ID {
            return None;
        }
        let rtid = t.remote_thread_id.clone()?;
        Some((t.environment_id.clone(), rtid, t.remote_run_id.clone()))
    }

    /// Fetches live diff/events from the remote peer for a proxy thread when online, falling back
    /// gracefully to locally cached proxy state when offline.
    pub(super) fn remote_proxy_fetch_detail(
        &self,
        env_id: &str,
        remote_tid: &str,
        include_diff: bool,
    ) -> Option<JsonValue> {
        self.remote_call_json(
            env_id,
            &json!({
                "op": "thread_get",
                "thread_id": remote_tid,
                "include_diff": include_diff,
            }),
        )
        .ok()
    }

    /// Starts a follow-up run on a remote proxy thread, persisting a local proxy run record and
    /// ensuring the encrypted SSE subscriber is active before dispatching to the peer.
    #[expect(
        clippy::too_many_lines,
        reason = "creates local proxy run, ensures SSE subscriber, forwards attachments, and commits or rolls back"
    )]
    pub(super) fn remote_proxy_run_start(
        self: &Arc<Self>,
        thread_id: &str,
        prompt: &str,
        interaction_mode: Option<InteractionMode>,
        reasoning_effort: Option<ReasoningEffort>,
        attachments: &[flash_agents::AgentAttachment],
        diff_comments: Option<&JsonValue>,
    ) -> Result<String, Error> {
        let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) else {
            return Err(Error::NotFound {
                what: "remote proxy thread",
            });
        };
        let now = self.clock.now_ms();
        let proxy_run_id = allocate_id("run");
        let (writer, shared, proxy_run, updated_thread) = {
            let mut g = lock(&self.inner);
            if g.shutting_down {
                return Err(Error::ShuttingDown);
            }
            let thread =
                g.threads
                    .iter_mut()
                    .find(|t| t.id == thread_id)
                    .ok_or(Error::NotFound {
                        what: "agent thread",
                    })?;
            if matches!(
                thread.status,
                ThreadStatus::Running | ThreadStatus::WaitingApproval
            ) {
                return Err(Error::InvalidArgument {
                    what: "thread already has an active run",
                });
            }
            let eff_mode = interaction_mode.unwrap_or(thread.interaction_mode);
            let eff_effort = reasoning_effort.unwrap_or(thread.reasoning_effort);
            if thread.title == "New Thread" {
                thread.title = truncate_title(prompt);
            }
            // Clear stale `remote_run_id` from any prior turn before dispatching the new run so
            // early SSE events for the new run backfill cleanly and are never rejected as mismatched.
            thread.remote_run_id = None;
            thread.status = ThreadStatus::Running;
            thread.unread = false;
            thread.updated_at_ms = now;
            let run = AgentRun {
                id: proxy_run_id.clone(),
                thread_id: thread.id.clone(),
                driver: thread.driver,
                model: thread.model.clone(),
                interaction_mode: eff_mode,
                reasoning_effort: eff_effort,
                status: RunStatus::Running,
                prompt: prompt.to_owned(),
                error_message: None,
                input_tokens: 0,
                output_tokens: 0,
                started_at_ms: now,
                finished_at_ms: None,
            };
            let t_clone = thread.clone();
            g.runs.push(run.clone());
            (g.writer.clone(), g.shared.clone(), run, t_clone)
        };
        commit_ops(
            writer.clone(),
            vec![
                WriteOp::AgentThreadPut(thread_to_row(&updated_thread)),
                WriteOp::AgentRunPut(run_to_row(&proxy_run)),
            ],
        )?;
        self.ensure_peer_subscriber(&env_id);

        let mut req_payload = json!({
            "op": "run_start",
            "thread_id": remote_tid,
            "prompt": prompt,
            "interaction_mode": proxy_run.interaction_mode.as_str(),
            "reasoning_effort": proxy_run.reasoning_effort.as_str(),
        });
        if !attachments.is_empty() {
            req_payload["attachments"] =
                serde_json::to_value(attachments).unwrap_or(JsonValue::Null);
        }
        if let Some(dc) = diff_comments.filter(|v| !v.is_null()) {
            req_payload["diff_comments"] = dc.clone();
        }
        let started = self.remote_call_json(&env_id, &req_payload);
        match started {
            Ok(val) => {
                let remote_run_id = val
                    .get("run")
                    .and_then(|r| r.get("id"))
                    .and_then(JsonValue::as_str)
                    .map(ToOwned::to_owned);
                let patched = {
                    let mut g = lock(&self.inner);
                    if let Some(t) = g.threads.iter_mut().find(|t| t.id == thread_id) {
                        t.remote_run_id.clone_from(&remote_run_id);
                        Some(t.clone())
                    } else {
                        None
                    }
                };
                if let Some(t) = patched.as_ref() {
                    let _ = commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(t)));
                }
                emit_agents_changed_force(shared.as_ref());
                to_json(&json!({ "run": proxy_run, "remote_run_id": remote_run_id }))
            }
            Err(err) => {
                self.rollback_failed_proxy_run(thread_id, &proxy_run_id, &err);
                Err(err)
            }
        }
    }

    /// Marks a local proxy thread/run `Failed` when the remote `run_start` RPC fails so SQLite
    /// and Presence never retain ghost `Running` state.
    pub(super) fn rollback_failed_proxy_run(&self, thread_id: &str, run_id: &str, err: &Error) {
        let failed_now = self.clock.now_ms();
        let mut rollback_ops = Vec::new();
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            if let Some(r) = g.runs.iter_mut().find(|r| r.id == run_id) {
                r.status = RunStatus::Failed;
                r.finished_at_ms = Some(failed_now);
                r.error_message = Some(err.to_string());
                rollback_ops.push(WriteOp::AgentRunPut(run_to_row(r)));
            }
            if let Some(t) = g.threads.iter_mut().find(|t| t.id == thread_id) {
                t.status = ThreadStatus::Failed;
                t.updated_at_ms = failed_now;
                rollback_ops.push(WriteOp::AgentThreadPut(thread_to_row(t)));
            }
            (g.writer.clone(), g.shared.clone())
        };
        let _ = commit_ops(writer, rollback_ops);
        emit_agents_changed_force(shared.as_ref());
    }

    /// Wakes an idle parent thread (either locally via `start_run_internal` or remotely via
    /// `remote_proxy_run_start`), respecting `shutting_down` and archived state.
    pub(super) fn dispatch_parent_wakeup(self: &Arc<Self>, parent_id: &str, prompt: &str) {
        let is_remote = {
            let g = lock(&self.inner);
            if g.shutting_down {
                return;
            }
            let Some(p) = g.threads.iter().find(|t| t.id == parent_id) else {
                return;
            };
            if p.archived {
                return;
            }
            p.environment_id != DEFAULT_ENVIRONMENT_ID
        };
        if is_remote {
            let _ = self.remote_proxy_run_start(parent_id, prompt, None, None, &[], None);
        } else {
            let _ = self.start_run_internal(parent_id, prompt, StartRunOptions::default());
        }
    }

    /// Captures a bounded `git diff HEAD` patch from a local thread's worktree or project root
    /// for `thread_handoff(include_patch: true)`.
    pub(super) fn capture_local_worktree_patch(&self, thread: &AgentThread) -> Option<String> {
        let root = thread.worktree_path.clone().or_else(|| {
            lock(&self.inner)
                .projects
                .iter()
                .find(|p| p.id == thread.project_id)
                .map(|p| p.root_path.clone())
        })?;
        let path = Path::new(&root);
        if !path.join(".git").exists() {
            return None;
        }
        let stop = RunStop::new();
        let spec = RunSpec {
            program: std::path::PathBuf::from("git"),
            args: vec![
                std::ffi::OsString::from("diff"),
                std::ffi::OsString::from("HEAD"),
            ],
            cwd: Some(path.to_path_buf()),
            env_add: vec![
                (
                    std::ffi::OsString::from("GIT_TERMINAL_PROMPT"),
                    std::ffi::OsString::from("0"),
                ),
                (
                    std::ffi::OsString::from("LC_ALL"),
                    std::ffi::OsString::from("C"),
                ),
            ],
            env_secret: Vec::new(),
            env_remove: scrubbed_env_keys_from_current(),
            deadline: std::time::Duration::from_secs(15),
            capture: Some(Capture::plain(512 * 1024, false)),
            purpose: "agents.git.handoff_diff",
            is_secret: false,
        };
        let out = run_program(&spec, &stop);
        if !matches!(out.outcome, RunOutcome::Exited(0)) {
            return None;
        }
        let text = String::from_utf8_lossy(&out.output).into_owned();
        (!text.trim().is_empty()).then_some(text)
    }

    /// Forwards a secret submission over the dedicated fixed-bucket padded E2EE endpoint when
    /// `run_id` belongs to a remote proxy thread.
    pub(super) fn try_remote_secret_submit(
        &self,
        run_id: &str,
        request_id: &str,
        secret: &SecretBytes,
    ) -> Option<Result<bool, Error>> {
        let (env_id, remote_run_id) = self.find_remote_run_target(run_id)?;
        let res = self.peer_client(&env_id).and_then(|c| {
            c.submit_secret(&remote_run_id, request_id, secret)
                .map_err(|e| map_agent_err(&e))
        });
        Some(res)
    }

    /// Forwards a secret denial to the owning remote peer when `run_id` belongs to a proxy thread.
    pub(super) fn try_remote_secret_deny(
        &self,
        run_id: &str,
        request_id: &str,
    ) -> Option<Result<bool, Error>> {
        let (env_id, remote_run_id) = self.find_remote_run_target(run_id)?;
        let res = self
            .remote_call_json(
                &env_id,
                &json!({
                    "op": "secret_deny",
                    "run_id": remote_run_id,
                    "request_id": request_id,
                }),
            )
            .map(|v| v.get("ok").and_then(JsonValue::as_bool).unwrap_or(false));
        Some(res)
    }

    /// Forwards an approval decision to the owning remote peer if `approval_id` belongs to a proxy.
    pub(super) fn try_remote_approval_decide(
        &self,
        approval_id: &str,
        decision: ApprovalDecision,
    ) -> Option<Result<String, Error>> {
        let env_id = {
            let g = lock(&self.inner);
            let appr = g.approvals.iter().find(|a| a.id == approval_id)?;
            let thread = g.threads.iter().find(|t| t.id == appr.thread_id)?;
            if thread.environment_id == DEFAULT_ENVIRONMENT_ID {
                return None;
            }
            thread.environment_id.clone()
        };
        let res = self.remote_call_json(
            &env_id,
            &json!({
                "op": "approval_decide",
                "approval_id": approval_id,
                "decision": decision.as_str(),
            }),
        );
        match res {
            Ok(_) => {
                let now = self.clock.now_ms();
                let (writer, shared) = {
                    let mut g = lock(&self.inner);
                    if let Some(a) = g.approvals.iter_mut().find(|a| a.id == approval_id) {
                        a.decision = decision;
                        a.resolved_at_ms = Some(now);
                    }
                    (g.writer.clone(), g.shared.clone())
                };
                let _ = commit_op(
                    writer,
                    WriteOp::AgentApprovalResolve {
                        id: approval_id.to_owned(),
                        decision: decision.as_str().to_owned(),
                        resolved_at: now,
                    },
                );
                emit_agents_changed_force(shared.as_ref());
                Some(to_json(&json!({ "ok": true, "remote": true })))
            }
            Err(err) => Some(Err(err)),
        }
    }

    /// Forwards a run cancel to a remote peer (or queues it in `agent_remote_pending_ops` if offline).
    pub(super) fn try_remote_run_cancel(
        &self,
        run_id: Option<&str>,
        thread_id: Option<&str>,
    ) -> Option<Result<String, Error>> {
        let (env_id, remote_run_id) = if let Some(rid) = run_id {
            self.find_remote_run_target(rid)?
        } else {
            let tid = thread_id?;
            let (env_id, _, rrid) = self.remote_proxy_target(tid)?;
            (env_id, rrid?)
        };
        let cmd = json!({ "op": "run_cancel", "run_id": remote_run_id });
        if self.remote_call_json(&env_id, &cmd).is_err() {
            self.enqueue_pending_remote_op(&env_id, "run_cancel", &cmd);
            return Some(to_json(&json!({ "ok": true, "queued_offline": true })));
        }
        Some(to_json(&json!({ "ok": true, "remote": true })))
    }

    fn find_remote_run_target(&self, run_id: &str) -> Option<(String, String)> {
        let g = lock(&self.inner);
        if let Some(run) = g.runs.iter().find(|r| r.id == run_id)
            && let Some(thread) = g.threads.iter().find(|t| t.id == run.thread_id)
            && thread.environment_id != DEFAULT_ENVIRONMENT_ID
        {
            return Some((
                thread.environment_id.clone(),
                thread
                    .remote_run_id
                    .clone()
                    .unwrap_or_else(|| run_id.to_owned()),
            ));
        }
        // Fallback: UI or Secret Card may supply the Host's `remote_run_id` directly.
        let thread = g.threads.iter().find(|t| {
            t.environment_id != DEFAULT_ENVIRONMENT_ID && t.remote_run_id.as_deref() == Some(run_id)
        })?;
        Some((thread.environment_id.clone(), run_id.to_owned()))
    }
}
