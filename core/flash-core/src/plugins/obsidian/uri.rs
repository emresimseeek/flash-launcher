//! Obsidian URI builders (`obsidian://open`, `obsidian://daily`, `obsidian://new`).
//!
//! Percent-encodes every query parameter value with `/` as `%2F` and space as `%20`, as
//! required by Obsidian's URI specification.

use std::fmt::Write as _;

/// Percent-encodes a single Obsidian URI query parameter value.
///
/// Keeps only unreserved RFC 3986 characters (`A-Z`, `a-z`, `0-9`, `-`, `.`, `_`, `~`).
/// Forward slashes become `%2F` and spaces become `%20`.
#[must_use]
pub fn encode_uri_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Builds `obsidian://open?vault=<id>&file=<relative path>`.
#[must_use]
pub fn open_note_uri(vault_id: &str, rel_path: &str) -> String {
    format!(
        "obsidian://open?vault={}&file={}",
        encode_uri_value(vault_id),
        encode_uri_value(rel_path)
    )
}

/// Builds `obsidian://open?vault=<id>`.
#[must_use]
pub fn open_vault_uri(vault_id: &str) -> String {
    format!("obsidian://open?vault={}", encode_uri_value(vault_id))
}

/// Builds `obsidian://daily?vault=<id>`.
#[must_use]
pub fn daily_note_uri(vault_id: &str) -> String {
    format!("obsidian://daily?vault={}", encode_uri_value(vault_id))
}

/// Builds `obsidian://new?vault=<id>&name=<text>`.
#[must_use]
pub fn create_note_uri(vault_id: &str, name: &str) -> String {
    format!(
        "obsidian://new?vault={}&name={}",
        encode_uri_value(vault_id),
        encode_uri_value(name)
    )
}

#[cfg(test)]
mod tests {
    use super::{create_note_uri, daily_note_uri, open_note_uri, open_vault_uri};

    #[test]
    fn obsidian_urls_encode_slash_and_space() {
        assert_eq!(
            open_note_uri("v1", "Projects/My Note.md"),
            "obsidian://open?vault=v1&file=Projects%2FMy%20Note.md"
        );
        assert_eq!(open_vault_uri("v 1"), "obsidian://open?vault=v%201");
        assert_eq!(daily_note_uri("v1"), "obsidian://daily?vault=v1");
        assert_eq!(
            create_note_uri("v1", "2026/Meeting Notes"),
            "obsidian://new?vault=v1&name=2026%2FMeeting%20Notes"
        );
    }
}
