//! Native pure-Rust autonomous agent loop built directly on `flash_ai::stream_chat_with_callbacks`.

use std::fmt::Write as _;
use std::time::Instant;

use flash_ai::{
    AiImageAttachment, AiMessageInput, AiRequest, AiRole, StreamTurnResult,
    stream_chat_with_callbacks,
};
use flash_plugin_host::program::RunStop;

use crate::AgentError;
use crate::driver::{DEFAULT_MAX_STEPS, DriverRunOutcome, DriverRunRequest, HARD_MAX_STEPS};
use crate::model::{AgentEvent, RunStatus};
use crate::policy::PathConfine;
use crate::runtime::{AgentEventSink, ApprovalGate, McpToolBridge, ToolExecutionContext};
use crate::skills::{discover_skills, format_skills_index};
use crate::sparks_types::{format_text_attachments_block, validate_attachments};
use crate::tools::ToolRegistry;
use crate::truncate_utf8_bytes;
use crate::workspace::diff::diff_summary;
use crate::workspace::memory::compose_instructions;

/// Soft byte threshold above which oldest tool results are compacted in-place to keep context
/// bounded across long multi-step runs.
const COMPACTION_THRESHOLD_BYTES: usize = 192 * 1024;
const COMPACTED_TOOL_PREVIEW_BYTES: usize = 512;

/// Native autonomous agent loop supporting local (Ollama, LM Studio, MLX) and BYOK cloud models.
pub struct NativeDriver;

struct RunCounters {
    started_at: Instant,
    steps_executed: u32,
    input_tokens: u64,
    output_tokens: u64,
    final_text: String,
}

impl NativeDriver {
    /// Executes one full autonomous agent run until the model emits a final answer, the run is
    /// cancelled via `stop`, an unrecoverable provider error occurs, or `max_steps` is reached.
    pub fn run(
        req: &DriverRunRequest,
        stop: &RunStop,
        approval_gate: &ApprovalGate,
        sink: &dyn AgentEventSink,
        mcp_bridge: Option<&dyn McpToolBridge>,
    ) -> Result<DriverRunOutcome, AgentError> {
        Self::run_with_host_bridge(req, stop, approval_gate, sink, mcp_bridge, None)
    }

    /// Executes one autonomous run with an optional in-process Sparks host tool bridge
    /// (`html_render`, `preview_*`).
    pub fn run_with_host_bridge(
        req: &DriverRunRequest,
        stop: &RunStop,
        approval_gate: &ApprovalGate,
        sink: &dyn AgentEventSink,
        mcp_bridge: Option<&dyn McpToolBridge>,
        host_bridge: Option<&dyn McpToolBridge>,
    ) -> Result<DriverRunOutcome, AgentError> {
        if req.provider.is_cli() {
            return Err(AgentError::InvalidInput(
                "NativeDriver requires a local HTTP or BYOK cloud provider".to_owned(),
            ));
        }
        validate_attachments(&req.attachments)?;

        let confine = PathConfine::new(&req.worktree_root)?;
        let skills = discover_skills(&req.worktree_root, &req.data_dir).unwrap_or_default();
        let mcp_tools = mcp_bridge.map_or_else(Vec::new, McpToolBridge::list_tools);
        let host_tools = host_bridge.map_or_else(Vec::new, McpToolBridge::list_tools);
        let registry = ToolRegistry::build_with_host_tools(mcp_tools, host_tools);
        let mut system_prompt = build_system_prompt(req, &skills);
        let effective_policy = if req.interaction_mode == crate::sparks_types::InteractionMode::Plan
        {
            system_prompt.push_str(
                "\n\n## Plan Mode (Read-Only)\nYou are in Plan Mode. Only inspect files, search, and propose a clear step-by-step plan. Do not attempt to edit files, run shell commands, or call mutating tools.",
            );
            crate::model::ApprovalPolicy::ReadOnly
        } else {
            req.policy
        };
        let max_steps = if req.max_steps == 0 {
            DEFAULT_MAX_STEPS
        } else {
            req.max_steps.min(HARD_MAX_STEPS)
        };

        let mut counters = RunCounters {
            started_at: Instant::now(),
            steps_executed: 0,
            input_tokens: 0,
            output_tokens: 0,
            final_text: String::new(),
        };

        sink.emit(AgentEvent::StatusChanged {
            run_id: req.run_id.clone(),
            thread_id: req.thread_id.clone(),
            status: RunStatus::Running,
            detail: None,
        });

        let mut messages = req.history.clone();
        messages.push(build_user_message(req));

        let tool_ctx = ToolExecutionContext {
            worktree_root: &req.worktree_root,
            data_dir: &req.data_dir,
            project_id: &req.project_id,
            thread_id: &req.thread_id,
            run_id: &req.run_id,
            confine: &confine,
            policy: effective_policy,
            is_automation: req.is_automation,
            base_commit: req.base_commit.as_deref(),
            stop,
            approval_gate,
            sink,
            skills: &skills,
            mcp_bridge,
            host_bridge,
        };

        for _ in 0..max_steps {
            if stop.is_stopped() || approval_gate.is_cancelled() {
                return Ok(finish_cancelled(req, sink, counters));
            }
            compact_messages_if_needed(&mut messages);
            counters.steps_executed = counters.steps_executed.saturating_add(1);

            let (step_text, turn_result) =
                match run_inference_step(req, &system_prompt, &messages, &registry, stop, sink) {
                    Ok(res) => res,
                    Err(msg) => {
                        return if stop.is_stopped() || approval_gate.is_cancelled() {
                            Ok(finish_cancelled(req, sink, counters))
                        } else {
                            Ok(finish_failed(req, sink, counters, "provider_error", msg))
                        };
                    }
                };

            record_usage(req, sink, &mut counters, &turn_result);

            if stop.is_stopped() || approval_gate.is_cancelled() || !turn_result.finished {
                counters.final_text = step_text;
                return Ok(finish_cancelled(req, sink, counters));
            }

            if turn_result.tool_calls.is_empty() {
                counters.final_text = step_text;
                return Ok(finish_completed(req, sink, counters));
            }

            messages.push(assistant_tool_call_message(
                step_text,
                turn_result.tool_calls.clone(),
            ));

            if execute_tool_batch(&registry, &tool_ctx, &turn_result.tool_calls, &mut messages) {
                return Ok(finish_cancelled(req, sink, counters));
            }
        }

        if stop.is_stopped() || approval_gate.is_cancelled() {
            return Ok(finish_cancelled(req, sink, counters));
        }

        let msg = format!("maximum agent step limit ({max_steps}) reached");
        Ok(finish_failed(req, sink, counters, "max_steps_reached", msg))
    }
}

fn run_inference_step(
    req: &DriverRunRequest,
    system_prompt: &str,
    messages: &[AiMessageInput],
    registry: &ToolRegistry,
    stop: &RunStop,
    sink: &dyn AgentEventSink,
) -> Result<(String, StreamTurnResult), String> {
    let ai_req = AiRequest {
        provider: req.provider,
        model: req.model.clone(),
        system_prompt: system_prompt.to_owned(),
        messages: messages.to_vec(),
        temperature: req.temperature,
        reasoning_effort: req.reasoning_effort,
        tools: registry.definitions().to_vec(),
    };
    let mut step_text = String::new();
    let turn = stream_chat_with_callbacks(
        &ai_req,
        &req.provider_config,
        stop.cancel_flag(),
        |chunk| {
            if stop.is_stopped() {
                return false;
            }
            step_text.push_str(chunk);
            sink.emit(AgentEvent::TextDelta {
                run_id: req.run_id.clone(),
                delta: chunk.to_owned(),
            });
            true
        },
        |reasoning| {
            if stop.is_stopped() {
                return false;
            }
            sink.emit(AgentEvent::ReasoningDelta {
                run_id: req.run_id.clone(),
                delta: reasoning.to_owned(),
            });
            true
        },
    )
    .map_err(|e| e.to_string())?;
    Ok((step_text, turn))
}

fn execute_tool_batch(
    registry: &ToolRegistry,
    tool_ctx: &ToolExecutionContext<'_>,
    calls: &[flash_ai::AiToolCall],
    messages: &mut Vec<AiMessageInput>,
) -> bool {
    let mut workspace_mutated = false;
    for call in calls {
        if tool_ctx.stop.is_stopped() || tool_ctx.approval_gate.is_cancelled() {
            return true;
        }
        let output = registry.execute(tool_ctx, call);
        if output.mutated_workspace {
            workspace_mutated = true;
        }
        messages.push(AiMessageInput {
            role: AiRole::Tool,
            content: output.content,
            image: None,
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: Some(call.id.clone()),
            tool_name: Some(call.name.clone()),
        });
    }
    let cancelled = tool_ctx.stop.is_stopped() || tool_ctx.approval_gate.is_cancelled();
    if workspace_mutated && !cancelled {
        emit_diff_updated(tool_ctx);
    }
    cancelled
}

fn record_usage(
    req: &DriverRunRequest,
    sink: &dyn AgentEventSink,
    counters: &mut RunCounters,
    turn_result: &StreamTurnResult,
) {
    if let Some(usage) = turn_result.usage {
        counters.input_tokens = counters.input_tokens.saturating_add(usage.input_tokens);
        counters.output_tokens = counters.output_tokens.saturating_add(usage.output_tokens);
        sink.emit(AgentEvent::UsageReported {
            run_id: req.run_id.clone(),
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            estimated_cost_usd_micros: None,
        });
    }
}

fn build_user_message(req: &DriverRunRequest) -> AiMessageInput {
    let text_block = format_text_attachments_block(&req.attachments);
    let mut user_content = req.user_prompt.clone();
    if !text_block.is_empty() {
        user_content.push_str(&text_block);
    }
    let images: Vec<AiImageAttachment> = req
        .attachments
        .iter()
        .filter(|a| a.is_image())
        .map(|a| AiImageAttachment {
            mime_type: a.mime_type.clone(),
            base64_data: a
                .data_base64
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect(),
        })
        .collect();
    user_message_with_images(user_content, images)
}

fn user_message_with_images(content: String, images: Vec<AiImageAttachment>) -> AiMessageInput {
    AiMessageInput {
        role: AiRole::User,
        content,
        image: None,
        images,
        tool_calls: Vec::new(),
        tool_call_id: None,
        tool_name: None,
    }
}

fn assistant_tool_call_message(
    content: String,
    tool_calls: Vec<flash_ai::AiToolCall>,
) -> AiMessageInput {
    AiMessageInput {
        role: AiRole::Assistant,
        content,
        image: None,
        images: Vec::new(),
        tool_calls,
        tool_call_id: None,
        tool_name: None,
    }
}

fn finish_completed(
    req: &DriverRunRequest,
    sink: &dyn AgentEventSink,
    counters: RunCounters,
) -> DriverRunOutcome {
    let duration_ms = u64::try_from(counters.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
    sink.emit(AgentEvent::TurnCompleted {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status: RunStatus::Completed,
        duration_ms,
    });
    sink.emit(AgentEvent::StatusChanged {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status: RunStatus::Completed,
        detail: None,
    });
    DriverRunOutcome {
        status: RunStatus::Completed,
        final_text: counters.final_text,
        steps_executed: counters.steps_executed,
        input_tokens: counters.input_tokens,
        output_tokens: counters.output_tokens,
        error_message: None,
    }
}

fn finish_cancelled(
    req: &DriverRunRequest,
    sink: &dyn AgentEventSink,
    counters: RunCounters,
) -> DriverRunOutcome {
    let duration_ms = u64::try_from(counters.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
    sink.emit(AgentEvent::TurnCompleted {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status: RunStatus::Cancelled,
        duration_ms,
    });
    sink.emit(AgentEvent::StatusChanged {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status: RunStatus::Cancelled,
        detail: None,
    });
    DriverRunOutcome {
        status: RunStatus::Cancelled,
        final_text: counters.final_text,
        steps_executed: counters.steps_executed,
        input_tokens: counters.input_tokens,
        output_tokens: counters.output_tokens,
        error_message: None,
    }
}

fn finish_failed(
    req: &DriverRunRequest,
    sink: &dyn AgentEventSink,
    counters: RunCounters,
    code: &str,
    message: String,
) -> DriverRunOutcome {
    let duration_ms = u64::try_from(counters.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
    sink.emit(AgentEvent::Error {
        run_id: req.run_id.clone(),
        code: code.to_owned(),
        message: message.clone(),
        recoverable: false,
    });
    sink.emit(AgentEvent::TurnCompleted {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status: RunStatus::Failed,
        duration_ms,
    });
    sink.emit(AgentEvent::StatusChanged {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status: RunStatus::Failed,
        detail: Some(code.to_owned()),
    });
    DriverRunOutcome {
        status: RunStatus::Failed,
        final_text: counters.final_text,
        steps_executed: counters.steps_executed,
        input_tokens: counters.input_tokens,
        output_tokens: counters.output_tokens,
        error_message: Some(message),
    }
}

fn emit_diff_updated(ctx: &ToolExecutionContext<'_>) {
    if let Ok(summary) = diff_summary(ctx.worktree_root, ctx.base_commit, ctx.stop) {
        let files_changed = u32::try_from(summary.files.len()).unwrap_or(u32::MAX);
        ctx.sink.emit(AgentEvent::DiffUpdated {
            run_id: ctx.run_id.to_owned(),
            thread_id: ctx.thread_id.to_owned(),
            files_changed,
            insertions: summary.total_insertions,
            deletions: summary.total_deletions,
        });
    }
}

fn build_system_prompt(req: &DriverRunRequest, skills: &[crate::skills::SkillSummary]) -> String {
    let mut prompt = String::from(
        "You are an autonomous software engineering agent operating inside a local workspace.\n\
         Use the provided tools to inspect files, make precise edits, run tests, and verify your changes.\n\
         Never fabricate file contents or command output. Keep responses concise and factual.\n",
    );

    if let Ok(composed) = compose_instructions(
        &req.data_dir,
        &req.project_id,
        &req.worktree_root,
        &req.global_memories,
    ) && !composed.text.is_empty()
    {
        let _ = write!(prompt, "\n{}\n", composed.text);
    }

    let skills_index = format_skills_index(skills);
    if !skills_index.is_empty() {
        let _ = write!(
            prompt,
            "\n{skills_index}\nCall `load_skill` before applying a listed skill.\n"
        );
    }

    if let Some(handoff) = req
        .handoff_context
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = write!(prompt, "\n{handoff}\n");
    }

    prompt
}

/// Trims oldest `AiRole::Tool` outputs in-place when total conversation bytes exceed
/// [`COMPACTION_THRESHOLD_BYTES`], preserving the initial user prompt and recent turns.
pub(crate) fn compact_messages_if_needed(messages: &mut [AiMessageInput]) {
    let mut total_bytes: usize = messages.iter().map(|m| m.content.len()).sum();
    if total_bytes <= COMPACTION_THRESHOLD_BYTES {
        return;
    }
    let protected_tail = messages.len().saturating_sub(6);
    for msg in messages.iter_mut().take(protected_tail) {
        if msg.role == AiRole::Tool && msg.content.len() > COMPACTED_TOOL_PREVIEW_BYTES {
            let old_len = msg.content.len();
            let (head, _) = truncate_utf8_bytes(&msg.content, COMPACTED_TOOL_PREVIEW_BYTES);
            let compacted = format!("{head}\n... [compacted earlier tool output]");
            total_bytes = total_bytes
                .saturating_sub(old_len)
                .saturating_add(compacted.len());
            msg.content = compacted;
            if total_bytes <= COMPACTION_THRESHOLD_BYTES {
                break;
            }
        }
    }
}
