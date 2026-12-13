//! Flash AI service: 100% free local Ollama/LM Studio/MLX + BYOK cloud streaming workspace.
//!
//! - API keys live strictly in OS Keychain / Credential Manager via `HostServices`.
//! - Prompts, responses, `@context` snippets, and keys are never logged.
//! - Zero background threads when idle; streaming threads spawn per request and cancel cleanly.

mod chats;
pub mod commands;
pub mod context;
mod mcp_tools;
mod stream;
#[cfg(test)]
mod tests;
mod types;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flash_ai::{AiMessageInput, AiProviderKind, AiRole, discover_local_models};
use flash_store::{
    AiChatRow, AiCommandRow, AiMemoryRow, AiMessageRow, AiQuickHistoryRow, MAX_AI_MEMORIES, WriteOp,
};
use serde_json::{Value as JsonValue, json};

use crate::clock::CoreClock;
use crate::cloud::HostServices;
use crate::error::Error;
use crate::search::Shared;
use crate::settings::SettingsSnapshot;
use crate::writer::WriterHandle;

use self::commands::{AiCommandItem, AiCommandsExport, builtin_ai_commands, render_command_prompt};
use self::context::{AiContextInputs, assemble_context};
use self::stream::{StreamLaunch, spawn_stream};
use self::types::{
    AiInner, MemoryWire, QuickHistoryWire, ToolApprovalDecision, commit_op, commit_ops,
    emit_ai_changed, lock, merged_models, parse_cloud_provider, parse_image_attachment,
    parse_string_array, provider_statuses, require_str, to_json,
};
pub use self::types::{AiSettings, AiStreamSnapshot};

/// Core-owned Flash AI workspace service.
pub struct AiService {
    pub(in crate::ai) clock: Arc<CoreClock>,
    pub(in crate::ai) inner: Arc<Mutex<AiInner>>,
    pub(in crate::ai) next_id: AtomicU64,
}

impl AiService {
    /// Creates an idle `AiService` with zero background threads or startup writes.
    #[must_use]
    pub fn new(clock: Arc<CoreClock>, flash_version: String) -> Self {
        Self {
            clock,
            inner: Arc::new(Mutex::new(AiInner {
                settings: AiSettings::default(),
                writer: None,
                shared: None,
                host: None,
                flash_version,
                custom_commands: Vec::new(),
                chats: Vec::new(),
                messages_by_chat: HashMap::new(),
                memories: Vec::new(),
                quick_history: Vec::new(),
                discovered_models: Vec::new(),
                stream: AiStreamSnapshot::default(),
                active_cancel: None,
                approval_gate: None,
                mcp: None,
                key_cache: HashMap::new(),
            })),
            next_id: AtomicU64::new(1),
        }
    }

    /// Attaches persistence, search notice bus, OS Keychain host services, and loaded rows.
    #[expect(
        clippy::too_many_arguments,
        reason = "single startup wiring entry point called once from Core::start"
    )]
    pub(crate) fn attach(
        &self,
        writer: WriterHandle,
        shared: Arc<Shared>,
        host: Option<Arc<dyn HostServices>>,
        settings: AiSettings,
        commands: Vec<AiCommandRow>,
        chats: Vec<AiChatRow>,
        messages: Vec<(String, Vec<AiMessageRow>)>,
        memories: Vec<AiMemoryRow>,
        quick_history: Vec<AiQuickHistoryRow>,
    ) {
        let mut g = lock(&self.inner);
        g.writer = Some(writer);
        g.shared = Some(shared);
        g.host = host;
        g.settings = settings;
        g.custom_commands = commands
            .into_iter()
            .map(|r| AiCommandItem {
                id: r.id,
                title: r.title,
                prompt: r.prompt,
                icon: r.icon,
                provider: r.provider,
                model: r.model,
                temperature: r.temperature,
                is_builtin: false,
                updated_at: r.updated_at,
            })
            .collect();
        g.chats = chats;
        g.messages_by_chat = messages.into_iter().collect();
        g.memories = memories;
        g.quick_history = quick_history;
        g.key_cache.clear();
    }

    /// Attaches the Flash MCP Hub service so `@mcp` prompts can discover and invoke tools.
    pub(crate) fn attach_mcp(&self, mcp: Arc<crate::core::mcp::McpService>) {
        lock(&self.inner).mcp = Some(mcp);
    }

    #[cfg(test)]
    pub(crate) fn set_test_settings(&self, settings: AiSettings) {
        lock(&self.inner).settings = settings;
    }

    /// Updates live settings when `[ai]` changes.
    pub fn on_settings_changed(&self, snap: &SettingsSnapshot) {
        let shared = {
            let mut g = lock(&self.inner);
            g.settings = AiSettings::from_snapshot(snap);
            g.shared.clone()
        };
        emit_ai_changed(shared.as_ref());
    }

    /// Cancels any active stream during shutdown.
    pub fn shutdown(&self) {
        let (cancel, gate) = {
            let mut g = lock(&self.inner);
            (g.active_cancel.take(), g.approval_gate.take())
        };
        if let Some(flag) = cancel {
            flag.store(true, Ordering::Release);
        }
        if let Some(g) = gate {
            g.cancel();
        }
    }

    /// Serializes the top-level Flash AI state snapshot as JSON (never contains raw API keys).
    pub fn state_json(&self) -> Result<String, Error> {
        let (settings, providers, models, stream, counts) = {
            let mut g = lock(&self.inner);
            let providers = provider_statuses(&mut g);
            let models = merged_models(&g);
            let counts = (
                g.chats.iter().filter(|c| !c.archived).count(),
                g.custom_commands.len(),
                g.memories.len(),
                g.quick_history.len(),
            );
            (
                g.settings.clone(),
                providers,
                models,
                g.stream.clone(),
                counts,
            )
        };
        to_json(&json!({
            "enabled": settings.enabled,
            "default_provider": settings.default_provider.id(),
            "default_model": settings.default_model,
            "quick_ai_tab": settings.quick_ai_tab,
            "temperature": format!("{:.1}", settings.temperature),
            "reasoning_effort": settings.reasoning_effort.as_str(),
            "profile": settings.profile,
            "memory_enabled": settings.memory_enabled,
            "system_prompt": settings.system_prompt,
            "providers": providers,
            "models": models,
            "stream": stream,
            "counts": {
                "chats": counts.0,
                "custom_commands": counts.1,
                "memories": counts.2,
                "quick_history": counts.3,
            }
        }))
    }

    /// Dispatches one JSON-encoded AI command and returns its JSON reply.
    pub fn handle_command_json(
        &self,
        raw: &str,
        context_inputs: &AiContextInputs,
    ) -> Result<String, Error> {
        let v: JsonValue = serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
            what: "ai command json",
        })?;
        let op = v
            .get("op")
            .and_then(JsonValue::as_str)
            .ok_or(Error::InvalidArgument { what: "op" })?;

        match op {
            "state" => self.state_json(),
            "stream_snapshot" => to_json(&lock(&self.inner).stream.clone()),
            "list_models" => self.op_list_models(),
            "discover_local_models" => self.op_discover_local_models(&v),
            "set_api_key" => self.op_set_api_key(&v),
            "delete_api_key" => self.op_delete_api_key(&v),
            "ask" => self.op_ask(&v, context_inputs),
            "cancel" => self.op_cancel(),
            "tool_approve" => self.op_tool_approve(&v),
            "chat_list" => self.op_chat_list(&v),
            "chat_get" => self.op_chat_get(&v),
            "chat_create" => self.op_chat_create(&v),
            "chat_send" => self.op_chat_send(&v, context_inputs),
            "chat_rename" => self.op_chat_rename(&v),
            "chat_pin" => self.op_chat_pin(&v),
            "chat_archive" => self.op_chat_archive(&v),
            "chat_delete" => self.op_chat_delete(&v),
            "promote_quick_to_chat" => self.op_promote_quick_to_chat(),
            "command_list" => self.op_command_list(),
            "command_save" => self.op_command_save(&v),
            "command_delete" => self.op_command_delete(&v),
            "command_export" => self.op_command_export(),
            "command_import" => self.op_command_import(&v),
            "memory_list" => self.op_memory_list(),
            "memory_add" => self.op_memory_add(&v),
            "memory_delete" => self.op_memory_delete(&v),
            "memory_clear" => self.op_memory_clear(),
            "quick_history_list" => self.op_quick_history_list(),
            "quick_history_clear" => self.op_quick_history_clear(),
            "resolve_context" => Self::op_resolve_context(&v, context_inputs),
            _ => Err(Error::InvalidArgument { what: "op" }),
        }
    }

    fn op_list_models(&self) -> Result<String, Error> {
        let mut g = lock(&self.inner);
        let providers = provider_statuses(&mut g);
        let models = merged_models(&g);
        to_json(&json!({ "providers": providers, "models": models }))
    }

    fn op_discover_local_models(&self, v: &JsonValue) -> Result<String, Error> {
        let (targets, version) = {
            let g = lock(&self.inner);
            let requested = v
                .get("provider")
                .and_then(JsonValue::as_str)
                .and_then(AiProviderKind::parse);
            let list: Vec<(AiProviderKind, String)> = match requested {
                Some(p) if p.is_local() => vec![(p, g.settings.base_url_for(p))],
                _ => vec![
                    (AiProviderKind::Ollama, g.settings.ollama_url.clone()),
                    (AiProviderKind::LmStudio, g.settings.lmstudio_url.clone()),
                    (AiProviderKind::Mlx, g.settings.mlx_url.clone()),
                ],
            };
            (list, g.flash_version.clone())
        };

        let mut discovered = Vec::new();
        let mut reachable = Vec::new();
        for (provider, url) in targets {
            if let Ok(found) = discover_local_models(provider, &url, &version) {
                if !found.is_empty() {
                    reachable.push(provider.id());
                }
                discovered.extend(found);
            }
        }

        let (models, shared) = {
            let mut g = lock(&self.inner);
            g.discovered_models = discovered;
            (merged_models(&g), g.shared.clone())
        };
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "reachable": reachable, "models": models }))
    }

    fn op_set_api_key(&self, v: &JsonValue) -> Result<String, Error> {
        let provider = parse_cloud_provider(v)?;
        let api_key = v
            .get("api_key")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "api_key" })?;
        if api_key.len() > 2048 || api_key.chars().any(char::is_control) {
            return Err(Error::InvalidArgument { what: "api_key" });
        }
        let secret_name = provider
            .secret_key()
            .ok_or(Error::InvalidArgument { what: "provider" })?;
        let (host, shared) = {
            let g = lock(&self.inner);
            (g.host.clone(), g.shared.clone())
        };
        let host = host.ok_or(Error::NotFound {
            what: "keychain secret store",
        })?;
        host.secret_write(secret_name, api_key.as_bytes())
            .map_err(|(status, code)| Error::Internal {
                message: format!("storing api key: {status:?} ({code})"),
            })?;
        lock(&self.inner).key_cache.insert(provider, true);
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "provider": provider.id(), "has_key": true }))
    }

    fn op_delete_api_key(&self, v: &JsonValue) -> Result<String, Error> {
        let provider = parse_cloud_provider(v)?;
        let secret_name = provider
            .secret_key()
            .ok_or(Error::InvalidArgument { what: "provider" })?;
        let (host, shared) = {
            let g = lock(&self.inner);
            (g.host.clone(), g.shared.clone())
        };
        let host = host.ok_or(Error::NotFound {
            what: "keychain secret store",
        })?;
        let _ = host.secret_delete(secret_name);
        lock(&self.inner).key_cache.insert(provider, false);
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "provider": provider.id(), "has_key": false }))
    }

    fn op_ask(&self, v: &JsonValue, context_inputs: &AiContextInputs) -> Result<String, Error> {
        let command_id = v
            .get("command_id")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let raw_prompt = v.get("prompt").and_then(JsonValue::as_str).unwrap_or("");
        let selection_override = v.get("selection").and_then(JsonValue::as_str).unwrap_or("");
        let argument = v.get("argument").and_then(JsonValue::as_str).unwrap_or("");
        let explicit_tags = parse_string_array(v.get("context_tags"));
        let image = parse_image_attachment(v);

        let mut merged_ctx = context_inputs.clone();
        if !selection_override.trim().is_empty() {
            selection_override.clone_into(&mut merged_ctx.selection);
        }
        if image.is_some() {
            merged_ctx.has_screen_image = true;
        }

        let (prompt_text, mode, cmd_override) = if command_id.is_empty() {
            let trimmed = raw_prompt.trim();
            if trimmed.is_empty() {
                return Err(Error::InvalidArgument { what: "prompt" });
            }
            (trimmed.to_owned(), "quick".to_owned(), None)
        } else {
            let cmd = self
                .find_command(command_id)
                .ok_or(Error::NotFound { what: "ai command" })?;
            let rendered = render_command_prompt(
                &cmd.prompt,
                &merged_ctx.selection,
                &merged_ctx.clipboard,
                argument,
            );
            (rendered, "command".to_owned(), Some(cmd))
        };

        let resolved = assemble_context(&prompt_text, &explicit_tags, &merged_ctx);
        let final_user_content = if resolved.preamble.is_empty() {
            prompt_text.clone()
        } else {
            format!("{}\n\n{}", resolved.preamble, prompt_text)
        };

        let provider_override = v
            .get("provider")
            .and_then(JsonValue::as_str)
            .and_then(AiProviderKind::parse)
            .or_else(|| {
                cmd_override
                    .as_ref()
                    .and_then(|c| AiProviderKind::parse(&c.provider))
            });
        let model_override = v
            .get("model")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                cmd_override
                    .as_ref()
                    .map(|c| c.model.trim().to_owned())
                    .filter(|s| !s.is_empty())
            });
        let temp_override = cmd_override
            .as_ref()
            .and_then(|c| c.temperature.trim().parse::<f32>().ok())
            .filter(|t| t.is_finite());

        let snap = spawn_stream(
            &self.inner,
            &self.clock,
            StreamLaunch {
                stream_id: self.next_id.fetch_add(1, Ordering::Relaxed),
                mode,
                chat_id: String::new(),
                display_prompt: prompt_text,
                context_tags: resolved.tags,
                wants_mcp: resolved.wants_mcp,
                mcp_server_filter: resolved.mcp_server_filter,
                messages: vec![AiMessageInput {
                    role: AiRole::User,
                    content: final_user_content,
                    image,
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                    tool_name: None,
                }],
                provider_override,
                model_override,
                temp_override,
                msg_id_for_chat: self.gen_id("msg"),
                hist_id: self.gen_id("qai"),
            },
        );
        to_json(&snap)
    }

    fn op_cancel(&self) -> Result<String, Error> {
        let (cancel, gate, shared, snap) = {
            let mut g = lock(&self.inner);
            let cancel = g.active_cancel.take();
            let gate = g.approval_gate.take();
            if g.stream.status == "streaming" || g.stream.status == "awaiting_tool_approval" {
                g.stream.status = "cancelled".into();
                g.stream.pending_tool_calls.clear();
            }
            (cancel, gate, g.shared.clone(), g.stream.clone())
        };
        if let Some(flag) = cancel {
            flag.store(true, Ordering::Release);
        }
        if let Some(g) = gate {
            g.cancel();
        }
        emit_ai_changed(shared.as_ref());
        to_json(&snap)
    }

    fn op_tool_approve(&self, v: &JsonValue) -> Result<String, Error> {
        let stream_id = v
            .get("stream_id")
            .and_then(JsonValue::as_u64)
            .ok_or(Error::InvalidArgument { what: "stream_id" })?;
        let call_id = require_str(v, "call_id")?.trim();
        if call_id.is_empty() {
            return Err(Error::InvalidArgument { what: "call_id" });
        }
        let decision = match require_str(v, "decision")?
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "allow" | "approve" => ToolApprovalDecision::Allow,
            "deny" | "reject" => ToolApprovalDecision::Deny,
            _ => return Err(Error::InvalidArgument { what: "decision" }),
        };
        let gate = {
            let g = lock(&self.inner);
            if g.stream.stream_id != stream_id {
                return Err(Error::NotFound { what: "ai stream" });
            }
            g.approval_gate.clone()
        };
        let gate = gate.ok_or(Error::NotFound {
            what: "pending tool approval",
        })?;
        gate.decide(call_id, decision);
        to_json(&json!({ "ok": true, "stream_id": stream_id, "call_id": call_id }))
    }

    fn op_command_list(&self) -> Result<String, Error> {
        let mut all = builtin_ai_commands();
        all.extend(lock(&self.inner).custom_commands.clone());
        to_json(&json!({ "commands": all }))
    }

    fn op_command_save(&self, v: &JsonValue) -> Result<String, Error> {
        let title = require_str(v, "title")?.trim();
        let prompt = require_str(v, "prompt")?.trim();
        if title.is_empty() || prompt.is_empty() {
            return Err(Error::InvalidArgument {
                what: "command title or prompt",
            });
        }
        let id = v
            .get("id")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with("builtin."))
            .map_or_else(|| self.gen_id("cmd"), str::to_owned);
        let now = self.clock.now_ms();
        let item = AiCommandItem {
            id: id.clone(),
            title: title.to_owned(),
            prompt: prompt.to_owned(),
            icon: v
                .get("icon")
                .and_then(JsonValue::as_str)
                .unwrap_or("ai.commands")
                .to_owned(),
            provider: v
                .get("provider")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .to_owned(),
            model: v
                .get("model")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .to_owned(),
            temperature: v
                .get("temperature")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .to_owned(),
            is_builtin: false,
            updated_at: now,
        };
        let row = AiCommandRow {
            id: item.id.clone(),
            title: item.title.clone(),
            prompt: item.prompt.clone(),
            icon: item.icon.clone(),
            provider: item.provider.clone(),
            model: item.model.clone(),
            temperature: item.temperature.clone(),
            updated_at: now,
        };
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            if let Some(slot) = g.custom_commands.iter_mut().find(|c| c.id == id) {
                *slot = item.clone();
            } else {
                g.custom_commands.push(item.clone());
            }
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiCommandPut(row))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "command": item }))
    }

    fn op_command_delete(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        if id.starts_with("builtin.") {
            return Err(Error::InvalidArgument {
                what: "cannot delete built-in ai command",
            });
        }
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.custom_commands.retain(|c| c.id != id);
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiCommandDelete { id: id.to_owned() })?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    fn op_command_export(&self) -> Result<String, Error> {
        let commands = lock(&self.inner).custom_commands.clone();
        to_json(&AiCommandsExport {
            version: 1,
            commands,
        })
    }

    fn op_command_import(&self, v: &JsonValue) -> Result<String, Error> {
        let payload_str = require_str(v, "json")?;
        let parsed: AiCommandsExport =
            serde_json::from_str(payload_str).map_err(|_| Error::InvalidArgument {
                what: "ai commands import json",
            })?;
        let now = self.clock.now_ms();
        let mut ops = Vec::new();
        let mut imported = 0_usize;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            for mut cmd in parsed.commands {
                if cmd.title.trim().is_empty() || cmd.prompt.trim().is_empty() {
                    continue;
                }
                if cmd.id.trim().is_empty() || cmd.id.starts_with("builtin.") {
                    cmd.id = self.gen_id("cmd");
                }
                cmd.is_builtin = false;
                cmd.updated_at = now;
                ops.push(WriteOp::AiCommandPut(AiCommandRow {
                    id: cmd.id.clone(),
                    title: cmd.title.clone(),
                    prompt: cmd.prompt.clone(),
                    icon: cmd.icon.clone(),
                    provider: cmd.provider.clone(),
                    model: cmd.model.clone(),
                    temperature: cmd.temperature.clone(),
                    updated_at: now,
                }));
                if let Some(slot) = g.custom_commands.iter_mut().find(|c| c.id == cmd.id) {
                    *slot = cmd;
                } else {
                    g.custom_commands.push(cmd);
                }
                imported += 1;
            }
            (g.writer.clone(), g.shared.clone())
        };
        commit_ops(writer, ops)?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "imported": imported }))
    }

    fn op_memory_list(&self) -> Result<String, Error> {
        let memories: Vec<MemoryWire> = lock(&self.inner)
            .memories
            .iter()
            .map(|m| MemoryWire {
                id: m.id.clone(),
                content: m.content.clone(),
                created_at: m.created_at,
            })
            .collect();
        to_json(&json!({ "memories": memories }))
    }

    fn op_memory_add(&self, v: &JsonValue) -> Result<String, Error> {
        let content = require_str(v, "content")?.trim();
        if content.is_empty() || content.len() > 1024 {
            return Err(Error::InvalidArgument { what: "content" });
        }
        let now = self.clock.now_ms();
        let row = AiMemoryRow {
            id: self.gen_id("mem"),
            content: content.to_owned(),
            created_at: now,
        };
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.memories.insert(0, row.clone());
            g.memories.truncate(MAX_AI_MEMORIES);
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiMemoryPut(row.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({
            "memory": MemoryWire {
                id: row.id,
                content: row.content,
                created_at: row.created_at,
            }
        }))
    }

    fn op_memory_delete(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.memories.retain(|m| m.id != id);
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiMemoryDelete { id: id.to_owned() })?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    fn op_memory_clear(&self) -> Result<String, Error> {
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.memories.clear();
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiMemoryClear)?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    fn op_quick_history_list(&self) -> Result<String, Error> {
        let items: Vec<QuickHistoryWire> = lock(&self.inner)
            .quick_history
            .iter()
            .map(|r| QuickHistoryWire {
                id: r.id.clone(),
                prompt: r.prompt.clone(),
                response: r.response.clone(),
                provider: r.provider.clone(),
                model: r.model.clone(),
                created_at: r.created_at,
            })
            .collect();
        to_json(&json!({ "history": items }))
    }

    fn op_quick_history_clear(&self) -> Result<String, Error> {
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.quick_history.clear();
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiQuickHistoryClear)?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    fn op_resolve_context(
        v: &JsonValue,
        context_inputs: &AiContextInputs,
    ) -> Result<String, Error> {
        let prompt = v.get("prompt").and_then(JsonValue::as_str).unwrap_or("");
        let explicit = parse_string_array(v.get("context_tags"));
        let resolved = assemble_context(prompt, &explicit, context_inputs);
        to_json(&resolved)
    }

    fn find_command(&self, id: &str) -> Option<AiCommandItem> {
        if let Some(found) = builtin_ai_commands().into_iter().find(|c| c.id == id) {
            return Some(found);
        }
        lock(&self.inner)
            .custom_commands
            .iter()
            .find(|c| c.id == id)
            .cloned()
    }

    pub(super) fn gen_id(&self, prefix: &str) -> String {
        let seq = self.next_id.fetch_add(1, Ordering::Relaxed);
        let ts = self.clock.now_ms();
        format!("{prefix}-{ts}-{seq}")
    }

    /// Returns `(active_chat_count, latest (id, title, model))` for the opt-in Root Widgets strip.
    #[must_use]
    pub(crate) fn recent_chats_summary(&self) -> (usize, Option<(String, String, String)>) {
        let g = lock(&self.inner);
        let active: Vec<_> = g.chats.iter().filter(|c| !c.archived).collect();
        let count = active.len();
        let latest = active
            .iter()
            .max_by_key(|c| c.updated_at)
            .map(|c| (c.id.clone(), c.title.clone(), c.model.clone()));
        (count, latest)
    }

    /// Returns a cloned snapshot of custom AI commands (used by encrypted backup and BYO-Folder sync).
    #[must_use]
    pub(crate) fn custom_commands_snapshot(&self) -> Vec<AiCommandItem> {
        lock(&self.inner).custom_commands.clone()
    }

    /// Replaces custom AI commands from an encrypted backup or BYO-Folder sync merge.
    pub(crate) fn replace_custom_commands(
        &self,
        commands: Vec<AiCommandItem>,
    ) -> Result<(), Error> {
        let (writer, shared, ops) = {
            let mut g = lock(&self.inner);
            let mut ops = Vec::with_capacity(g.custom_commands.len() + commands.len());
            for existing in &g.custom_commands {
                ops.push(WriteOp::AiCommandDelete {
                    id: existing.id.clone(),
                });
            }
            for cmd in &commands {
                ops.push(WriteOp::AiCommandPut(AiCommandRow {
                    id: cmd.id.clone(),
                    title: cmd.title.clone(),
                    prompt: cmd.prompt.clone(),
                    icon: cmd.icon.clone(),
                    provider: cmd.provider.clone(),
                    model: cmd.model.clone(),
                    temperature: cmd.temperature.clone(),
                    updated_at: cmd.updated_at,
                }));
            }
            g.custom_commands = commands;
            (g.writer.clone(), g.shared.clone(), ops)
        };
        commit_ops(writer, ops)?;
        emit_ai_changed(shared.as_ref());
        Ok(())
    }
}
