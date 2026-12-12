//! Built-in and custom AI Commands, prompt placeholder rendering, and JSON import/export.

use serde::{Deserialize, Serialize};

/// One AI Command exposed in Launcher, Quick AI, and Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiCommandItem {
    /// Stable identifier (e.g. `builtin.improve_writing` or `custom-...`).
    pub id: String,
    /// Display title.
    pub title: String,
    /// Prompt template supporting `{selection}`, `{clipboard}`, and `{argument}`.
    pub prompt: String,
    /// Icon key.
    #[serde(default)]
    pub icon: String,
    /// Optional provider override (empty = default provider).
    #[serde(default)]
    pub provider: String,
    /// Optional model override (empty = default model).
    #[serde(default)]
    pub model: String,
    /// Optional temperature override (empty = default temperature).
    #[serde(default)]
    pub temperature: String,
    /// True for the 8 built-in commands.
    #[serde(default)]
    pub is_builtin: bool,
    /// Last updated timestamp (Unix ms).
    #[serde(default)]
    pub updated_at: i64,
}

/// Returns the 8 built-in AI commands (kept lazily in RAM; zero startup DB writes).
#[must_use]
pub fn builtin_ai_commands() -> Vec<AiCommandItem> {
    vec![
        AiCommandItem {
            id: "builtin.improve_writing".into(),
            title: "Improve Writing".into(),
            prompt: "Improve the clarity, flow, and conciseness of the following text while preserving its original meaning and language. Return only the improved text:\n\n{selection}".into(),
            icon: "ai.improve_writing".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.4".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.fix_spelling".into(),
            title: "Fix Spelling & Grammar".into(),
            prompt: "Fix spelling, punctuation, and grammar mistakes in the following text without changing its tone or meaning. Return only the corrected text:\n\n{selection}".into(),
            icon: "ai.quick_fix".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.1".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.explain_simply".into(),
            title: "Explain Simply".into(),
            prompt: "Explain the following concept or snippet clearly and simply using short paragraphs and plain language:\n\n{selection}".into(),
            icon: "ai.explain".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.5".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.professional_tone".into(),
            title: "Professional Tone".into(),
            prompt: "Rewrite the following text in a clear, polite, professional tone while keeping the same meaning. Return only the rewritten text:\n\n{selection}".into(),
            icon: "ai.commands".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.4".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.friendly_tone".into(),
            title: "Friendly Tone".into(),
            prompt: "Rewrite the following text in a warm, natural, friendly tone while keeping the same meaning. Return only the rewritten text:\n\n{selection}".into(),
            icon: "ai.commands".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.6".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.find_bugs".into(),
            title: "Find Bugs".into(),
            prompt: "Review the following code for bugs, edge cases, race conditions, and security issues. List each concrete issue and show the minimal fix:\n\n{selection}".into(),
            icon: "ai.find_bugs".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.2".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.summarize".into(),
            title: "Summarize".into(),
            prompt: "Summarize the following content into concise bullet points capturing the key takeaways:\n\n{selection}".into(),
            icon: "ai.summarize".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.3".into(),
            is_builtin: true,
            updated_at: 0,
        },
        AiCommandItem {
            id: "builtin.translate".into(),
            title: "Translate".into(),
            prompt: "Translate the following text into {argument} (if no language is specified, translate to English if non-English or keep concise). Return only the translation:\n\n{selection}".into(),
            icon: "ai.commands".into(),
            provider: String::new(),
            model: String::new(),
            temperature: "0.2".into(),
            is_builtin: true,
            updated_at: 0,
        },
    ]
}

/// Renders `{selection}`, `{clipboard}`, and `{argument}` placeholders in an AI command template.
///
/// If `{selection}` is empty, falls back to `{clipboard}` so commands work smoothly even when
/// no text is currently highlighted.
#[must_use]
pub fn render_command_prompt(
    template: &str,
    selection: &str,
    clipboard: &str,
    argument: &str,
) -> String {
    let effective_selection = if selection.trim().is_empty() {
        clipboard
    } else {
        selection
    };
    let mut rendered = template
        .replace("{selection}", effective_selection)
        .replace("{clipboard}", clipboard)
        .replace("{argument}", argument.trim());
    if !template.contains("{selection}")
        && !template.contains("{clipboard}")
        && !template.contains("{argument}")
    {
        if !argument.trim().is_empty() {
            rendered.push_str("\n\n");
            rendered.push_str(argument.trim());
        } else if !effective_selection.trim().is_empty() {
            rendered.push_str("\n\n");
            rendered.push_str(effective_selection);
        }
    }
    rendered
}

/// Portable JSON envelope for importing/exporting custom AI Commands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCommandsExport {
    /// Schema format version.
    pub version: u32,
    /// Exported custom commands.
    pub commands: Vec<AiCommandItem>,
}
