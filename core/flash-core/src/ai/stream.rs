//! Background per-request AI streaming runner with 30 ms event coalescing and clean cancellation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use flash_ai::{AiMessageInput, AiProviderConfig, AiProviderKind, AiRequest};
use flash_store::{AiMessageRow, AiQuickHistoryRow, MAX_AI_QUICK_HISTORY, WriteOp};

use crate::clock::CoreClock;

use super::context::compose_system_prompt;
use super::mcp_tools::{load_mcp_tools, run_stream_with_mcp_tools};
use super::types::{
    AiInner, AiStreamSnapshot, ToolApprovalGate, commit_ops, emit_ai_changed, lock,
    read_provider_key,
};

pub(super) struct StreamLaunch {
    pub(super) stream_id: u64,
    pub(super) mode: String,
    pub(super) chat_id: String,
    pub(super) display_prompt: String,
    pub(super) context_tags: Vec<String>,
    pub(super) wants_mcp: bool,
    pub(super) mcp_server_filter: Option<String>,
    pub(super) messages: Vec<AiMessageInput>,
    pub(super) provider_override: Option<AiProviderKind>,
    pub(super) model_override: Option<String>,
    pub(super) temp_override: Option<f32>,
    pub(super) msg_id_for_chat: String,
    pub(super) hist_id: String,
}

#[expect(
    clippy::too_many_lines,
    reason = "single streaming worker lifecycle with MCP tool approval and atomic completion persistence"
)]
pub(super) fn spawn_stream(
    inner: &Arc<Mutex<AiInner>>,
    clock: &Arc<CoreClock>,
    launch: StreamLaunch,
) -> AiStreamSnapshot {
    let now = clock.now_ms();
    let cancel = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(ToolApprovalGate::default());
    let stream_id = launch.stream_id;

    let (prev_cancel, prev_gate, mcp, req, cfg, snap, shared) = {
        let mut g = lock(inner);
        let provider = launch
            .provider_override
            .unwrap_or(g.settings.default_provider);
        let model = launch
            .model_override
            .unwrap_or_else(|| g.settings.default_model.clone());
        let temperature = launch
            .temp_override
            .unwrap_or(g.settings.temperature)
            .clamp(0.0, 2.0);
        let memories: Vec<String> = g.memories.iter().map(|m| m.content.clone()).collect();
        let system_prompt = compose_system_prompt(
            &g.settings.system_prompt,
            &g.settings.profile,
            g.settings.memory_enabled,
            &memories,
        );
        let api_key = read_provider_key(g.host.as_ref(), provider);
        let cfg = AiProviderConfig {
            base_url: g.settings.base_url_for(provider),
            api_key,
            flash_version: g.flash_version.clone(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        let req = AiRequest {
            provider,
            model: model.clone(),
            system_prompt,
            messages: launch.messages,
            temperature,
            reasoning_effort: g.settings.reasoning_effort,
            tools: Vec::new(),
        };
        let prev = g.active_cancel.replace(Arc::clone(&cancel));
        let prev_g = g.approval_gate.replace(Arc::clone(&gate));
        let snap = AiStreamSnapshot {
            stream_id,
            status: "streaming".into(),
            mode: launch.mode.clone(),
            chat_id: launch.chat_id.clone(),
            provider: provider.id().to_owned(),
            model,
            prompt: launch.display_prompt.clone(),
            text: String::new(),
            error: String::new(),
            context_tags: launch.context_tags,
            started_at: now,
            pending_tool_calls: Vec::new(),
            tool_events: Vec::new(),
        };
        g.stream = snap.clone();
        (
            prev,
            prev_g,
            g.mcp.clone(),
            req,
            cfg,
            snap,
            g.shared.clone(),
        )
    };

    if let Some(prev) = prev_cancel {
        prev.store(true, Ordering::Release);
    }
    if let Some(prev_g) = prev_gate {
        prev_g.cancel();
    }
    emit_ai_changed(shared.as_ref());

    let inner_arc = Arc::clone(inner);
    let clock_arc = Arc::clone(clock);
    let mode = launch.mode;
    let chat_id = launch.chat_id;
    let display_prompt = launch.display_prompt;
    let msg_id_for_chat = launch.msg_id_for_chat;
    let hist_id = launch.hist_id;
    let wants_mcp = launch.wants_mcp;
    let mcp_server_filter = launch.mcp_server_filter;

    let _ = std::thread::Builder::new()
        .name(format!("flash-ai-{stream_id}"))
        .spawn(move || {
            let (discovered, tool_defs) = if req.provider.is_cli() {
                (Vec::new(), Vec::new())
            } else {
                load_mcp_tools(mcp.as_ref(), wants_mcp, mcp_server_filter.as_deref())
            };
            let mut req = req;
            req.tools = tool_defs;
            let provider = req.provider;
            let model_name = req.model.clone();

            let result = run_stream_with_mcp_tools(
                &inner_arc,
                shared.as_ref(),
                mcp.as_ref(),
                &gate,
                stream_id,
                req,
                &cfg,
                &cancel,
                &discovered,
            );

            let finished_at = clock_arc.now_ms();
            let mut ops_to_write = Vec::new();
            let writer = {
                let mut g = lock(&inner_arc);
                if g.stream.stream_id == stream_id {
                    g.stream.pending_tool_calls.clear();
                    match result {
                        Ok((true, accumulated)) => {
                            g.stream.status = "done".into();
                            if mode == "chat" && !chat_id.is_empty() && !accumulated.is_empty() {
                                let assistant_msg = AiMessageRow {
                                    id: msg_id_for_chat,
                                    chat_id: chat_id.clone(),
                                    role: "assistant".into(),
                                    content: accumulated.clone(),
                                    model: model_name.clone(),
                                    context_tags: String::new(),
                                    created_at: finished_at,
                                };
                                g.messages_by_chat
                                    .entry(chat_id.clone())
                                    .or_default()
                                    .push(assistant_msg.clone());
                                ops_to_write.push(WriteOp::AiMessagePut(assistant_msg));
                                if let Some(chat) = g.chats.iter_mut().find(|c| c.id == chat_id) {
                                    chat.updated_at = finished_at;
                                    ops_to_write.push(WriteOp::AiChatPut(chat.clone()));
                                }
                            } else if (mode == "quick" || mode == "command")
                                && !accumulated.is_empty()
                            {
                                let row = AiQuickHistoryRow {
                                    id: hist_id,
                                    prompt: display_prompt,
                                    response: accumulated,
                                    provider: provider.id().to_owned(),
                                    model: model_name,
                                    created_at: finished_at,
                                };
                                g.quick_history.insert(0, row.clone());
                                g.quick_history.truncate(MAX_AI_QUICK_HISTORY);
                                ops_to_write.push(WriteOp::AiQuickHistoryPut(row));
                            }
                        }
                        Ok((false, _)) => {
                            g.stream.status = "cancelled".into();
                        }
                        Err(err) => {
                            g.stream.status = "error".into();
                            g.stream.error = err.to_string();
                        }
                    }
                    g.active_cancel = None;
                    g.approval_gate = None;
                }
                g.writer.clone()
            };
            if !ops_to_write.is_empty() {
                let _ = commit_ops(writer, ops_to_write);
            }
            emit_ai_changed(shared.as_ref());
        });

    snap
}
