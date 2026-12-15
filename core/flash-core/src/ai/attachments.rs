//! Bounded user-selected attachment file reading and replacement text sanitization for Flash AI.
//!
//! Never logs file paths, file contents, or clipboard/replacement text.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use flash_ai::clean_replacement_text;
use flash_plugin_protocol::base64::encode as b64_encode;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;

use super::context::{AiAttachmentInput, MAX_ATTACHMENT_TEXT_BYTES};
use super::types::{require_str, to_json};

const MAX_IMAGE_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Parses optional `attachments` JSON array from `ask` / `chat_send` requests.
pub(super) fn parse_attachments(v: &JsonValue) -> Vec<AiAttachmentInput> {
    v.get("attachments")
        .and_then(|val| serde_json::from_value::<Vec<AiAttachmentInput>>(val.clone()).ok())
        .unwrap_or_default()
}

/// Safely reads one user-chosen file path for an explicit AI attachment (`<= 32 KB` UTF-8 text or
/// `<= 8 MB` image base64). Never logs paths or contents.
pub(super) fn op_read_attachment_file(v: &JsonValue) -> Result<String, Error> {
    let raw_path = require_str(v, "path")?.trim();
    if raw_path.is_empty() || raw_path.contains('\0') {
        return Err(Error::InvalidArgument { what: "path" });
    }
    let path = Path::new(raw_path);
    let meta = std::fs::metadata(path).map_err(|_| Error::NotFound {
        what: "attachment file",
    })?;
    if !meta.is_file() {
        return Err(Error::InvalidArgument {
            what: "path must be a regular file",
        });
    }
    let label = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_owned();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Some(mime) = image_mime_for_ext(&ext) {
        if meta.len() > MAX_IMAGE_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "image file exceeds 8 MB limit",
            });
        }
        let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
        let file = File::open(path).map_err(|_| Error::NotFound {
            what: "attachment file",
        })?;
        file.take(MAX_IMAGE_FILE_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|_| Error::Internal {
                message: "reading image attachment".into(),
            })?;
        if u64::try_from(buf.len()).unwrap_or(u64::MAX) > MAX_IMAGE_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "image file exceeds 8 MB limit",
            });
        }
        let encoded = b64_encode(&buf);
        return to_json(&json!({
            "kind": "image",
            "label": label,
            "mime": mime,
            "size_bytes": buf.len(),
            "truncated": false,
            "content": encoded,
        }));
    }

    let limit = u64::try_from(MAX_ATTACHMENT_TEXT_BYTES).unwrap_or(32 * 1024);
    let mut buf = Vec::new();
    let file = File::open(path).map_err(|_| Error::NotFound {
        what: "attachment file",
    })?;
    file.take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|_| Error::Internal {
            message: "reading text attachment".into(),
        })?;
    let truncated = buf.len() > MAX_ATTACHMENT_TEXT_BYTES;
    if truncated {
        buf.truncate(MAX_ATTACHMENT_TEXT_BYTES);
    }
    // Reject binary files containing NUL bytes.
    if buf.contains(&0) {
        return Err(Error::InvalidArgument {
            what: "binary file is not supported as text attachment",
        });
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    let mime = text_mime_for_ext(&ext);
    to_json(&json!({
        "kind": "file",
        "label": label,
        "mime": mime,
        "size_bytes": text.len(),
        "truncated": truncated,
        "content": text,
    }))
}

/// Cleans an AI replacement reply by stripping accidental surrounding fences or quotes.
pub(super) fn op_clean_replacement(v: &JsonValue) -> Result<String, Error> {
    let raw = require_str(v, "text")?;
    let cleaned = clean_replacement_text(raw);
    to_json(&json!({ "text": cleaned }))
}

fn image_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn text_mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "md" | "markdown" => "text/markdown",
        "json" => "application/json",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "yaml" | "yml" => "text/yaml",
        "toml" => "application/toml",
        _ => "text/plain",
    }
}
