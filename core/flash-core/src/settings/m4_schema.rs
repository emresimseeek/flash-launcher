//! Core-owned Flash AI (`[ai]` and `[ai_routing]`) settings schemas.
//!
//! Both sections are late-registered so no earlier setting describe index ever shifts.

use crate::abi::SettingKind;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_URL_BYTES: usize = 256;
const MAX_MODEL_BYTES: usize = 256;
const MAX_LABEL_BYTES: usize = 64;
const MAX_TEXT_BYTES: usize = 4096;

/// Allowed provider ids for `[ai].default_provider` and `[ai_routing].quick_provider`.
pub const ALLOWED_AI_PROVIDERS: &[&str] = &[
    "ollama",
    "lmstudio",
    "mlx",
    "claude_cli",
    "codex_cli",
    "agy_cli",
    "openai",
    "anthropic",
    "gemini",
    "openrouter",
    "custom_openai",
];

/// Allowed reasoning effort levels for `[ai].reasoning_effort`.
pub const ALLOWED_REASONING_EFFORTS: &[&str] = &["low", "medium", "high"];

/// The `[ai]` section for Flash AI (100% free local Ollama/LM Studio/MLX + BYOK cloud workspace).
pub const AI_SCHEMA: Schema = Schema {
    section: "ai",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Enable Flash AI commands, Quick AI, and the floating AI Chat window.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_provider",
            kind: SettingKind::String,
            default: "\"ollama\"",
            doc: "Default AI provider: \"ollama\", \"lmstudio\", \"mlx\", \"claude_cli\", \"codex_cli\", \"agy_cli\", \"openai\", \"anthropic\", \"gemini\", \"openrouter\", or \"custom_openai\".",
            check: Some(check_provider),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_model",
            kind: SettingKind::String,
            default: "\"llama3.2\"",
            doc: "Default model identifier sent to the selected AI provider.",
            check: Some(check_model),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "quick_ai_tab",
            kind: SettingKind::Bool,
            default: "false",
            doc: "When enabled, pressing Tab on a non-empty Root Search query opens Quick AI instead of Clipboard History.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "temperature",
            kind: SettingKind::String,
            default: "\"0.7\"",
            doc: "Sampling temperature between 0.0 (focused) and 2.0 (creative).",
            check: Some(check_temperature),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "reasoning_effort",
            kind: SettingKind::String,
            default: "\"medium\"",
            doc: "Reasoning effort for reasoning-capable models: \"low\", \"medium\", or \"high\".",
            check: Some(check_reasoning),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "ollama_url",
            kind: SettingKind::String,
            default: "\"http://127.0.0.1:11434\"",
            doc: "Loopback base URL for a local Ollama daemon.",
            check: Some(check_local_url),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "lmstudio_url",
            kind: SettingKind::String,
            default: "\"http://127.0.0.1:1234\"",
            doc: "Loopback base URL for a local LM Studio server.",
            check: Some(check_local_url),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "mlx_url",
            kind: SettingKind::String,
            default: "\"http://127.0.0.1:8080\"",
            doc: "Loopback base URL for a local Apple MLX OpenAI-compatible server.",
            check: Some(check_local_url),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "profile",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Local personal context appended to AI system instructions (kept on device).",
            check: Some(check_long_text),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "memory_enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Include saved local AI memories in prompts (opt-in, stays on device).",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "system_prompt",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional custom system instruction prepended to Quick AI and AI Chat prompts.",
            check: Some(check_long_text),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// Late-appended `[ai_routing]` section for role-based model routing, custom `OpenAI` endpoint,
/// Quick AI inline behavior, and Chat/MCP ergonomic preferences.
///
/// Appended strictly at the end of `LATE_SECTIONS` so no earlier setting describe index shifts.
pub const AI_ROUTING_SCHEMA: Schema = Schema {
    section: "ai_routing",
    settings: &[
        SettingDescriptor {
            key: "quick_provider",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional provider override for Quick AI and Selection actions (empty inherits ai.default_provider).",
            check: Some(check_optional_provider),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "quick_model",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional fast model override for Quick AI and Selection actions (empty inherits ai.default_model).",
            check: Some(check_optional_model),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "quick_prefix_enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Enable the \"? \" prefix trigger in Root Search for instant Quick AI.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "quick_inline_mode",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Render Quick AI inline inside the Launcher panel instead of opening a separate floating window.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "custom_openai_name",
            kind: SettingKind::String,
            default: "\"Custom OpenAI\"",
            doc: "Display name for the Custom OpenAI-compatible provider.",
            check: Some(check_short_label),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "custom_openai_url",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "HTTPS base URL for a Custom OpenAI-compatible provider (e.g. https://api.groq.com/openai/v1).",
            check: Some(check_optional_custom_url),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "chat_pinned",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Keep the AI Chat window pinned above other windows.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "chat_send_on_enter",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Send AI Chat messages on Enter (Shift+Enter inserts a newline).",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "auto_mcp_tools",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Offer connected MCP Hub tools in AI Chat automatically without typing @mcp.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "mcp_allow_readonly_session",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Automatically allow read-only MCP tools during active AI Chat sessions (mutating tools always ask).",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_provider(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_AI_PROVIDERS.contains(&s) => Ok(()),
        _ => Err(
            "must be \"ollama\", \"lmstudio\", \"mlx\", \"claude_cli\", \"codex_cli\", \"agy_cli\", \"openai\", \"anthropic\", \"gemini\", \"openrouter\", or \"custom_openai\"",
        ),
    }
}

fn check_optional_provider(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some("") => Ok(()),
        Some(s) if ALLOWED_AI_PROVIDERS.contains(&s) => Ok(()),
        _ => Err("must be empty or a supported AI provider id"),
    }
}

fn check_optional_model(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some("") => Ok(()),
        Some(s) if s.len() <= MAX_MODEL_BYTES && !s.chars().any(char::is_control) => Ok(()),
        _ => Err("model must be empty or a single-line identifier"),
    }
}

fn check_short_label(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if s.len() <= MAX_LABEL_BYTES && !s.chars().any(char::is_control) => Ok(()),
        _ => Err("must be a single-line label of at most 64 bytes"),
    }
}

fn check_optional_custom_url(val: &Value) -> Result<(), &'static str> {
    let Some(s) = val.as_str() else {
        return Err("custom OpenAI URL must be a string");
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > MAX_URL_BYTES {
        return Err("custom OpenAI URL is too long");
    }
    if flash_ai::parse_custom_openai_base(trimmed).is_ok() {
        Ok(())
    } else {
        Err("must be an HTTPS URL targeting a valid public hostname on port 443")
    }
}

fn check_model(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s)
            if !s.trim().is_empty()
                && s.len() <= MAX_MODEL_BYTES
                && !s.chars().any(char::is_control) =>
        {
            Ok(())
        }
        _ => Err("model must be a non-empty single-line identifier"),
    }
}

fn check_temperature(val: &Value) -> Result<(), &'static str> {
    let Some(s) = val.as_str() else {
        return Err("temperature must be a decimal string");
    };
    let Ok(parsed) = s.trim().parse::<f32>() else {
        return Err("temperature must be a number between 0.0 and 2.0");
    };
    if parsed.is_finite() && (0.0..=2.0).contains(&parsed) {
        Ok(())
    } else {
        Err("temperature must be between 0.0 and 2.0")
    }
}

fn check_reasoning(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_REASONING_EFFORTS.contains(&s) => Ok(()),
        _ => Err("must be \"low\", \"medium\", or \"high\""),
    }
}

fn check_local_url(val: &Value) -> Result<(), &'static str> {
    let Some(s) = val.as_str() else {
        return Err("local URL must be a string");
    };
    if s.len() > MAX_URL_BYTES {
        return Err("local URL is too long");
    }
    if flash_ai::client::parse_loopback_base(s).is_ok() {
        Ok(())
    } else {
        Err("must be a loopback http:// or https:// URL (localhost or 127.0.0.1)")
    }
}

fn check_long_text(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if s.len() <= MAX_TEXT_BYTES => Ok(()),
        _ => Err("must be a string of at most 4096 bytes"),
    }
}
