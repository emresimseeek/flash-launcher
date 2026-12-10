//! Tolerant parser for `/usr/bin/shortcuts list --show-identifiers` output.

use std::collections::HashSet;

use crate::abi::MAX_APP_STRING_BYTES;

/// Maximum number of Apple Shortcuts kept in the root view.
pub const MAX_APPLE_SHORTCUTS: usize = 5000;

/// One parsed Apple Shortcut entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutEntry {
    /// Stable UUID printed by `shortcuts list --show-identifiers`.
    pub id: String,
    /// Display title before ` (UUID)`.
    pub name: String,
}

/// Output of [`parse_list`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedShortcuts {
    /// Accepted entries in input order, at most [`MAX_APPLE_SHORTCUTS`].
    pub items: Vec<ShortcutEntry>,
    /// True when the input had at least one non-empty line.
    pub had_non_empty_lines: bool,
    /// Lines skipped for invalid UTF-8, bad format, oversized name, or duplicate id.
    pub skipped: usize,
    /// Valid entries dropped after [`MAX_APPLE_SHORTCUTS`].
    pub overflow: usize,
}

/// Parses raw bytes from `shortcuts list --show-identifiers`.
#[must_use]
pub fn parse_list(bytes: &[u8]) -> ParsedShortcuts {
    let mut out = ParsedShortcuts::default();
    let mut seen = HashSet::new();

    for raw_line in bytes.split(|&b| b == b'\n') {
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        out.had_non_empty_lines = true;
        let Ok(text) = std::str::from_utf8(line) else {
            out.skipped += 1;
            continue;
        };
        let Some((name, id)) = parse_line(text) else {
            out.skipped += 1;
            continue;
        };
        if name.is_empty() || name.len() > MAX_APP_STRING_BYTES {
            out.skipped += 1;
            continue;
        }
        if !seen.insert(id.to_ascii_uppercase()) {
            out.skipped += 1;
            continue;
        }
        if out.items.len() >= MAX_APPLE_SHORTCUTS {
            out.overflow += 1;
            continue;
        }
        out.items.push(ShortcutEntry {
            id: id.to_owned(),
            name: name.to_owned(),
        });
    }
    out
}

fn parse_line(line: &str) -> Option<(&str, &str)> {
    // Format: `<name> (<8-4-4-4-12 hex>)`
    const UUID_LEN: usize = 36;
    const SUFFIX_LEN: usize = UUID_LEN + 3; // " (" + UUID + ")"

    if line.len() <= SUFFIX_LEN || !line.ends_with(')') {
        return None;
    }
    let split_at = line.len() - SUFFIX_LEN;
    if !line.is_char_boundary(split_at) {
        return None;
    }
    let (prefix, suffix) = line.split_at(split_at);
    let inner = suffix.strip_prefix(" (")?.strip_suffix(')')?;
    if !is_uuid(inner) {
        return None;
    }
    Some((prefix.trim(), inner))
}

fn is_uuid(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        let is_dash = matches!(idx, 8 | 13 | 18 | 23);
        if is_dash {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}
