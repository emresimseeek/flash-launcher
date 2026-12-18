//! Background agent run execution worker, event persistence, approval gate wiring, and
//! automation triggering.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use flash_agents::{
    AcpServerConfig, AcpStdioDriver, AgentApproval, AgentAttachment, AgentError, AgentEvent,
    AgentEventSink, AgentRun, AgyCliDriver, ApprovalDecision, ApprovalGate, ApprovalPolicy,
    ClaudeCliDriver, CodexCliDriver, DriverKind, DriverRunRequest, ExternalCliRequest,
    HandoffContextInput, HandoffTurn, InteractionMode, McpToolBridge, NativeDriver,
    ProjectMcpOverride, ProjectMcpTrust, ReasoningEffort, RunStatus, ThreadStatus,
    build_driver_handoff_context, inspect_repo_mcp_manifest, resolve_effective_mcp_plan,
};
use flash_ai::{AiMessageInput, AiRole};
use flash_plugin_host::program::RunStop;
use flash_store::WriteOp;
use serde_json::json;
use tracing::{info, warn};

use crate::ai::AiService;
use crate::clock::CoreClock;
use crate::core::mcp::McpService;
use crate::settings::AgentsSettings;
use crate::sync::lock;

use super::convert::{CoreMcpBridge, approval_to_row, event_to_row, run_to_row, thread_to_row};
use super::{AgentsInner, AgentsService, emit_agents_changed_force, emit_agents_changed_throttled};

const MAX_RETAINED_LIVE_EVENTS: usize = 200;

/// Inputs captured before spawning a run worker thread.
pub(super) struct RunLaunch {
    pub(super) run: AgentRun,
    pub(super) project_id: String,
    pub(super) project_root: PathBuf,
    pub(super) worktree_root: PathBuf,
    pub(super) data_dir: PathBuf,
    pub(super) base_commit: Option<String>,
    pub(super) policy: ApprovalPolicy,
    pub(super) interaction_mode: InteractionMode,
    pub(super) reasoning_effort: ReasoningEffort,
    pub(super) is_automation: bool,
    pub(super) origin_peer_env_id: Option<String>,
    pub(super) provider_override: Option<String>,
    pub(super) resume_session_id: Option<String>,
    pub(super) prior_history: Vec<AiMessageInput>,
    pub(super) handoff_turns: Vec<HandoffTurn>,
    pub(super) switched_from: Option<DriverKind>,
    pub(super) mcp_write_enabled: bool,
    pub(super) mcp_overrides: Vec<ProjectMcpOverride>,
    pub(super) mcp_trusts: Vec<ProjectMcpTrust>,
    pub(super) thread_mcp_pinned: Vec<String>,
    pub(super) thread_mcp_disabled: Vec<String>,
    pub(super) attachments: Vec<AgentAttachment>,
    pub(super) runtime_prompt_suffix: String,
    pub(super) settings: AgentsSettings,
    pub(super) stop: Arc<RunStop>,
    pub(super) gate: Arc<ApprovalGate>,
}

/// Event sink bridging live `flash_agents::AgentEvent` notifications into SQLite persistence,
/// in-memory `AgentsInner` state, and 30ms coalesced `Notice::AgentsChanged` delivery.
struct CoreAgentEventSink {
    inner: Arc<Mutex<AgentsInner>>,
    service: Weak<AgentsService>,
    clock: Arc<CoreClock>,
    run_id: String,
    thread_id: String,
    origin_peer_env_id: Option<String>,
    seq: AtomicI64,
    last_delta_emit_ms: AtomicU64,
    last_remote_live_ms: AtomicU64,
    started: Instant,
}

impl CoreAgentEventSink {
    fn new(
        inner: Arc<Mutex<AgentsInner>>,
        service: Weak<AgentsService>,
        clock: Arc<CoreClock>,
        run_id: String,
        thread_id: String,
        origin_peer_env_id: Option<String>,
    ) -> Self {
        Self {
            inner,
            service,
            clock,
            run_id,
            thread_id,
            origin_peer_env_id,
            seq: AtomicI64::new(1),
            last_delta_emit_ms: AtomicU64::new(0),
            last_remote_live_ms: AtomicU64::new(0),
            started: Instant::now(),
        }
    }
}

impl AgentEventSink for CoreAgentEventSink {
    #[expect(
        clippy::too_many_lines,
        reason = "handles event persistence, live tail, approval state transitions, and throttled UI notice"
    )]
    fn emit(&self, event: AgentEvent) {
        let now_ms = self.clock.now_ms();
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let is_streaming_delta = matches!(
            event,
            AgentEvent::TextDelta { .. } | AgentEvent::ReasoningDelta { .. }
        );

        let mut ops = Vec::new();
        if let Some(row) = event_to_row(&self.run_id, &self.thread_id, seq, &event, now_ms) {
            ops.push(WriteOp::AgentEventPut(row));
        }

        let (writer, shared, live_text_snapshot) = {
            let mut g = lock(&self.inner);
            let tail = g.live_events.entry(self.run_id.clone()).or_default();
            tail.push(event.clone());
            if tail.len() > MAX_RETAINED_LIVE_EVENTS {
                let drain = tail.len() - MAX_RETAINED_LIVE_EVENTS;
                tail.drain(..drain);
            }

            match &event {
                AgentEvent::ApprovalRequested {
                    approval_id,
                    call_id,
                    tool_name,
                    source,
                    risk,
                    summary,
                    can_allow_thread,
                    ..
                } => {
                    let record = AgentApproval {
                        id: approval_id.clone(),
                        run_id: self.run_id.clone(),
                        thread_id: self.thread_id.clone(),
                        call_id: call_id.clone(),
                        tool_name: tool_name.clone(),
                        source: *source,
                        risk: *risk,
                        summary: summary.clone(),
                        arguments_json: "{}".to_owned(),
                        can_allow_thread: *can_allow_thread,
                        decision: ApprovalDecision::Pending,
                        created_at_ms: now_ms,
                        resolved_at_ms: None,
                    };
                    ops.push(WriteOp::AgentApprovalPut(approval_to_row(&record)));
                    g.approvals.push(record);
                    if let Some(t) = g.threads.iter_mut().find(|t| t.id == self.thread_id) {
                        t.status = ThreadStatus::WaitingApproval;
                        t.updated_at_ms = now_ms;
                        ops.push(WriteOp::AgentThreadPut(thread_to_row(t)));
                    }
                    if let Some(r) = g.runs.iter_mut().find(|r| r.id == self.run_id) {
                        r.status = RunStatus::WaitingApproval;
                        ops.push(WriteOp::AgentRunPut(run_to_row(r)));
                    }
                }
                AgentEvent::ApprovalResolved {
                    approval_id,
                    decision,
                    ..
                } => {
                    if let Some(a) = g.approvals.iter_mut().find(|a| a.id == *approval_id) {
                        a.decision = *decision;
                        a.resolved_at_ms = Some(now_ms);
                    }
                    ops.push(WriteOp::AgentApprovalResolve {
                        id: approval_id.clone(),
                        decision: decision.as_str().to_owned(),
                        resolved_at: now_ms,
                    });
                    let still_waiting = g.approvals.iter().any(|a| {
                        a.thread_id == self.thread_id && a.decision == ApprovalDecision::Pending
                    });
                    if !still_waiting {
                        if let Some(t) = g.threads.iter_mut().find(|t| t.id == self.thread_id)
                            && t.status == ThreadStatus::WaitingApproval
                        {
                            t.status = ThreadStatus::Running;
                            t.updated_at_ms = now_ms;
                            ops.push(WriteOp::AgentThreadPut(thread_to_row(t)));
                        }
                        if let Some(r) = g.runs.iter_mut().find(|r| r.id == self.run_id)
                            && r.status == RunStatus::WaitingApproval
                        {
                            r.status = RunStatus::Running;
                            ops.push(WriteOp::AgentRunPut(run_to_row(r)));
                        }
                    }
                }
                AgentEvent::TextDelta { delta, .. } => {
                    let entry = g.live_text.entry(self.run_id.clone()).or_default();
                    entry.push_str(delta);
                }
                AgentEvent::UsageReported {
                    input_tokens,
                    output_tokens,
                    ..
                } => {
                    if let Some(r) = g.runs.iter_mut().find(|r| r.id == self.run_id) {
                        r.input_tokens = *input_tokens;
                        r.output_tokens = *output_tokens;
                    }
                }
                _ => {}
            }
            let snap = if is_streaming_delta {
                g.live_text.get(&self.run_id).cloned()
            } else {
                None
            };
            (g.writer.clone(), g.shared.clone(), snap)
        };

        if let Some(w) = writer {
            for op in ops {
                w.send(op);
            }
        }

        if is_streaming_delta {
            let elapsed = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
            emit_agents_changed_throttled(shared.as_ref(), &self.last_delta_emit_ms, elapsed);
            // Coalesce ephemeral (`outbox_seq: 0`) live streaming frames to ~150ms for remote peers.
            let prev_remote = self.last_remote_live_ms.load(Ordering::Acquire);
            if elapsed.saturating_sub(prev_remote) >= 150
                && self
                    .last_remote_live_ms
                    .compare_exchange(prev_remote, elapsed, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                && let Some(svc) = self.service.upgrade()
            {
                svc.broadcast_remote_live_for_thread(
                    &self.thread_id,
                    self.origin_peer_env_id.as_deref(),
                    "run_live",
                    &json!({
                        "remote_thread_id": self.thread_id,
                        "remote_run_id": self.run_id,
                        "live_text": live_text_snapshot,
                    }),
                );
            }
        } else {
            emit_agents_changed_force(shared.as_ref());
            if let Some(svc) = self.service.upgrade() {
                forward_remote_sink_milestone(
                    &svc,
                    self.origin_peer_env_id.as_deref(),
                    &self.thread_id,
                    &self.run_id,
                    &event,
                );
            }
        }
    }
}

/// Spawns one background worker thread for `launch` whose slot was pre-reserved in `active_runs`.
pub(super) fn spawn_run_worker(
    service: Weak<AgentsService>,
    inner: &Arc<Mutex<AgentsInner>>,
    clock: &Arc<CoreClock>,
    ai: Option<Arc<AiService>>,
    mcp: Option<Arc<McpService>>,
    launch: RunLaunch,
) -> Result<(), crate::error::Error> {
    let run_id = launch.run.id.clone();
    let worker_inner = Arc::clone(inner);
    let worker_clock = Arc::clone(clock);
    let worker_run_id = run_id.clone();
    let handle = thread::Builder::new()
        .name(format!("flash-agent-{}", &run_id[..run_id.len().min(12)]))
        .spawn(move || {
            execute_run_worker(
                &service,
                &worker_inner,
                &worker_clock,
                ai.as_ref(),
                mcp.as_ref(),
                launch,
            );
        })
        .map_err(|source| crate::error::Error::Io {
            context: "spawning agent run worker thread",
            source,
        })?;

    let mut finished_handle = None;
    {
        let mut g = lock(inner);
        if let Some(slot) = g.active_runs.get_mut(&worker_run_id) {
            slot.worker = Some(handle);
        } else {
            // Worker already completed & removed itself from `active_runs` (or shutdown drained it).
            finished_handle = Some(handle);
        }
    }
    if let Some(h) = finished_handle {
        let _ = h.join();
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "dispatches driver execution, captures session & usage, and finalizes thread/run state"
)]
fn execute_run_worker(
    service: &Weak<AgentsService>,
    inner: &Arc<Mutex<AgentsInner>>,
    clock: &Arc<CoreClock>,
    ai: Option<&Arc<AiService>>,
    mcp: Option<&Arc<McpService>>,
    launch: RunLaunch,
) {
    let started_instant = Instant::now();
    let run_id = launch.run.id.clone();
    let thread_id = launch.run.thread_id.clone();
    let origin_peer_env_id = launch.origin_peer_env_id.clone();
    let driver = launch.run.driver;
    let sink = CoreAgentEventSink::new(
        Arc::clone(inner),
        Weak::clone(service),
        Arc::clone(clock),
        run_id.clone(),
        thread_id.clone(),
        origin_peer_env_id.clone(),
    );

    let handoff_context = launch.switched_from.map(|prev| {
        build_driver_handoff_context(&HandoffContextInput {
            thread_title: "",
            from_driver: prev,
            to_driver: driver,
            to_model: &launch.run.model,
            branch_name: None,
            diff_summary: None,
            recent_turns: &launch.handoff_turns,
            pending_note: None,
        })
    });

    let effective_mcp_plan = if launch.settings.mcp_bridge_enabled {
        let global_servers = mcp.map_or_else(Vec::new, |svc| svc.enabled_server_names());
        let repo_manifest = inspect_repo_mcp_manifest(&launch.project_root)
            .ok()
            .flatten();
        let plan = resolve_effective_mcp_plan(
            &global_servers,
            repo_manifest,
            &launch.mcp_trusts,
            &launch.mcp_overrides,
            &launch.thread_mcp_pinned,
            &launch.thread_mcp_disabled,
        );
        if let Some(ref untrusted) = plan.untrusted_manifest {
            sink.emit(AgentEvent::RepoMcpTrustRequired {
                project_id: launch.project_id.clone(),
                rel_path: untrusted.rel_path.clone(),
                sha256_hex: untrusted.sha256_hex.clone(),
                server_count: u32::try_from(untrusted.servers.len()).unwrap_or(u32::MAX),
            });
        }
        Some(plan)
    } else {
        None
    };

    let allow_mcp_write = launch.mcp_write_enabled
        && launch.interaction_mode != InteractionMode::Plan
        && launch.policy != ApprovalPolicy::ReadOnly;
    // Remote-originated runs never get access to the Host machine's personal `/s/flash` tools.
    let allow_flash_personal = origin_peer_env_id.is_none();
    let allowed_server_set: Option<BTreeSet<String>> = effective_mcp_plan
        .as_ref()
        .map(|p| p.active_servers.iter().cloned().collect());
    let mcp_bridge: Option<Box<dyn McpToolBridge>> = if launch.settings.mcp_bridge_enabled {
        mcp.map(|svc| {
            Box::new(CoreMcpBridge::new(
                Arc::clone(svc),
                allow_mcp_write,
                allow_flash_personal,
                allowed_server_set,
            )) as Box<dyn McpToolBridge>
        })
    } else {
        None
    };

    let gateway_mcp_servers = if launch.settings.mcp_bridge_enabled {
        mcp.map_or_else(Vec::new, |svc| {
            let names = effective_mcp_plan
                .as_ref()
                .map_or(&[][..], |p| p.active_servers.as_slice());
            svc.build_agent_gateway_endpoints(names, allow_mcp_write, allow_flash_personal)
        })
    } else {
        Vec::new()
    };

    let final_status: RunStatus;
    let mut final_text = String::new();
    let mut input_tokens = 0_u64;
    let mut output_tokens = 0_u64;
    let error_message: Option<String>;
    let mut captured_session: Option<String> = None;

    match driver {
        DriverKind::Native => {
            let Some(ai_svc) = ai else {
                final_status = RunStatus::Failed;
                error_message = Some("Flash AI service is unavailable".to_owned());
                sink.emit(AgentEvent::Error {
                    run_id: run_id.clone(),
                    code: "ai_unavailable".to_owned(),
                    message: "Flash AI service is unavailable".to_owned(),
                    recoverable: false,
                });
                finalize_run(
                    service,
                    inner,
                    clock,
                    FinalizeParams {
                        run_id,
                        thread_id,
                        origin_peer_env_id,
                        driver,
                        status: final_status,
                        final_text,
                        input_tokens,
                        output_tokens,
                        error_message,
                        captured_session,
                    },
                );
                return;
            };
            let provider_hint = launch
                .provider_override
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    (!launch.settings.default_provider.is_empty())
                        .then_some(launch.settings.default_provider.as_str())
                });
            let model_hint = (!launch.run.model.is_empty())
                .then_some(launch.run.model.as_str())
                .or_else(|| {
                    (!launch.settings.default_model.is_empty())
                        .then_some(launch.settings.default_model.as_str())
                });
            let (provider, resolved_model, provider_config, _default_effort, temperature) =
                ai_svc.resolve_agent_provider(provider_hint, model_hint);

            let user_prompt = if launch.runtime_prompt_suffix.is_empty() {
                launch.run.prompt.clone()
            } else {
                format!("{}{}", launch.run.prompt, launch.runtime_prompt_suffix)
            };
            let req = DriverRunRequest {
                run_id: run_id.clone(),
                thread_id: thread_id.clone(),
                project_id: launch.project_id.clone(),
                worktree_root: launch.worktree_root.clone(),
                data_dir: launch.data_dir.clone(),
                base_commit: launch.base_commit.clone(),
                policy: launch.policy,
                interaction_mode: launch.interaction_mode,
                is_automation: launch.is_automation,
                provider,
                provider_config,
                model: resolved_model,
                temperature,
                reasoning_effort: launch.reasoning_effort.to_ai_effort(),
                user_prompt,
                attachments: launch.attachments,
                history: launch.prior_history,
                global_memories: Vec::new(),
                handoff_context,
                max_steps: launch.settings.max_steps_per_run,
            };
            let host_bridge = super::preview_ops::SparksHostToolBridge::new(
                Weak::clone(service),
                thread_id.clone(),
                run_id.clone(),
                allow_flash_personal,
                launch.interaction_mode != InteractionMode::Plan
                    && launch.policy != ApprovalPolicy::ReadOnly,
            );
            match NativeDriver::run_with_host_bridge(
                &req,
                &launch.stop,
                &launch.gate,
                &sink,
                mcp_bridge.as_deref(),
                Some(&host_bridge),
            ) {
                Ok(out) => {
                    final_status = out.status;
                    final_text = out.final_text;
                    input_tokens = out.input_tokens;
                    output_tokens = out.output_tokens;
                    error_message = out.error_message;
                }
                Err(err) => {
                    final_status = RunStatus::Failed;
                    error_message = Some(sanitize_driver_err(&err));
                }
            }
        }
        DriverKind::ClaudeCli
        | DriverKind::CodexCli
        | DriverKind::AgyCli
        | DriverKind::AcpStdio => {
            let prompt_with_handoff = match handoff_context {
                Some(ctx) => format!(
                    "{ctx}\n\nUser request:\n{}{}",
                    launch.run.prompt, launch.runtime_prompt_suffix
                ),
                None => format!("{}{}", launch.run.prompt, launch.runtime_prompt_suffix),
            };
            let ext_req = ExternalCliRequest {
                run_id: run_id.clone(),
                thread_id: thread_id.clone(),
                worktree_root: launch.worktree_root.clone(),
                prompt: prompt_with_handoff,
                attachments: launch.attachments,
                model: launch.run.model.clone(),
                resume_session_id: launch.resume_session_id.clone(),
                policy: launch.policy,
                interaction_mode: launch.interaction_mode,
                reasoning_effort: launch.reasoning_effort,
                is_automation: launch.is_automation,
                base_commit: launch.base_commit.clone(),
                binary_override: None,
                extra_args: Vec::new(),
                mcp_config_json: None,
                mcp_servers: gateway_mcp_servers,
                timeout: Some(Duration::from_millis(launch.settings.run_timeout_ms)),
            };
            let res = match driver {
                DriverKind::ClaudeCli => ClaudeCliDriver::run(&ext_req, &launch.stop, &sink),
                DriverKind::CodexCli => CodexCliDriver::run(&ext_req, &launch.stop, &sink),
                DriverKind::AgyCli => AgyCliDriver::run(&ext_req, &launch.stop, &sink),
                DriverKind::AcpStdio => {
                    let bin = launch.settings.acp_binary.trim();
                    if bin.is_empty() {
                        Err(AgentError::InvalidInput(
                            "agents.acp_binary is not configured".to_owned(),
                        ))
                    } else {
                        let srv = AcpServerConfig {
                            command: PathBuf::from(bin),
                            args: launch.settings.acp_args.clone(),
                        };
                        AcpStdioDriver::run(&srv, &ext_req, &launch.stop, &launch.gate, &sink)
                    }
                }
                DriverKind::Native => unreachable!(),
            };
            match res {
                Ok(out) => {
                    final_status = out.status;
                    final_text = out.final_text;
                    input_tokens = out.input_tokens;
                    output_tokens = out.output_tokens;
                    error_message = out.error_message;
                    captured_session = out.session_id;
                }
                Err(err) => {
                    final_status = RunStatus::Failed;
                    let msg = sanitize_driver_err(&err);
                    sink.emit(AgentEvent::Error {
                        run_id: run_id.clone(),
                        code: "driver_failed".to_owned(),
                        message: msg.clone(),
                        recoverable: false,
                    });
                    error_message = Some(msg);
                }
            }
        }
    }

    let elapsed_ms = u64::try_from(started_instant.elapsed().as_millis()).unwrap_or(0);
    if final_status == RunStatus::Failed {
        warn!(
            target: "flash::agents",
            run_id = %run_id,
            driver = driver.as_str(),
            duration_ms = elapsed_ms,
            "agent run failed"
        );
    } else {
        info!(
            target: "flash::agents",
            run_id = %run_id,
            driver = driver.as_str(),
            status = final_status.as_str(),
            duration_ms = elapsed_ms,
            input_tokens,
            output_tokens,
            "agent run finished"
        );
    }

    finalize_run(
        service,
        inner,
        clock,
        FinalizeParams {
            run_id,
            thread_id,
            origin_peer_env_id,
            driver,
            status: final_status,
            final_text,
            input_tokens,
            output_tokens,
            error_message,
            captured_session,
        },
    );
}

struct FinalizeParams {
    run_id: String,
    thread_id: String,
    origin_peer_env_id: Option<String>,
    driver: DriverKind,
    status: RunStatus,
    final_text: String,
    input_tokens: u64,
    output_tokens: u64,
    error_message: Option<String>,
    captured_session: Option<String>,
}

#[expect(
    clippy::too_many_lines,
    reason = "finalizes run/thread/approvals, emits remote outbox terminal event, and handles parent wakeup"
)]
fn finalize_run(
    service: &Weak<AgentsService>,
    inner: &Arc<Mutex<AgentsInner>>,
    clock: &Arc<CoreClock>,
    params: FinalizeParams,
) {
    let now_ms = clock.now_ms();
    let mut ops = Vec::new();
    let mut wake_parent_request: Option<(String, String)> = None;
    let (writer, shared) = {
        let mut g = lock(inner);
        g.active_runs.remove(&params.run_id);

        if let Some(run) = g.runs.iter_mut().find(|r| r.id == params.run_id) {
            run.status = params.status;
            run.input_tokens = params.input_tokens;
            run.output_tokens = params.output_tokens;
            run.error_message.clone_from(&params.error_message);
            run.finished_at_ms = Some(now_ms);
            ops.push(WriteOp::AgentRunPut(run_to_row(run)));
        }

        if !params.final_text.is_empty() {
            g.live_text
                .insert(params.run_id.clone(), params.final_text.clone());
        }

        for approval in &mut g.approvals {
            if approval.run_id == params.run_id && approval.decision == ApprovalDecision::Pending {
                approval.decision = ApprovalDecision::Cancelled;
                approval.resolved_at_ms = Some(now_ms);
                ops.push(WriteOp::AgentApprovalResolve {
                    id: approval.id.clone(),
                    decision: ApprovalDecision::Cancelled.as_str().to_owned(),
                    resolved_at: now_ms,
                });
            }
        }

        let mut completed_parent_info: Option<(String, String, bool)> = None;
        if let Some(thread) = g.threads.iter_mut().find(|t| t.id == params.thread_id) {
            if let Some(sid) = params.captured_session
                && !sid.trim().is_empty()
            {
                thread.driver_sessions.insert(params.driver, sid);
            }
            thread.status = match params.status {
                RunStatus::Completed => ThreadStatus::Completed,
                RunStatus::Failed => ThreadStatus::Failed,
                RunStatus::Cancelled | RunStatus::Interrupted => ThreadStatus::Idle,
                RunStatus::Queued | RunStatus::Running => ThreadStatus::Running,
                RunStatus::WaitingApproval => ThreadStatus::WaitingApproval,
            };
            if matches!(params.status, RunStatus::Completed | RunStatus::Failed) {
                thread.unread = true;
            }
            thread.updated_at_ms = now_ms;
            if let Some(pid) = thread.parent_thread_id.clone() {
                completed_parent_info = Some((pid, thread.role.clone(), thread.wake_parent));
            }
            ops.push(WriteOp::AgentThreadPut(thread_to_row(thread)));
        }

        // Reactive parent notification when a delegated child run reaches a terminal status.
        if let Some((parent_id, child_role, wake_flag)) = completed_parent_info {
            let summary_excerpt: String = params.final_text.chars().take(1_000).collect();
            let ev = AgentEvent::ChildCompleted {
                parent_thread_id: parent_id.clone(),
                child_thread_id: params.thread_id.clone(),
                child_run_id: params.run_id.clone(),
                role: child_role.clone(),
                status: params.status,
                summary: summary_excerpt.clone(),
            };
            let parent_run_id = g
                .runs
                .iter()
                .filter(|r| r.thread_id == parent_id)
                .max_by_key(|r| r.started_at_ms)
                .map(|r| r.id.clone());
            if let Some(prid) = parent_run_id {
                g.live_events
                    .entry(prid.clone())
                    .or_default()
                    .push(ev.clone());
                if let Some(row) = event_to_row(&prid, &parent_id, now_ms, &ev, now_ms) {
                    ops.push(WriteOp::AgentEventPut(row));
                }
            }
            let (parent_archived, parent_busy) =
                if let Some(parent) = g.threads.iter_mut().find(|t| t.id == parent_id) {
                    parent.unread = true;
                    parent.updated_at_ms = now_ms;
                    ops.push(WriteOp::AgentThreadPut(thread_to_row(parent)));
                    let remote_busy = parent.environment_id != flash_agents::DEFAULT_ENVIRONMENT_ID
                        && matches!(
                            parent.status,
                            ThreadStatus::Running | ThreadStatus::WaitingApproval
                        );
                    (parent.archived, remote_busy)
                } else {
                    (true, true)
                };
            let local_busy = g.active_runs.values().any(|h| h.thread_id == parent_id);
            if wake_flag
                && g.settings.remote_auto_wake_parent
                && params.status != RunStatus::Cancelled
                && !parent_archived
                && !parent_busy
                && !local_busy
            {
                let prompt = format!(
                    "Child subagent ({child_role}, thread {}) finished with status {}.\n\nSummary:\n{}",
                    params.thread_id,
                    params.status.as_str(),
                    summary_excerpt
                );
                wake_parent_request = Some((parent_id, prompt));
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

    if let Some(svc) = service.upgrade() {
        let summary_excerpt: String = params.final_text.chars().take(2_000).collect();
        svc.broadcast_remote_outbox_for_thread(
            &params.thread_id,
            params.origin_peer_env_id.as_deref(),
            "run_terminal",
            &json!({
                "remote_thread_id": params.thread_id,
                "remote_run_id": params.run_id,
                "status": params.status.as_str(),
                "summary": summary_excerpt,
                "error_message": params.error_message,
                "input_tokens": params.input_tokens,
                "output_tokens": params.output_tokens,
            }),
        );
    }

    if let Some((parent_id, wake_prompt)) = wake_parent_request
        && let Some(svc) = service.upgrade()
    {
        svc.dispatch_parent_wakeup(&parent_id, &wake_prompt);
    }
}

fn forward_remote_sink_milestone(
    svc: &AgentsService,
    origin_peer_env_id: Option<&str>,
    thread_id: &str,
    run_id: &str,
    event: &AgentEvent,
) {
    match event {
        AgentEvent::ApprovalRequested {
            approval_id,
            call_id,
            tool_name,
            source,
            risk,
            summary,
            can_allow_thread,
            ..
        } => {
            svc.broadcast_remote_outbox_for_thread(
                thread_id,
                origin_peer_env_id,
                "approval_requested",
                &json!({
                    "remote_thread_id": thread_id,
                    "remote_run_id": run_id,
                    "approval_id": approval_id,
                    "call_id": call_id,
                    "tool_name": tool_name,
                    "source": source.as_str(),
                    "risk": risk.as_str(),
                    "summary": summary,
                    "arguments_json": "{}",
                    "can_allow_thread": can_allow_thread,
                }),
            );
        }
        AgentEvent::ApprovalResolved {
            approval_id,
            decision,
            ..
        } => {
            svc.broadcast_remote_outbox_for_thread(
                thread_id,
                origin_peer_env_id,
                "approval_resolved",
                &json!({
                    "remote_thread_id": thread_id,
                    "remote_run_id": run_id,
                    "approval_id": approval_id,
                    "decision": decision.as_str(),
                }),
            );
        }
        AgentEvent::SecretRequested { .. } => {
            svc.broadcast_remote_outbox_for_thread(
                thread_id,
                origin_peer_env_id,
                "secret_requested",
                &json!({
                    "remote_thread_id": thread_id,
                    "remote_run_id": run_id,
                    "event": event,
                }),
            );
        }
        AgentEvent::SecretResolved { .. } => {
            svc.broadcast_remote_outbox_for_thread(
                thread_id,
                origin_peer_env_id,
                "secret_resolved",
                &json!({
                    "remote_thread_id": thread_id,
                    "remote_run_id": run_id,
                    "event": event,
                }),
            );
        }
        AgentEvent::ToolCallStarted { .. }
        | AgentEvent::ToolCallCompleted { .. }
        | AgentEvent::StatusChanged { .. }
        | AgentEvent::Error { .. } => {
            svc.broadcast_remote_live_for_thread(
                thread_id,
                origin_peer_env_id,
                "run_live",
                &json!({
                    "remote_thread_id": thread_id,
                    "remote_run_id": run_id,
                    "event": event,
                }),
            );
        }
        _ => {}
    }
}

fn sanitize_driver_err(err: &AgentError) -> String {
    match err {
        AgentError::GitNotFound => "git executable not found".to_owned(),
        AgentError::WorktreeDirty => "worktree has uncommitted changes".to_owned(),
        AgentError::PolicyDenied { reason } | AgentError::PathViolation { reason } => {
            reason.clone()
        }
        AgentError::InvalidInput(msg) => msg.clone(),
        AgentError::SizeLimitExceeded { what, limit_bytes } => {
            format!("{what} exceeded {limit_bytes} bytes")
        }
        AgentError::GitFailed { context, code } => {
            format!("git failed while {context} (exit: {code:?})")
        }
        AgentError::Serialization(_) => "invalid JSON response from driver".to_owned(),
        AgentError::Io { context, .. } => format!("i/o error while {context}"),
    }
}

/// Builds bounded prior `AiMessageInput` history for a follow-up native run on a thread.
pub(super) fn build_prior_history(
    runs: &[AgentRun],
    live_text: &std::collections::HashMap<String, String>,
    thread_id: &str,
) -> (Vec<AiMessageInput>, Vec<HandoffTurn>) {
    let mut thread_runs: Vec<&AgentRun> = runs
        .iter()
        .filter(|r| r.thread_id == thread_id && r.status == RunStatus::Completed)
        .collect();
    thread_runs.sort_by_key(|r| r.started_at_ms);

    let mut history = Vec::new();
    let mut handoff = Vec::new();
    for run in thread_runs {
        if !run.prompt.trim().is_empty() {
            history.push(AiMessageInput {
                role: AiRole::User,
                content: run.prompt.clone(),
                image: None,
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                tool_name: None,
            });
            handoff.push(HandoffTurn {
                role: "user".to_owned(),
                content: run.prompt.clone(),
            });
        }
        if let Some(reply) = live_text.get(&run.id)
            && !reply.trim().is_empty()
        {
            history.push(AiMessageInput {
                role: AiRole::Assistant,
                content: reply.clone(),
                image: None,
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                tool_name: None,
            });
            handoff.push(HandoffTurn {
                role: "assistant".to_owned(),
                content: reply.clone(),
            });
        }
    }
    (history, handoff)
}
