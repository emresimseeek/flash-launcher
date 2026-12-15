//! Approval-gated multi-round MCP tool execution loop for Flash AI (`@mcp` / `@mcp:<server>`
//! or opt-in auto-MCP in AI Chat).
//!
//! Security & privacy invariants:
//! - Mutating / write tools ALWAYS pause with `status = "awaiting_tool_approval"` and wait for
//!   explicit user `allow` or `deny`.
//! - Read-only tools may be auto-approved ONLY within an active chat where the user explicitly
//!   granted session-scoped read-only approval (`chat_allow_readonly_tools` or
//!   `ai_routing.mcp_allow_readonly_session`), while still enforcing `flash-ai` ACLs, rate limits,
//!   30s timeout, 8KB output cap, and redacted audit logs on every call.
//! - Arguments previews shown in `pending_tool_calls` are bounded (`<= 16 KB`) and never logged.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_ai::{
    AiError, AiMessageInput, AiProviderConfig, AiRequest, AiRole, AiToolDefinition,
    stream_chat_with_tools,
};
use serde_json::{Value as JsonValue, json};

use crate::core::mcp::{AiMcpTool, McpService};
use crate::search::Shared;

use super::types::{
    AiInner, AiPendingToolCall, AiToolEvent, ToolApprovalDecision, ToolApprovalGate,
    emit_ai_changed, lock,
};

const MAX_TOOL_ROUNDS: usize = 5;
const STREAM_EMIT_INTERVAL: Duration = Duration::from_millis(30);

/// Prepares ACL-filtered tool definitions for a stream when MCP tools are active.
#[must_use]
pub(super) fn load_mcp_tools(
    mcp: Option<&Arc<McpService>>,
    wants_mcp: bool,
    server_filter: Option<&str>,
    allowed_servers: &[String],
) -> (Vec<AiMcpTool>, Vec<AiToolDefinition>) {
    if !wants_mcp {
        return (Vec::new(), Vec::new());
    }
    let Some(service) = mcp else {
        return (Vec::new(), Vec::new());
    };
    let mut discovered = service.list_ai_tools(server_filter);
    if !allowed_servers.is_empty() {
        discovered.retain(|t| {
            allowed_servers
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&t.server))
        });
    }
    let defs = discovered
        .iter()
        .map(|t| AiToolDefinition {
            name: t.wire_name.clone(),
            description: t.description.clone(),
            input_schema: t.input_schema.clone(),
        })
        .collect();
    (discovered, defs)
}

/// Runs up to `MAX_TOOL_ROUNDS` streaming rounds, pausing for explicit user approval whenever the
/// model requests MCP tool call(s). Returns `(finished_ok, accumulated_text)`.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "cohesive multi-round streaming + approval gate loop keeping stream.rs concise"
)]
pub(super) fn run_stream_with_mcp_tools(
    inner: &Arc<Mutex<AiInner>>,
    shared: Option<&Arc<Shared>>,
    mcp: Option<&Arc<McpService>>,
    gate: &Arc<ToolApprovalGate>,
    stream_id: u64,
    chat_id: &str,
    mut req: AiRequest,
    cfg: &AiProviderConfig,
    cancel: &AtomicBool,
    discovered: &[AiMcpTool],
) -> Result<(bool, String), AiError> {
    let mut accumulated = String::new();
    let mut last_emit = Instant::now();

    for round in 0..=MAX_TOOL_ROUNDS {
        if cancel.load(Ordering::Acquire) {
            return Ok((false, accumulated));
        }

        let mut round_text = String::new();
        let turn = stream_chat_with_tools(&req, cfg, cancel, |chunk| {
            round_text.push_str(chunk);
            accumulated.push_str(chunk);
            {
                let mut g = lock(inner);
                let Some(slot) = g.streams.get_mut(&stream_id) else {
                    return false;
                };
                slot.snapshot.text.push_str(chunk);
            }
            if last_emit.elapsed() >= STREAM_EMIT_INTERVAL {
                last_emit = Instant::now();
                emit_ai_changed(shared);
            }
            true
        })?;

        if !turn.finished || cancel.load(Ordering::Acquire) {
            return Ok((false, accumulated));
        }

        if turn.tool_calls.is_empty() || round == MAX_TOOL_ROUNDS {
            return Ok((true, accumulated));
        }

        let Some(mcp_service) = mcp else {
            return Ok((true, accumulated));
        };

        let readonly_auto = {
            let g = lock(inner);
            !chat_id.is_empty()
                && (g.readonly_mcp_chats.contains(chat_id)
                    || g.settings.routing.mcp_allow_readonly_session)
        };

        // Build pending approval cards for offered tools only; reject invented/unoffered names
        // immediately instead of falling back to `is_mutating = false`.
        let mut pending = Vec::with_capacity(turn.tool_calls.len());
        let mut call_ids = Vec::with_capacity(turn.tool_calls.len());
        let mut resolved_targets = Vec::with_capacity(turn.tool_calls.len());
        let mut auto_approved_ids = std::collections::HashSet::new();
        let mut rejected_events = Vec::new();
        let mut rejected_messages = Vec::new();

        for tc in &turn.tool_calls {
            let Some((server, tool, is_mutating)) = resolve_tool_target(&tc.name, discovered)
            else {
                let err_msg = format!(
                    "Tool '{}' was not offered in the discovered MCP tool list and was rejected",
                    tc.name
                );
                rejected_events.push(AiToolEvent {
                    call_id: tc.id.clone(),
                    server: "unknown".into(),
                    tool: tc.name.clone(),
                    status: "denied".into(),
                    summary: "Rejected: unoffered tool name".into(),
                    duration_ms: 0,
                });
                rejected_messages.push(AiMessageInput {
                    role: AiRole::Tool,
                    content: err_msg,
                    image: None,
                    images: Vec::new(),
                    tool_calls: Vec::new(),
                    tool_call_id: Some(tc.id.clone()),
                    tool_name: Some(tc.name.clone()),
                });
                continue;
            };
            let args_val: JsonValue =
                serde_json::from_str(&tc.arguments_json).unwrap_or_else(|_| json!({}));
            let acl_allowed = mcp_service.is_ai_tool_allowed(&server, &tool);

            if !is_mutating && acl_allowed && readonly_auto {
                auto_approved_ids.insert(tc.id.clone());
            } else {
                let preview = format_approval_args_preview(&args_val);
                call_ids.push(tc.id.clone());
                pending.push(AiPendingToolCall {
                    call_id: tc.id.clone(),
                    server: server.clone(),
                    tool: tool.clone(),
                    arguments_preview: preview,
                    is_mutating,
                    acl_allowed,
                });
            }
            resolved_targets.push((tc.clone(), server, tool, is_mutating, args_val));
        }

        if pending.is_empty() && auto_approved_ids.is_empty() {
            req.messages.push(AiMessageInput {
                role: AiRole::Assistant,
                content: round_text,
                image: None,
                images: Vec::new(),
                tool_calls: turn.tool_calls,
                tool_call_id: None,
                tool_name: None,
            });
            req.messages.extend(rejected_messages);
            {
                let mut g = lock(inner);
                let Some(slot) = g.streams.get_mut(&stream_id) else {
                    return Ok((false, accumulated));
                };
                slot.snapshot.tool_events.extend(rejected_events);
                slot.snapshot.status = "streaming".into();
            }
            emit_ai_changed(shared);
            continue;
        }

        let decisions = if pending.is_empty() {
            std::collections::HashMap::new()
        } else {
            {
                let mut g = lock(inner);
                let Some(slot) = g.streams.get_mut(&stream_id) else {
                    return Ok((false, accumulated));
                };
                slot.snapshot.status = "awaiting_tool_approval".into();
                slot.snapshot.pending_tool_calls = pending;
            }
            emit_ai_changed(shared);

            let Some(dec) = gate.wait_for_all(&call_ids) else {
                return Ok((false, accumulated));
            };
            if cancel.load(Ordering::Acquire) {
                return Ok((false, accumulated));
            }
            if !chat_id.is_empty()
                && dec
                    .values()
                    .any(|&d| d == ToolApprovalDecision::AllowReadOnlySession)
            {
                lock(inner).readonly_mcp_chats.insert(chat_id.to_owned());
            }
            dec
        };

        // Append assistant tool-call message to conversation history.
        req.messages.push(AiMessageInput {
            role: AiRole::Assistant,
            content: round_text,
            image: None,
            images: Vec::new(),
            tool_calls: turn.tool_calls,
            tool_call_id: None,
            tool_name: None,
        });

        // Execute approved tools and inject Tool results.
        let mut new_events = rejected_events;
        req.messages.extend(rejected_messages);
        for (tc, server, tool, _is_mutating, args_val) in resolved_targets {
            let decision = if auto_approved_ids.contains(&tc.id) {
                ToolApprovalDecision::Allow
            } else {
                decisions
                    .get(&tc.id)
                    .copied()
                    .unwrap_or(ToolApprovalDecision::Deny)
            };
            let (tool_content, ev) = match decision {
                ToolApprovalDecision::Deny => (
                    "Tool call denied by user".to_owned(),
                    AiToolEvent {
                        call_id: tc.id.clone(),
                        server,
                        tool,
                        status: "denied".into(),
                        summary: "Denied by user".into(),
                        duration_ms: 0,
                    },
                ),
                ToolApprovalDecision::Allow | ToolApprovalDecision::AllowReadOnlySession => {
                    let started = Instant::now();
                    match mcp_service.call_ai_tool(&server, &tool, &args_val) {
                        Ok(output) => {
                            let dur = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                            (
                                output,
                                AiToolEvent {
                                    call_id: tc.id.clone(),
                                    server,
                                    tool,
                                    status: "completed".into(),
                                    summary: "Completed".into(),
                                    duration_ms: dur,
                                },
                            )
                        }
                        Err(e) => {
                            let dur = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                            let msg = format!("Tool error: {e}");
                            (
                                msg.clone(),
                                AiToolEvent {
                                    call_id: tc.id.clone(),
                                    server,
                                    tool,
                                    status: "error".into(),
                                    summary: msg,
                                    duration_ms: dur,
                                },
                            )
                        }
                    }
                }
            };
            new_events.push(ev);
            req.messages.push(AiMessageInput {
                role: AiRole::Tool,
                content: tool_content,
                image: None,
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: Some(tc.id),
                tool_name: Some(tc.name),
            });
        }

        {
            let mut g = lock(inner);
            let Some(slot) = g.streams.get_mut(&stream_id) else {
                return Ok((false, accumulated));
            };
            slot.snapshot.pending_tool_calls.clear();
            slot.snapshot.tool_events.extend(new_events);
            slot.snapshot.status = "streaming".into();
        }
        emit_ai_changed(shared);
    }

    Ok((true, accumulated))
}

const MAX_APPROVAL_ARGS_BYTES: usize = 16 * 1024;

/// Formats tool arguments for the local interactive approval card without log redaction so the
/// user can inspect the exact values that will be executed. Never written to logs.
fn format_approval_args_preview(args: &JsonValue) -> String {
    let rendered = serde_json::to_string_pretty(args).unwrap_or_else(|_| "{}".to_owned());
    if rendered.len() <= MAX_APPROVAL_ARGS_BYTES {
        return rendered;
    }
    let mut end = MAX_APPROVAL_ARGS_BYTES;
    while end > 0 && !rendered.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n... [truncated: showing {end} of {} bytes]",
        &rendered[..end],
        rendered.len()
    )
}

fn resolve_tool_target(
    wire_name: &str,
    discovered: &[AiMcpTool],
) -> Option<(String, String, bool)> {
    discovered
        .iter()
        .find(|t| t.wire_name == wire_name)
        .map(|found| (found.server.clone(), found.tool.clone(), found.is_mutating))
}
