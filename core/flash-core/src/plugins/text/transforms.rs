//! Text transforms and bounded previews for the text scope.

#[cfg(test)]
use std::cell::Cell;

use unicode_normalization::char::is_combining_mark;

use super::title_form::{is_cased_letter, push_title_form, title_form};

/// Maximum characters shown in a text action's one-line preview: fills the launcher row width
/// without building full transforms on large inputs.
pub(crate) const PREVIEW_MAX_CHARS: usize = 120;

#[cfg(test)]
thread_local! {
    static PREVIEW_OUTPUT_CHARS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_preview_char_count() {
    PREVIEW_OUTPUT_CHARS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn preview_char_count() -> usize {
    PREVIEW_OUTPUT_CHARS.with(Cell::get)
}

/// Bounded preview buffer that stops after `limit + 1` output chars so previews never allocate or
/// transform past the cut.
pub(crate) struct PreviewBuf {
    out: String,
    count: usize,
    limit: usize,
    truncated: bool,
}

impl PreviewBuf {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            out: String::new(),
            count: 0,
            limit,
            truncated: false,
        }
    }

    /// Pushes one output char; returns `false` once the buffer has seen one char past `limit`.
    pub(crate) fn push(&mut self, c: char) -> bool {
        if self.count >= self.limit {
            self.truncated = true;
            #[cfg(test)]
            PREVIEW_OUTPUT_CHARS.with(|c| c.set(c.get() + 1));
            return false;
        }
        self.out.push(c);
        self.count += 1;
        #[cfg(test)]
        PREVIEW_OUTPUT_CHARS.with(|c| c.set(c.get() + 1));
        true
    }

    pub(crate) fn is_full(&self) -> bool {
        self.truncated
    }

    pub(crate) fn finish(mut self) -> String {
        if self.out.is_empty() {
            return "Empty".to_owned();
        }
        if self.truncated {
            self.out.push('…');
        }
        self.out
    }
}

/// First line of `text`, without its trailing LF or CRLF.
fn first_line(text: &str) -> &str {
    match text.find('\n') {
        Some(pos) => text[..pos].strip_suffix('\r').unwrap_or(&text[..pos]),
        None => text,
    }
}

fn is_case_ignorable(c: char) -> bool {
    is_combining_mark(c)
        || matches!(
            c,
            '\'' | '.'
                | ':'
                | '\u{00AD}'
                | '\u{00B7}'
                | '\u{0387}'
                | '\u{05F4}'
                | '\u{2018}'
                | '\u{2019}'
                | '\u{2024}'
                | '\u{2027}'
                | '\u{FE13}'
                | '\u{FE52}'
                | '\u{FE55}'
                | '\u{FF07}'
                | '\u{FF0E}'
                | '\u{FF1A}'
        )
}

fn is_final_sigma(prev_cased: bool, rest: &str) -> bool {
    if !prev_cased {
        return false;
    }
    for next in rest.chars() {
        if is_case_ignorable(next) {
            continue;
        }
        return !is_cased_letter(next);
    }
    true
}

fn push_lower_in_context(c: char, prev_cased: bool, rest: &str, out: &mut String) {
    if c == 'Σ' && is_final_sigma(prev_cased, rest) {
        out.push('ς');
    } else {
        for lc in c.to_lowercase() {
            out.push(lc);
        }
    }
}

fn push_lower_preview(c: char, prev_cased: bool, rest: &str, buf: &mut PreviewBuf) -> bool {
    if c == 'Σ' && is_final_sigma(prev_cased, rest) {
        return buf.push('ς');
    }
    for lc in c.to_lowercase() {
        if !buf.push(lc) {
            return false;
        }
    }
    true
}

// --- Standard prose cases ---

#[must_use]
pub(crate) fn upper(text: &str) -> String {
    text.to_uppercase()
}

#[must_use]
pub(crate) fn upper_preview(text: &str) -> String {
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    'outer: for c in first_line(text).chars() {
        for uc in c.to_uppercase() {
            if !buf.push(uc) {
                break 'outer;
            }
        }
    }
    buf.finish()
}

#[must_use]
pub(crate) fn lower(text: &str) -> String {
    text.to_lowercase()
}

#[must_use]
pub(crate) fn lower_preview(text: &str) -> String {
    let line = first_line(text);
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    let mut prev_cased = false;
    for (idx, c) in line.char_indices() {
        let rest = &line[idx + c.len_utf8()..];
        if !push_lower_preview(c, prev_cased, rest, &mut buf) {
            break;
        }
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    buf.finish()
}

#[must_use]
pub(crate) fn title_case(text: &str, turkish: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_word_start = true;
    let mut prev_cased = false;
    let mut chars = text.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let rest = &text[idx + c.len_utf8()..];
        if c.is_whitespace() {
            out.push(c);
            at_word_start = true;
            prev_cased = false;
            continue;
        }
        if at_word_start && is_cased_letter(c) {
            push_first_letter(c, turkish, &mut out);
            at_word_start = false;
            prev_cased = true;
            continue;
        }
        if turkish && push_turkish_lower(c, &mut chars, &mut out) {
            prev_cased = true;
            continue;
        }
        push_lower_in_context(c, prev_cased, rest, &mut out);
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    out
}

#[must_use]
pub(crate) fn title_preview(text: &str, turkish: bool) -> String {
    let line = first_line(text);
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    let mut at_word_start = true;
    let mut prev_cased = false;
    let mut chars = line.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let rest = &line[idx + c.len_utf8()..];
        if c.is_whitespace() {
            if !buf.push(c) {
                break;
            }
            at_word_start = true;
            prev_cased = false;
            continue;
        }
        if at_word_start && is_cased_letter(c) {
            if !push_first_letter_preview(c, turkish, &mut buf) {
                break;
            }
            at_word_start = false;
            prev_cased = true;
            continue;
        }
        if turkish && let Some(keep_going) = push_turkish_lower_preview(c, &mut chars, &mut buf) {
            if !keep_going {
                break;
            }
            prev_cased = true;
            continue;
        }
        if !push_lower_preview(c, prev_cased, rest, &mut buf) {
            break;
        }
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    buf.finish()
}

#[must_use]
pub(crate) fn sentence_case(text: &str, turkish: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut raise_next = true;
    let mut pending_punct = false;
    let mut prev_cased = false;
    let mut chars = text.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let rest = &text[idx + c.len_utf8()..];
        if c == '\n' {
            out.push(c);
            raise_next = true;
            pending_punct = false;
            prev_cased = false;
            continue;
        }
        if c.is_whitespace() {
            out.push(c);
            if pending_punct {
                raise_next = true;
                pending_punct = false;
            }
            prev_cased = false;
            continue;
        }
        if matches!(c, '.' | '!' | '?') {
            out.push(c);
            pending_punct = true;
            prev_cased = false;
            continue;
        }
        pending_punct = false;
        if raise_next && is_cased_letter(c) {
            push_first_letter(c, turkish, &mut out);
            raise_next = false;
            prev_cased = true;
            continue;
        }
        if turkish && push_turkish_lower(c, &mut chars, &mut out) {
            prev_cased = true;
            continue;
        }
        push_lower_in_context(c, prev_cased, rest, &mut out);
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    out
}

#[must_use]
pub(crate) fn sentence_preview(text: &str, turkish: bool) -> String {
    let line = first_line(text);
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    let mut raise_next = true;
    let mut pending_punct = false;
    let mut prev_cased = false;
    let mut chars = line.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let rest = &line[idx + c.len_utf8()..];
        if c.is_whitespace() {
            if !buf.push(c) {
                break;
            }
            if pending_punct {
                raise_next = true;
                pending_punct = false;
            }
            prev_cased = false;
            continue;
        }
        if matches!(c, '.' | '!' | '?') {
            if !buf.push(c) {
                break;
            }
            pending_punct = true;
            prev_cased = false;
            continue;
        }
        pending_punct = false;
        if raise_next && is_cased_letter(c) {
            if !push_first_letter_preview(c, turkish, &mut buf) {
                break;
            }
            raise_next = false;
            prev_cased = true;
            continue;
        }
        if turkish && let Some(keep_going) = push_turkish_lower_preview(c, &mut chars, &mut buf) {
            if !keep_going {
                break;
            }
            prev_cased = true;
            continue;
        }
        if !push_lower_preview(c, prev_cased, rest, &mut buf) {
            break;
        }
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    buf.finish()
}

// --- Turkish upper / lower helpers ---

fn push_first_letter(c: char, turkish: bool, out: &mut String) {
    if turkish {
        match c {
            'i' => {
                out.push('İ');
                return;
            }
            'ı' => {
                out.push('I');
                return;
            }
            _ => {}
        }
    }
    push_title_form(c, out);
}

fn push_first_letter_preview(c: char, turkish: bool, buf: &mut PreviewBuf) -> bool {
    if turkish {
        match c {
            'i' => return buf.push('İ'),
            'ı' => return buf.push('I'),
            _ => {}
        }
    }
    for &ch in title_form(c).as_slice() {
        if !buf.push(ch) {
            return false;
        }
    }
    true
}

fn push_turkish_lower(
    c: char,
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    out: &mut String,
) -> bool {
    match c {
        'I' => {
            if chars.peek().is_some_and(|&(_, next)| next == '\u{0307}') {
                chars.next();
                out.push('i');
            } else {
                out.push('ı');
            }
            true
        }
        'İ' => {
            out.push('i');
            true
        }
        _ => false,
    }
}

fn push_turkish_lower_preview(
    c: char,
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    buf: &mut PreviewBuf,
) -> Option<bool> {
    match c {
        'I' => {
            if chars.peek().is_some_and(|&(_, next)| next == '\u{0307}') {
                chars.next();
                Some(buf.push('i'))
            } else {
                Some(buf.push('ı'))
            }
        }
        'İ' => Some(buf.push('i')),
        _ => None,
    }
}

#[must_use]
pub(crate) fn upper_turkish(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'i' => out.push('İ'),
            'ı' => out.push('I'),
            _ => {
                for uc in c.to_uppercase() {
                    out.push(uc);
                }
            }
        }
    }
    out
}

#[must_use]
pub(crate) fn upper_turkish_preview(text: &str) -> String {
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    'outer: for c in first_line(text).chars() {
        match c {
            'i' => {
                if !buf.push('İ') {
                    break;
                }
            }
            'ı' => {
                if !buf.push('I') {
                    break;
                }
            }
            _ => {
                for uc in c.to_uppercase() {
                    if !buf.push(uc) {
                        break 'outer;
                    }
                }
            }
        }
    }
    buf.finish()
}

#[must_use]
pub(crate) fn lower_turkish(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_cased = false;
    let mut chars = text.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let rest = &text[idx + c.len_utf8()..];
        if push_turkish_lower(c, &mut chars, &mut out) {
            prev_cased = true;
            continue;
        }
        push_lower_in_context(c, prev_cased, rest, &mut out);
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    out
}

#[must_use]
pub(crate) fn lower_turkish_preview(text: &str) -> String {
    let line = first_line(text);
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    let mut prev_cased = false;
    let mut chars = line.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let rest = &line[idx + c.len_utf8()..];
        if let Some(keep_going) = push_turkish_lower_preview(c, &mut chars, &mut buf) {
            if !keep_going {
                break;
            }
            prev_cased = true;
            continue;
        }
        if !push_lower_preview(c, prev_cased, rest, &mut buf) {
            break;
        }
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
    buf.finish()
}

// --- Identifier cases ---

#[derive(Debug, Clone, Copy)]
pub(crate) enum IdentStyle {
    Camel,
    Pascal,
    Snake,
    Kebab,
    Constant,
}

/// Streams identifier words from `line`, yielding each word's slice until `visit` returns `false`.
pub(crate) fn visit_ident_words<'a>(line: &'a str, mut visit: impl FnMut(&'a str) -> bool) {
    let mut iter = line.char_indices().peekable();
    while let Some((start, c)) = iter.next() {
        if !c.is_alphanumeric() {
            continue;
        }
        let mut word_start = start;
        let mut prev = c;
        let mut prev_upper_run = usize::from(c.is_uppercase());
        while let Some(&(idx, cur)) = iter.peek() {
            if !cur.is_alphanumeric() {
                break;
            }
            let next_is_lower = line[idx + cur.len_utf8()..]
                .chars()
                .next()
                .is_some_and(char::is_lowercase);
            let split_before_cur = (cur.is_uppercase()
                && (prev.is_lowercase() || prev.is_numeric()))
                || (cur.is_uppercase() && prev_upper_run >= 1 && next_is_lower);
            if split_before_cur {
                if !visit(&line[word_start..idx]) {
                    return;
                }
                word_start = idx;
                prev_upper_run = 0;
            }
            iter.next();
            if cur.is_uppercase() {
                prev_upper_run += 1;
            } else {
                prev_upper_run = 0;
            }
            prev = cur;
        }
        let end = iter.peek().map_or(line.len(), |&(idx, _)| idx);
        if !visit(&line[word_start..end]) {
            return;
        }
    }
}

#[must_use]
pub(crate) fn ident_case(text: &str, style: IdentStyle) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = 0usize;
    let bytes = text.as_bytes();
    loop {
        let lf = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|rel| start + rel);
        let end = lf.unwrap_or(text.len());
        let raw = &text[start..end];
        let (line, brk) = match (lf, raw.strip_suffix('\r')) {
            (Some(_), Some(stripped)) => (stripped, "\r\n"),
            (Some(_), None) => (raw, "\n"),
            (None, _) => (raw, ""),
        };
        let mut first = true;
        visit_ident_words(line, |word| {
            append_ident_word(word, style, first, &mut out);
            first = false;
            true
        });
        out.push_str(brk);
        match lf {
            Some(pos) => start = pos + 1,
            None => break,
        }
    }
    out
}

fn append_ident_word(word: &str, style: IdentStyle, first: bool, out: &mut String) {
    match style {
        IdentStyle::Camel => {
            if first {
                out.push_str(&word.to_lowercase());
            } else {
                push_titled_word(word, out);
            }
        }
        IdentStyle::Pascal => push_titled_word(word, out),
        IdentStyle::Snake => {
            if !first {
                out.push('_');
            }
            out.push_str(&word.to_lowercase());
        }
        IdentStyle::Kebab => {
            if !first {
                out.push('-');
            }
            out.push_str(&word.to_lowercase());
        }
        IdentStyle::Constant => {
            if !first {
                out.push('_');
            }
            out.push_str(&word.to_uppercase());
        }
    }
}

fn push_titled_word(word: &str, out: &mut String) {
    let mut chars = word.chars();
    if let Some(first) = chars.next() {
        push_title_form(first, out);
        let rest = chars.as_str();
        if !rest.is_empty() {
            out.push_str(&rest.to_lowercase());
        }
    }
}

#[must_use]
pub(crate) fn ident_preview(text: &str, style: IdentStyle) -> String {
    let line = first_line(text);
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    let mut first = true;
    visit_ident_words(line, |word| {
        append_ident_word_preview(word, style, first, &mut buf);
        first = false;
        !buf.is_full()
    });
    buf.finish()
}

fn append_ident_word_preview(word: &str, style: IdentStyle, first: bool, buf: &mut PreviewBuf) {
    match style {
        IdentStyle::Camel => {
            if first {
                push_lower_slice_preview(word, buf);
            } else {
                push_titled_word_preview(word, buf);
            }
        }
        IdentStyle::Pascal => push_titled_word_preview(word, buf),
        IdentStyle::Snake => {
            if !first && !buf.push('_') {
                return;
            }
            push_lower_slice_preview(word, buf);
        }
        IdentStyle::Kebab => {
            if !first && !buf.push('-') {
                return;
            }
            push_lower_slice_preview(word, buf);
        }
        IdentStyle::Constant => {
            if !first && !buf.push('_') {
                return;
            }
            for c in word.chars() {
                for uc in c.to_uppercase() {
                    if !buf.push(uc) {
                        return;
                    }
                }
            }
        }
    }
}

fn push_lower_slice_preview(word: &str, buf: &mut PreviewBuf) {
    let mut prev_cased = false;
    for (idx, c) in word.char_indices() {
        let rest = &word[idx + c.len_utf8()..];
        if !push_lower_preview(c, prev_cased, rest, buf) {
            return;
        }
        if !is_case_ignorable(c) {
            prev_cased = is_cased_letter(c);
        }
    }
}

fn push_titled_word_preview(word: &str, buf: &mut PreviewBuf) {
    let mut chars = word.chars();
    if let Some(first) = chars.next() {
        for &ch in title_form(first).as_slice() {
            if !buf.push(ch) {
                return;
            }
        }
        push_lower_slice_preview(chars.as_str(), buf);
    }
}

// --- Trim ---

#[must_use]
pub(crate) fn trim_whitespace(text: &str) -> String {
    text.trim().to_owned()
}

#[must_use]
pub(crate) fn trim_whitespace_preview(text: &str) -> String {
    let trimmed = text.trim();
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    for c in first_line(trimmed).chars() {
        if !buf.push(c) {
            break;
        }
    }
    buf.finish()
}

#[must_use]
pub(crate) fn trim_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = 0usize;
    let bytes = text.as_bytes();
    loop {
        let lf = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|rel| start + rel);
        let end = lf.unwrap_or(text.len());
        let raw = &text[start..end];
        let (line, brk) = match (lf, raw.strip_suffix('\r')) {
            (Some(_), Some(stripped)) => (stripped, "\r\n"),
            (Some(_), None) => (raw, "\n"),
            (None, _) => (raw, ""),
        };
        out.push_str(line.trim());
        out.push_str(brk);
        match lf {
            Some(pos) => start = pos + 1,
            None => break,
        }
    }
    out
}

#[must_use]
pub(crate) fn trim_lines_preview(text: &str) -> String {
    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    for c in first_line(text).trim().chars() {
        if !buf.push(c) {
            break;
        }
    }
    buf.finish()
}
