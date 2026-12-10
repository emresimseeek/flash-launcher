//! Snippet placeholder parser and renderer.
//!
//! Parses Raycast-compatible `{name [key=value ...] [| modifier ...]}` placeholders, leaving
//! unrecognized or invalid placeholders literal. Called at view build (to mark template snippets)
//! and by `Core::snippet_render` off the key thread.

use std::sync::Arc;
use std::time::Instant;

use flash_search::{paste_facts, pastes};
use percent_encoding::utf8_percent_encode;
use tracing::debug;

use super::check_text;
use super::date::{
    DateOffset, DateWords, LocalDateTime, MAX_UTC_OFFSET_S, format_date, is_valid_pattern,
};
use crate::abi::ExpandMode;
use crate::devtools::random::RandomStream;
use crate::devtools::url::UNRESERVED_ENCODE_SET;
use crate::devtools::uuid::{UuidCase, generate_v4};
use crate::error::Error;
use crate::plugins::clipboard;
use crate::plugins::text::transforms::{lower, trim_whitespace, upper};

/// Longest `{...}` candidate scanned from a `{`: covers a 256-byte snippet name plus syntax and
/// keeps scanning linear.
pub const MAX_PLACEHOLDER_BYTES: usize = 512;
/// Highest `{clipboard offset=N}` index: stays inside the RAM mirror and bounds look-back.
pub const MAX_CLIPBOARD_OFFSET: usize = 99;
/// Maximum Unicode scalars allowed after `{cursor}`: bounds synthetic Left Arrow presses to the
/// Mac typing cap.
pub const MAX_CURSOR_TAIL_SCALARS: usize = 2000;
/// Maximum UTF-8 bytes a rendered snippet may produce: one largest clip inside one largest snippet.
pub const MAX_RENDERED_BYTES: usize = clipboard::MAX_TEXT_BYTES + super::MAX_TEXT_BYTES;
/// Maximum distinct `{argument}` placeholders per snippet or quicklink.
pub const MAX_ARGUMENTS: usize = 3;
/// Maximum UTF-8 bytes in an argument's `name`.
pub const MAX_ARGUMENT_NAME_BYTES: usize = 32;
/// Minimum choices in an argument's `options` list.
pub const MIN_ARGUMENT_OPTIONS: usize = 2;
/// Maximum choices in an argument's `options` list.
pub const MAX_ARGUMENT_OPTIONS: usize = 16;
/// Maximum UTF-8 bytes in a single `options` choice.
pub const MAX_ARGUMENT_OPTION_BYTES: usize = 64;
/// Maximum UTF-8 bytes in a supplied argument value (matches the search query limit).
pub const MAX_ARGUMENT_VALUE_BYTES: usize = 1024;
/// `FlashArgumentRecord.flags` bit: the argument has no default and requires a non-empty value.
pub const ARGUMENT_FLAG_REQUIRED: u32 = 1;

/// One distinct argument declared by a snippet, quicklink, or command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentSpec {
    /// Argument name (`""` for the unnamed `{argument}`).
    pub name: String,
    /// Default value when the argument is optional; empty when required or defaulting to empty.
    pub default_value: String,
    /// Allowed choices for a picker argument; empty for a free-text field.
    pub options: Vec<String>,
    /// True when the argument has no `default` and must be non-empty at render time.
    pub is_required: bool,
}

/// `SnippetRenderRequest.flags` bit: the user's current clipboard is not in history, so
/// `{clipboard}` (offset 0) renders empty and `offset=N` reads history entry `N - 1`.
pub const SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED: u32 = 1;
/// Every known `SNIPPET_RENDER_FLAG_*` bit.
pub const SNIPPET_RENDER_FLAGS_KNOWN: u32 = SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED;

/// Per-call OS facts for rendering a snippet or quicklink template.
#[derive(Debug, Clone, Copy, Default)]
pub struct SnippetRenderRequest<'a> {
    /// `SNIPPET_RENDER_FLAG_*` bits.
    pub flags: u32,
    /// Local time minus UTC in seconds (`-86399..=86399`).
    pub utc_offset_s: i32,
    /// 67 LF-separated locale lines, or empty for built-in English.
    pub date_words: &'a str,
    /// Argument values in [`extract_arguments`] order; `None` keeps `{argument}` literal.
    pub argument_values: Option<&'a [&'a str]>,
}

/// Output of `Core::snippet_render`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedSnippet {
    /// The rendered text to insert or copy.
    pub text: String,
    /// Byte offset into `text` where the caret should end (`text.len()` when none).
    pub cursor_at: u32,
    /// Insertion mode decided from the rendered text (`Type` or `Paste`).
    pub mode: ExpandMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Uppercase,
    Lowercase,
    Trim,
    PercentEncode,
    JsonStringify,
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DateKind {
    Date,
    Time,
    DateTime,
    Day,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Placeholder<'a> {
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
}

struct ParsedPlaceholder<'a> {
    kind: Placeholder<'a>,
    modifiers: Vec<Modifier>,
}

/// Returns `true` when `text` contains at least one valid placeholder (excluding `{argument}`).
#[cfg(test)]
#[must_use]
pub(crate) fn has_valid_placeholder(text: &str, snippet_exists: impl Fn(&str) -> bool) -> bool {
    has_valid_placeholder_with_args(text, false, snippet_exists)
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
fn parse_candidate(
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

fn resolve_arguments(
    specs: &[ArgumentSpec],
    values: Option<&[&str]>,
) -> Result<Option<Vec<(String, String)>>, Error> {
    let Some(values) = values else {
        return Ok(None);
    };
    if values.len() != specs.len() {
        return Err(Error::InvalidArgument {
            what: "argument count",
        });
    }
    let mut resolved = Vec::with_capacity(specs.len());
    for (spec, &raw) in specs.iter().zip(values) {
        if raw.len() > MAX_ARGUMENT_VALUE_BYTES || raw.chars().any(char::is_control) {
            return Err(Error::InvalidArgument {
                what: "argument value",
            });
        }
        let val = if raw.is_empty() {
            if spec.is_required {
                return Err(Error::InvalidArgument {
                    what: "required argument empty",
                });
            }
            spec.default_value.clone()
        } else {
            if !spec.options.is_empty() && !spec.options.iter().any(|o| o == raw) {
                return Err(Error::InvalidArgument {
                    what: "argument option",
                });
            }
            raw.to_owned()
        };
        resolved.push((spec.name.clone(), val));
    }
    Ok(Some(resolved))
}

#[derive(Default)]
struct RenderCounts {
    date: u32,
    time: u32,
    datetime: u32,
    day: u32,
    clipboard: u32,
    cursor: u32,
    uuid: u32,
    snippet: u32,
}

/// Dependencies supplied by `Core` to render a snippet template.
pub(crate) struct RenderDeps<'a> {
    pub(crate) now_ms: i64,
    pub(crate) paste_threshold: u32,
    pub(crate) random: &'a RandomStream,
    pub(crate) read_clip: &'a dyn Fn(usize) -> Result<Option<String>, Error>,
    pub(crate) lookup_snippet: &'a dyn Fn(&str) -> Option<Arc<str>>,
}

struct RenderCtx<'a> {
    deps: &'a RenderDeps<'a>,
    words: DateWords<'a>,
    utc_offset_s: i32,
    unrecorded: bool,
    is_link: bool,
    encode_url: bool,
    arguments: Option<Vec<(String, String)>>,
    clip_cache: Vec<(usize, Option<String>)>,
    counts: RenderCounts,
}

impl RenderCtx<'_> {
    fn clip_text(&mut self, offset: usize) -> Result<Option<&str>, Error> {
        let effective = if self.unrecorded {
            if offset == 0 {
                return Ok(None);
            }
            offset - 1
        } else {
            offset
        };
        if let Some(pos) = self.clip_cache.iter().position(|(k, _)| *k == effective) {
            return Ok(self.clip_cache[pos].1.as_deref());
        }
        let fetched = (self.deps.read_clip)(effective)?;
        self.clip_cache.push((effective, fetched));
        Ok(self.clip_cache.last().and_then(|(_, v)| v.as_deref()))
    }
}

/// Validates inputs and renders `text` with `request` and `deps`.
pub(crate) fn render_template(
    text: &str,
    request: &SnippetRenderRequest<'_>,
    deps: &RenderDeps<'_>,
) -> Result<RenderedSnippet, Error> {
    let started = Instant::now();
    let result = render_inner(text, request, deps);
    match &result {
        Ok((rendered, counts)) => {
            let duration_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            debug!(
                target: "flash::snippets",
                date = counts.date,
                time = counts.time,
                datetime = counts.datetime,
                day = counts.day,
                clipboard = counts.clipboard,
                cursor = counts.cursor,
                uuid = counts.uuid,
                snippet = counts.snippet,
                rendered_bytes = rendered.text.len(),
                cursor_set = (rendered.cursor_at as usize) < rendered.text.len(),
                duration_us,
                "snippet rendered"
            );
        }
        Err(err) => {
            debug!(
                target: "flash::snippets",
                error_kind = ?err.kind(),
                "snippet render refused"
            );
        }
    }
    result.map(|(rendered, _)| rendered)
}

fn render_inner(
    text: &str,
    request: &SnippetRenderRequest<'_>,
    deps: &RenderDeps<'_>,
) -> Result<(RenderedSnippet, RenderCounts), Error> {
    check_text(text)?;
    if request.flags & !SNIPPET_RENDER_FLAGS_KNOWN != 0 {
        return Err(Error::InvalidArgument {
            what: "snippet render flags",
        });
    }
    if !(-MAX_UTC_OFFSET_S..=MAX_UTC_OFFSET_S).contains(&request.utc_offset_s) {
        return Err(Error::InvalidArgument {
            what: "snippet render utc_offset_s",
        });
    }
    let words = DateWords::parse(request.date_words)?;
    let specs = extract_arguments(text, false);
    let arguments = resolve_arguments(&specs, request.argument_values)?;
    let mut ctx = RenderCtx {
        deps,
        words,
        utc_offset_s: request.utc_offset_s,
        unrecorded: request.flags & SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED != 0,
        is_link: false,
        encode_url: false,
        arguments,
        clip_cache: Vec::new(),
        counts: RenderCounts::default(),
    };
    let mut out = String::with_capacity(text.len());
    let mut cursor_at: Option<usize> = None;
    render_pass(text, true, &mut ctx, &mut out, &mut cursor_at)?;
    let final_cursor = match cursor_at {
        Some(pos) if out[pos..].chars().count() <= MAX_CURSOR_TAIL_SCALARS => pos,
        _ => out.len(),
    };
    let cursor_at_u32 = u32::try_from(final_cursor).map_err(|_| too_long())?;
    let mode = if pastes(paste_facts(&out), deps.paste_threshold) {
        ExpandMode::Paste
    } else {
        ExpandMode::Type
    };
    Ok((
        RenderedSnippet {
            text: out,
            cursor_at: cursor_at_u32,
            mode,
        },
        ctx.counts,
    ))
}

/// Validates inputs and renders a quicklink template in link mode. When `is_url` is true, every
/// placeholder's result (after its modifiers) is percent-encoded unless its last modifier is `raw`.
pub(crate) fn render_link(
    text: &str,
    request: &SnippetRenderRequest<'_>,
    deps: &RenderDeps<'_>,
    is_url: bool,
) -> Result<String, Error> {
    if request.flags & !SNIPPET_RENDER_FLAGS_KNOWN != 0 {
        return Err(Error::InvalidArgument {
            what: "snippet render flags",
        });
    }
    if !(-MAX_UTC_OFFSET_S..=MAX_UTC_OFFSET_S).contains(&request.utc_offset_s) {
        return Err(Error::InvalidArgument {
            what: "snippet render utc_offset_s",
        });
    }
    let words = DateWords::parse(request.date_words)?;
    let specs = extract_arguments(text, true);
    let arguments = resolve_arguments(&specs, request.argument_values)?;
    let mut ctx = RenderCtx {
        deps,
        words,
        utc_offset_s: request.utc_offset_s,
        unrecorded: request.flags & SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED != 0,
        is_link: true,
        encode_url: is_url,
        arguments,
        clip_cache: Vec::new(),
        counts: RenderCounts::default(),
    };
    let mut out = String::with_capacity(text.len());
    let mut ignored_cursor = None;
    render_pass(text, true, &mut ctx, &mut out, &mut ignored_cursor)?;
    Ok(out)
}

fn render_pass(
    text: &str,
    allow_outer_only: bool,
    ctx: &mut RenderCtx<'_>,
    out: &mut String,
    cursor_at: &mut Option<usize>,
) -> Result<(), Error> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = bytes[i..].iter().position(|&b| b == b'{') else {
            push_bounded(out, &text[i..])?;
            break;
        };
        let start = i + rel;
        push_bounded(out, &text[i..start])?;
        if let Some((end, parsed)) = parse_candidate(text, start, ctx.is_link && allow_outer_only)
            && let Some(value) =
                eval_placeholder(&parsed, allow_outer_only, ctx, out.len(), cursor_at)?
        {
            push_bounded(out, &value)?;
            i = end;
            continue;
        }
        push_bounded(out, "{")?;
        i = start + 1;
    }
    Ok(())
}

/// Evaluates one parsed placeholder. Returns `Ok(None)` when runtime facts (such as a missing
/// snippet name, a nested `{snippet}`, or a date outside years 1..=9999) make the placeholder
/// invalid so it stays literal.
fn eval_placeholder(
    parsed: &ParsedPlaceholder<'_>,
    allow_outer_only: bool,
    ctx: &mut RenderCtx<'_>,
    current_out_len: usize,
    cursor_at: &mut Option<usize>,
) -> Result<Option<String>, Error> {
    let raw = match &parsed.kind {
        Placeholder::Cursor => {
            if ctx.is_link {
                return Ok(None);
            }
            ctx.counts.cursor = ctx.counts.cursor.saturating_add(1);
            if allow_outer_only && cursor_at.is_none() {
                *cursor_at = Some(current_out_len);
            }
            return Ok(Some(String::new()));
        }
        Placeholder::Argument { name, .. } => {
            if !allow_outer_only {
                return Ok(None);
            }
            let Some(args) = &ctx.arguments else {
                return Ok(None);
            };
            let Some((_, val)) = args.iter().find(|(n, _)| n == name) else {
                return Ok(None);
            };
            val.clone()
        }
        Placeholder::Query => {
            if !ctx.is_link || !allow_outer_only {
                return Ok(None);
            }
            let Some(args) = &ctx.arguments else {
                return Ok(None);
            };
            let Some((_, val)) = args.iter().find(|(n, _)| n == "query") else {
                return Ok(None);
            };
            val.clone()
        }
        Placeholder::Clipboard { offset } => {
            ctx.counts.clipboard = ctx.counts.clipboard.saturating_add(1);
            ctx.clip_text(*offset)?.unwrap_or("").to_owned()
        }
        Placeholder::Date {
            kind,
            format,
            offset,
        } => {
            let Some(dt) = LocalDateTime::from_utc_ms(ctx.deps.now_ms, ctx.utc_offset_s, *offset)
            else {
                return Ok(None);
            };
            let pattern = format.unwrap_or(match kind {
                DateKind::Date => ctx.words.date_pattern,
                DateKind::Time => ctx.words.time_pattern,
                DateKind::DateTime => ctx.words.datetime_pattern,
                DateKind::Day => "EEEE",
            });
            match kind {
                DateKind::Date => ctx.counts.date = ctx.counts.date.saturating_add(1),
                DateKind::Time => ctx.counts.time = ctx.counts.time.saturating_add(1),
                DateKind::DateTime => ctx.counts.datetime = ctx.counts.datetime.saturating_add(1),
                DateKind::Day => ctx.counts.day = ctx.counts.day.saturating_add(1),
            }
            let mut buf = String::new();
            format_date(pattern, &dt, &ctx.words, &mut buf);
            buf
        }
        Placeholder::Uuid => {
            ctx.counts.uuid = ctx.counts.uuid.saturating_add(1);
            let mut reader = ctx.deps.random.made_reader();
            let mut buf = String::with_capacity(36);
            generate_v4(&mut reader, UuidCase::Upper, &mut buf);
            buf
        }
        Placeholder::Snippet { name } => {
            if !allow_outer_only {
                return Ok(None);
            }
            let Some(sub) = (ctx.deps.lookup_snippet)(name) else {
                return Ok(None);
            };
            ctx.counts.snippet = ctx.counts.snippet.saturating_add(1);
            let mut sub_out = String::with_capacity(sub.len());
            let mut ignored_cursor = None;
            render_pass(&sub, false, ctx, &mut sub_out, &mut ignored_cursor)?;
            sub_out
        }
    };
    let mut value = apply_modifiers(raw, &parsed.modifiers)?;
    if ctx.is_link
        && allow_outer_only
        && ctx.encode_url
        && parsed.modifiers.last() != Some(&Modifier::Raw)
    {
        let mut encoded = String::with_capacity(value.len());
        for piece in utf8_percent_encode(&value, UNRESERVED_ENCODE_SET) {
            push_bounded(&mut encoded, piece)?;
        }
        value = encoded;
    }
    Ok(Some(value))
}

fn apply_modifiers(mut value: String, modifiers: &[Modifier]) -> Result<String, Error> {
    for &modifier in modifiers {
        value = match modifier {
            Modifier::Uppercase => {
                let next = upper(&value);
                check_cap(next.len())?;
                next
            }
            Modifier::Lowercase => {
                let next = lower(&value);
                check_cap(next.len())?;
                next
            }
            Modifier::Trim => trim_whitespace(&value),
            Modifier::PercentEncode => {
                let mut encoded = String::with_capacity(value.len());
                for piece in utf8_percent_encode(&value, UNRESERVED_ENCODE_SET) {
                    push_bounded(&mut encoded, piece)?;
                }
                encoded
            }
            Modifier::JsonStringify => {
                let next = serde_json::to_string(&value).map_err(|_| Error::Internal {
                    message: "json string serialization failed".to_owned(),
                })?;
                check_cap(next.len())?;
                next
            }
            Modifier::Raw => value,
        };
    }
    Ok(value)
}

fn push_bounded(out: &mut String, piece: &str) -> Result<(), Error> {
    if out.len().saturating_add(piece.len()) > MAX_RENDERED_BYTES {
        return Err(too_long());
    }
    out.push_str(piece);
    Ok(())
}

fn check_cap(len: usize) -> Result<(), Error> {
    if len > MAX_RENDERED_BYTES {
        return Err(too_long());
    }
    Ok(())
}

const fn too_long() -> Error {
    Error::InvalidArgument {
        what: "rendered snippet too long",
    }
}
