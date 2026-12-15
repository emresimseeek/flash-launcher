//! Concurrent background per-request AI streaming runner with 30 ms event coalescing and clean
//! cancellation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use flash_ai::{AiMessageInput, AiProviderConfig, AiProviderKind, AiRequest};
use flash_store::{AiMessageRow, AiQuickHistoryRow, MAX_AI_QUICK_HISTORY, WriteOp};

use crate::clock::CoreClock;

use super::context::compose_system_prompt;
use super::mcp_tools::{load_mcp_tools, run_stream_with_mcp_tools};
use super::types::{
    AiInner, AiStreamSnapshot, StreamSlot, ToolApprovalGate, commit_ops, emit_ai_changed, lock,
    read_provider_key, resolve_effective_provider_model,
};

pub(super) struct StreamLaunch {
    pub(super) stream_id: u64,
    pub(super) mode: String,
    pub(super) chat_id: String,
    pub(super) display_prompt: String,
    pub(super) context_tags: Vec<String>,
    pub(super) wants_mcp: bool,
    pub(super) mcp_server_filter: Option<String>,
    pub(super) mcp_servers: Vec<String>,
    pub(super) messages: Vec<AiMessageInput>,
    pub(super) provider_override: Option<AiProviderKind>,
    pub(super) model_override: Option<String>,
    pub(super) temp_override: Option<f32>,
    pub(super) msg_id_for_chat: String,
    pub(super) hist_id: String,
}

#[expect(
    clippy::too_many_lines,
    reason = "single concurrent streaming worker lifecycle with MCP approval and completion persistence"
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
    let is_quick = launch.mode != "chat";

    let (same_chat_cancels, mcp, req, cfg, snap, shared) = {
        let mut g = lock(inner);
        let (fallback_provider, fallback_model) =
            resolve_effective_provider_model(&mut g, is_quick);
        let provider = launch.provider_override.unwrap_or(fallback_provider);
        let model = launch.model_override.unwrap_or(fallback_model);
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

        // Only cancel an older active stream targeting the exact same chat thread; concurrent
        // Quick AI and AI Chat (or two distinct chats) run independently in their own slots.
        let mut same_chat_cancels = Vec::new();
        if !launch.chat_id.is_empty() {
            for slot in g.streams.values_mut() {
                if slot.snapshot.chat_id == launch.chat_id
                    && (slot.snapshot.status == "streaming"
                        || slot.snapshot.status == "awaiting_tool_approval")
                {
                    slot.snapshot.status = "cancelled".into();
                    slot.snapshot.pending_tool_calls.clear();
                    same_chat_cancels.push((slot.cancel.take(), slot.gate.take()));
                }
            }
        }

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
        g.streams.insert(
            stream_id,
            StreamSlot {
                snapshot: snap.clone(),
                cancel: Some(Arc::clone(&cancel)),
                gate: Some(Arc::clone(&gate)),
            },
        );
        g.latest_stream_id = stream_id;
        g.prune_finished_streams();
        (
            same_chat_cancels,
            g.mcp.clone(),
            req,
            cfg,
            snap,
            g.shared.clone(),
        )
    };

    for (prev_cancel, prev_gate) in same_chat_cancels {
        if let Some(flag) = prev_cancel {
            flag.store(true, Ordering::Release);
        }
        if let Some(prev_g) = prev_gate {
            prev_g.cancel();
        }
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
    let mcp_servers = launch.mcp_servers;

    let _ = std::thread::Builder::new()
        .name(format!("flash-ai-{stream_id}"))
        .spawn(move || {
            let (discovered, tool_defs) = if req.provider.is_cli() {
                (Vec::new(), Vec::new())
            } else {
                load_mcp_tools(
                    mcp.as_ref(),
                    wants_mcp,
                    mcp_server_filter.as_deref(),
                    &mcp_servers,
                )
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
                &chat_id,
                req,
                &cfg,
                &cancel,
                &discovered,
            );

            let finished_at = clock_arc.now_ms();
            let mut ops_to_write = Vec::new();
            let writer = {
                let mut g = lock(&inner_arc);
                let tool_events_json = g
                    .streams
                    .get(&stream_id)
                    .filter(|slot| !slot.snapshot.tool_events.is_empty())
                    .and_then(|slot| serde_json::to_string(&slot.snapshot.tool_events).ok())
                    .unwrap_or_default();

                if let Some(slot) = g.streams.get_mut(&stream_id) {
                    slot.snapshot.pending_tool_calls.clear();
                    slot.cancel = None;
                    slot.gate = None;
                    match &result {
                        Ok((true, _)) => {
                            slot.snapshot.status = "done".into();
                        }
                        Ok((false, _)) => {
                            slot.snapshot.status = "cancelled".into();
                        }
                        Err(err) => {
                            slot.snapshot.status = "error".into();
                            slot.snapshot.error = err.to_string();
                        }
                    }
                }

                if let Ok((true, accumulated)) = result {
                    if mode == "chat" && !chat_id.is_empty() && !accumulated.is_empty() {
                        let assistant_msg = AiMessageRow {
                            id: msg_id_for_chat,
                            chat_id: chat_id.clone(),
                            role: "assistant".into(),
                            content: accumulated,
                            model: model_name,
                            context_tags: String::new(),
                            tool_events_json,
                            attachments_json: String::new(),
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
                    } else if (mode == "quick" || mode == "command") && !accumulated.is_empty() {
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

                g.writer.clone()
            };
            if !ops_to_write.is_empty() {
                let _ = commit_ops(writer, ops_to_write);
            }
            emit_ai_changed(shared.as_ref());
        });

    snap
}
