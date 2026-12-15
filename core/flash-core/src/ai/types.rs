//! Settings, wire DTOs, stream slots, and pure helpers for Flash AI.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex};

use flash_ai::{
    AiImageAttachment, AiModel, AiProviderKind, CliProviderInfo, ProviderTestResult,
    ReasoningEffort, default_model_catalog, resolve_cli_binary,
};
use flash_store::{AiChatRow, AiMemoryRow, AiMessageRow, AiQuickHistoryRow, WriteOp};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::cloud::{HostServices, SecretReadResult};
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{SettingsSnapshot, Value};
use crate::writer::WriterHandle;

use super::commands::AiCommandItem;
use super::context::AiAttachmentMeta;

const MAX_TITLE_CHARS: usize = 64;
pub(super) const MAX_RETAINED_STREAMS: usize = 16;

/// Live snapshot of `[ai_routing]` settings.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent user preference toggles in [ai_routing]"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiRoutingSettings {
    /// Optional provider override for Quick AI and Selection actions (`""` = inherit default).
    pub quick_provider: String,
    /// Optional model override for Quick AI and Selection actions (`""` = inherit default).
    pub quick_model: String,
    /// Whether `"? "` prefix in Root Search activates inline Quick AI.
    pub quick_prefix_enabled: bool,
    /// Whether Quick AI renders inline inside the Launcher panel instead of a floating window.
    pub quick_inline_mode: bool,
    /// Display name for the Custom OpenAI-compatible provider.
    pub custom_openai_name: String,
    /// Validated HTTPS base URL for Custom OpenAI-compatible provider.
    pub custom_openai_url: String,
    /// Whether AI Chat stays pinned above other windows.
    pub chat_pinned: bool,
    /// Whether Enter sends in AI Chat (`false` = Cmd/Ctrl+Enter sends).
    pub chat_send_on_enter: bool,
    /// Whether connected MCP Hub tools are offered automatically in AI Chat.
    pub auto_mcp_tools: bool,
    /// Whether read-only MCP tools are auto-approved during active AI Chat sessions.
    pub mcp_allow_readonly_session: bool,
}

impl Default for AiRoutingSettings {
    fn default() -> Self {
        Self {
            quick_provider: String::new(),
            quick_model: String::new(),
            quick_prefix_enabled: true,
            quick_inline_mode: true,
            custom_openai_name: "Custom OpenAI".into(),
            custom_openai_url: String::new(),
            chat_pinned: false,
            chat_send_on_enter: true,
            auto_mcp_tools: true,
            mcp_allow_readonly_session: false,
        }
    }
}

impl AiRoutingSettings {
    /// Reads `[ai_routing]` values from a live `SettingsSnapshot`.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let mut out = Self::default();
        let Some(table) = snap.section("ai_routing") else {
            return out;
        };
        if let Some(s) = table.get("quick_provider").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.quick_provider);
        }
        if let Some(s) = table.get("quick_model").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.quick_model);
        }
        if let Some(v) = table.get("quick_prefix_enabled").and_then(Value::as_bool) {
            out.quick_prefix_enabled = v;
        }
        if let Some(v) = table.get("quick_inline_mode").and_then(Value::as_bool) {
            out.quick_inline_mode = v;
        }
        if let Some(s) = table.get("custom_openai_name").and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            s.trim().clone_into(&mut out.custom_openai_name);
        }
        if let Some(s) = table.get("custom_openai_url").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.custom_openai_url);
        }
        if let Some(v) = table.get("chat_pinned").and_then(Value::as_bool) {
            out.chat_pinned = v;
        }
        if let Some(v) = table.get("chat_send_on_enter").and_then(Value::as_bool) {
            out.chat_send_on_enter = v;
        }
        if let Some(v) = table.get("auto_mcp_tools").and_then(Value::as_bool) {
            out.auto_mcp_tools = v;
        }
        if let Some(v) = table
            .get("mcp_allow_readonly_session")
            .and_then(Value::as_bool)
        {
            out.mcp_allow_readonly_session = v;
        }
        out
    }
}

/// Live snapshot of `[ai]` and `[ai_routing]` settings.
#[derive(Debug, Clone)]
pub struct AiSettings {
    /// Master enable flag.
    pub enabled: bool,
    /// Default provider id.
    pub default_provider: AiProviderKind,
    /// Default model id.
    pub default_model: String,
    /// Whether `Tab` on a non-empty root query opens Quick AI.
    pub quick_ai_tab: bool,
    /// Default sampling temperature (`0.0..=2.0`).
    pub temperature: f32,
    /// Reasoning effort level.
    pub reasoning_effort: ReasoningEffort,
    /// Local Ollama loopback URL.
    pub ollama_url: String,
    /// Local LM Studio loopback URL.
    pub lmstudio_url: String,
    /// Local Apple MLX loopback URL.
    pub mlx_url: String,
    /// Local personal profile context.
    pub profile: String,
    /// Opt-in local memory injection.
    pub memory_enabled: bool,
    /// Optional custom system prompt.
    pub system_prompt: String,
    /// Late-appended `[ai_routing]` preferences.
    pub routing: AiRoutingSettings,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            default_provider: AiProviderKind::Ollama,
            default_model: "llama3.2".into(),
            quick_ai_tab: false,
            temperature: 0.7,
            reasoning_effort: ReasoningEffort::Medium,
            ollama_url: AiProviderKind::Ollama.default_base_url().into(),
            lmstudio_url: AiProviderKind::LmStudio.default_base_url().into(),
            mlx_url: AiProviderKind::Mlx.default_base_url().into(),
            profile: String::new(),
            memory_enabled: false,
            system_prompt: String::new(),
            routing: AiRoutingSettings::default(),
        }
    }
}

impl AiSettings {
    /// Reads `[ai]` and `[ai_routing]` values from a live `SettingsSnapshot`.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let mut out = Self {
            routing: AiRoutingSettings::from_snapshot(snap),
            ..Self::default()
        };
        let Some(table) = snap.section("ai") else {
            return out;
        };
        if let Some(v) = table.get("enabled").and_then(Value::as_bool) {
            out.enabled = v;
        }
        if let Some(s) = table.get("default_provider").and_then(Value::as_str)
            && let Some(p) = AiProviderKind::parse(s)
        {
            out.default_provider = p;
        }
        if let Some(s) = table.get("default_model").and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            s.trim().clone_into(&mut out.default_model);
        }
        if let Some(v) = table.get("quick_ai_tab").and_then(Value::as_bool) {
            out.quick_ai_tab = v;
        }
        if let Some(s) = table.get("temperature").and_then(Value::as_str)
            && let Ok(t) = s.trim().parse::<f32>()
            && t.is_finite()
        {
            out.temperature = t.clamp(0.0, 2.0);
        }
        if let Some(s) = table.get("reasoning_effort").and_then(Value::as_str) {
            out.reasoning_effort = ReasoningEffort::parse(s);
        }
        if let Some(s) = table.get("ollama_url").and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            s.trim().clone_into(&mut out.ollama_url);
        }
        if let Some(s) = table.get("lmstudio_url").and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            s.trim().clone_into(&mut out.lmstudio_url);
        }
        if let Some(s) = table.get("mlx_url").and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            s.trim().clone_into(&mut out.mlx_url);
        }
        if let Some(s) = table.get("profile").and_then(Value::as_str) {
            s.clone_into(&mut out.profile);
        }
        if let Some(v) = table.get("memory_enabled").and_then(Value::as_bool) {
            out.memory_enabled = v;
        }
        if let Some(s) = table.get("system_prompt").and_then(Value::as_str) {
            s.clone_into(&mut out.system_prompt);
        }
        out
    }

    pub(super) fn base_url_for(&self, provider: AiProviderKind) -> String {
        match provider {
            AiProviderKind::Ollama => self.ollama_url.clone(),
            AiProviderKind::LmStudio => self.lmstudio_url.clone(),
            AiProviderKind::Mlx => self.mlx_url.clone(),
            AiProviderKind::CustomOpenAi => self.routing.custom_openai_url.clone(),
            _ => provider.default_base_url().to_owned(),
        }
    }

    pub(super) fn provider_display_name(&self, provider: AiProviderKind) -> String {
        if provider == AiProviderKind::CustomOpenAi
            && !self.routing.custom_openai_name.trim().is_empty()
        {
            return self.routing.custom_openai_name.trim().to_owned();
        }
        provider.display_name().to_owned()
    }
}

/// One pending MCP tool call waiting for explicit user Allow/Deny approval in the UI.
#[derive(Debug, Clone, Serialize)]
pub struct AiPendingToolCall {
    /// Unique call id for this tool invocation (echoed in `op: "tool_approve"`).
    pub call_id: String,
    /// Target MCP server name (e.g. `"flash"`, `"github"`).
    pub server: String,
    /// Unprefixed MCP tool name.
    pub tool: String,
    /// Redacted, bounded (`<= 16 KB`) JSON preview of the arguments.
    pub arguments_preview: String,
    /// True when the tool is mutating/destructive.
    pub is_mutating: bool,
    /// True when current `flash-ai` ACL permits this tool.
    pub acl_allowed: bool,
}

/// One completed, denied, or failed MCP tool call pill recorded on the stream snapshot and
/// persisted in `ai_messages.tool_events_json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiToolEvent {
    /// Call identifier.
    pub call_id: String,
    /// Target MCP server name.
    pub server: String,
    /// Unprefixed MCP tool name.
    pub tool: String,
    /// `"completed"`, `"denied"`, or `"error"`.
    pub status: String,
    /// Short human-readable summary.
    pub summary: String,
    /// Execution duration in milliseconds (`0` when denied).
    pub duration_ms: u64,
}

/// User approval decision for one pending MCP tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolApprovalDecision {
    /// Allow this single invocation.
    Allow,
    /// Allow this call and enable session-scoped read-only tool auto-approval for this chat.
    AllowReadOnlySession,
    /// Deny this invocation and inform the model.
    Deny,
}

/// Per-stream synchronization gate pausing the streaming worker until every pending tool call is
/// approved/denied or the stream is cancelled.
#[derive(Debug, Default)]
pub struct ToolApprovalGate {
    decisions: Mutex<HashMap<String, ToolApprovalDecision>>,
    cancelled: Mutex<bool>,
    cv: Condvar,
}

impl ToolApprovalGate {
    /// Records a user decision for `call_id` and wakes the waiting stream worker.
    pub fn decide(&self, call_id: &str, decision: ToolApprovalDecision) {
        {
            let mut map = lock(&self.decisions);
            map.insert(call_id.to_owned(), decision);
        }
        self.cv.notify_all();
    }

    /// Cancels waiting on all pending tool calls immediately.
    pub fn cancel(&self) {
        {
            let mut flag = lock(&self.cancelled);
            *flag = true;
        }
        self.cv.notify_all();
    }

    /// Blocks until every `call_id` in `call_ids` has a decision or the gate is cancelled.
    pub fn wait_for_all(
        &self,
        call_ids: &[String],
    ) -> Option<HashMap<String, ToolApprovalDecision>> {
        let mut map = lock(&self.decisions);
        loop {
            if *lock(&self.cancelled) {
                return None;
            }
            if call_ids.iter().all(|id| map.contains_key(id)) {
                return Some(map.clone());
            }
            map = self
                .cv
                .wait_timeout(map, std::time::Duration::from_millis(250))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

/// Wire status of one streaming AI request.
#[derive(Debug, Clone, Serialize)]
pub struct AiStreamSnapshot {
    /// Monotonic stream identifier (`0` when idle).
    pub stream_id: u64,
    /// `"idle"`, `"streaming"`, `"awaiting_tool_approval"`, `"done"`, `"error"`, or `"cancelled"`.
    pub status: String,
    /// `"quick"`, `"chat"`, or `"command"`.
    pub mode: String,
    /// Associated chat id when `mode == "chat"`.
    pub chat_id: String,
    /// Provider id used for this stream.
    pub provider: String,
    /// Model id used for this stream.
    pub model: String,
    /// Prompt text submitted by the user.
    pub prompt: String,
    /// Accumulated assistant response text.
    pub text: String,
    /// Error message when `status == "error"`.
    pub error: String,
    /// Detected/applied `@context` tags.
    pub context_tags: Vec<String>,
    /// Start timestamp (Unix ms).
    pub started_at: i64,
    /// Pending MCP tool calls awaiting explicit user approval.
    pub pending_tool_calls: Vec<AiPendingToolCall>,
    /// Completed/denied MCP tool call status pills for this turn.
    pub tool_events: Vec<AiToolEvent>,
}

impl Default for AiStreamSnapshot {
    fn default() -> Self {
        Self {
            stream_id: 0,
            status: "idle".into(),
            mode: "quick".into(),
            chat_id: String::new(),
            provider: String::new(),
            model: String::new(),
            prompt: String::new(),
            text: String::new(),
            error: String::new(),
            context_tags: Vec::new(),
            started_at: 0,
            pending_tool_calls: Vec::new(),
            tool_events: Vec::new(),
        }
    }
}

pub(super) struct StreamSlot {
    pub(super) snapshot: AiStreamSnapshot,
    pub(super) cancel: Option<Arc<AtomicBool>>,
    pub(super) gate: Option<Arc<ToolApprovalGate>>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "wire DTO mirrors independent provider capability flags for native UIs"
)]
#[derive(Debug, Clone, Serialize)]
pub(super) struct ProviderStatusWire {
    pub(super) id: &'static str,
    pub(super) name: String,
    pub(super) is_local: bool,
    pub(super) is_cli: bool,
    pub(super) cli_installed: bool,
    pub(super) cli_version: Option<String>,
    pub(super) base_url: String,
    pub(super) has_key: bool,
    pub(super) reachable: bool,
    pub(super) latency_ms: Option<u64>,
    pub(super) model_count: usize,
    pub(super) supports_tools: bool,
    pub(super) supports_vision: bool,
    pub(super) last_error_kind: Option<String>,
    pub(super) last_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ChatWire {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) pinned: bool,
    pub(super) archived: bool,
    pub(super) readonly_tools_allowed: bool,
    pub(super) created_at: i64,
    pub(super) updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct MessageWire {
    pub(super) id: String,
    pub(super) chat_id: String,
    pub(super) role: String,
    pub(super) content: String,
    pub(super) model: String,
    pub(super) context_tags: Vec<String>,
    pub(super) tool_events: Vec<AiToolEvent>,
    pub(super) attachments: Vec<AiAttachmentMeta>,
    pub(super) created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct MemoryWire {
    pub(super) id: String,
    pub(super) content: String,
    pub(super) created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct QuickHistoryWire {
    pub(super) id: String,
    pub(super) prompt: String,
    pub(super) response: String,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) created_at: i64,
}

pub(super) type CommandsObserver = Arc<dyn Fn(Vec<AiCommandItem>) + Send + Sync>;

pub(super) struct AiInner {
    pub(super) settings: AiSettings,
    pub(super) writer: Option<WriterHandle>,
    pub(super) shared: Option<Arc<Shared>>,
    pub(super) host: Option<Arc<dyn HostServices>>,
    pub(super) flash_version: String,
    pub(super) custom_commands: Vec<AiCommandItem>,
    pub(super) chats: Vec<AiChatRow>,
    pub(super) messages_by_chat: HashMap<String, Vec<AiMessageRow>>,
    pub(super) memories: Vec<AiMemoryRow>,
    pub(super) quick_history: Vec<AiQuickHistoryRow>,
    pub(super) discovered_models: Vec<AiModel>,
    pub(super) streams: HashMap<u64, StreamSlot>,
    pub(super) latest_stream_id: u64,
    pub(super) mcp: Option<Arc<crate::core::mcp::McpService>>,
    pub(super) key_cache: HashMap<AiProviderKind, bool>,
    pub(super) cli_cache: HashMap<AiProviderKind, CliProviderInfo>,
    pub(super) provider_probes: HashMap<AiProviderKind, ProviderTestResult>,
    pub(super) readonly_mcp_chats: HashSet<String>,
    pub(super) commands_observer: Option<CommandsObserver>,
}

impl AiInner {
    pub(super) fn latest_stream(&self) -> AiStreamSnapshot {
        self.streams
            .get(&self.latest_stream_id)
            .map_or_default(|s| s.snapshot.clone())
    }

    pub(super) fn active_streams(&self) -> Vec<AiStreamSnapshot> {
        let mut active: Vec<AiStreamSnapshot> = self
            .streams
            .values()
            .filter(|s| {
                s.snapshot.status == "streaming" || s.snapshot.status == "awaiting_tool_approval"
            })
            .map(|s| s.snapshot.clone())
            .collect();
        active.sort_by_key(|s| s.stream_id);
        active
    }

    pub(super) fn prune_finished_streams(&mut self) {
        if self.streams.len() <= MAX_RETAINED_STREAMS {
            return;
        }
        let latest = self.latest_stream_id;
        let mut finished_ids: Vec<u64> = self
            .streams
            .iter()
            .filter(|&(&id, slot)| {
                id != latest
                    && slot.snapshot.status != "streaming"
                    && slot.snapshot.status != "awaiting_tool_approval"
            })
            .map(|(&id, _)| id)
            .collect();
        finished_ids.sort_unstable();
        let to_remove = self.streams.len().saturating_sub(MAX_RETAINED_STREAMS);
        for id in finished_ids.into_iter().take(to_remove) {
            self.streams.remove(&id);
        }
    }
}

pub(super) fn provider_has_key(g: &mut AiInner, p: AiProviderKind) -> bool {
    if p.secret_key().is_none() {
        return true;
    }
    if let Some(&cached) = g.key_cache.get(&p) {
        return cached;
    }
    let present = read_provider_key(g.host.as_ref(), p).is_some();
    g.key_cache.insert(p, present);
    present
}

pub(super) fn provider_statuses(g: &mut AiInner) -> Vec<ProviderStatusWire> {
    AiProviderKind::ALL
        .iter()
        .map(|&p| {
            let has_key = provider_has_key(g, p);
            let (cli_installed, cli_version) = if p.is_cli() {
                if let Some(info) = g.cli_cache.get(&p) {
                    (info.installed, info.version.clone())
                } else {
                    (resolve_cli_binary(p).is_some(), None)
                }
            } else {
                (false, None)
            };
            let base_url = g.settings.base_url_for(p);
            let probe = g.provider_probes.get(&p).cloned();
            let discovered_count = g
                .discovered_models
                .iter()
                .filter(|m| m.provider == p)
                .count();
            let model_count = if discovered_count > 0 {
                discovered_count
            } else if let Some(pr) = &probe
                && pr.ok
            {
                pr.model_count
            } else if p.is_cli() && cli_installed {
                default_model_catalog()
                    .into_iter()
                    .filter(|m| m.provider == p)
                    .count()
            } else {
                0
            };
            let reachable = if let Some(pr) = &probe {
                pr.ok
            } else if p.is_cli() {
                cli_installed
            } else if p.is_local() {
                discovered_count > 0
            } else if p == AiProviderKind::CustomOpenAi {
                !base_url.trim().is_empty()
            } else {
                has_key
            };
            ProviderStatusWire {
                id: p.id(),
                name: g.settings.provider_display_name(p),
                is_local: p.is_local(),
                is_cli: p.is_cli(),
                cli_installed,
                cli_version,
                base_url,
                has_key,
                reachable,
                latency_ms: probe.as_ref().map(|pr| pr.latency_ms),
                model_count,
                supports_tools: p.supports_tools(),
                supports_vision: p.supports_vision(),
                last_error_kind: probe.as_ref().map(|pr| pr.error_kind.clone()),
                last_message: probe.as_ref().map(|pr| pr.message.clone()),
            }
        })
        .collect()
}

/// Resolves the effective `(provider, model)` for Chat (`is_quick == false`) or Quick AI / Selection
/// (`is_quick == true`), falling back away from the untouched default `ollama` / `llama3.2` when
/// Ollama is confirmed unavailable and another local, cloud, or CLI provider is ready.
pub(super) fn resolve_effective_provider_model(
    g: &mut AiInner,
    is_quick: bool,
) -> (AiProviderKind, String) {
    if is_quick && let Some(qp) = AiProviderKind::parse(&g.settings.routing.quick_provider) {
        let qm = g.settings.routing.quick_model.trim();
        let model = if qm.is_empty() {
            first_model_for_provider(g, qp)
        } else {
            qm.to_owned()
        };
        return (qp, model);
    }

    let default_p = g.settings.default_provider;
    let default_m = g.settings.default_model.clone();
    let is_untouched_ollama = default_p == AiProviderKind::Ollama
        && default_m == "llama3.2"
        && g.settings.ollama_url == AiProviderKind::Ollama.default_base_url();

    if !is_untouched_ollama {
        return (default_p, default_m);
    }

    let ollama_ready = g
        .discovered_models
        .iter()
        .any(|m| m.provider == AiProviderKind::Ollama)
        || g.provider_probes
            .get(&AiProviderKind::Ollama)
            .is_some_and(|p| p.ok);
    if ollama_ready {
        return (default_p, default_m);
    }

    let ollama_confirmed_down = g
        .provider_probes
        .get(&AiProviderKind::Ollama)
        .is_some_and(|p| !p.ok);
    let other_local_ready = [AiProviderKind::LmStudio, AiProviderKind::Mlx]
        .into_iter()
        .find(|&p| {
            g.discovered_models.iter().any(|m| m.provider == p)
                || g.provider_probes.get(&p).is_some_and(|pr| pr.ok)
        });
    if let Some(p) = other_local_ready {
        return (p, first_model_for_provider(g, p));
    }

    for p in [
        AiProviderKind::OpenAi,
        AiProviderKind::Anthropic,
        AiProviderKind::Gemini,
        AiProviderKind::OpenRouter,
    ] {
        if provider_has_key(g, p) {
            return (p, first_model_for_provider(g, p));
        }
    }
    if !g.settings.routing.custom_openai_url.trim().is_empty()
        && (g
            .provider_probes
            .get(&AiProviderKind::CustomOpenAi)
            .is_some_and(|pr| pr.ok)
            || g.discovered_models
                .iter()
                .any(|m| m.provider == AiProviderKind::CustomOpenAi))
    {
        return (
            AiProviderKind::CustomOpenAi,
            first_model_for_provider(g, AiProviderKind::CustomOpenAi),
        );
    }

    if ollama_confirmed_down {
        for p in [
            AiProviderKind::ClaudeCli,
            AiProviderKind::CodexCli,
            AiProviderKind::AgyCli,
        ] {
            let installed = g
                .cli_cache
                .get(&p)
                .map_or_else(|| resolve_cli_binary(p).is_some(), |info| info.installed);
            if installed {
                return (p, first_model_for_provider(g, p));
            }
        }
    }

    (default_p, default_m)
}

pub(super) fn first_model_for_provider(g: &AiInner, provider: AiProviderKind) -> String {
    if let Some(found) = g.discovered_models.iter().find(|m| m.provider == provider) {
        return found.id.clone();
    }
    if let Some(found) = default_model_catalog()
        .into_iter()
        .find(|m| m.provider == provider)
    {
        return found.id;
    }
    "default".to_owned()
}

pub(super) fn read_provider_key(
    host: Option<&Arc<dyn HostServices>>,
    provider: AiProviderKind,
) -> Option<String> {
    let key_name = provider.secret_key()?;
    let host = host?;
    let SecretReadResult::Found(bytes) = host.secret_read(key_name) else {
        return None;
    };
    let text = String::from_utf8(bytes).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub(super) fn merged_models(g: &AiInner) -> Vec<AiModel> {
    let mut out = g.discovered_models.clone();
    for starter in default_model_catalog() {
        if !out
            .iter()
            .any(|m| m.provider == starter.provider && m.id == starter.id)
        {
            out.push(starter);
        }
    }
    out
}

pub(super) fn parse_keyed_provider(v: &JsonValue) -> Result<AiProviderKind, Error> {
    let raw = require_str(v, "provider")?;
    let provider = AiProviderKind::parse(raw).ok_or(Error::InvalidArgument { what: "provider" })?;
    if provider.secret_key().is_none() {
        return Err(Error::InvalidArgument {
            what: "local or CLI provider does not use an API key",
        });
    }
    Ok(provider)
}

pub(super) fn require_str<'a>(v: &'a JsonValue, key: &'static str) -> Result<&'a str, Error> {
    v.get(key)
        .and_then(JsonValue::as_str)
        .ok_or(Error::InvalidArgument { what: key })
}

pub(super) fn parse_string_array(val: Option<&JsonValue>) -> Vec<String> {
    val.and_then(JsonValue::as_array).map_or_default(|arr| {
        arr.iter()
            .filter_map(JsonValue::as_str)
            .map(str::to_owned)
            .collect()
    })
}

pub(super) fn parse_image_attachment(v: &JsonValue) -> Option<AiImageAttachment> {
    let data = v
        .get("image_base64")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let mime = v
        .get("image_mime")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("image/png");
    Some(AiImageAttachment {
        mime_type: mime.to_owned(),
        base64_data: data.to_owned(),
    })
}

pub(super) fn chat_to_wire(c: &AiChatRow, readonly_allowed: bool) -> ChatWire {
    ChatWire {
        id: c.id.clone(),
        title: c.title.clone(),
        provider: c.provider.clone(),
        model: c.model.clone(),
        pinned: c.pinned,
        archived: c.archived,
        readonly_tools_allowed: readonly_allowed,
        created_at: c.created_at,
        updated_at: c.updated_at,
    }
}

pub(super) fn message_to_wire(m: &AiMessageRow) -> MessageWire {
    let context_tags = if m.context_tags.trim().is_empty() {
        Vec::new()
    } else {
        m.context_tags
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .collect()
    };
    let tool_events = if m.tool_events_json.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str::<Vec<AiToolEvent>>(&m.tool_events_json).unwrap_or_default()
    };
    let attachments = if m.attachments_json.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str::<Vec<AiAttachmentMeta>>(&m.attachments_json).unwrap_or_default()
    };
    MessageWire {
        id: m.id.clone(),
        chat_id: m.chat_id.clone(),
        role: m.role.clone(),
        content: m.content.clone(),
        model: m.model.clone(),
        context_tags,
        tool_events,
        attachments,
        created_at: m.created_at,
    }
}

pub(super) fn truncate_title(raw: &str) -> String {
    let first_line = raw.lines().next().unwrap_or(raw).trim();
    let mut out: String = first_line.chars().take(MAX_TITLE_CHARS).collect();
    if first_line.chars().count() > MAX_TITLE_CHARS {
        out.push('…');
    }
    if out.is_empty() {
        "New Chat".into()
    } else {
        out
    }
}

pub(super) fn emit_ai_changed(shared: Option<&Arc<Shared>>) {
    if let Some(s) = shared {
        s.post(Notice::AiChanged);
    }
}

pub(super) fn commit_op(writer: Option<WriterHandle>, op: WriteOp) -> Result<(), Error> {
    if let Some(w) = writer {
        w.commit(vec![op])?;
    }
    Ok(())
}

pub(super) fn commit_ops(writer: Option<WriterHandle>, ops: Vec<WriteOp>) -> Result<(), Error> {
    if let Some(w) = writer
        && !ops.is_empty()
    {
        w.commit(ops)?;
    }
    Ok(())
}

pub(super) fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::Internal {
        message: "serializing ai json".into(),
    })
}

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
