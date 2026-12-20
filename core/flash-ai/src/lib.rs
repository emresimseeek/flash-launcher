//! Pure-Rust streaming AI client for local engines (Ollama, LM Studio, Apple MLX) and BYOK cloud
//! providers (`OpenAI`, Anthropic, Google Gemini, `OpenRouter`).
//!
//! - Zero proxy, zero telemetry, zero credit walls.
//! - Local providers use `flash_http::LocalHttpClient` (`LocalScope::Loopback`), so loopback calls
//!   never trigger macOS Local Network permission prompts.
//! - Cloud BYOK providers use `flash_http::HttpClient` (HTTPS-only, global-address-only resolver).
//! - Prompts, responses, and API keys are never logged.
#![forbid(unsafe_code)]

pub mod cli;
pub mod client;
pub mod discover;
pub mod sse;
pub mod tools;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use cli::{
    CliProviderInfo, detect_cli_provider, detect_cli_providers, resolve_cli_binary, stream_cli_chat,
};
pub use client::{
    discover_local_models, stream_chat, stream_chat_with_callbacks, stream_chat_with_timeouts,
    stream_chat_with_tools,
};
pub use discover::{
    custom_openai_endpoint, discover_cloud_models, parse_custom_openai_base,
    test_provider_connection,
};
pub use tools::{AiToolCall, AiToolDefinition, AiUsage, StreamTurnResult};

/// Supported local HTTP, local CLI agent, and BYOK cloud AI providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    /// Local Ollama daemon (`http://127.0.0.1:11434`).
    Ollama,
    /// Local LM Studio OpenAI-compatible server (`http://127.0.0.1:1234`).
    LmStudio,
    /// Local Apple MLX OpenAI-compatible server (`http://127.0.0.1:8080`).
    Mlx,
    /// Local Claude Code CLI binary (`claude`).
    ClaudeCli,
    /// Local Codex CLI binary (`codex`).
    CodexCli,
    /// Local Antigravity CLI binary (`agy`).
    AgyCli,
    /// `OpenAI` API (`https://api.openai.com`).
    OpenAi,
    /// Anthropic Messages API (`https://api.anthropic.com`).
    Anthropic,
    /// Google Gemini API (`https://generativelanguage.googleapis.com`).
    Gemini,
    /// `OpenRouter` API (`https://openrouter.ai`).
    OpenRouter,
    /// Custom `OpenAI`-compatible HTTPS endpoint (Groq, `DeepSeek`, Together, Mistral, `LiteLLM`, etc.).
    CustomOpenAi,
}

impl AiProviderKind {
    /// All providers in display order (local HTTP, local CLI agents, then BYOK cloud).
    pub const ALL: [AiProviderKind; 11] = [
        AiProviderKind::Ollama,
        AiProviderKind::LmStudio,
        AiProviderKind::Mlx,
        AiProviderKind::ClaudeCli,
        AiProviderKind::CodexCli,
        AiProviderKind::AgyCli,
        AiProviderKind::OpenAi,
        AiProviderKind::Anthropic,
        AiProviderKind::Gemini,
        AiProviderKind::OpenRouter,
        AiProviderKind::CustomOpenAi,
    ];

    /// Stable machine identifier stored in settings and JSON APIs.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            AiProviderKind::Ollama => "ollama",
            AiProviderKind::LmStudio => "lmstudio",
            AiProviderKind::Mlx => "mlx",
            AiProviderKind::ClaudeCli => "claude_cli",
            AiProviderKind::CodexCli => "codex_cli",
            AiProviderKind::AgyCli => "agy_cli",
            AiProviderKind::OpenAi => "openai",
            AiProviderKind::Anthropic => "anthropic",
            AiProviderKind::Gemini => "gemini",
            AiProviderKind::OpenRouter => "openrouter",
            AiProviderKind::CustomOpenAi => "custom_openai",
        }
    }

    /// Human-readable display label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            AiProviderKind::Ollama => "Ollama (Local)",
            AiProviderKind::LmStudio => "LM Studio (Local)",
            AiProviderKind::Mlx => "Apple MLX (Local)",
            AiProviderKind::ClaudeCli => "Claude CLI",
            AiProviderKind::CodexCli => "Codex CLI",
            AiProviderKind::AgyCli => "Agy CLI",
            AiProviderKind::OpenAi => "OpenAI",
            AiProviderKind::Anthropic => "Anthropic",
            AiProviderKind::Gemini => "Google Gemini",
            AiProviderKind::OpenRouter => "OpenRouter",
            AiProviderKind::CustomOpenAi => "Custom OpenAI",
        }
    }

    /// Parses a provider id (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<AiProviderKind> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ollama" => Some(AiProviderKind::Ollama),
            "lmstudio" | "lm_studio" => Some(AiProviderKind::LmStudio),
            "mlx" | "apple_mlx" => Some(AiProviderKind::Mlx),
            "claude_cli" | "claude-cli" | "claude_code" | "claude-code" => {
                Some(AiProviderKind::ClaudeCli)
            }
            "codex_cli" | "codex-cli" | "codex" => Some(AiProviderKind::CodexCli),
            "agy_cli" | "agy-cli" | "agy" => Some(AiProviderKind::AgyCli),
            "openai" | "open_ai" => Some(AiProviderKind::OpenAi),
            "anthropic" | "claude" => Some(AiProviderKind::Anthropic),
            "gemini" | "google" | "google_gemini" => Some(AiProviderKind::Gemini),
            "openrouter" | "open_router" => Some(AiProviderKind::OpenRouter),
            "custom_openai" | "custom-openai" | "custom" => Some(AiProviderKind::CustomOpenAi),
            _ => None,
        }
    }

    /// True when the provider runs as a local loopback HTTP server.
    #[must_use]
    pub const fn is_local(self) -> bool {
        matches!(
            self,
            AiProviderKind::Ollama | AiProviderKind::LmStudio | AiProviderKind::Mlx
        )
    }

    /// True when the provider invokes a local AI agent CLI binary (`claude`, `codex`, `agy`).
    #[must_use]
    pub const fn is_cli(self) -> bool {
        matches!(
            self,
            AiProviderKind::ClaudeCli | AiProviderKind::CodexCli | AiProviderKind::AgyCli
        )
    }

    /// True when the provider requires a user-configured API key in OS Keychain / Credential Manager.
    #[must_use]
    pub const fn requires_api_key(self) -> bool {
        !self.is_local() && !self.is_cli() && !matches!(self, AiProviderKind::CustomOpenAi)
    }

    /// True when the provider supports MCP/function tool calling over HTTP.
    #[must_use]
    pub const fn supports_tools(self) -> bool {
        !self.is_cli()
    }

    /// True when the provider supports multimodal image inputs.
    #[must_use]
    pub const fn supports_vision(self) -> bool {
        !self.is_cli()
    }

    /// Allowlisted binary name for CLI agent providers.
    #[must_use]
    pub const fn cli_binary_name(self) -> Option<&'static str> {
        match self {
            AiProviderKind::ClaudeCli => Some("claude"),
            AiProviderKind::CodexCli => Some("codex"),
            AiProviderKind::AgyCli => Some("agy"),
            _ => None,
        }
    }

    /// OS Keychain / Credential Manager secret key name for BYOK cloud providers.
    #[must_use]
    pub const fn secret_key(self) -> Option<&'static str> {
        match self {
            AiProviderKind::OpenAi => Some("ai.key.openai"),
            AiProviderKind::Anthropic => Some("ai.key.anthropic"),
            AiProviderKind::Gemini => Some("ai.key.gemini"),
            AiProviderKind::OpenRouter => Some("ai.key.openrouter"),
            AiProviderKind::CustomOpenAi => Some("ai.key.custom_openai"),
            AiProviderKind::Ollama
            | AiProviderKind::LmStudio
            | AiProviderKind::Mlx
            | AiProviderKind::ClaudeCli
            | AiProviderKind::CodexCli
            | AiProviderKind::AgyCli => None,
        }
    }

    /// Default base URL for this provider (`""` for local CLI agent and custom providers).
    #[must_use]
    pub const fn default_base_url(self) -> &'static str {
        match self {
            AiProviderKind::Ollama => "http://127.0.0.1:11434",
            AiProviderKind::LmStudio => "http://127.0.0.1:1234",
            AiProviderKind::Mlx => "http://127.0.0.1:8080",
            AiProviderKind::ClaudeCli
            | AiProviderKind::CodexCli
            | AiProviderKind::AgyCli
            | AiProviderKind::CustomOpenAi => "",
            AiProviderKind::OpenAi => "https://api.openai.com",
            AiProviderKind::Anthropic => "https://api.anthropic.com",
            AiProviderKind::Gemini => "https://generativelanguage.googleapis.com",
            AiProviderKind::OpenRouter => "https://openrouter.ai",
        }
    }

    /// Allowed HTTPS host for cloud providers (enforced by `flash_http::HttpClient`).
    #[must_use]
    pub const fn cloud_host(self) -> Option<&'static str> {
        match self {
            AiProviderKind::OpenAi => Some("api.openai.com"),
            AiProviderKind::Anthropic => Some("api.anthropic.com"),
            AiProviderKind::Gemini => Some("generativelanguage.googleapis.com"),
            AiProviderKind::OpenRouter => Some("openrouter.ai"),
            AiProviderKind::CustomOpenAi
            | AiProviderKind::Ollama
            | AiProviderKind::LmStudio
            | AiProviderKind::Mlx
            | AiProviderKind::ClaudeCli
            | AiProviderKind::CodexCli
            | AiProviderKind::AgyCli => None,
        }
    }
}

/// Structured result of a live connection/auth/reachability probe for one AI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderTestResult {
    /// True when the provider responded successfully.
    pub ok: bool,
    /// Measured round-trip latency in milliseconds.
    pub latency_ms: u64,
    /// Number of usable models reported (`0` when unavailable).
    pub model_count: usize,
    /// Structured error category: `"ok"`, `"auth"`, `"quota"`, `"network"`, or `"config"`.
    pub error_kind: String,
    /// Sanitized human-readable status message (never contains API keys or raw bodies).
    pub message: String,
}

const fn default_supports_tools() -> bool {
    true
}

/// One selectable model exposed in Quick AI, AI Chat, and Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModel {
    /// Model identifier sent to the provider API (e.g. `llama3.2`, `gpt-4o-mini`).
    pub id: String,
    /// Human-readable label shown in pickers.
    pub name: String,
    /// Provider serving this model.
    pub provider: AiProviderKind,
    /// True when the model accepts vision image inputs (`@screen`).
    pub supports_vision: bool,
    /// True when the model supports tool/function calling (e.g. MCP tools).
    #[serde(default = "default_supports_tools")]
    pub supports_tools: bool,
    /// True when discovered dynamically from a local or cloud provider.
    pub local_discovered: bool,
}

const DEFAULT_CATALOG_SPECS: &[(&str, &str, AiProviderKind, bool)] = &[
    (
        "llama3.2",
        "Llama 3.2 (Local)",
        AiProviderKind::Ollama,
        false,
    ),
    (
        "llama3.2-vision",
        "Llama 3.2 Vision (Local)",
        AiProviderKind::Ollama,
        true,
    ),
    (
        "qwen2.5-coder:7b",
        "Qwen 2.5 Coder 7B (Local)",
        AiProviderKind::Ollama,
        false,
    ),
    (
        "local-model",
        "LM Studio Active Model",
        AiProviderKind::LmStudio,
        true,
    ),
    (
        "mlx-community/Llama-3.2-3B-Instruct-4bit",
        "MLX Llama 3.2 3B (Local)",
        AiProviderKind::Mlx,
        false,
    ),
    (
        "default",
        "Claude CLI (Default)",
        AiProviderKind::ClaudeCli,
        false,
    ),
    (
        "sonnet",
        "Claude CLI · Sonnet",
        AiProviderKind::ClaudeCli,
        false,
    ),
    (
        "opus",
        "Claude CLI · Opus",
        AiProviderKind::ClaudeCli,
        false,
    ),
    (
        "haiku",
        "Claude CLI · Haiku",
        AiProviderKind::ClaudeCli,
        false,
    ),
    (
        "default",
        "Codex CLI (Default)",
        AiProviderKind::CodexCli,
        false,
    ),
    (
        "default",
        "Agy CLI (Default)",
        AiProviderKind::AgyCli,
        false,
    ),
    ("gpt-4o-mini", "GPT-4o mini", AiProviderKind::OpenAi, true),
    ("gpt-4o", "GPT-4o", AiProviderKind::OpenAi, true),
    ("o3-mini", "o3-mini", AiProviderKind::OpenAi, false),
    (
        "claude-sonnet-4-5",
        "Claude Sonnet 4.5",
        AiProviderKind::Anthropic,
        true,
    ),
    (
        "claude-haiku-4-5",
        "Claude Haiku 4.5",
        AiProviderKind::Anthropic,
        true,
    ),
    (
        "gemini-2.5-flash",
        "Gemini 2.5 Flash",
        AiProviderKind::Gemini,
        true,
    ),
    (
        "gemini-2.5-pro",
        "Gemini 2.5 Pro",
        AiProviderKind::Gemini,
        true,
    ),
    (
        "anthropic/claude-sonnet-4.5",
        "OpenRouter: Claude Sonnet 4.5",
        AiProviderKind::OpenRouter,
        true,
    ),
    (
        "openai/gpt-4o-mini",
        "OpenRouter: GPT-4o mini",
        AiProviderKind::OpenRouter,
        true,
    ),
];

/// Curated starter model catalog (augmented dynamically by local Ollama/LM Studio/MLX discovery).
#[must_use]
pub fn default_model_catalog() -> Vec<AiModel> {
    DEFAULT_CATALOG_SPECS
        .iter()
        .map(|&(id, name, provider, supports_vision)| AiModel {
            id: id.into(),
            name: name.into(),
            provider,
            supports_vision,
            supports_tools: provider.supports_tools(),
            local_discovered: false,
        })
        .collect()
}

/// Role of a single chat turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiRole {
    /// System instruction turn.
    System,
    /// User turn.
    User,
    /// Model assistant turn.
    Assistant,
    /// Tool execution result turn returned to the model.
    Tool,
}

/// Optional base64-encoded image attachment (e.g. from `@screen`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiImageAttachment {
    /// MIME type, e.g. `image/png` or `image/jpeg`.
    pub mime_type: String,
    /// Standard base64 image payload (without `data:` prefix).
    pub base64_data: String,
}

/// One message in a completion request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiMessageInput {
    /// Turn role.
    pub role: AiRole,
    /// Plain text or Markdown content.
    pub content: String,
    /// Legacy optional single multimodal image attachment on user turns.
    #[serde(default)]
    pub image: Option<AiImageAttachment>,
    /// Multi-image attachments on user turns (combined with `image` when present).
    #[serde(default)]
    pub images: Vec<AiImageAttachment>,
    /// Optional tool invocations requested by an assistant turn.
    #[serde(default)]
    pub tool_calls: Vec<AiToolCall>,
    /// Tool call id referenced by an [`AiRole::Tool`] result turn.
    #[serde(default)]
    pub tool_call_id: Option<String>,
    /// Tool name referenced by an [`AiRole::Tool`] result turn (required by Gemini).
    #[serde(default)]
    pub tool_name: Option<String>,
}

impl AiMessageInput {
    /// Returns all attached images in order (legacy `image` followed by `images`).
    #[must_use]
    pub fn all_images(&self) -> Vec<&AiImageAttachment> {
        let mut out = Vec::with_capacity(usize::from(self.image.is_some()) + self.images.len());
        if let Some(img) = &self.image {
            out.push(img);
        }
        for img in &self.images {
            out.push(img);
        }
        out
    }
}

/// Sanitizes an AI replacement reply for pasting over highlighted text.
///
/// Strips a single outer Markdown code fence (```` ```lang\n...\n``` ````) and accidental
/// matching surrounding quotes (`"..."` / `“...”`) while leaving multi-block content and
/// normal prose untouched.
#[must_use]
pub fn clean_replacement_text(raw: &str) -> String {
    let mut text = raw.trim();
    if text.is_empty() {
        return String::new();
    }

    // Strip a single wrapping Markdown code fence if the entire reply is fenced.
    if let Some(after_open) = text.strip_prefix("```")
        && let Some(nl) = after_open.find('\n')
    {
        let lang = after_open[..nl].trim();
        let lang_ok = lang
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '.' | '#'));
        let body_and_close = &after_open[nl + 1..];
        if lang_ok
            && let Some(inner) = body_and_close.strip_suffix("```")
            && !inner.contains("```")
        {
            text = inner.trim_matches(|c| c == '\r' || c == '\n');
        }
    }

    let trimmed = text.trim();
    if trimmed.len() >= 2 {
        if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
            && !inner.is_empty()
            && !inner.contains('"')
        {
            return inner.trim().to_owned();
        }
        if let Some(inner) = trimmed.strip_prefix('“').and_then(|s| s.strip_suffix('”'))
            && !inner.is_empty()
            && !inner.contains('“')
            && !inner.contains('”')
        {
            return inner.trim().to_owned();
        }
    }

    trimmed.to_owned()
}

/// Reasoning effort preference for models that support it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    /// Fast, minimal reasoning.
    Low,
    /// Balanced default.
    Medium,
    /// Deep reasoning.
    High,
}

impl ReasoningEffort {
    /// Parses a reasoning effort string.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Self::Low,
            "high" => Self::High,
            _ => Self::Medium,
        }
    }

    /// Stable wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Parameters for one streaming AI completion.
#[derive(Debug, Clone)]
pub struct AiRequest {
    /// Provider to call.
    pub provider: AiProviderKind,
    /// Provider-specific model identifier.
    pub model: String,
    /// Optional system prompt prepended to the conversation.
    pub system_prompt: String,
    /// Conversation messages (user/assistant turns).
    pub messages: Vec<AiMessageInput>,
    /// Sampling temperature (`0.0..=2.0`).
    pub temperature: f32,
    /// Reasoning effort for reasoning-capable models.
    pub reasoning_effort: ReasoningEffort,
    /// Optional tool schemas exposed to the model (empty when `@mcp` is inactive).
    pub tools: Vec<AiToolDefinition>,
}

/// Runtime connection settings for one provider call (never serialized to disk).
#[derive(Debug, Clone)]
pub struct AiProviderConfig {
    /// Base URL override (loopback only for local providers; ignored for cloud providers).
    pub base_url: String,
    /// API key retrieved from OS Keychain / Credential Manager (`None` for local providers).
    pub api_key: Option<String>,
    /// Flash version string for the `User-Agent` header.
    pub flash_version: String,
    /// Proxy choice for cloud providers.
    pub proxy_choice: flash_http::ProxyChoice,
}

/// Incremental event emitted while streaming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamDelta {
    /// Assistant output text chunk.
    Text(String),
    /// Incremental reasoning / thinking trace chunk from reasoning-capable models.
    Reasoning(String),
    /// Token usage metadata emitted during or at the end of a turn.
    Usage(AiUsage),
    /// Start of a streamed tool invocation (`OpenAI` / Anthropic).
    ToolCallStart {
        /// Streamed tool-call slot index.
        index: usize,
        /// Provider call identifier (may be empty on continuation chunks).
        id: String,
        /// Wire tool name.
        name: String,
    },
    /// Incremental JSON argument fragment for a streamed tool invocation.
    ToolCallArgumentsDelta {
        /// Streamed tool-call slot index.
        index: usize,
        /// Partial JSON string fragment.
        delta: String,
    },
    /// Complete tool invocation emitted in one frame (Ollama / Gemini).
    ToolCallComplete {
        /// Provider or empty call identifier.
        id: String,
        /// Wire tool name.
        name: String,
        /// Serialized JSON object arguments.
        arguments_json: String,
    },
    /// Provider signaled clean end-of-stream.
    Done,
}

/// Errors produced by `flash-ai`.
#[derive(Debug, Error)]
pub enum AiError {
    /// Provider requires an API key in Keychain / Credential Manager.
    #[error("API key not configured for {0}")]
    MissingApiKey(&'static str),
    /// Local endpoint URL is malformed or outside loopback.
    #[error("invalid local endpoint URL: {0}")]
    InvalidEndpoint(String),
    /// Invalid request parameter.
    #[error("invalid AI request: {0}")]
    InvalidRequest(&'static str),
    /// Underlying HTTP transport or policy error.
    #[error("{0}")]
    Http(#[from] flash_http::HttpError),
    /// Provider returned a non-2xx HTTP status.
    #[error("provider returned HTTP {status}: {message}")]
    ProviderStatus {
        /// HTTP status code.
        status: u16,
        /// Sanitized error message from provider body.
        message: String,
    },
    /// Provider returned malformed JSON or stream error.
    #[error("provider response error: {0}")]
    Protocol(String),
}
