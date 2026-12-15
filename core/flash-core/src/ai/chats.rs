//! Chat thread CRUD, search, pinning, archiving, regenerate, edit, delete-turn, export,
//! session read-only MCP approval, and multi-turn sending for `AiService`.

use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use flash_ai::{AiMessageInput, AiProviderKind, AiRole};
use flash_store::{AiChatRow, AiMessageRow, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;

use super::AiService;
use super::attachments::parse_attachments;
use super::context::{AiContextInputs, assemble_context, build_attachments_preamble};
use super::stream::{StreamLaunch, spawn_stream};
use super::types::{
    ChatWire, MessageWire, chat_to_wire, commit_op, commit_ops, emit_ai_changed, lock,
    message_to_wire, parse_image_attachment, parse_string_array, require_str,
    resolve_effective_provider_model, to_json, truncate_title,
};

const MAX_CHAT_CONTEXT_TURNS: usize = 24;

impl AiService {
    pub(super) fn op_chat_list(&self, v: &JsonValue) -> Result<String, Error> {
        let include_archived = v
            .get("include_archived")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let query = v
            .get("query")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let g = lock(&self.inner);
        let mut chats: Vec<ChatWire> = g
            .chats
            .iter()
            .filter(|c| include_archived || !c.archived)
            .filter(|c| {
                if query.is_empty() {
                    return true;
                }
                if c.title.to_ascii_lowercase().contains(&query) {
                    return true;
                }
                g.messages_by_chat.get(&c.id).is_some_and(|msgs| {
                    msgs.iter()
                        .any(|m| m.content.to_ascii_lowercase().contains(&query))
                })
            })
            .map(|c| chat_to_wire(c, g.readonly_mcp_chats.contains(&c.id)))
            .collect();
        chats.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        to_json(&json!({ "chats": chats }))
    }

    pub(super) fn op_chat_get(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let g = lock(&self.inner);
        let chat = g
            .chats
            .iter()
            .find(|c| c.id == id)
            .ok_or(Error::NotFound { what: "ai chat" })?;
        let messages: Vec<MessageWire> = g
            .messages_by_chat
            .get(id)
            .map_or_default(|list| list.iter().map(message_to_wire).collect());
        to_json(&json!({
            "chat": chat_to_wire(chat, g.readonly_mcp_chats.contains(&chat.id)),
            "messages": messages
        }))
    }

    pub(super) fn op_chat_create(&self, v: &JsonValue) -> Result<String, Error> {
        let now = self.clock.now_ms();
        let id = self.gen_id("chat");
        let title = v
            .get("title")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("New Chat")
            .to_owned();
        let (chat, writer, shared) = {
            let mut g = lock(&self.inner);
            let (eff_p, eff_m) = resolve_effective_provider_model(&mut g, false);
            let provider = v
                .get("provider")
                .and_then(JsonValue::as_str)
                .and_then(AiProviderKind::parse)
                .unwrap_or(eff_p)
                .id()
                .to_owned();
            let model = v
                .get("model")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or(eff_m, str::to_owned);
            let row = AiChatRow {
                id: id.clone(),
                title: truncate_title(&title),
                provider,
                model,
                pinned: false,
                archived: false,
                created_at: now,
                updated_at: now,
            };
            g.chats.push(row.clone());
            g.messages_by_chat.entry(id).or_default();
            (row, g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat, false) }))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "chat turn creates thread if needed, saves message with attachments, and launches stream"
    )]
    pub(super) fn op_chat_send(
        &self,
        v: &JsonValue,
        context_inputs: &AiContextInputs,
    ) -> Result<String, Error> {
        let trimmed = require_str(v, "prompt")?.trim();
        if trimmed.is_empty() {
            return Err(Error::InvalidArgument { what: "prompt" });
        }
        let explicit_tags = parse_string_array(v.get("context_tags"));
        let legacy_image = parse_image_attachment(v);
        let attachments_in = parse_attachments(v);
        let (att_preamble, att_images, att_meta) = build_attachments_preamble(&attachments_in);

        let mut merged_ctx = context_inputs.clone();
        if let Some(sel) = v.get("selection").and_then(JsonValue::as_str)
            && !sel.trim().is_empty()
        {
            sel.clone_into(&mut merged_ctx.selection);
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
        let resolved = assemble_context(trimmed, &explicit_tags, &merged_ctx);

        let combined_preamble = match (resolved.preamble.is_empty(), att_preamble.is_empty()) {
            (true, true) => String::new(),
            (false, true) => resolved.preamble,
            (true, false) => att_preamble,
            (false, false) => format!("{}\n\n{}", resolved.preamble, att_preamble),
        };
        let attachments_json = if att_meta.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&att_meta).unwrap_or_default()
        };

        let now = self.clock.now_ms();
        let req_chat_id = v.get("chat_id").and_then(JsonValue::as_str).unwrap_or("");
        let provider_opt = v
            .get("provider")
            .and_then(JsonValue::as_str)
            .and_then(AiProviderKind::parse);
        let model_opt = v
            .get("model")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mcp_servers = parse_string_array(v.get("mcp_servers"));
        let explicit_use_mcp = v.get("use_mcp").and_then(JsonValue::as_bool);

        let (chat_id, chat_row, user_msg, history_inputs, auto_mcp, writer) = {
            let mut g = lock(&self.inner);
            let auto_mcp = g.settings.routing.auto_mcp_tools;
            let (eff_p, eff_m) = resolve_effective_provider_model(&mut g, false);
            let cid = if !req_chat_id.is_empty() && g.chats.iter().any(|c| c.id == req_chat_id) {
                req_chat_id.to_owned()
            } else {
                let new_id = self.gen_id("chat");
                let prov = provider_opt.unwrap_or(eff_p).id().to_owned();
                let mdl = model_opt.clone().unwrap_or(eff_m);
                g.chats.push(AiChatRow {
                    id: new_id.clone(),
                    title: truncate_title(trimmed),
                    provider: prov,
                    model: mdl,
                    pinned: false,
                    archived: false,
                    created_at: now,
                    updated_at: now,
                });
                new_id
            };

            let chat_row = if let Some(chat) = g.chats.iter_mut().find(|c| c.id == cid) {
                if chat.title == "New Chat" {
                    chat.title = truncate_title(trimmed);
                }
                if let Some(p) = provider_opt {
                    p.id().clone_into(&mut chat.provider);
                }
                if let Some(m) = &model_opt {
                    chat.model.clone_from(m);
                }
                chat.updated_at = now;
                chat.clone()
            } else {
                return Err(Error::NotFound { what: "ai chat" });
            };

            let user_msg = AiMessageRow {
                id: self.gen_id("msg"),
                chat_id: cid.clone(),
                role: "user".into(),
                content: trimmed.to_owned(),
                model: String::new(),
                context_tags: resolved.tags.join(","),
                tool_events_json: String::new(),
                attachments_json,
                created_at: now,
            };
            let list = g.messages_by_chat.entry(cid.clone()).or_default();
            list.push(user_msg.clone());

            let mut inputs = build_history_inputs(list);
            if let Some(last) = inputs.last_mut() {
                if !combined_preamble.is_empty() {
                    last.content = format!("{combined_preamble}\n\n{}", last.content);
                }
                last.image = legacy_image;
                last.images = att_images;
            }
            (cid, chat_row, user_msg, inputs, auto_mcp, g.writer.clone())
        };

        commit_ops(
            writer,
            vec![
                WriteOp::AiChatPut(chat_row.clone()),
                WriteOp::AiMessagePut(user_msg),
            ],
        )?;
        let provider = provider_opt.or_else(|| AiProviderKind::parse(&chat_row.provider));
        let model = model_opt.or_else(|| {
            if chat_row.model.is_empty() {
                None
            } else {
                Some(chat_row.model.clone())
            }
        });
        let wants_mcp = explicit_use_mcp.unwrap_or(resolved.wants_mcp || auto_mcp);
        let snap = spawn_stream(
            &self.inner,
            &self.clock,
            StreamLaunch {
                stream_id: self.next_id.fetch_add(1, Ordering::Relaxed),
                mode: "chat".into(),
                chat_id,
                display_prompt: trimmed.to_owned(),
                context_tags: resolved.tags,
                wants_mcp,
                mcp_server_filter: resolved.mcp_server_filter,
                mcp_servers,
                messages: history_inputs,
                provider_override: provider,
                model_override: model,
                temp_override: None,
                msg_id_for_chat: self.gen_id("msg"),
                hist_id: self.gen_id("qai"),
            },
        );
        to_json(&snap)
    }

    /// Drops trailing assistant turn(s) on `chat_id` and re-streams from the last user turn.
    pub(super) fn op_chat_regenerate(&self, v: &JsonValue) -> Result<String, Error> {
        let chat_id = require_str(v, "chat_id")?;
        let provider_opt = v
            .get("provider")
            .and_then(JsonValue::as_str)
            .and_then(AiProviderKind::parse);
        let model_opt = v
            .get("model")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let now = self.clock.now_ms();

        let (chat_row, last_prompt, history_inputs, deleted_ids, auto_mcp, writer) = {
            let mut g = lock(&self.inner);
            let auto_mcp = g.settings.routing.auto_mcp_tools;
            let chat_exists = g.chats.iter().any(|c| c.id == chat_id);
            if !chat_exists {
                return Err(Error::NotFound { what: "ai chat" });
            }
            let list = g.messages_by_chat.entry(chat_id.to_owned()).or_default();
            let mut deleted_ids = Vec::new();
            while list.last().is_some_and(|m| m.role == "assistant") {
                if let Some(popped) = list.pop() {
                    deleted_ids.push(popped.id);
                }
            }
            let Some(last_user) = list.last() else {
                return Err(Error::NotFound {
                    what: "user message to regenerate",
                });
            };
            if last_user.role != "user" {
                return Err(Error::InvalidArgument {
                    what: "last message must be a user turn",
                });
            }
            let last_prompt = last_user.content.clone();
            let inputs = build_history_inputs(list);

            let chat_row = g
                .chats
                .iter_mut()
                .find(|c| c.id == chat_id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            if let Some(p) = provider_opt {
                p.id().clone_into(&mut chat_row.provider);
            }
            if let Some(m) = &model_opt {
                chat_row.model.clone_from(m);
            }
            chat_row.updated_at = now;
            (
                chat_row.clone(),
                last_prompt,
                inputs,
                deleted_ids,
                auto_mcp,
                g.writer.clone(),
            )
        };

        let mut ops: Vec<WriteOp> = deleted_ids
            .into_iter()
            .map(|id| WriteOp::AiMessageDelete { id })
            .collect();
        ops.push(WriteOp::AiChatPut(chat_row.clone()));
        commit_ops(writer, ops)?;

        let provider = provider_opt.or_else(|| AiProviderKind::parse(&chat_row.provider));
        let model = model_opt.or_else(|| {
            if chat_row.model.is_empty() {
                None
            } else {
                Some(chat_row.model.clone())
            }
        });
        let snap = spawn_stream(
            &self.inner,
            &self.clock,
            StreamLaunch {
                stream_id: self.next_id.fetch_add(1, Ordering::Relaxed),
                mode: "chat".into(),
                chat_id: chat_id.to_owned(),
                display_prompt: last_prompt,
                context_tags: Vec::new(),
                wants_mcp: auto_mcp,
                mcp_server_filter: None,
                mcp_servers: Vec::new(),
                messages: history_inputs,
                provider_override: provider,
                model_override: model,
                temp_override: None,
                msg_id_for_chat: self.gen_id("msg"),
                hist_id: self.gen_id("qai"),
            },
        );
        to_json(&snap)
    }

    /// Edits an existing user message in `chat_id`, truncates all subsequent turns, and re-streams.
    pub(super) fn op_chat_edit_message(&self, v: &JsonValue) -> Result<String, Error> {
        let chat_id = require_str(v, "chat_id")?;
        let message_id = require_str(v, "message_id")?;
        let content = require_str(v, "content")?.trim();
        if content.is_empty() {
            return Err(Error::InvalidArgument { what: "content" });
        }
        let provider_opt = v
            .get("provider")
            .and_then(JsonValue::as_str)
            .and_then(AiProviderKind::parse);
        let model_opt = v
            .get("model")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let now = self.clock.now_ms();

        let (chat_row, edited_msg, dropped_ids, history_inputs, auto_mcp, writer) = {
            let mut g = lock(&self.inner);
            let auto_mcp = g.settings.routing.auto_mcp_tools;
            if !g.chats.iter().any(|c| c.id == chat_id) {
                return Err(Error::NotFound { what: "ai chat" });
            }
            let list = g.messages_by_chat.entry(chat_id.to_owned()).or_default();
            let idx = list
                .iter()
                .position(|m| m.id == message_id)
                .ok_or(Error::NotFound { what: "ai message" })?;
            if list[idx].role != "user" {
                return Err(Error::InvalidArgument {
                    what: "only user messages can be edited and resent",
                });
            }
            let dropped: Vec<String> = list.drain((idx + 1)..).map(|m| m.id).collect();
            content.clone_into(&mut list[idx].content);
            let edited_msg = list[idx].clone();
            let inputs = build_history_inputs(list);

            let chat_row = g
                .chats
                .iter_mut()
                .find(|c| c.id == chat_id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            if let Some(p) = provider_opt {
                p.id().clone_into(&mut chat_row.provider);
            }
            if let Some(m) = &model_opt {
                chat_row.model.clone_from(m);
            }
            chat_row.updated_at = now;
            (
                chat_row.clone(),
                edited_msg,
                dropped,
                inputs,
                auto_mcp,
                g.writer.clone(),
            )
        };

        let mut ops: Vec<WriteOp> = dropped_ids
            .into_iter()
            .map(|id| WriteOp::AiMessageDelete { id })
            .collect();
        ops.push(WriteOp::AiMessagePut(edited_msg));
        ops.push(WriteOp::AiChatPut(chat_row.clone()));
        commit_ops(writer, ops)?;

        let provider = provider_opt.or_else(|| AiProviderKind::parse(&chat_row.provider));
        let model = model_opt.or_else(|| {
            if chat_row.model.is_empty() {
                None
            } else {
                Some(chat_row.model.clone())
            }
        });
        let snap = spawn_stream(
            &self.inner,
            &self.clock,
            StreamLaunch {
                stream_id: self.next_id.fetch_add(1, Ordering::Relaxed),
                mode: "chat".into(),
                chat_id: chat_id.to_owned(),
                display_prompt: content.to_owned(),
                context_tags: Vec::new(),
                wants_mcp: auto_mcp,
                mcp_server_filter: None,
                mcp_servers: Vec::new(),
                messages: history_inputs,
                provider_override: provider,
                model_override: model,
                temp_override: None,
                msg_id_for_chat: self.gen_id("msg"),
                hist_id: self.gen_id("qai"),
            },
        );
        to_json(&snap)
    }

    /// Deletes a single message turn from `chat_id`.
    pub(super) fn op_chat_delete_message(&self, v: &JsonValue) -> Result<String, Error> {
        let chat_id = require_str(v, "chat_id")?;
        let message_id = require_str(v, "message_id")?;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            let list = g
                .messages_by_chat
                .get_mut(chat_id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            let before = list.len();
            list.retain(|m| m.id != message_id);
            if list.len() == before {
                return Err(Error::NotFound { what: "ai message" });
            }
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(
            writer,
            WriteOp::AiMessageDelete {
                id: message_id.to_owned(),
            },
        )?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "chat_id": chat_id, "message_id": message_id }))
    }

    /// Exports one chat thread as a clean Markdown document string.
    pub(super) fn op_chat_export(&self, v: &JsonValue) -> Result<String, Error> {
        let chat_id = require_str(v, "chat_id")?;
        let g = lock(&self.inner);
        let chat = g
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .ok_or(Error::NotFound { what: "ai chat" })?;
        let messages = g.messages_by_chat.get(chat_id);

        let mut md = String::new();
        md.push_str("# ");
        md.push_str(&chat.title);
        md.push_str("\n\n");
        if !chat.provider.is_empty() || !chat.model.is_empty() {
            let _ = write!(
                md,
                "*Provider: {} · Model: {}*\n\n",
                chat.provider, chat.model
            );
        }
        md.push_str("---\n\n");
        if let Some(list) = messages {
            for msg in list {
                if msg.role == "assistant" {
                    if msg.model.is_empty() {
                        md.push_str("### Assistant\n\n");
                    } else {
                        let _ = write!(md, "### Assistant ({})\n\n", msg.model);
                    }
                } else {
                    md.push_str("### You\n\n");
                }
                md.push_str(msg.content.trim());
                md.push_str("\n\n");
            }
        }
        to_json(&json!({
            "chat_id": chat.id,
            "title": chat.title,
            "markdown": md.trim_end(),
        }))
    }

    /// Grants or revokes session-only read-only MCP tool auto-approval for one chat thread.
    /// Mutating tools always require explicit approval regardless of this setting.
    pub(super) fn op_chat_allow_readonly_tools(&self, v: &JsonValue) -> Result<String, Error> {
        let chat_id = require_str(v, "chat_id")?;
        let allow = v
            .get("allow")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "allow" })?;
        let shared = {
            let mut g = lock(&self.inner);
            if !g.chats.iter().any(|c| c.id == chat_id) {
                return Err(Error::NotFound { what: "ai chat" });
            }
            if allow {
                g.readonly_mcp_chats.insert(chat_id.to_owned());
            } else {
                g.readonly_mcp_chats.remove(chat_id);
            }
            g.shared.clone()
        };
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "chat_id": chat_id, "allow": allow }))
    }

    pub(super) fn op_chat_rename(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let title = require_str(v, "title")?.trim();
        if title.is_empty() {
            return Err(Error::InvalidArgument { what: "title" });
        }
        let now = self.clock.now_ms();
        let (chat, readonly, writer, shared) = {
            let mut g = lock(&self.inner);
            let readonly = g.readonly_mcp_chats.contains(id);
            let chat = g
                .chats
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            chat.title = truncate_title(title);
            chat.updated_at = now;
            (chat.clone(), readonly, g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat, readonly) }))
    }

    pub(super) fn op_chat_pin(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let pinned = v
            .get("pinned")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "pinned" })?;
        let (chat, readonly, writer, shared) = {
            let mut g = lock(&self.inner);
            let readonly = g.readonly_mcp_chats.contains(id);
            let chat = g
                .chats
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            chat.pinned = pinned;
            (chat.clone(), readonly, g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat, readonly) }))
    }

    pub(super) fn op_chat_archive(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let archived = v
            .get("archived")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "archived" })?;
        let (chat, readonly, writer, shared) = {
            let mut g = lock(&self.inner);
            let readonly = g.readonly_mcp_chats.contains(id);
            let chat = g
                .chats
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            chat.archived = archived;
            (chat.clone(), readonly, g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat, readonly) }))
    }

    pub(super) fn op_chat_delete(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.chats.retain(|c| c.id != id);
            g.messages_by_chat.remove(id);
            g.readonly_mcp_chats.remove(id);
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatDelete { id: id.to_owned() })?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_promote_quick_to_chat(&self, v: &JsonValue) -> Result<String, Error> {
        let now = self.clock.now_ms();
        let req_stream_id = v.get("stream_id").and_then(JsonValue::as_u64);
        let (chat, user_msg, assistant_msg, writer, shared) = {
            let mut g = lock(&self.inner);
            let s = req_stream_id
                .and_then(|id| g.streams.get(&id).map(|slot| slot.snapshot.clone()))
                .unwrap_or_else(|| g.latest_stream());
            if s.prompt.trim().is_empty() {
                return Err(Error::NotFound {
                    what: "quick ai exchange",
                });
            }
            let chat_id = self.gen_id("chat");
            let chat = AiChatRow {
                id: chat_id.clone(),
                title: truncate_title(&s.prompt),
                provider: s.provider,
                model: s.model.clone(),
                pinned: false,
                archived: false,
                created_at: now,
                updated_at: now,
            };
            let user_msg = AiMessageRow {
                id: self.gen_id("msg"),
                chat_id: chat_id.clone(),
                role: "user".into(),
                content: s.prompt,
                model: String::new(),
                context_tags: s.context_tags.join(","),
                tool_events_json: String::new(),
                attachments_json: String::new(),
                created_at: now,
            };
            let tool_events_json = if s.tool_events.is_empty() {
                String::new()
            } else {
                serde_json::to_string(&s.tool_events).unwrap_or_default()
            };
            let assistant_msg = if s.text.trim().is_empty() {
                None
            } else {
                Some(AiMessageRow {
                    id: self.gen_id("msg"),
                    chat_id: chat_id.clone(),
                    role: "assistant".into(),
                    content: s.text,
                    model: s.model,
                    context_tags: String::new(),
                    tool_events_json,
                    attachments_json: String::new(),
                    created_at: now.saturating_add(1),
                })
            };
            g.chats.push(chat.clone());
            let list = g.messages_by_chat.entry(chat_id).or_default();
            list.push(user_msg.clone());
            if let Some(a) = &assistant_msg {
                list.push(a.clone());
            }
            (
                chat,
                user_msg,
                assistant_msg,
                g.writer.clone(),
                g.shared.clone(),
            )
        };
        let mut ops = vec![
            WriteOp::AiChatPut(chat.clone()),
            WriteOp::AiMessagePut(user_msg),
        ];
        if let Some(a) = assistant_msg {
            ops.push(WriteOp::AiMessagePut(a));
        }
        commit_ops(writer, ops)?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat, false) }))
    }
}

fn build_history_inputs(list: &[AiMessageRow]) -> Vec<AiMessageInput> {
    let start = list.len().saturating_sub(MAX_CHAT_CONTEXT_TURNS);
    list[start..]
        .iter()
        .map(|m| AiMessageInput {
            role: if m.role == "assistant" {
                AiRole::Assistant
            } else {
                AiRole::User
            },
            content: m.content.clone(),
            image: None,
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        })
        .collect()
}
