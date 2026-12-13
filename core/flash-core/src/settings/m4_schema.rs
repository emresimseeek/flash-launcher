//! Core-owned Flash AI (`[ai]`) settings schema.
//!
//! Kept as a late section appended after `[dictation]` so no earlier setting index shifts.

use crate::abi::SettingKind;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_URL_BYTES: usize = 256;
const MAX_MODEL_BYTES: usize = 256;
const MAX_TEXT_BYTES: usize = 4096;

/// Allowed provider ids for `[ai].default_provider`.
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
            doc: "Default AI provider: \"ollama\", \"lmstudio\", \"mlx\", \"claude_cli\", \"codex_cli\", \"agy_cli\", \"openai\", \"anthropic\", \"gemini\", or \"openrouter\".",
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

fn check_provider(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_AI_PROVIDERS.contains(&s) => Ok(()),
        _ => Err(
            "must be \"ollama\", \"lmstudio\", \"mlx\", \"claude_cli\", \"codex_cli\", \"agy_cli\", \"openai\", \"anthropic\", \"gemini\", or \"openrouter\"",
        ),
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
