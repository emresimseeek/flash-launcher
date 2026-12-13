//! Chat thread CRUD, search, pinning, archiving, and multi-turn sending for `AiService`.

use std::sync::atomic::Ordering;

use flash_ai::{AiMessageInput, AiProviderKind, AiRole};
use flash_store::{AiChatRow, AiMessageRow, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;

use super::AiService;
use super::context::{AiContextInputs, assemble_context};
use super::stream::{StreamLaunch, spawn_stream};
use super::types::{
    ChatWire, MessageWire, chat_to_wire, commit_op, commit_ops, emit_ai_changed, lock,
    message_to_wire, parse_image_attachment, parse_string_array, require_str, to_json,
    truncate_title,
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
            .map(chat_to_wire)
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
        to_json(&json!({ "chat": chat_to_wire(chat), "messages": messages }))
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
            let provider = v
                .get("provider")
                .and_then(JsonValue::as_str)
                .and_then(AiProviderKind::parse)
                .unwrap_or(g.settings.default_provider)
                .id()
                .to_owned();
            let model = v
                .get("model")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(|| g.settings.default_model.clone(), str::to_owned);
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
        to_json(&json!({ "chat": chat_to_wire(&chat) }))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "chat turn creates thread if needed, saves message, and launches stream"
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
        let image = parse_image_attachment(v);
        let mut merged_ctx = context_inputs.clone();
        if let Some(sel) = v.get("selection").and_then(JsonValue::as_str)
            && !sel.trim().is_empty()
        {
            sel.clone_into(&mut merged_ctx.selection);
        }
        if image.is_some() {
            merged_ctx.has_screen_image = true;
        }
        let resolved = assemble_context(trimmed, &explicit_tags, &merged_ctx);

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

        let (chat_id, chat_row, user_msg, history_inputs, writer) = {
            let mut g = lock(&self.inner);
            let cid = if !req_chat_id.is_empty() && g.chats.iter().any(|c| c.id == req_chat_id) {
                req_chat_id.to_owned()
            } else {
                let new_id = self.gen_id("chat");
                let prov = provider_opt
                    .unwrap_or(g.settings.default_provider)
                    .id()
                    .to_owned();
                let mdl = model_opt
                    .clone()
                    .unwrap_or_else(|| g.settings.default_model.clone());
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
                created_at: now,
            };
            let list = g.messages_by_chat.entry(cid.clone()).or_default();
            list.push(user_msg.clone());

            let start = list.len().saturating_sub(MAX_CHAT_CONTEXT_TURNS);
            let mut inputs: Vec<AiMessageInput> = list[start..]
                .iter()
                .map(|m| AiMessageInput {
                    role: if m.role == "assistant" {
                        AiRole::Assistant
                    } else {
                        AiRole::User
                    },
                    content: m.content.clone(),
                    image: None,
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                    tool_name: None,
                })
                .collect();
            if let Some(last) = inputs.last_mut() {
                if !resolved.preamble.is_empty() {
                    last.content = format!("{}\n\n{}", resolved.preamble, last.content);
                }
                last.image = image;
            }
            (cid, chat_row, user_msg, inputs, g.writer.clone())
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
        let snap = spawn_stream(
            &self.inner,
            &self.clock,
            StreamLaunch {
                stream_id: self.next_id.fetch_add(1, Ordering::Relaxed),
                mode: "chat".into(),
                chat_id,
                display_prompt: trimmed.to_owned(),
                context_tags: resolved.tags,
                wants_mcp: resolved.wants_mcp,
                mcp_server_filter: resolved.mcp_server_filter,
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

    pub(super) fn op_chat_rename(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let title = require_str(v, "title")?.trim();
        if title.is_empty() {
            return Err(Error::InvalidArgument { what: "title" });
        }
        let now = self.clock.now_ms();
        let (chat, writer, shared) = {
            let mut g = lock(&self.inner);
            let chat = g
                .chats
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            chat.title = truncate_title(title);
            chat.updated_at = now;
            (chat.clone(), g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat) }))
    }

    pub(super) fn op_chat_pin(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let pinned = v
            .get("pinned")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "pinned" })?;
        let (chat, writer, shared) = {
            let mut g = lock(&self.inner);
            let chat = g
                .chats
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            chat.pinned = pinned;
            (chat.clone(), g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat) }))
    }

    pub(super) fn op_chat_archive(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let archived = v
            .get("archived")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "archived" })?;
        let (chat, writer, shared) = {
            let mut g = lock(&self.inner);
            let chat = g
                .chats
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or(Error::NotFound { what: "ai chat" })?;
            chat.archived = archived;
            (chat.clone(), g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatPut(chat.clone()))?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "chat": chat_to_wire(&chat) }))
    }

    pub(super) fn op_chat_delete(&self, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            g.chats.retain(|c| c.id != id);
            g.messages_by_chat.remove(id);
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AiChatDelete { id: id.to_owned() })?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_promote_quick_to_chat(&self) -> Result<String, Error> {
        let now = self.clock.now_ms();
        let (chat, user_msg, assistant_msg, writer, shared) = {
            let mut g = lock(&self.inner);
            let s = g.stream.clone();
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
                created_at: now,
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
        to_json(&json!({ "chat": chat_to_wire(&chat) }))
    }
}
