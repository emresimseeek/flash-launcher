//! `@context` tag detection and bounded in-process context assembly for Flash AI.
//!
//! Supported mentions inside any prompt:
//! - `@clipboard` — latest clipboard text
//! - `@selection` — active selected text (or front app input)
//! - `@window` / `@app` — active application name and window title
//! - `@notes` — recent/matching Flash Notes
//! - `@calendar` — upcoming Flash Calendar events (with local start–end times)
//! - `@files` — matching indexed files
//! - `@screen` — marks that a screenshot vision attachment is requested/attached
//! - `@mcp` / `@mcp:<server>` — advertises connected MCP Hub tools

use flash_ai::AiImageAttachment;
use serde::{Deserialize, Serialize};

const MAX_CONTEXT_SECTION_CHARS: usize = 4_000;
const MAX_NOTE_ITEMS: usize = 5;
const MAX_CALENDAR_ITEMS: usize = 8;
const MAX_FILE_ITEMS: usize = 10;

/// Maximum UTF-8 bytes allowed per attached text/file/note payload.
pub const MAX_ATTACHMENT_TEXT_BYTES: usize = 32 * 1024;
/// Maximum number of explicit text/file/note attachments per turn.
pub const MAX_TEXT_ATTACHMENTS: usize = 4;
/// Maximum number of image attachments per turn.
pub const MAX_IMAGE_ATTACHMENTS: usize = 4;
/// Maximum total base64 bytes across image attachments (~8 MB raw decoded).
pub const MAX_TOTAL_IMAGE_BASE64_BYTES: usize = 11 * 1024 * 1024;

/// One explicit attachment passed on `ask` or `chat_send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiAttachmentInput {
    /// Attachment kind: `"file"`, `"note"`, `"image"`, `"selection"`, or `"clipboard"`.
    pub kind: String,
    /// Human-readable label (e.g. filename, note title, or `"Screenshot"`).
    #[serde(default)]
    pub label: String,
    /// Text content or base64 image payload (depending on `kind`).
    #[serde(default, alias = "content_or_base64")]
    pub content: String,
    /// Optional MIME type (e.g. `"image/png"`, `"text/plain"`).
    #[serde(default)]
    pub mime: String,
}

/// Lightweight attachment metadata persisted on `ai_messages.attachments_json` (no large blobs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiAttachmentMeta {
    /// Attachment kind (`"file"`, `"note"`, `"image"`, `"selection"`, or `"clipboard"`).
    pub kind: String,
    /// Display label.
    pub label: String,
    /// Optional MIME type.
    #[serde(default)]
    pub mime: String,
    /// Byte length of the attached content or decoded image payload.
    #[serde(default)]
    pub size_bytes: usize,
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
    /// Active window title (empty if unavailable).
    pub window_title: String,
    /// Recent/matching Flash Notes summaries (`title: snippet`).
    pub notes: Vec<(String, String)>,
    /// Upcoming Flash Calendar events (`date start–end: title`).
    pub calendar_events: Vec<String>,
    /// Matching indexed file paths/names.
    pub files: Vec<String>,
    /// Whether an image attachment (`@screen`) is attached.
    pub has_screen_image: bool,
}

/// Resolved `@context` metadata returned alongside prompts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResolvedContext {
    /// Mention tags found or explicitly requested (e.g. `["@clipboard", "@window", "@mcp"]`).
    pub tags: Vec<String>,
    /// Combined bounded context preamble to inject ahead of the user prompt.
    pub preamble: String,
    /// True when `@screen` was mentioned in the prompt or an image is attached.
    pub wants_screen: bool,
    /// True when `@mcp` or `@mcp:<server>` was mentioned or explicitly attached.
    pub wants_mcp: bool,
    /// Optional server name when `@mcp:<server>` was requested.
    pub mcp_server_filter: Option<String>,
}

/// Extracts known `@context` tags from `prompt` in stable deduplicated order.
///
/// `@app` is normalized to `@window`.
#[must_use]
pub fn detect_context_tags(prompt: &str) -> Vec<&'static str> {
    const KNOWN: [&str; 8] = [
        "@clipboard",
        "@selection",
        "@window",
        "@notes",
        "@calendar",
        "@files",
        "@screen",
        "@mcp",
    ];
    let lower = prompt.to_ascii_lowercase();
    let mut found = Vec::new();
    for tag in KNOWN {
        let matched = match tag {
            "@window" => contains_mention(&lower, "@window") || contains_mention(&lower, "@app"),
            "@mcp" => {
                contains_mention(&lower, "@mcp") || extract_mcp_server_filter(prompt).is_some()
            }
            _ => contains_mention(&lower, tag),
        };
        if matched {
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
#[expect(
    clippy::too_many_lines,
    reason = "assembles every @context mention section in declared order"
)]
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
    let mut mcp_server_filter = extract_mcp_server_filter(prompt);
    for raw in explicit_tags {
        let mut norm = if raw.starts_with('@') {
            raw.to_ascii_lowercase()
        } else {
            format!("@{}", raw.to_ascii_lowercase())
        };
        if norm == "@app" {
            "@window".clone_into(&mut norm);
        }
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
                | "@window"
                | "@notes"
                | "@calendar"
                | "@files"
                | "@screen"
                | "@mcp"
        ) && !tags.contains(&norm)
        {
            tags.push(norm);
        }
    }

    let wants_screen = tags.iter().any(|t| t == "@screen") || inputs.has_screen_image;
    let wants_mcp = tags.iter().any(|t| t == "@mcp") || mcp_server_filter.is_some();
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
            "@window" => {
                if let Some(section) =
                    format_window_section(&inputs.front_app, &inputs.window_title)
                {
                    sections.push(section);
                }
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
        wants_mcp,
        mcp_server_filter,
    }
}

/// Converts explicit user attachments (`file`, `note`, `image`, `selection`, `clipboard`) into a
/// bounded text preamble, multimodal image payloads, and lightweight metadata for DB persistence.
#[must_use]
pub fn build_attachments_preamble(
    attachments: &[AiAttachmentInput],
) -> (String, Vec<AiImageAttachment>, Vec<AiAttachmentMeta>) {
    let mut sections = Vec::new();
    let mut images = Vec::new();
    let mut meta = Vec::new();
    let mut text_count = 0_usize;
    let mut total_image_b64 = 0_usize;

    for att in attachments {
        let kind = att.kind.trim().to_ascii_lowercase();
        let label = truncate_chars(att.label.trim(), 120);
        if kind == "image" {
            let b64 = att.content.trim();
            if b64.is_empty()
                || images.len() >= MAX_IMAGE_ATTACHMENTS
                || total_image_b64.saturating_add(b64.len()) > MAX_TOTAL_IMAGE_BASE64_BYTES
            {
                continue;
            }
            let mime = if att.mime.trim().is_empty() {
                "image/png".to_owned()
            } else {
                att.mime.trim().to_owned()
            };
            total_image_b64 = total_image_b64.saturating_add(b64.len());
            images.push(AiImageAttachment {
                mime_type: mime.clone(),
                base64_data: b64.to_owned(),
            });
            meta.push(AiAttachmentMeta {
                kind,
                label: if label.is_empty() {
                    "Image".into()
                } else {
                    label
                },
                mime,
                size_bytes: (b64.len() / 4).saturating_mul(3),
            });
            continue;
        }

        if text_count >= MAX_TEXT_ATTACHMENTS {
            continue;
        }
        let body = truncate_bytes(att.content.trim(), MAX_ATTACHMENT_TEXT_BYTES);
        if body.is_empty() {
            continue;
        }
        let heading = match kind.as_str() {
            "file" => {
                if label.is_empty() {
                    "[Attached File]".to_owned()
                } else {
                    format!("[Attached File: {label}]")
                }
            }
            "note" => {
                if label.is_empty() {
                    "[Attached Flash Note]".to_owned()
                } else {
                    format!("[Attached Flash Note: {label}]")
                }
            }
            "selection" => {
                if label.is_empty() {
                    "[Selected Text]".to_owned()
                } else {
                    format!("[Selected Text: {label}]")
                }
            }
            "clipboard" => "[Clipboard]".to_owned(),
            _ => continue,
        };
        text_count += 1;
        let size_bytes = body.len();
        sections.push(format!("{heading}\n{body}"));
        meta.push(AiAttachmentMeta {
            kind,
            label,
            mime: att.mime.trim().to_owned(),
            size_bytes,
        });
    }

    (sections.join("\n\n"), images, meta)
}

fn format_window_section(front_app: &str, window_title: &str) -> Option<String> {
    let app = front_app.trim();
    let title = window_title.trim();
    if app.is_empty() && title.is_empty() {
        return None;
    }
    let mut block = String::from("[Active Window]\n");
    if !app.is_empty() {
        block.push_str("App: ");
        block.push_str(&truncate_chars(app, 128));
        block.push('\n');
    }
    if !title.is_empty() {
        block.push_str("Title: ");
        block.push_str(&truncate_chars(title, 256));
        block.push('\n');
    }
    Some(block.trim_end().to_owned())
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

fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}
