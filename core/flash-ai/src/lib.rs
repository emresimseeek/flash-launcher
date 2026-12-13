//! Pure-Rust streaming AI client for local engines (Ollama, LM Studio, Apple MLX) and BYOK cloud
//! providers (`OpenAI`, Anthropic, Google Gemini, `OpenRouter`).
//!
//! - Zero proxy, zero telemetry, zero credit walls.
//! - Local providers use `flash_http::LocalHttpClient` (`LocalScope::Loopback`), so loopback calls
//!   never trigger macOS Local Network permission prompts.
//! - Cloud BYOK providers use `flash_http::HttpClient` (HTTPS-only, global-address-only resolver).
//! - Prompts, responses, and API keys are never logged.
#![forbid(unsafe_code)]

pub mod client;
pub mod sse;
pub mod tools;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use client::{discover_local_models, stream_chat, stream_chat_with_tools};
pub use tools::{AiToolCall, AiToolDefinition, StreamTurnResult};

/// Supported local and BYOK AI providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    /// Local Ollama daemon (`http://127.0.0.1:11434`).
    Ollama,
    /// Local LM Studio OpenAI-compatible server (`http://127.0.0.1:1234`).
    LmStudio,
    /// Local Apple MLX OpenAI-compatible server (`http://127.0.0.1:8080`).
    Mlx,
    /// `OpenAI` API (`https://api.openai.com`).
    OpenAi,
    /// Anthropic Messages API (`https://api.anthropic.com`).
    Anthropic,
    /// Google Gemini API (`https://generativelanguage.googleapis.com`).
    Gemini,
    /// `OpenRouter` API (`https://openrouter.ai`).
    OpenRouter,
}

impl AiProviderKind {
    /// All providers in display order (local-first, then BYOK cloud).
    pub const ALL: [AiProviderKind; 7] = [
        AiProviderKind::Ollama,
        AiProviderKind::LmStudio,
        AiProviderKind::Mlx,
        AiProviderKind::OpenAi,
        AiProviderKind::Anthropic,
        AiProviderKind::Gemini,
        AiProviderKind::OpenRouter,
    ];

    /// Stable machine identifier stored in settings and JSON APIs.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            AiProviderKind::Ollama => "ollama",
            AiProviderKind::LmStudio => "lmstudio",
            AiProviderKind::Mlx => "mlx",
            AiProviderKind::OpenAi => "openai",
            AiProviderKind::Anthropic => "anthropic",
            AiProviderKind::Gemini => "gemini",
            AiProviderKind::OpenRouter => "openrouter",
        }
    }

    /// Human-readable display label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            AiProviderKind::Ollama => "Ollama (Local)",
            AiProviderKind::LmStudio => "LM Studio (Local)",
            AiProviderKind::Mlx => "Apple MLX (Local)",
            AiProviderKind::OpenAi => "OpenAI",
            AiProviderKind::Anthropic => "Anthropic",
            AiProviderKind::Gemini => "Google Gemini",
            AiProviderKind::OpenRouter => "OpenRouter",
        }
    }

    /// Parses a provider id (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<AiProviderKind> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ollama" => Some(AiProviderKind::Ollama),
            "lmstudio" | "lm_studio" => Some(AiProviderKind::LmStudio),
            "mlx" | "apple_mlx" => Some(AiProviderKind::Mlx),
            "openai" | "open_ai" => Some(AiProviderKind::OpenAi),
            "anthropic" | "claude" => Some(AiProviderKind::Anthropic),
            "gemini" | "google" | "google_gemini" => Some(AiProviderKind::Gemini),
            "openrouter" | "open_router" => Some(AiProviderKind::OpenRouter),
            _ => None,
        }
    }

    /// True when the provider runs locally on loopback and requires no API key.
    #[must_use]
    pub const fn is_local(self) -> bool {
        matches!(
            self,
            AiProviderKind::Ollama | AiProviderKind::LmStudio | AiProviderKind::Mlx
        )
    }

    /// OS Keychain / Credential Manager secret key name for BYOK cloud providers.
    #[must_use]
    pub const fn secret_key(self) -> Option<&'static str> {
        match self {
            AiProviderKind::OpenAi => Some("ai.key.openai"),
            AiProviderKind::Anthropic => Some("ai.key.anthropic"),
            AiProviderKind::Gemini => Some("ai.key.gemini"),
            AiProviderKind::OpenRouter => Some("ai.key.openrouter"),
            AiProviderKind::Ollama | AiProviderKind::LmStudio | AiProviderKind::Mlx => None,
        }
    }

    /// Default base URL for this provider.
    #[must_use]
    pub const fn default_base_url(self) -> &'static str {
        match self {
            AiProviderKind::Ollama => "http://127.0.0.1:11434",
            AiProviderKind::LmStudio => "http://127.0.0.1:1234",
            AiProviderKind::Mlx => "http://127.0.0.1:8080",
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
            AiProviderKind::Ollama | AiProviderKind::LmStudio | AiProviderKind::Mlx => None,
        }
    }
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
    /// True when discovered dynamically from a local server.
    pub local_discovered: bool,
}

/// Curated starter model catalog (augmented dynamically by local Ollama/LM Studio/MLX discovery).
#[must_use]
pub fn default_model_catalog() -> Vec<AiModel> {
    vec![
        AiModel {
            id: "llama3.2".into(),
            name: "Llama 3.2 (Local)".into(),
            provider: AiProviderKind::Ollama,
            supports_vision: false,
            local_discovered: false,
        },
        AiModel {
            id: "llama3.2-vision".into(),
            name: "Llama 3.2 Vision (Local)".into(),
            provider: AiProviderKind::Ollama,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "qwen2.5-coder:7b".into(),
            name: "Qwen 2.5 Coder 7B (Local)".into(),
            provider: AiProviderKind::Ollama,
            supports_vision: false,
            local_discovered: false,
        },
        AiModel {
            id: "local-model".into(),
            name: "LM Studio Active Model".into(),
            provider: AiProviderKind::LmStudio,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "mlx-community/Llama-3.2-3B-Instruct-4bit".into(),
            name: "MLX Llama 3.2 3B (Local)".into(),
            provider: AiProviderKind::Mlx,
            supports_vision: false,
            local_discovered: false,
        },
        AiModel {
            id: "gpt-4o-mini".into(),
            name: "GPT-4o mini".into(),
            provider: AiProviderKind::OpenAi,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "gpt-4o".into(),
            name: "GPT-4o".into(),
            provider: AiProviderKind::OpenAi,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "o3-mini".into(),
            name: "o3-mini".into(),
            provider: AiProviderKind::OpenAi,
            supports_vision: false,
            local_discovered: false,
        },
        AiModel {
            id: "claude-sonnet-4-5".into(),
            name: "Claude Sonnet 4.5".into(),
            provider: AiProviderKind::Anthropic,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "claude-haiku-4-5".into(),
            name: "Claude Haiku 4.5".into(),
            provider: AiProviderKind::Anthropic,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "gemini-2.5-flash".into(),
            name: "Gemini 2.5 Flash".into(),
            provider: AiProviderKind::Gemini,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "gemini-2.5-pro".into(),
            name: "Gemini 2.5 Pro".into(),
            provider: AiProviderKind::Gemini,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "anthropic/claude-sonnet-4.5".into(),
            name: "OpenRouter: Claude Sonnet 4.5".into(),
            provider: AiProviderKind::OpenRouter,
            supports_vision: true,
            local_discovered: false,
        },
        AiModel {
            id: "openai/gpt-4o-mini".into(),
            name: "OpenRouter: GPT-4o mini".into(),
            provider: AiProviderKind::OpenRouter,
            supports_vision: true,
            local_discovered: false,
        },
    ]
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
    /// Optional multimodal image attachment on user turns.
    #[serde(default)]
    pub image: Option<AiImageAttachment>,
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
