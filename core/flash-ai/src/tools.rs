//! Provider-agnostic AI tool calling types and wire-protocol serializers for OpenAI/OpenRouter/
//! LM Studio/MLX, Ollama, Anthropic, and Google Gemini.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{AiMessageInput, AiRole};

/// One tool schema advertised to an LLM provider (mapped from an ACL-filtered MCP tool).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiToolDefinition {
    /// Wire-safe tool name (e.g. `mcp__flash__flash_notes_list`).
    pub name: String,
    /// Human-readable description shown to the model.
    pub description: String,
    /// JSON Schema describing the tool's input object.
    pub input_schema: Value,
}

/// One tool invocation requested by an LLM assistant turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiToolCall {
    /// Provider-assigned or synthesized call identifier.
    pub id: String,
    /// Wire tool name requested by the model.
    pub name: String,
    /// Raw JSON object string of arguments requested by the model.
    pub arguments_json: String,
}

/// Token usage statistics reported by an AI provider for one turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiUsage {
    /// Prompt / input tokens consumed.
    pub input_tokens: u64,
    /// Completion / output tokens generated.
    pub output_tokens: u64,
}

impl AiUsage {
    /// Merges non-zero usage fields from `other` (used when providers split input/output across
    /// `message_start` and `message_delta` events).
    pub const fn merge(&mut self, other: Self) {
        if other.input_tokens > 0 {
            self.input_tokens = other.input_tokens;
        }
        if other.output_tokens > 0 {
            self.output_tokens = other.output_tokens;
        }
    }

    /// True when at least one token counter is non-zero.
    #[must_use]
    pub const fn is_non_zero(self) -> bool {
        self.input_tokens > 0 || self.output_tokens > 0
    }
}

/// Result of one streaming completion round with optional tool calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamTurnResult {
    /// True when the stream ended normally (not cancelled).
    pub finished: bool,
    /// Completed tool calls emitted by the model during this turn (empty for plain text turns).
    pub tool_calls: Vec<AiToolCall>,
    /// Token usage reported by the provider for this turn, if available.
    pub usage: Option<AiUsage>,
}

/// Accumulates incremental `ToolCallStart` / `ToolCallArgumentsDelta` / `ToolCallComplete` deltas
/// into ordered [`AiToolCall`] values.
#[derive(Debug, Default)]
pub struct ToolCallAssembler {
    by_index: BTreeMap<usize, AiToolCall>,
    completed: Vec<AiToolCall>,
    next_seq: usize,
}

impl ToolCallAssembler {
    /// Records the start of a streamed tool call at `index`.
    pub fn on_start(&mut self, index: usize, id: String, name: String) {
        let call_id = if id.trim().is_empty() {
            self.alloc_id()
        } else {
            id
        };
        let entry = self.by_index.entry(index).or_insert_with(|| AiToolCall {
            id: call_id.clone(),
            name: String::new(),
            arguments_json: String::new(),
        });
        if entry.id.is_empty() {
            entry.id = call_id;
        }
        if !name.is_empty() {
            entry.name = name;
        }
    }

    /// Appends an incremental JSON argument fragment to tool call `index`.
    pub fn on_args_delta(&mut self, index: usize, delta: &str) {
        let fallback_id = self.alloc_id();
        let entry = self.by_index.entry(index).or_insert_with(|| AiToolCall {
            id: fallback_id,
            name: String::new(),
            arguments_json: String::new(),
        });
        entry.arguments_json.push_str(delta);
    }

    /// Records a fully-formed tool call (used by Ollama and Gemini streams).
    pub fn on_complete(&mut self, id: String, name: String, arguments_json: String) {
        let call_id = if id.trim().is_empty() {
            self.alloc_id()
        } else {
            id
        };
        let args = if arguments_json.trim().is_empty() {
            "{}".to_owned()
        } else {
            arguments_json
        };
        self.completed.push(AiToolCall {
            id: call_id,
            name,
            arguments_json: args,
        });
    }

    /// Finalizes and returns all assembled tool calls in order.
    #[must_use]
    pub fn finish(mut self) -> Vec<AiToolCall> {
        let mut out = Vec::with_capacity(self.by_index.len() + self.completed.len());
        for (_, mut call) in self.by_index {
            if call.arguments_json.trim().is_empty() {
                "{}".clone_into(&mut call.arguments_json);
            }
            if !call.name.trim().is_empty() {
                out.push(call);
            }
        }
        out.append(&mut self.completed);
        out
    }

    fn alloc_id(&mut self) -> String {
        self.next_seq += 1;
        format!("call_{}", self.next_seq)
    }
}

/// Serializes tools for `OpenAI` / `OpenRouter` / LM Studio / MLX / Ollama (`[{type:"function", ...}]`).
#[must_use]
pub fn openai_tools_json(tools: &[AiToolDefinition]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": normalize_schema(&t.input_schema),
                    }
                })
            })
            .collect(),
    )
}

/// Serializes tools for Anthropic Messages API (`[{name, description, input_schema}]`).
#[must_use]
pub fn anthropic_tools_json(tools: &[AiToolDefinition]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": normalize_schema(&t.input_schema),
                })
            })
            .collect(),
    )
}

/// Serializes tools for Google Gemini (`[{function_declarations: [...]}]`).
#[must_use]
pub fn gemini_tools_json(tools: &[AiToolDefinition]) -> Value {
    let decls: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "parameters": normalize_schema(&t.input_schema),
            })
        })
        .collect();
    json!([{ "function_declarations": decls }])
}

/// Serializes one `OpenAI`-compatible message (handling `Assistant` `tool_calls` and `Tool` results).
#[must_use]
pub fn openai_message_json(m: &AiMessageInput) -> Value {
    if m.role == AiRole::Tool {
        return json!({
            "role": "tool",
            "tool_call_id": m.tool_call_id.as_deref().unwrap_or(""),
            "content": m.content,
        });
    }
    if m.role == AiRole::Assistant && !m.tool_calls.is_empty() {
        let calls: Vec<Value> = m
            .tool_calls
            .iter()
            .map(|tc| {
                json!({
                    "id": tc.id,
                    "type": "function",
                    "function": {
                        "name": tc.name,
                        "arguments": tc.arguments_json,
                    }
                })
            })
            .collect();
        return json!({
            "role": "assistant",
            "content": m.content,
            "tool_calls": calls,
        });
    }
    let images = m.all_images();
    if !images.is_empty() && m.role == AiRole::User {
        let mut content = vec![json!({ "type": "text", "text": m.content })];
        for img in images {
            let data_url = format!("data:{};base64,{}", img.mime_type, img.base64_data);
            content.push(json!({ "type": "image_url", "image_url": { "url": data_url } }));
        }
        return json!({
            "role": "user",
            "content": content
        });
    }
    json!({
        "role": role_str(m.role),
        "content": m.content,
    })
}

/// Serializes one Ollama `/api/chat` message (handling `Assistant` `tool_calls` and `Tool` results).
#[must_use]
pub fn ollama_message_json(m: &AiMessageInput) -> Value {
    if m.role == AiRole::Tool {
        return json!({
            "role": "tool",
            "content": m.content,
        });
    }
    let mut obj = json!({
        "role": role_str(m.role),
        "content": m.content,
    });
    if let Some(map) = obj.as_object_mut() {
        let images = m.all_images();
        if !images.is_empty() {
            let encoded: Vec<&str> = images.iter().map(|img| img.base64_data.as_str()).collect();
            map.insert("images".into(), json!(encoded));
        }
        if m.role == AiRole::Assistant && !m.tool_calls.is_empty() {
            let calls: Vec<Value> = m
                .tool_calls
                .iter()
                .map(|tc| {
                    let parsed_args = serde_json::from_str::<Value>(&tc.arguments_json)
                        .unwrap_or_else(|_| json!({}));
                    json!({
                        "function": {
                            "name": tc.name,
                            "arguments": parsed_args,
                        }
                    })
                })
                .collect();
            map.insert("tool_calls".into(), Value::Array(calls));
        }
    }
    obj
}

/// Serializes one Anthropic `/v1/messages` turn (mapping `Assistant` `tool_use` and `Tool` `tool_result`).
#[must_use]
pub fn anthropic_message_json(m: &AiMessageInput) -> Option<Value> {
    if m.role == AiRole::System {
        return None;
    }
    if m.role == AiRole::Tool {
        return Some(json!({
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": m.tool_call_id.as_deref().unwrap_or(""),
                "content": m.content,
            }]
        }));
    }
    if m.role == AiRole::Assistant && !m.tool_calls.is_empty() {
        let mut blocks = Vec::new();
        if !m.content.is_empty() {
            blocks.push(json!({ "type": "text", "text": m.content }));
        }
        for tc in &m.tool_calls {
            let input_val =
                serde_json::from_str::<Value>(&tc.arguments_json).unwrap_or_else(|_| json!({}));
            blocks.push(json!({
                "type": "tool_use",
                "id": tc.id,
                "name": tc.name,
                "input": input_val,
            }));
        }
        return Some(json!({
            "role": "assistant",
            "content": blocks,
        }));
    }
    let images = m.all_images();
    if !images.is_empty() && m.role == AiRole::User {
        let mut content = Vec::with_capacity(images.len() + 1);
        for img in images {
            content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": img.mime_type,
                    "data": img.base64_data,
                }
            }));
        }
        content.push(json!({ "type": "text", "text": m.content }));
        return Some(json!({
            "role": "user",
            "content": content
        }));
    }
    Some(json!({
        "role": role_str(m.role),
        "content": m.content,
    }))
}

/// Serializes one Google Gemini content turn (mapping `functionCall` and `functionResponse`).
#[must_use]
pub fn gemini_message_json(m: &AiMessageInput) -> Option<Value> {
    if m.role == AiRole::System {
        return None;
    }
    if m.role == AiRole::Tool {
        let fn_name = m
            .tool_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("mcp_tool");
        return Some(json!({
            "role": "user",
            "parts": [{
                "functionResponse": {
                    "name": fn_name,
                    "response": { "output": m.content },
                }
            }]
        }));
    }
    if m.role == AiRole::Assistant && !m.tool_calls.is_empty() {
        let mut parts = Vec::new();
        if !m.content.is_empty() {
            parts.push(json!({ "text": m.content }));
        }
        for tc in &m.tool_calls {
            let args_val =
                serde_json::from_str::<Value>(&tc.arguments_json).unwrap_or_else(|_| json!({}));
            parts.push(json!({
                "functionCall": {
                    "name": tc.name,
                    "args": args_val,
                }
            }));
        }
        return Some(json!({ "role": "model", "parts": parts }));
    }
    let role = if m.role == AiRole::Assistant {
        "model"
    } else {
        "user"
    };
    let mut parts = vec![json!({ "text": m.content })];
    if m.role == AiRole::User {
        for img in m.all_images() {
            parts.push(json!({
                "inline_data": {
                    "mime_type": img.mime_type,
                    "data": img.base64_data,
                }
            }));
        }
    }
    Some(json!({ "role": role, "parts": parts }))
}

fn normalize_schema(schema: &Value) -> Value {
    if schema.is_object() {
        schema.clone()
    } else {
        json!({ "type": "object", "properties": {} })
    }
}

const fn role_str(role: AiRole) -> &'static str {
    match role {
        AiRole::System => "system",
        AiRole::User => "user",
        AiRole::Assistant => "assistant",
        AiRole::Tool => "tool",
    }
}
