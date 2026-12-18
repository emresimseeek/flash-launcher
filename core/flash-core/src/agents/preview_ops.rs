//! In-process browser preview hub bridging agent `preview_*` tool calls to a lazy native
//! `WKWebView` / `WebView2` host attached by the active Flash Sparks UI window.
//!
//! Security boundaries:
//! - Strictly allows only `http://` and `https://` URLs (rejects `file://`, `javascript:`, `data:`).
//! - Blocks interactive mutations (`click`, `type`) in `Plan` mode and `ReadOnly` policy.
//! - Returns immediately (`{ "attached": false, "open": false }`) when no UI browser is attached.
//! - Cancels pending waiters immediately on run cancellation (`RunStop`) or service shutdown.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use flash_agents::{
    AgentError, ApprovalPolicy, InteractionMode, McpBridgeTool, McpToolBridge, allocate_id,
};
use flash_plugin_host::program::RunStop;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{opt_str, require_str, to_json};
use super::{AgentsService, emit_agents_changed_force};

const PREVIEW_COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
const PREVIEW_POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_PENDING_REQUESTS: usize = 64;
const MAX_PREVIEW_URL_BYTES: usize = 2048;

#[derive(Clone)]
struct PendingPreviewRequest {
    request_id: String,
    thread_id: String,
    action: String,
    params: JsonValue,
    created_at_ms: i64,
}

impl PendingPreviewRequest {
    fn to_json(&self) -> JsonValue {
        json!({
            "request_id": self.request_id,
            "thread_id": self.thread_id,
            "action": self.action,
            "params": self.params,
            "created_at_ms": self.created_at_ms,
        })
    }
}

#[derive(Default)]
struct PreviewReplySlot {
    done: bool,
    ok: bool,
    payload: JsonValue,
    error: Option<String>,
}

struct PreviewWaiter {
    slot: Mutex<PreviewReplySlot>,
    cv: Condvar,
}

impl PreviewWaiter {
    fn new() -> Self {
        Self {
            slot: Mutex::new(PreviewReplySlot::default()),
            cv: Condvar::new(),
        }
    }

    fn resolve(&self, ok: bool, payload: JsonValue, error: Option<String>) {
        let mut g = lock(&self.slot);
        if g.done {
            return;
        }
        g.done = true;
        g.ok = ok;
        g.payload = payload;
        g.error = error;
        self.cv.notify_all();
    }

    fn wait(&self, stop: &RunStop, timeout: Duration) -> Result<JsonValue, Error> {
        let deadline = Instant::now() + timeout;
        let mut g = lock(&self.slot);
        loop {
            if g.done {
                return if g.ok {
                    Ok(g.payload.clone())
                } else {
                    Err(Error::Internal {
                        message: g
                            .error
                            .clone()
                            .unwrap_or_else(|| "browser preview command failed".to_owned()),
                    })
                };
            }
            if stop.is_stopped() {
                return Err(Error::InvalidArgument {
                    what: "preview command cancelled",
                });
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Internal {
                    message: "browser preview host timed out".to_owned(),
                });
            }
            let wait_for = remaining.min(PREVIEW_POLL_INTERVAL);
            let (next_g, _) = self
                .cv
                .wait_timeout(g, wait_for)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            g = next_g;
        }
    }
}

#[derive(Default)]
struct PreviewHubState {
    shutting_down: bool,
    global_attached: bool,
    attached_threads: HashMap<String, i64>,
    queue: VecDeque<PendingPreviewRequest>,
    waiters: HashMap<String, Arc<PreviewWaiter>>,
}

/// Thread-safe relay between agent `preview_*` commands and native UI `WebView` hosts.
#[derive(Default)]
pub(in crate::agents) struct BrowserPreviewHub {
    state: Mutex<PreviewHubState>,
}

impl BrowserPreviewHub {
    #[must_use]
    pub(in crate::agents) fn new() -> Self {
        Self::default()
    }

    pub(in crate::agents) fn set_attached(&self, thread_id: &str, attached: bool, now_ms: i64) {
        let mut g = lock(&self.state);
        if thread_id == "*" {
            g.global_attached = attached;
        } else if attached {
            g.attached_threads.insert(thread_id.to_owned(), now_ms);
        } else {
            g.attached_threads.remove(thread_id);
        }
    }

    #[must_use]
    pub(in crate::agents) fn is_attached(&self, thread_id: &str) -> bool {
        let g = lock(&self.state);
        !g.shutting_down && (g.global_attached || g.attached_threads.contains_key(thread_id))
    }

    #[must_use]
    pub(in crate::agents) fn pending_requests_json(
        &self,
        thread_id: Option<&str>,
    ) -> Vec<JsonValue> {
        let g = lock(&self.state);
        g.queue
            .iter()
            .filter(|r| thread_id.is_none_or(|t| r.thread_id == t))
            .map(PendingPreviewRequest::to_json)
            .collect()
    }

    pub(in crate::agents) fn reply(
        &self,
        request_id: &str,
        ok: bool,
        payload: JsonValue,
        error: Option<String>,
    ) -> bool {
        let waiter = {
            let mut g = lock(&self.state);
            g.queue.retain(|r| r.request_id != request_id);
            g.waiters.remove(request_id)
        };
        if let Some(w) = waiter {
            w.resolve(ok, payload, error);
            true
        } else {
            false
        }
    }

    fn enqueue(
        &self,
        thread_id: &str,
        action: &str,
        params: JsonValue,
        now_ms: i64,
    ) -> Result<(String, Arc<PreviewWaiter>), Error> {
        let mut g = lock(&self.state);
        if g.shutting_down {
            return Err(Error::ShuttingDown);
        }
        if g.queue.len() >= MAX_PENDING_REQUESTS {
            return Err(Error::InvalidArgument {
                what: "browser preview queue is full",
            });
        }
        let request_id = allocate_id("prv");
        let waiter = Arc::new(PreviewWaiter::new());
        g.queue.push_back(PendingPreviewRequest {
            request_id: request_id.clone(),
            thread_id: thread_id.to_owned(),
            action: action.to_owned(),
            params,
            created_at_ms: now_ms,
        });
        g.waiters.insert(request_id.clone(), Arc::clone(&waiter));
        Ok((request_id, waiter))
    }

    fn remove_waiter(&self, request_id: &str) {
        let mut g = lock(&self.state);
        g.queue.retain(|r| r.request_id != request_id);
        g.waiters.remove(request_id);
    }

    pub(in crate::agents) fn drop_thread(&self, thread_id: &str) {
        let waiters: Vec<Arc<PreviewWaiter>> = {
            let mut g = lock(&self.state);
            g.attached_threads.remove(thread_id);
            let mut dropped_ids = Vec::new();
            g.queue.retain(|r| {
                if r.thread_id == thread_id {
                    dropped_ids.push(r.request_id.clone());
                    false
                } else {
                    true
                }
            });
            dropped_ids
                .into_iter()
                .filter_map(|id| g.waiters.remove(&id))
                .collect()
        };
        for w in waiters {
            w.resolve(false, JsonValue::Null, Some("thread deleted".to_owned()));
        }
    }

    pub(in crate::agents) fn shutdown(&self) {
        let waiters: Vec<Arc<PreviewWaiter>> = {
            let mut g = lock(&self.state);
            g.shutting_down = true;
            g.global_attached = false;
            g.attached_threads.clear();
            g.queue.clear();
            g.waiters.drain().map(|(_, w)| w).collect()
        };
        for w in waiters {
            w.resolve(
                false,
                JsonValue::Null,
                Some("service shutting down".to_owned()),
            );
        }
    }
}

/// Validates that a preview browser URL uses `http://` or `https://` with no control chars.
pub(super) fn validate_preview_url(raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PREVIEW_URL_BYTES {
        return Err(Error::InvalidArgument {
            what: "preview url must be 1..=2048 bytes",
        });
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::InvalidArgument {
            what: "preview url must not contain whitespace or control characters",
        });
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or(Error::InvalidArgument {
            what: "preview url must start with http:// or https://",
        })?;
    if rest.is_empty() || rest.starts_with('/') {
        return Err(Error::InvalidArgument {
            what: "preview url must include a host",
        });
    }
    Ok(trimmed.to_owned())
}

fn validate_preview_params(action: &str, v: &JsonValue) -> Result<(bool, JsonValue), Error> {
    match action {
        "status" | "snapshot" | "screenshot" | "close" => Ok((false, json!({}))),
        "open" | "navigate" => {
            let mut obj = serde_json::Map::new();
            if let Some(raw_url) = opt_str(v, "url") {
                obj.insert("url".to_owned(), json!(validate_preview_url(raw_url)?));
            } else if action == "navigate" {
                return Err(Error::InvalidArgument { what: "url" });
            }
            Ok((false, JsonValue::Object(obj)))
        }
        "click" => {
            let ref_id = require_str(v, "ref_id")?;
            if ref_id.len() > 64
                || !ref_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(Error::InvalidArgument { what: "ref_id" });
            }
            Ok((true, json!({ "ref_id": ref_id })))
        }
        "type" => {
            let ref_id = require_str(v, "ref_id")?;
            if ref_id.len() > 64
                || !ref_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(Error::InvalidArgument { what: "ref_id" });
            }
            let text = v.get("text").and_then(JsonValue::as_str).unwrap_or("");
            if text.len() > 4096 {
                return Err(Error::InvalidArgument {
                    what: "preview text exceeds 4096 bytes",
                });
            }
            let submit = v
                .get("submit")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            Ok((
                true,
                json!({ "ref_id": ref_id, "text": text, "submit": submit }),
            ))
        }
        _ => Err(Error::InvalidArgument {
            what: "unknown preview action",
        }),
    }
}

impl AgentsService {
    pub(super) fn op_preview_attach(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = opt_str(v, "thread_id").unwrap_or("*");
        let attached = v
            .get("attached")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true);
        self.preview_hub
            .set_attached(thread_id, attached, self.clock.now_ms());
        let shared = lock(&self.inner).shared.clone();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true, "attached": attached, "thread_id": thread_id }))
    }

    pub(super) fn op_preview_poll(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = opt_str(v, "thread_id");
        let requests = self.preview_hub.pending_requests_json(thread_id);
        to_json(&json!({ "requests": requests }))
    }

    pub(super) fn op_preview_reply(&self, v: &JsonValue) -> Result<String, Error> {
        let request_id = require_str(v, "request_id")?;
        let ok = v.get("ok").and_then(JsonValue::as_bool).unwrap_or(true);
        let payload = v.get("payload").cloned().unwrap_or_else(|| json!({}));
        let error = opt_str(v, "error").map(str::to_owned);
        let resolved = self.preview_hub.reply(request_id, ok, payload, error);
        to_json(&json!({ "ok": resolved }))
    }

    pub(super) fn execute_preview_command(
        &self,
        thread_id: &str,
        action: &str,
        args: &JsonValue,
        stop: &RunStop,
    ) -> Result<JsonValue, Error> {
        let (is_mutating, params) = validate_preview_params(action, args)?;
        {
            let g = lock(&self.inner);
            let thread = g
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .ok_or(Error::NotFound {
                    what: "agent thread",
                })?;
            if is_mutating
                && (thread.interaction_mode == InteractionMode::Plan
                    || thread.approval_policy == ApprovalPolicy::ReadOnly)
            {
                return Err(Error::InvalidArgument {
                    what: "interactive browser actions are disabled in plan or read_only mode",
                });
            }
        }
        if !self.preview_hub.is_attached(thread_id) {
            return Ok(json!({ "attached": false, "open": false }));
        }
        let (request_id, waiter) =
            self.preview_hub
                .enqueue(thread_id, action, params, self.clock.now_ms())?;
        let shared = lock(&self.inner).shared.clone();
        emit_agents_changed_force(shared.as_ref());
        let res = waiter.wait(stop, PREVIEW_COMMAND_TIMEOUT);
        if res.is_err() {
            self.preview_hub.remove_waiter(&request_id);
        }
        res
    }

    pub(super) fn op_preview_command(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let action = require_str(v, "action")?;
        let stop = RunStop::new();
        let res = self.execute_preview_command(thread_id, action, v, &stop)?;
        to_json(&res)
    }
}

/// In-process Sparks host tool bridge advertising `html_render` and `preview_*` tools directly
/// to [`flash_agents::NativeDriver`].
pub(super) struct SparksHostToolBridge {
    service: Weak<AgentsService>,
    thread_id: String,
    run_id: String,
    allow_preview: bool,
    allow_write: bool,
}

impl SparksHostToolBridge {
    #[must_use]
    pub(super) fn new(
        service: Weak<AgentsService>,
        thread_id: String,
        run_id: String,
        allow_preview: bool,
        allow_write: bool,
    ) -> Self {
        Self {
            service,
            thread_id,
            run_id,
            allow_preview,
            allow_write,
        }
    }
}

impl McpToolBridge for SparksHostToolBridge {
    fn list_tools(&self) -> Vec<McpBridgeTool> {
        let mut tools = vec![host_tool(
            "html_render",
            "Render a self-contained HTML, SVG, or Markdown preview card inline in Flash Sparks.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "html": { "type": "string" },
                    "kind": { "type": "string", "enum": ["html", "svg", "markdown"] }
                },
                "required": ["html"]
            }),
            false,
        )];
        if !self.allow_preview {
            return tools;
        }
        tools.extend([
            host_tool(
                "preview_status",
                "Check whether the shared Flash Sparks browser preview panel is attached and open.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            host_tool(
                "preview_open",
                "Open the shared Flash Sparks browser preview panel (optionally navigating to an http/https URL).",
                json!({
                    "type": "object",
                    "properties": { "url": { "type": "string" } }
                }),
                false,
            ),
            host_tool(
                "preview_navigate",
                "Navigate the shared Flash Sparks browser preview to an http/https URL.",
                json!({
                    "type": "object",
                    "properties": { "url": { "type": "string" } },
                    "required": ["url"]
                }),
                false,
            ),
            host_tool(
                "preview_snapshot",
                "Capture an interactive accessibility snapshot with element refs (`e1`, `e2`, ...) and redacted password inputs.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            host_tool(
                "preview_screenshot",
                "Capture a bounded PNG screenshot of the shared browser preview panel.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            host_tool(
                "preview_close",
                "Close the shared browser preview panel.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
        ]);
        if self.allow_write {
            tools.push(host_tool(
                "preview_click",
                "Click an interactive element ref (`eN`) in the shared browser preview.",
                json!({
                    "type": "object",
                    "properties": { "ref_id": { "type": "string" } },
                    "required": ["ref_id"]
                }),
                true,
            ));
            tools.push(host_tool(
                "preview_type",
                "Type text into an input ref (`eN`) in the shared browser preview.",
                json!({
                    "type": "object",
                    "properties": {
                        "ref_id": { "type": "string" },
                        "text": { "type": "string" },
                        "submit": { "type": "boolean" }
                    },
                    "required": ["ref_id", "text"]
                }),
                true,
            ));
        }
        tools
    }

    fn call_tool(
        &self,
        _server_id: &str,
        tool_name: &str,
        arguments: &JsonValue,
        stop: &RunStop,
    ) -> Result<String, AgentError> {
        let svc = self
            .service
            .upgrade()
            .ok_or_else(|| AgentError::PolicyDenied {
                reason: "Flash Agents service is shutting down".to_owned(),
            })?;
        if tool_name == "html_render" {
            let title = arguments
                .get("title")
                .and_then(JsonValue::as_str)
                .unwrap_or("Preview");
            let html = arguments
                .get("html")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| AgentError::InvalidInput("missing html argument".to_owned()))?;
            let kind = opt_str(arguments, "kind");
            let res = svc
                .render_artifact_for_thread(&self.thread_id, Some(&self.run_id), title, html, kind)
                .map_err(|e| AgentError::InvalidInput(e.to_string()))?;
            return serde_json::to_string(&res).map_err(AgentError::Serialization);
        }
        if !self.allow_preview {
            return Err(AgentError::PolicyDenied {
                reason: "browser preview tools are disabled for remote-originated runs".to_owned(),
            });
        }
        let action = tool_name
            .strip_prefix("preview_")
            .ok_or_else(|| AgentError::InvalidInput("unknown host tool".to_owned()))?;
        let res = svc
            .execute_preview_command(&self.thread_id, action, arguments, stop)
            .map_err(|e| AgentError::InvalidInput(e.to_string()))?;
        serde_json::to_string(&res).map_err(AgentError::Serialization)
    }
}

fn host_tool(
    name: &str,
    description: &str,
    input_schema: JsonValue,
    is_mutating: bool,
) -> McpBridgeTool {
    McpBridgeTool {
        server_id: "flash_sparks".to_owned(),
        tool_name: name.to_owned(),
        wire_name: name.to_owned(),
        description: description.to_owned(),
        input_schema,
        is_mutating,
    }
}
