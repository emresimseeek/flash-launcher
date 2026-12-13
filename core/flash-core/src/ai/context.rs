//! `@context` tag detection and bounded in-process context assembly for Flash AI.
//!
//! Supported mentions inside any prompt:
//! - `@clipboard` — latest clipboard text
//! - `@selection` — active selected text (or front app input)
//! - `@notes` — recent/matching Flash Notes
//! - `@calendar` — upcoming Flash Calendar events
//! - `@files` — matching indexed files
//! - `@screen` — marks that a screenshot vision attachment is requested/attached

use serde::Serialize;

const MAX_CONTEXT_SECTION_CHARS: usize = 4000;
const MAX_NOTE_ITEMS: usize = 5;
const MAX_CALENDAR_ITEMS: usize = 8;
const MAX_FILE_ITEMS: usize = 10;

/// Live context inputs gathered from Core services for one prompt.
#[derive(Debug, Default, Clone)]
pub struct AiContextInputs {
    /// Latest clipboard text (empty if none).
    pub clipboard: String,
    /// Current selected text (empty if none).
    pub selection: String,
    /// Front application name or bundle id.
    pub front_app: String,
    /// Recent/matching Flash Notes summaries (`title: snippet`).
    pub notes: Vec<(String, String)>,
    /// Upcoming Flash Calendar events (`start — title`).
    pub calendar_events: Vec<String>,
    /// Matching indexed file paths/names.
    pub files: Vec<String>,
    /// Whether an image attachment (`@screen`) is attached.
    pub has_screen_image: bool,
}

/// Resolved `@context` metadata returned alongside prompts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResolvedContext {
    /// Mention tags found or explicitly requested (e.g. `["@clipboard", "@notes"]`).
    pub tags: Vec<String>,
    /// Combined bounded context preamble to inject ahead of the user prompt.
    pub preamble: String,
    /// True when `@screen` was mentioned in the prompt.
    pub wants_screen: bool,
}

/// Extracts known `@context` tags from `prompt` in stable deduplicated order.
#[must_use]
pub fn detect_context_tags(prompt: &str) -> Vec<&'static str> {
    const KNOWN: [&str; 6] = [
        "@clipboard",
        "@selection",
        "@notes",
        "@calendar",
        "@files",
        "@screen",
    ];
    let lower = prompt.to_ascii_lowercase();
    let mut found = Vec::new();
    for tag in KNOWN {
        if contains_mention(&lower, tag) {
            found.push(tag);
        }
    }
    found
}

fn contains_mention(haystack: &str, mention: &str) -> bool {
    let bytes = haystack.as_bytes();
    let m_len = mention.len();
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(mention) {
        let abs = offset + pos;
        let left_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let right_idx = abs + m_len;
        let right_ok = right_idx >= bytes.len()
            || !(bytes[right_idx].is_ascii_alphanumeric() || bytes[right_idx] == b'_');
        if left_ok && right_ok {
            return true;
        }
        offset = abs + 1;
    }
    false
}

/// Builds a bounded context block for every detected `@context` tag (plus explicit tags).
#[must_use]
pub fn assemble_context(
    prompt: &str,
    explicit_tags: &[String],
    inputs: &AiContextInputs,
) -> ResolvedContext {
    let mut tags: Vec<String> = detect_context_tags(prompt)
        .into_iter()
        .map(str::to_owned)
        .collect();
    for raw in explicit_tags {
        let norm = if raw.starts_with('@') {
            raw.to_ascii_lowercase()
        } else {
            format!("@{}", raw.to_ascii_lowercase())
        };
        if matches!(
            norm.as_str(),
            "@clipboard" | "@selection" | "@notes" | "@calendar" | "@files" | "@screen"
        ) && !tags.contains(&norm)
        {
            tags.push(norm);
        }
    }

    let wants_screen = tags.iter().any(|t| t == "@screen") || inputs.has_screen_image;
    let mut sections = Vec::new();

    for tag in &tags {
        match tag.as_str() {
            "@clipboard" if !inputs.clipboard.trim().is_empty() => {
                sections.push(format!(
                    "[Clipboard]\n{}",
                    truncate_chars(&inputs.clipboard, MAX_CONTEXT_SECTION_CHARS)
                ));
            }
            "@selection" if !inputs.selection.trim().is_empty() => {
                let header = if inputs.front_app.trim().is_empty() {
                    "[Selected Text]".to_owned()
                } else {
                    format!("[Selected Text from {}]", inputs.front_app.trim())
                };
                sections.push(format!(
                    "{header}\n{}",
                    truncate_chars(&inputs.selection, MAX_CONTEXT_SECTION_CHARS)
                ));
            }
            "@notes" if !inputs.notes.is_empty() => {
                let mut block = String::from("[Flash Notes]\n");
                for (title, body) in inputs.notes.iter().take(MAX_NOTE_ITEMS) {
                    block.push_str("- ");
                    block.push_str(title);
                    if !body.trim().is_empty() {
                        block.push_str(": ");
                        block.push_str(&truncate_chars(body.trim(), 500));
                    }
                    block.push('\n');
                }
                sections.push(truncate_chars(&block, MAX_CONTEXT_SECTION_CHARS));
            }
            "@calendar" if !inputs.calendar_events.is_empty() => {
                let mut block = String::from("[Upcoming Calendar Events]\n");
                for line in inputs.calendar_events.iter().take(MAX_CALENDAR_ITEMS) {
                    block.push_str("- ");
                    block.push_str(line);
                    block.push('\n');
                }
                sections.push(truncate_chars(&block, MAX_CONTEXT_SECTION_CHARS));
            }
            "@files" if !inputs.files.is_empty() => {
                let mut block = String::from("[Indexed Files]\n");
                for path in inputs.files.iter().take(MAX_FILE_ITEMS) {
                    block.push_str("- ");
                    block.push_str(path);
                    block.push('\n');
                }
                sections.push(truncate_chars(&block, MAX_CONTEXT_SECTION_CHARS));
            }
            _ => {}
        }
    }

    ResolvedContext {
        tags,
        preamble: sections.join("\n\n"),
        wants_screen,
    }
}

/// Composes the final system instruction from base system prompt, local AI Profile, and opt-in
/// local memories.
#[must_use]
pub fn compose_system_prompt(
    custom_system_prompt: &str,
    profile: &str,
    memory_enabled: bool,
    memories: &[String],
) -> String {
    let mut parts = Vec::new();
    let base = custom_system_prompt.trim();
    if base.is_empty() {
        parts.push(
            "You are Flash AI, a concise, accurate, local-first assistant built into Flash."
                .to_owned(),
        );
    } else {
        parts.push(base.to_owned());
    }
    if !profile.trim().is_empty() {
        parts.push(format!("[User Profile]\n{}", profile.trim()));
    }
    if memory_enabled && !memories.is_empty() {
        let mut mem_block = String::from("[Saved Local Memories]\n");
        for item in memories.iter().take(25) {
            mem_block.push_str("- ");
            mem_block.push_str(item.trim());
            mem_block.push('\n');
        }
        parts.push(mem_block);
    }
    parts.join("\n\n")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}
