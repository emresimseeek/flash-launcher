//! `@context` tag detection and bounded in-process context assembly for Flash AI.
//!
//! Supported mentions inside any prompt:
//! - `@clipboard` — latest clipboard text
//! - `@selection` — active selected text (or front app input)
//! - `@notes` — recent/matching Flash Notes
//! - `@calendar` — upcoming Flash Calendar events
//! - `@files` — matching indexed files
//! - `@screen` — marks that a screenshot vision attachment is requested/attached
//! - `@browser` — active browser tab URL, title, and bounded sanitized Markdown

use serde::Serialize;

const MAX_CONTEXT_SECTION_CHARS: usize = 4000;
const MAX_BROWSER_MARKDOWN_CHARS: usize = 8000;
const MAX_NOTE_ITEMS: usize = 5;
const MAX_CALENDAR_ITEMS: usize = 8;
const MAX_FILE_ITEMS: usize = 10;

/// Active browser tab context passed when `@browser` is requested.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BrowserTabContext {
    /// Browser identifier (`chrome`, `arc`, `firefox`, ...).
    pub browser: String,
    /// Active tab URL.
    pub url: String,
    /// Active tab title.
    pub title: String,
    /// Optional bounded sanitized Markdown content of the active tab.
    pub markdown: Option<String>,
}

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
    /// Active browser tab context when `@browser` is requested.
    pub browser_tab: Option<BrowserTabContext>,
}

/// Resolved `@context` metadata returned alongside prompts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResolvedContext {
    /// Mention tags found or explicitly requested (e.g. `["@clipboard", "@notes", "@mcp"]`).
    pub tags: Vec<String>,
    /// Combined bounded context preamble to inject ahead of the user prompt.
    pub preamble: String,
    /// True when `@screen` was mentioned in the prompt.
    pub wants_screen: bool,
    /// True when `@mcp` or `@mcp:<server>` was mentioned or explicitly attached.
    pub wants_mcp: bool,
    /// Optional server name when `@mcp:<server>` was requested.
    pub mcp_server_filter: Option<String>,
    /// True when `@browser` was mentioned or explicitly attached.
    pub wants_browser: bool,
}

/// Extracts known `@context` tags from `prompt` in stable deduplicated order.
#[must_use]
pub fn detect_context_tags(prompt: &str) -> Vec<&'static str> {
    const KNOWN: [&str; 8] = [
        "@clipboard",
        "@selection",
        "@notes",
        "@calendar",
        "@files",
        "@screen",
        "@mcp",
        "@browser",
    ];
    let lower = prompt.to_ascii_lowercase();
    let mut found = Vec::new();
    for tag in KNOWN {
        if contains_mention(&lower, tag)
            || (tag == "@mcp" && extract_mcp_server_filter(prompt).is_some())
        {
            found.push(tag);
        }
    }
    found
}

/// Extracts an explicit `@mcp:<server>` server filter from a prompt or tag string, if present.
#[must_use]
pub fn extract_mcp_server_filter(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find("@mcp:") {
        let abs = offset + pos;
        let left_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        if left_ok {
            let start = abs + 5;
            let rest = &text[start..];
            let server: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .collect();
            if !server.is_empty() {
                return Some(server);
            }
        }
        offset = abs + 1;
    }
    None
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
#[expect(
    clippy::too_many_lines,
    reason = "assembles every @context mention section in declared order"
)]
pub fn assemble_context(
    prompt: &str,
    explicit_tags: &[String],
    inputs: &AiContextInputs,
) -> ResolvedContext {
    let mut tags: Vec<String> = detect_context_tags(prompt)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut mcp_server_filter = extract_mcp_server_filter(prompt);
    for raw in explicit_tags {
        let norm = if raw.starts_with('@') {
            raw.to_ascii_lowercase()
        } else {
            format!("@{}", raw.to_ascii_lowercase())
        };
        if let Some(srv) = extract_mcp_server_filter(&norm) {
            if mcp_server_filter.is_none() {
                mcp_server_filter = Some(srv);
            }
            if !tags.iter().any(|t| t == "@mcp") {
                tags.push("@mcp".to_owned());
            }
            continue;
        }
        if matches!(
            norm.as_str(),
            "@clipboard"
                | "@selection"
                | "@notes"
                | "@calendar"
                | "@files"
                | "@screen"
                | "@mcp"
                | "@browser"
        ) && !tags.contains(&norm)
        {
            tags.push(norm);
        }
    }

    let wants_screen = tags.iter().any(|t| t == "@screen") || inputs.has_screen_image;
    let wants_mcp = tags.iter().any(|t| t == "@mcp") || mcp_server_filter.is_some();
    let wants_browser = tags.iter().any(|t| t == "@browser");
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
            "@browser" => {
                if let Some(section) = format_browser_tab_section(inputs.browser_tab.as_ref()) {
                    sections.push(section);
                }
            }
            _ => {}
        }
    }

    ResolvedContext {
        tags,
        preamble: sections.join("\n\n"),
        wants_screen,
        wants_mcp,
        mcp_server_filter,
        wants_browser,
    }
}

fn format_browser_tab_section(tab: Option<&BrowserTabContext>) -> Option<String> {
    let tab = tab?;
    if tab.url.trim().is_empty() {
        return None;
    }
    let mut block = if tab.browser.trim().is_empty() {
        String::from("[Active Browser Tab]\n")
    } else {
        format!("[Active Browser Tab ({})]\n", tab.browser.trim())
    };
    if !tab.title.trim().is_empty() {
        block.push_str("Title: ");
        block.push_str(&truncate_chars(tab.title.trim(), 256));
        block.push('\n');
    }
    block.push_str("URL: ");
    block.push_str(&truncate_chars(tab.url.trim(), 1024));
    block.push('\n');
    if let Some(md) = tab.markdown.as_deref().map(str::trim)
        && !md.is_empty()
    {
        block.push_str("\nContent:\n");
        block.push_str(&truncate_chars(md, MAX_BROWSER_MARKDOWN_CHARS));
    }
    Some(block)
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
