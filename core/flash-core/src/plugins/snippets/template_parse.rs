//! Placeholder AST, parser, and argument extraction for snippet and quicklink templates.
//!
//! Parses dynamic `{name [key=value ...] [| modifier ...]}` placeholders, leaving unrecognized
//! or invalid placeholders literal.

use super::date::{DateOffset, is_valid_pattern};
use super::template::{
    ArgumentSpec, BrowserTabField, MAX_ARGUMENT_NAME_BYTES, MAX_ARGUMENT_OPTION_BYTES,
    MAX_ARGUMENT_OPTIONS, MAX_ARGUMENT_VALUE_BYTES, MAX_ARGUMENTS, MAX_CLIPBOARD_OFFSET,
    MAX_PLACEHOLDER_BYTES, MIN_ARGUMENT_OPTIONS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Modifier {
    Uppercase,
    Lowercase,
    Trim,
    PercentEncode,
    JsonStringify,
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DateKind {
    Date,
    Time,
    DateTime,
    Day,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Placeholder<'a> {
    Clipboard {
        offset: usize,
    },
    Cursor,
    Date {
        kind: DateKind,
        format: Option<&'a str>,
        offset: DateOffset,
    },
    Uuid,
    Snippet {
        name: &'a str,
    },
    Argument {
        name: &'a str,
        default_value: Option<&'a str>,
        options: Vec<&'a str>,
    },
    Query,
    BrowserTab {
        field: BrowserTabField,
    },
}

pub(super) struct ParsedPlaceholder<'a> {
    pub(super) kind: Placeholder<'a>,
    pub(super) modifiers: Vec<Modifier>,
}

/// Returns `true` when `text` contains at least one valid snippet placeholder, optionally counting
/// `{argument}` placeholders when `allow_arguments` is true.
#[must_use]
pub(crate) fn has_valid_placeholder_with_args(
    text: &str,
    allow_arguments: bool,
    snippet_exists: impl Fn(&str) -> bool,
) -> bool {
    if !text.as_bytes().contains(&b'{') {
        return false;
    }
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = bytes[i..].iter().position(|&b| b == b'{') else {
            return false;
        };
        let start = i + rel;
        if let Some((_, parsed)) = parse_candidate(text, start, false) {
            let valid = match parsed.kind {
                Placeholder::Snippet { name } => snippet_exists(name),
                Placeholder::Argument { .. } => allow_arguments,
                Placeholder::Query => false,
                _ => true,
            };
            if valid {
                return true;
            }
        }
        i = start + 1;
    }
    false
}

/// Returns `true` when a quicklink `url_template` contains any valid link-mode placeholder other
/// than bare `{query}` (without modifiers), so it needs `OPEN_QUICKLINK` rendering.
#[must_use]
pub(crate) fn has_extended_link_placeholder(
    text: &str,
    snippet_exists: impl Fn(&str) -> bool,
) -> bool {
    if !text.as_bytes().contains(&b'{') {
        return false;
    }
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = bytes[i..].iter().position(|&b| b == b'{') else {
            return false;
        };
        let start = i + rel;
        if let Some((_, parsed)) = parse_candidate(text, start, true) {
            let extended = match parsed.kind {
                Placeholder::Query => !parsed.modifiers.is_empty(),
                Placeholder::Cursor => false,
                Placeholder::Snippet { name } => snippet_exists(name),
                _ => true,
            };
            if extended {
                return true;
            }
        }
        i = start + 1;
    }
    false
}

/// Returns `true` when `text` contains at least one valid `{argument ...}` placeholder.
#[must_use]
pub(crate) fn has_explicit_argument(text: &str) -> bool {
    if !text.as_bytes().contains(&b'{') {
        return false;
    }
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = bytes[i..].iter().position(|&b| b == b'{') else {
            return false;
        };
        let start = i + rel;
        if let Some((_, parsed)) = parse_candidate(text, start, false)
            && matches!(parsed.kind, Placeholder::Argument { .. })
        {
            return true;
        }
        i = start + 1;
    }
    false
}

/// Extracts up to [`MAX_ARGUMENTS`] distinct arguments from `text` in first-occurrence order.
/// When `is_link` is true, `{query}` is treated as an optional argument named `"query"`.
#[must_use]
pub fn extract_arguments(text: &str, is_link: bool) -> Vec<ArgumentSpec> {
    if !text.as_bytes().contains(&b'{') {
        return Vec::new();
    }
    let mut specs: Vec<ArgumentSpec> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = bytes[i..].iter().position(|&b| b == b'{') else {
            break;
        };
        let start = i + rel;
        if let Some((end, parsed)) = parse_candidate(text, start, is_link) {
            match parsed.kind {
                Placeholder::Argument {
                    name,
                    default_value,
                    options,
                } => {
                    if !specs.iter().any(|s| s.name == name) && specs.len() < MAX_ARGUMENTS {
                        specs.push(ArgumentSpec {
                            name: name.to_owned(),
                            default_value: default_value.unwrap_or("").to_owned(),
                            options: options.into_iter().map(str::to_owned).collect(),
                            is_required: default_value.is_none(),
                        });
                    }
                    i = end;
                    continue;
                }
                Placeholder::Query if is_link => {
                    if !specs.iter().any(|s| s.name == "query") && specs.len() < MAX_ARGUMENTS {
                        specs.push(ArgumentSpec {
                            name: "query".to_owned(),
                            default_value: String::new(),
                            options: Vec::new(),
                            is_required: false,
                        });
                    }
                    i = end;
                    continue;
                }
                _ => {}
            }
        }
        i = start + 1;
    }
    specs
}

/// Searches for the first `}` within [`MAX_PLACEHOLDER_BYTES`] of `start` and parses `{...}`.
pub(super) fn parse_candidate(
    text: &str,
    start: usize,
    is_link: bool,
) -> Option<(usize, ParsedPlaceholder<'_>)> {
    let bytes = text.as_bytes();
    let max_end = bytes.len().min(start + MAX_PLACEHOLDER_BYTES);
    let rel_close = bytes[start + 1..max_end].iter().position(|&b| b == b'}')?;
    let close = start + 1 + rel_close;
    let inner = &text[start + 1..close];
    let parsed = parse_inner(inner, is_link)?;
    Some((close + 1, parsed))
}

fn parse_inner(inner: &str, is_link: bool) -> Option<ParsedPlaceholder<'_>> {
    if inner.is_empty() {
        return None;
    }
    let (name, rest) = split_token(inner);
    let (raw_options, mods_part) = split_options_and_modifiers(rest)?;
    // Spaces before `|` are allowed; trailing spaces directly before `}` are not.
    let options_part = if mods_part.is_some() {
        raw_options.trim_end_matches(' ')
    } else {
        raw_options
    };
    let modifiers = parse_modifiers(mods_part)?;
    let kind = match name {
        "clipboard" => parse_clipboard(options_part)?,
        "cursor" => {
            if !options_part.is_empty() || !modifiers.is_empty() {
                return None;
            }
            Placeholder::Cursor
        }
        "uuid" => {
            if !options_part.is_empty() {
                return None;
            }
            Placeholder::Uuid
        }
        "date" => parse_date(DateKind::Date, options_part)?,
        "time" => parse_date(DateKind::Time, options_part)?,
        "datetime" => parse_date(DateKind::DateTime, options_part)?,
        "day" => parse_date(DateKind::Day, options_part)?,
        "snippet" => parse_snippet(options_part)?,
        "argument" => parse_argument(options_part)?,
        "browser-tab" => parse_browser_tab(None, options_part)?,
        "browser-tab:url" => parse_browser_tab(Some(BrowserTabField::Url), options_part)?,
        "browser-tab:title" => parse_browser_tab(Some(BrowserTabField::Title), options_part)?,
        "browser-tab:markdown" => parse_browser_tab(Some(BrowserTabField::Markdown), options_part)?,
        "query" if is_link => {
            if !options_part.is_empty() {
                return None;
            }
            Placeholder::Query
        }
        _ => return None,
    };
    Some(ParsedPlaceholder { kind, modifiers })
}

fn split_token(s: &str) -> (&str, &str) {
    let end = s
        .bytes()
        .position(|b| matches!(b, b' ' | b'|'))
        .unwrap_or(s.len());
    (&s[..end], &s[end..])
}

/// Splits the remainder after the placeholder name into `(options, modifiers)` while respecting
/// double-quoted option values that may contain `|`.
fn split_options_and_modifiers(rest: &str) -> Option<(&str, Option<&str>)> {
    let bytes = rest.as_bytes();
    let mut in_quotes = false;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if b == b'|' && !in_quotes {
            let opts = &rest[..i];
            let mods = &rest[i + 1..];
            return Some((opts, Some(mods)));
        }
    }
    if in_quotes {
        return None;
    }
    Some((rest, None))
}

fn parse_modifiers(part: Option<&str>) -> Option<Vec<Modifier>> {
    let Some(part) = part else {
        return Some(Vec::new());
    };
    let mut mods = Vec::new();
    let mut segments = part.split('|').peekable();
    while let Some(seg) = segments.next() {
        let is_last = segments.peek().is_none();
        let trimmed_start = seg.trim_start_matches(' ');
        // Spaces (U+0020) are allowed around `|`, not trailing before `}`.
        let name = if is_last {
            trimmed_start
        } else {
            trimmed_start.trim_end_matches(' ')
        };
        let m = match name {
            "uppercase" => Modifier::Uppercase,
            "lowercase" => Modifier::Lowercase,
            "trim" => Modifier::Trim,
            "percent-encode" => Modifier::PercentEncode,
            "json-stringify" => Modifier::JsonStringify,
            "raw" => Modifier::Raw,
            _ => return None,
        };
        mods.push(m);
    }
    if mods.is_empty() {
        return None;
    }
    Some(mods)
}

/// Parses space-separated `key=value` options, yielding each `(key, value)`.
fn parse_options<'a>(
    raw: &'a str,
    mut on_opt: impl FnMut(&'a str, &'a str) -> Option<()>,
) -> Option<()> {
    if raw.is_empty() {
        return Some(());
    }
    // At least one space must separate the placeholder name from its first option.
    if !raw.starts_with(' ') {
        return None;
    }
    let mut rest = raw;
    while !rest.is_empty() {
        let after_spaces = rest.trim_start_matches(' ');
        if after_spaces.is_empty() || after_spaces.len() == rest.len() {
            return None;
        }
        let eq = after_spaces.find('=')?;
        let key = &after_spaces[..eq];
        if key.is_empty() || key.bytes().any(|b| matches!(b, b' ' | b'"' | b'|')) {
            return None;
        }
        let val_start = &after_spaces[eq + 1..];
        let (val, next) = if let Some(quoted) = val_start.strip_prefix('"') {
            let close = quoted.find('"')?;
            let v = &quoted[..close];
            if v.chars().any(char::is_control) {
                return None;
            }
            let after = &quoted[close + 1..];
            if !after.is_empty() && !after.starts_with(' ') {
                return None;
            }
            (v, after)
        } else {
            let end = val_start
                .bytes()
                .position(|b| b == b' ')
                .unwrap_or(val_start.len());
            let v = &val_start[..end];
            if v.is_empty()
                || v.bytes().any(|b| matches!(b, b'"' | b'|' | b'}'))
                || v.chars().any(char::is_control)
            {
                return None;
            }
            (v, &val_start[end..])
        };
        on_opt(key, val)?;
        rest = next;
    }
    Some(())
}

fn parse_clipboard(options_part: &str) -> Option<Placeholder<'_>> {
    let mut offset: Option<usize> = None;
    parse_options(options_part, |key, val| {
        if key != "offset" || offset.is_some() {
            return None;
        }
        if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: usize = val.parse().ok()?;
        if n > MAX_CLIPBOARD_OFFSET {
            return None;
        }
        offset = Some(n);
        Some(())
    })?;
    Some(Placeholder::Clipboard {
        offset: offset.unwrap_or(0),
    })
}

fn parse_date(kind: DateKind, options_part: &str) -> Option<Placeholder<'_>> {
    let mut format: Option<&str> = None;
    let mut offset: Option<DateOffset> = None;
    parse_options(options_part, |key, val| match key {
        "format" if format.is_none() => {
            if val.is_empty() || !is_valid_pattern(val) {
                return None;
            }
            format = Some(val);
            Some(())
        }
        "offset" if offset.is_none() => {
            offset = Some(DateOffset::parse(val)?);
            Some(())
        }
        _ => None,
    })?;
    Some(Placeholder::Date {
        kind,
        format,
        offset: offset.unwrap_or_default(),
    })
}

fn parse_snippet(options_part: &str) -> Option<Placeholder<'_>> {
    let mut name: Option<&str> = None;
    parse_options(options_part, |key, val| {
        if key != "name" || name.is_some() {
            return None;
        }
        name = Some(val);
        Some(())
    })?;
    let name = name?;
    if name.is_empty() {
        return None;
    }
    Some(Placeholder::Snippet { name })
}

fn parse_browser_tab(
    explicit: Option<BrowserTabField>,
    options_part: &str,
) -> Option<Placeholder<'_>> {
    if let Some(field) = explicit {
        if !options_part.is_empty() {
            return None;
        }
        return Some(Placeholder::BrowserTab { field });
    }
    let mut field: Option<BrowserTabField> = None;
    parse_options(options_part, |key, val| {
        if key != "format" || field.is_some() {
            return None;
        }
        field = match val {
            "url" => Some(BrowserTabField::Url),
            "title" => Some(BrowserTabField::Title),
            "markdown" => Some(BrowserTabField::Markdown),
            _ => return None,
        };
        Some(())
    })?;
    Some(Placeholder::BrowserTab {
        field: field.unwrap_or(BrowserTabField::Url),
    })
}

fn parse_argument(options_part: &str) -> Option<Placeholder<'_>> {
    let mut name: Option<&str> = None;
    let mut default_value: Option<&str> = None;
    let mut raw_options: Option<&str> = None;
    parse_options(options_part, |key, val| match key {
        "name" if name.is_none() => {
            if val.is_empty()
                || val.len() > MAX_ARGUMENT_NAME_BYTES
                || val.chars().any(char::is_control)
            {
                return None;
            }
            name = Some(val);
            Some(())
        }
        "default" if default_value.is_none() => {
            if val.len() > MAX_ARGUMENT_VALUE_BYTES || val.chars().any(char::is_control) {
                return None;
            }
            default_value = Some(val);
            Some(())
        }
        "options" if raw_options.is_none() => {
            raw_options = Some(val);
            Some(())
        }
        _ => None,
    })?;
    let mut options: Vec<&str> = Vec::new();
    if let Some(raw) = raw_options {
        for piece in raw.split(',') {
            let trimmed = piece.trim();
            if trimmed.is_empty()
                || trimmed.len() > MAX_ARGUMENT_OPTION_BYTES
                || trimmed.chars().any(char::is_control)
            {
                return None;
            }
            options.push(trimmed);
        }
        if !(MIN_ARGUMENT_OPTIONS..=MAX_ARGUMENT_OPTIONS).contains(&options.len()) {
            return None;
        }
        if let Some(def) = default_value
            && !options.contains(&def)
        {
            return None;
        }
    }
    Some(Placeholder::Argument {
        name: name.unwrap_or(""),
        default_value,
        options,
    })
}
