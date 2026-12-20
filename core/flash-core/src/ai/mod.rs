//! Flash AI service: 100% free local Ollama/LM Studio/MLX + local CLI agents + BYOK cloud
//! streaming workspace.
//!
//! - API keys live strictly in OS Keychain / Credential Manager via `HostServices`.
//! - Prompts, responses, `@context` snippets, file contents, and keys are never logged.
//! - Zero background threads when idle; streaming threads spawn per request and run concurrently
//!   across independent stream slots with clean cancellation.

mod attachments;
mod chats;
pub mod commands;
pub mod context;
mod mcp_tools;
mod providers;
mod stream;
#[cfg(test)]
mod tests;
mod types;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flash_ai::{
    AiMessageInput, AiModel, AiProviderConfig, AiProviderKind, AiRole, ReasoningEffort,
};
use flash_store::{
    AiChatRow, AiCommandRow, AiMemoryRow, AiMessageRow, AiModelCacheRow, AiQuickHistoryRow,
    MAX_AI_MEMORIES, WriteOp,
};
use serde_json::{Value as JsonValue, json};

use crate::clock::CoreClock;
use crate::cloud::HostServices;
use crate::error::Error;
use crate::search::Shared;
use crate::settings::SettingsSnapshot;
use crate::writer::WriterHandle;

use self::attachments::{op_clean_replacement, op_read_attachment_file, parse_attachments};
use self::commands::{
    AiCommandItem, AiCommandsExport, builtin_ai_commands, normalize_command_slug,
    normalize_output_mode, render_command_prompt_with_app,
};
use self::context::{AiContextInputs, assemble_context, build_attachments_preamble};
use self::stream::{StreamLaunch, spawn_stream};
use self::types::{
    AiInner, CommandsObserver, MemoryWire, QuickHistoryWire, ToolApprovalDecision, commit_op,
    commit_ops, emit_ai_changed, lock, merged_models, parse_image_attachment, parse_string_array,
    provider_statuses, require_str, resolve_effective_provider_model, to_json,
};
pub use self::types::{AiRoutingSettings, AiSettings, AiStreamSnapshot};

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
                streams: HashMap::new(),
                latest_stream_id: 0,
                mcp: None,
                key_cache: HashMap::new(),
                cli_cache: HashMap::new(),
                provider_probes: HashMap::new(),
                readonly_mcp_chats: HashSet::new(),
                commands_observer: None,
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
        cached_models: Vec<AiModelCacheRow>,
    ) {
        let (observer, custom_snapshot) = {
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
                    slug: normalize_command_slug(&r.slug),
                    output_mode: normalize_output_mode(&r.output_mode),
                    is_builtin: false,
                    updated_at: r.updated_at,
                })
                .collect();
            g.chats = chats;
            g.messages_by_chat = messages.into_iter().collect();
            g.memories = memories;
            g.quick_history = quick_history;
            g.discovered_models = cached_models
                .into_iter()
                .filter_map(|row| {
                    let provider = AiProviderKind::parse(&row.provider)?;
                    Some(AiModel {
                        id: row.model_id,
                        name: row.display_name,
                        provider,
                        supports_vision: row.supports_vision,
                        supports_tools: row.supports_tools,
                        local_discovered: true,
                    })
                })
                .collect();
            g.key_cache.clear();
            (g.commands_observer.clone(), g.custom_commands.clone())
        };
        if let Some(cb) = observer {
            cb(custom_snapshot);
        }
    }

    /// Registers an observer invoked whenever custom AI commands are saved, imported, or deleted
    /// (used to keep Root Search `CommandsPlugin` in sync without posting startup stale notices).
    pub(crate) fn set_commands_observer(&self, observer: CommandsObserver) {
        lock(&self.inner).commands_observer = Some(observer);
    }

    /// Returns a snapshot of currently loaded custom AI commands.
    #[must_use]
    pub(crate) fn custom_commands_snapshot(&self) -> Vec<AiCommandItem> {
        lock(&self.inner).custom_commands.clone()
    }

    /// Attaches the Flash MCP Hub service so prompts can discover and invoke tools.
    pub(crate) fn attach_mcp(&self, mcp: Arc<crate::core::mcp::McpService>) {
        lock(&self.inner).mcp = Some(mcp);
    }

    #[cfg(test)]
    pub(crate) fn set_test_settings(&self, settings: AiSettings) {
        lock(&self.inner).settings = settings;
    }

    /// Updates live settings when `[ai]` or `[ai_routing]` changes.
    pub fn on_settings_changed(&self, snap: &SettingsSnapshot) {
        let shared = {
            let mut g = lock(&self.inner);
            g.settings = AiSettings::from_snapshot(snap);
            g.shared.clone()
        };
        emit_ai_changed(shared.as_ref());
    }

    /// Resolves a fast non-CLI HTTP AI target for dictation cleanup without writing state or logs.
    #[must_use]
    pub(crate) fn dictation_ai_target(
        &self,
        local_only: bool,
    ) -> Option<crate::dictation::cleanup::DictationAiTarget> {
        let mut g = lock(&self.inner);
        let is_local_ready = |inner: &AiInner, p: AiProviderKind| {
            inner.discovered_models.iter().any(|m| m.provider == p)
                || inner.provider_probes.get(&p).is_some_and(|pr| pr.ok)
        };
        let local_ready = [
            AiProviderKind::Ollama,
            AiProviderKind::LmStudio,
            AiProviderKind::Mlx,
        ]
        .into_iter()
        .find(|&p| is_local_ready(&g, p));
        let (provider, model) = if local_only {
            let p = local_ready?;
            let m = self::types::first_model_for_provider(&g, p);
            (p, m)
        } else {
            let (p, m) = resolve_effective_provider_model(&mut g, true);
            if p.is_cli() {
                let fallback_p = local_ready.or_else(|| {
                    [
                        AiProviderKind::OpenAi,
                        AiProviderKind::Anthropic,
                        AiProviderKind::Gemini,
                        AiProviderKind::OpenRouter,
                    ]
                    .into_iter()
                    .find(|&cand| self::types::provider_has_key(&mut g, cand))
                })?;
                (
                    fallback_p,
                    self::types::first_model_for_provider(&g, fallback_p),
                )
            } else if p.is_local() {
                if is_local_ready(&g, p) {
                    (p, m)
                } else {
                    return None;
                }
            } else if self::types::provider_has_key(&mut g, p)
                || (p == AiProviderKind::CustomOpenAi
                    && !g.settings.routing.custom_openai_url.trim().is_empty())
            {
                (p, m)
            } else {
                return None;
            }
        };
        let cfg = flash_ai::AiProviderConfig {
            base_url: g.settings.base_url_for(provider),
            api_key: self::types::read_provider_key(g.host.as_ref(), provider),
            flash_version: g.flash_version.clone(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        Some(crate::dictation::cleanup::DictationAiTarget {
            provider,
            model,
            cfg,
        })
    }

    /// Cancels all active streams during shutdown.
    pub fn shutdown(&self) {
        let to_cancel: Vec<_> = {
            let mut g = lock(&self.inner);
            g.streams
                .values_mut()
                .filter_map(|slot| {
                    let c = slot.cancel.take();
                    let gate = slot.gate.take();
                    if c.is_some() || gate.is_some() {
                        Some((c, gate))
                    } else {
                        None
                    }
                })
                .collect()
        };
        for (cancel, gate) in to_cancel {
            if let Some(flag) = cancel {
                flag.store(true, Ordering::Release);
            }
            if let Some(g) = gate {
                g.cancel();
            }
        }
    }

    /// Serializes the top-level Flash AI state snapshot as JSON (never contains raw API keys).
    pub fn state_json(&self) -> Result<String, Error> {
        let (settings, providers, models, stream, active_streams, effective, counts) = {
            let mut g = lock(&self.inner);
            let providers = provider_statuses(&mut g);
            let models = merged_models(&g);
            let effective = resolve_effective_provider_model(&mut g, false);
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
                g.latest_stream(),
                g.active_streams(),
                effective,
                counts,
            )
        };
        to_json(&json!({
            "enabled": settings.enabled,
            "default_provider": settings.default_provider.id(),
            "default_model": settings.default_model,
            "effective_default_provider": effective.0.id(),
            "effective_default_model": effective.1,
            "quick_ai_tab": settings.quick_ai_tab,
            "temperature": format!("{:.1}", settings.temperature),
            "reasoning_effort": settings.reasoning_effort.as_str(),
            "profile": settings.profile,
            "memory_enabled": settings.memory_enabled,
            "system_prompt": settings.system_prompt,
            "routing": settings.routing,
            "providers": providers,
            "models": models,
            "stream": stream,
            "active_streams": active_streams,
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
            "stream_snapshot" => self.op_stream_snapshot(&v),
            "list_models" => self.op_list_models(),
            "discover_local_models" => self.op_discover_local_models(&v),
            "test_provider" => self.op_test_provider(&v),
            "fetch_models" => self.op_fetch_models(&v),
            "set_api_key" => self.op_set_api_key(&v),
            "delete_api_key" => self.op_delete_api_key(&v),
            "ask" => self.op_ask(&v, context_inputs),
            "cancel" => self.op_cancel(&v),
            "tool_approve" => self.op_tool_approve(&v),
            "chat_list" => self.op_chat_list(&v),
            "chat_get" => self.op_chat_get(&v),
            "chat_create" => self.op_chat_create(&v),
            "chat_send" => self.op_chat_send(&v, context_inputs),
            "chat_regenerate" => self.op_chat_regenerate(&v),
            "chat_edit_message" => self.op_chat_edit_message(&v),
            "chat_delete_message" => self.op_chat_delete_message(&v),
            "chat_export" => self.op_chat_export(&v),
            "chat_allow_readonly_tools" => self.op_chat_allow_readonly_tools(&v),
            "chat_rename" => self.op_chat_rename(&v),
            "chat_pin" => self.op_chat_pin(&v),
            "chat_archive" => self.op_chat_archive(&v),
            "chat_delete" => self.op_chat_delete(&v),
            "promote_quick_to_chat" => self.op_promote_quick_to_chat(&v),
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
            "read_attachment_file" => op_read_attachment_file(&v),
            "clean_replacement" => op_clean_replacement(&v),
            _ => Err(Error::InvalidArgument { what: "op" }),
        }
    }

    fn op_stream_snapshot(&self, v: &JsonValue) -> Result<String, Error> {
        let g = lock(&self.inner);
        let snap = if let Some(id) = v.get("stream_id").and_then(JsonValue::as_u64) {
            g.streams
                .get(&id)
                .map(|slot| slot.snapshot.clone())
                .ok_or(Error::NotFound { what: "ai stream" })?
        } else {
            g.latest_stream()
        };
        to_json(&snap)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "resolves command template, attachments, context preamble, overrides, and spawns stream"
    )]
    fn op_ask(&self, v: &JsonValue, context_inputs: &AiContextInputs) -> Result<String, Error> {
        let command_id = v
            .get("command_id")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let raw_prompt = v.get("prompt").and_then(JsonValue::as_str).unwrap_or("");
        let selection_override = v.get("selection").and_then(JsonValue::as_str).unwrap_or("");
        let argument = v.get("argument").and_then(JsonValue::as_str).unwrap_or("");
        let explicit_tags = parse_string_array(v.get("context_tags"));
        let legacy_image = parse_image_attachment(v);
        let attachments_in = parse_attachments(v);
        let (att_preamble, att_images, _) = build_attachments_preamble(&attachments_in);

        let mut merged_ctx = context_inputs.clone();
        if !selection_override.trim().is_empty() {
            selection_override.clone_into(&mut merged_ctx.selection);
        }
        if let Some(app) = v.get("front_app").and_then(JsonValue::as_str)
            && !app.trim().is_empty()
        {
            app.trim().clone_into(&mut merged_ctx.front_app);
        }
        if let Some(title) = v.get("window_title").and_then(JsonValue::as_str)
            && !title.trim().is_empty()
        {
            title.trim().clone_into(&mut merged_ctx.window_title);
        }
        if legacy_image.is_some() || !att_images.is_empty() {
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
            let rendered = render_command_prompt_with_app(
                &cmd.prompt,
                &merged_ctx.selection,
                &merged_ctx.clipboard,
                argument,
                &merged_ctx.front_app,
            );
            (rendered, "command".to_owned(), Some(cmd))
        };

        let resolved = assemble_context(&prompt_text, &explicit_tags, &merged_ctx);
        let combined_preamble = match (resolved.preamble.is_empty(), att_preamble.is_empty()) {
            (true, true) => String::new(),
            (false, true) => resolved.preamble,
            (true, false) => att_preamble,
            (false, false) => format!("{}\n\n{}", resolved.preamble, att_preamble),
        };
        let final_user_content = if combined_preamble.is_empty() {
            prompt_text.clone()
        } else {
            format!("{combined_preamble}\n\n{prompt_text}")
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
        let mcp_servers = parse_string_array(v.get("mcp_servers"));
        let wants_mcp = v
            .get("use_mcp")
            .and_then(JsonValue::as_bool)
            .unwrap_or(resolved.wants_mcp);

        let snap = spawn_stream(
            &self.inner,
            &self.clock,
            StreamLaunch {
                stream_id: self.next_id.fetch_add(1, Ordering::Relaxed),
                mode,
                chat_id: String::new(),
                display_prompt: prompt_text,
                context_tags: resolved.tags,
                wants_mcp,
                mcp_server_filter: resolved.mcp_server_filter,
                mcp_servers,
                messages: vec![AiMessageInput {
                    role: AiRole::User,
                    content: final_user_content,
                    image: legacy_image,
                    images: att_images,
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

    fn op_cancel(&self, v: &JsonValue) -> Result<String, Error> {
        let target_id = v.get("stream_id").and_then(JsonValue::as_u64);
        let (cancel, gate, shared, snap) = {
            let mut g = lock(&self.inner);
            let id = target_id.unwrap_or(g.latest_stream_id);
            let (cancel, gate, snap) = if let Some(slot) = g.streams.get_mut(&id) {
                let c = slot.cancel.take();
                let gt = slot.gate.take();
                if slot.snapshot.status == "streaming"
                    || slot.snapshot.status == "awaiting_tool_approval"
                {
                    slot.snapshot.status = "cancelled".into();
                    slot.snapshot.pending_tool_calls.clear();
                }
                (c, gt, slot.snapshot.clone())
            } else {
                (None, None, AiStreamSnapshot::default())
            };
            (cancel, gate, g.shared.clone(), snap)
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
            "allow_readonly_session" | "allow_readonly" => {
                ToolApprovalDecision::AllowReadOnlySession
            }
            "deny" | "reject" => ToolApprovalDecision::Deny,
            _ => return Err(Error::InvalidArgument { what: "decision" }),
        };
        let gate = {
            let g = lock(&self.inner);
            let slot = g
                .streams
                .get(&stream_id)
                .ok_or(Error::NotFound { what: "ai stream" })?;
            slot.gate.clone()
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
        let slug = normalize_command_slug(v.get("slug").and_then(JsonValue::as_str).unwrap_or(""));
        let output_mode = normalize_output_mode(
            v.get("output_mode")
                .and_then(JsonValue::as_str)
                .unwrap_or("inline"),
        );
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
            slug,
            output_mode,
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
            slug: item.slug.clone(),
            output_mode: item.output_mode.clone(),
            updated_at: now,
        };
        let (writer, shared, observer, custom_snapshot) = {
            let mut g = lock(&self.inner);
            if let Some(slot) = g.custom_commands.iter_mut().find(|c| c.id == id) {
                *slot = item.clone();
            } else {
                g.custom_commands.push(item.clone());
            }
            (
                g.writer.clone(),
                g.shared.clone(),
                g.commands_observer.clone(),
                g.custom_commands.clone(),
            )
        };
        commit_op(writer, WriteOp::AiCommandPut(row))?;
        if let Some(cb) = observer {
            cb(custom_snapshot);
        }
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
        let (writer, shared, observer, custom_snapshot) = {
            let mut g = lock(&self.inner);
            g.custom_commands.retain(|c| c.id != id);
            (
                g.writer.clone(),
                g.shared.clone(),
                g.commands_observer.clone(),
                g.custom_commands.clone(),
            )
        };
        commit_op(writer, WriteOp::AiCommandDelete { id: id.to_owned() })?;
        if let Some(cb) = observer {
            cb(custom_snapshot);
        }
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
        let (writer, shared, observer, custom_snapshot) = {
            let mut g = lock(&self.inner);
            for mut cmd in parsed.commands {
                if cmd.title.trim().is_empty() || cmd.prompt.trim().is_empty() {
                    continue;
                }
                if cmd.id.trim().is_empty() || cmd.id.starts_with("builtin.") {
                    cmd.id = self.gen_id("cmd");
                }
                cmd.slug = normalize_command_slug(&cmd.slug);
                cmd.output_mode = normalize_output_mode(&cmd.output_mode);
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
                    slug: cmd.slug.clone(),
                    output_mode: cmd.output_mode.clone(),
                    updated_at: now,
                }));
                if let Some(slot) = g.custom_commands.iter_mut().find(|c| c.id == cmd.id) {
                    *slot = cmd;
                } else {
                    g.custom_commands.push(cmd);
                }
                imported += 1;
            }
            (
                g.writer.clone(),
                g.shared.clone(),
                g.commands_observer.clone(),
                g.custom_commands.clone(),
            )
        };
        commit_ops(writer, ops)?;
        if let Some(cb) = observer {
            cb(custom_snapshot);
        }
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
        let mut merged = context_inputs.clone();
        if let Some(app) = v.get("front_app").and_then(JsonValue::as_str)
            && !app.trim().is_empty()
        {
            app.trim().clone_into(&mut merged.front_app);
        }
        if let Some(title) = v.get("window_title").and_then(JsonValue::as_str)
            && !title.trim().is_empty()
        {
            title.trim().clone_into(&mut merged.window_title);
        }
        let resolved = assemble_context(prompt, &explicit, &merged);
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

    /// Resolves effective provider, model, provider config (including keychain API key),
    /// reasoning effort, and temperature for a native Flash Agents run.
    #[must_use]
    pub(crate) fn resolve_agent_provider(
        &self,
        provider_override: Option<&str>,
        model_override: Option<&str>,
    ) -> (
        AiProviderKind,
        String,
        AiProviderConfig,
        ReasoningEffort,
        f32,
    ) {
        let mut g = lock(&self.inner);
        let (eff_provider, eff_model) = resolve_effective_provider_model(&mut g, false);
        let provider = provider_override
            .and_then(|raw| AiProviderKind::parse(raw.trim()))
            .filter(|p| !p.is_cli())
            .unwrap_or_else(|| {
                if eff_provider.is_cli() {
                    AiProviderKind::Ollama
                } else {
                    eff_provider
                }
            });
        let model = model_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or(eff_model, str::to_owned);
        let cfg = AiProviderConfig {
            base_url: g.settings.base_url_for(provider),
            api_key: self::types::read_provider_key(g.host.as_ref(), provider),
            flash_version: g.flash_version.clone(),
            proxy_choice: flash_http::ProxyChoice::default(),
        };
        (
            provider,
            model,
            cfg,
            g.settings.reasoning_effort,
            g.settings.temperature,
        )
    }

    /// Returns `(title, provider, model, Vec<(role, content)>)` for promoting an AI chat into an
    /// Agent thread.
    pub(crate) fn chat_transcript_for_promote(
        &self,
        chat_id: &str,
    ) -> Result<PromoteChatTranscript, Error> {
        let g = lock(&self.inner);
        let chat = g
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .ok_or(Error::NotFound { what: "ai chat" })?;
        let messages = g.messages_by_chat.get(chat_id).map_or_default(|rows| {
            rows.iter()
                .map(|m| (m.role.clone(), m.content.clone()))
                .collect()
        });
        Ok((
            chat.title.clone(),
            chat.provider.clone(),
            chat.model.clone(),
            messages,
        ))
    }
}

/// `(title, provider, model, Vec<(role, content)>)` snapshot used when promoting an AI chat into
/// an Agent thread.
pub(crate) type PromoteChatTranscript = (String, String, String, Vec<(String, String)>);
