//! Zero-allocation parser and RFC 3986 `{query}` expander for `!bang` syntax.

use percent_encoding::utf8_percent_encode;

use crate::devtools::url::UNRESERVED_ENCODE_SET;
use crate::plugins::quicklinks::PLACEHOLDER;

/// Maximum byte length of a bang trigger token (excluding leading `!`).
pub(super) const MAX_TRIGGER_BYTES: usize = 32;

/// Parsed form of a root query referencing a `!bang`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParsedBang<'a> {
    /// Lone `!` or `<query> !`: autocomplete popular/custom bangs.
    Browse { query: &'a str },
    /// `!<prefix>` with no argument yet: autocomplete triggers starting with `prefix`.
    Prefix { prefix: &'a str },
    /// `!<trigger> <query>` or `<query> !<trigger>`: resolved trigger and search query.
    Exact { trigger: &'a str, query: &'a str },
}

/// Valid bang triggers contain ASCII letters, digits, `-`, or `_` (never whitespace or `!`).
#[must_use]
pub(super) fn is_valid_trigger(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= MAX_TRIGGER_BYTES
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Parses prefix (`!gh rustlings`, `!g`, `!`) or suffix (`rustlings !gh`, `rust !`) syntax.
///
/// Allocates nothing and returns `None` immediately when `raw` contains no `'!'` byte or when `'!'`
/// is only attached to prose words (`"hello!"`).
#[must_use]
pub(super) fn parse_bang_query(raw: &str) -> Option<ParsedBang<'_>> {
    if !raw.as_bytes().contains(&b'!') {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed == "!" {
        return Some(ParsedBang::Browse { query: "" });
    }
    if let Some(after_bang) = trimmed.strip_prefix('!') {
        let Some(ws) = after_bang.find(char::is_whitespace) else {
            return is_valid_trigger(after_bang)
                .then_some(ParsedBang::Prefix { prefix: after_bang });
        };
        let trigger = &after_bang[..ws];
        let query = after_bang[ws..].trim_start();
        if !is_valid_trigger(trigger) {
            return None;
        }
        return Some(if query.is_empty() {
            ParsedBang::Prefix { prefix: trigger }
        } else {
            ParsedBang::Exact { trigger, query }
        });
    }
    let ws = trimmed.rfind(char::is_whitespace)?;
    let head = trimmed[..ws].trim_end();
    let tail = trimmed[ws..].trim_start();
    if head.is_empty() {
        return None;
    }
    if tail == "!" {
        return Some(ParsedBang::Browse { query: head });
    }
    let trigger = tail.strip_prefix('!')?;
    is_valid_trigger(trigger).then_some(ParsedBang::Exact {
        trigger,
        query: head,
    })
}

/// Case-insensitive ASCII prefix match (`needle` against sorted lowercase ASCII `haystack`).
#[must_use]
pub(super) fn starts_with_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    haystack
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle))
}

/// Case-insensitive ASCII equality.
#[must_use]
pub(super) fn eq_ignore_ascii_case(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Expands every `{query}` in `template` using RFC 3986 unreserved percent-encoding into `out`.
pub(super) fn expand_url_into(template: &str, query: &str, out: &mut String) {
    let mut rest = template;
    while let Some(pos) = rest.find(PLACEHOLDER) {
        out.push_str(&rest[..pos]);
        for piece in utf8_percent_encode(query, UNRESERVED_ENCODE_SET) {
            out.push_str(piece);
        }
        rest = &rest[pos + PLACEHOLDER.len()..];
    }
    out.push_str(rest);
}
