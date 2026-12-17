//! Background agent run execution worker, event persistence, approval gate wiring, and
//! automation triggering.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flash_agents::{
    AcpServerConfig, AcpStdioDriver, AgentApproval, AgentError, AgentEvent, AgentEventSink,
    AgentRun, AgyCliDriver, ApprovalDecision, ApprovalGate, ApprovalPolicy, ClaudeCliDriver,
    CodexCliDriver, DriverKind, DriverRunRequest, ExternalCliRequest, HandoffContextInput,
    HandoffTurn, McpToolBridge, NativeDriver, RunStatus, ThreadStatus,
    build_driver_handoff_context,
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
use super::{AgentsInner, emit_agents_changed_force, emit_agents_changed_throttled};

const MAX_RETAINED_LIVE_EVENTS: usize = 200;

/// Inputs captured before spawning a run worker thread.
pub(super) struct RunLaunch {
    pub(super) run: AgentRun,
    pub(super) project_id: String,
    pub(super) worktree_root: PathBuf,
    pub(super) data_dir: PathBuf,
    pub(super) base_commit: Option<String>,
    pub(super) policy: ApprovalPolicy,
    pub(super) is_automation: bool,
    pub(super) provider_override: Option<String>,
    pub(super) resume_session_id: Option<String>,
    pub(super) prior_history: Vec<AiMessageInput>,
    pub(super) handoff_turns: Vec<HandoffTurn>,
    pub(super) switched_from: Option<DriverKind>,
    pub(super) mcp_write_enabled: bool,
    pub(super) settings: AgentsSettings,
    pub(super) stop: Arc<RunStop>,
    pub(super) gate: Arc<ApprovalGate>,
}

/// Event sink bridging live `flash_agents::AgentEvent` notifications into SQLite persistence,
/// in-memory `AgentsInner` state, and 30ms coalesced `Notice::AgentsChanged` delivery.
struct CoreAgentEventSink {
    inner: Arc<Mutex<AgentsInner>>,
    clock: Arc<CoreClock>,
    run_id: String,
    thread_id: String,
    seq: AtomicI64,
    last_delta_emit_ms: AtomicU64,
    started: Instant,
}

impl CoreAgentEventSink {
    fn new(
        inner: Arc<Mutex<AgentsInner>>,
        clock: Arc<CoreClock>,
        run_id: String,
        thread_id: String,
    ) -> Self {
        Self {
            inner,
            clock,
            run_id,
            thread_id,
            seq: AtomicI64::new(1),
            last_delta_emit_ms: AtomicU64::new(0),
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

        let (writer, shared) = {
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
            (g.writer.clone(), g.shared.clone())
        };

        if let Some(w) = writer {
            for op in ops {
                w.send(op);
            }
        }

        if is_streaming_delta {
            let elapsed = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
            emit_agents_changed_throttled(shared.as_ref(), &self.last_delta_emit_ms, elapsed);
        } else {
            emit_agents_changed_force(shared.as_ref());
        }
    }
}

/// Spawns one background worker thread for `launch` whose slot was pre-reserved in `active_runs`.
pub(super) fn spawn_run_worker(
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
    inner: &Arc<Mutex<AgentsInner>>,
    clock: &Arc<CoreClock>,
    ai: Option<&Arc<AiService>>,
    mcp: Option<&Arc<McpService>>,
    launch: RunLaunch,
) {
    let started_instant = Instant::now();
    let run_id = launch.run.id.clone();
    let thread_id = launch.run.thread_id.clone();
    let driver = launch.run.driver;
    let sink = CoreAgentEventSink::new(
        Arc::clone(inner),
        Arc::clone(clock),
        run_id.clone(),
        thread_id.clone(),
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

    let mcp_bridge: Option<Box<dyn McpToolBridge>> = if launch.settings.mcp_bridge_enabled {
        mcp.map(|svc| {
            Box::new(CoreMcpBridge::new(
                Arc::clone(svc),
                launch.mcp_write_enabled,
            )) as Box<dyn McpToolBridge>
        })
    } else {
        None
    };

    let cli_mcp_config = if launch.settings.mcp_bridge_enabled {
        mcp.and_then(|svc| build_cli_mcp_config(svc, launch.mcp_write_enabled))
    } else {
        None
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
                    inner,
                    clock,
                    FinalizeParams {
                        run_id,
                        thread_id,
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
            let (provider, resolved_model, provider_config, reasoning_effort, temperature) =
                ai_svc.resolve_agent_provider(provider_hint, model_hint);

            let req = DriverRunRequest {
                run_id: run_id.clone(),
                thread_id: thread_id.clone(),
                project_id: launch.project_id.clone(),
                worktree_root: launch.worktree_root.clone(),
                data_dir: launch.data_dir.clone(),
                base_commit: launch.base_commit.clone(),
                policy: launch.policy,
                is_automation: launch.is_automation,
                provider,
                provider_config,
                model: resolved_model,
                temperature,
                reasoning_effort,
                user_prompt: launch.run.prompt.clone(),
                history: launch.prior_history,
                global_memories: Vec::new(),
                handoff_context,
                max_steps: launch.settings.max_steps_per_run,
            };
            match NativeDriver::run(
                &req,
                &launch.stop,
                &launch.gate,
                &sink,
                mcp_bridge.as_deref(),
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
                Some(ctx) => format!("{ctx}\n\nUser request:\n{}", launch.run.prompt),
                None => launch.run.prompt.clone(),
            };
            let ext_req = ExternalCliRequest {
                run_id: run_id.clone(),
                thread_id: thread_id.clone(),
                worktree_root: launch.worktree_root.clone(),
                prompt: prompt_with_handoff,
                model: launch.run.model.clone(),
                resume_session_id: launch.resume_session_id.clone(),
                policy: launch.policy,
                is_automation: launch.is_automation,
                base_commit: launch.base_commit.clone(),
                binary_override: None,
                extra_args: Vec::new(),
                mcp_config_json: cli_mcp_config,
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
        inner,
        clock,
        FinalizeParams {
            run_id,
            thread_id,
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
    driver: DriverKind,
    status: RunStatus,
    final_text: String,
    input_tokens: u64,
    output_tokens: u64,
    error_message: Option<String>,
    captured_session: Option<String>,
}

fn finalize_run(inner: &Arc<Mutex<AgentsInner>>, clock: &Arc<CoreClock>, params: FinalizeParams) {
    let now_ms = clock.now_ms();
    let mut ops = Vec::new();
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
            ops.push(WriteOp::AgentThreadPut(thread_to_row(thread)));
        }
        (g.writer.clone(), g.shared.clone())
    };

    if let Some(w) = writer {
        for op in ops {
            w.send(op);
        }
    }
    emit_agents_changed_force(shared.as_ref());
}

fn build_cli_mcp_config(mcp: &McpService, allow_write: bool) -> Option<String> {
    // Never hand a write-enabled `/s/flash` endpoint to external CLI drivers unless the project
    // explicitly opted into `mcp_write_enabled`.
    if mcp.local_server_write_enabled() && !allow_write {
        return None;
    }
    let (url, token) = mcp.local_flash_mcp_endpoint()?;
    let mut headers = serde_json::Map::new();
    if let Some(tok) = token {
        headers.insert("Authorization".to_owned(), json!(format!("Bearer {tok}")));
    }
    let cfg = json!({
        "mcpServers": {
            "flash": {
                "url": url,
                "headers": headers,
            }
        }
    });
    serde_json::to_string(&cfg).ok()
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
