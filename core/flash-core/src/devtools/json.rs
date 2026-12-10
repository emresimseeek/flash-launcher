//! Streaming RFC 8259 JSON formatter, minifier, and one-line previewer.
//!
//! Operates directly on the input token stream without building a DOM so key order, duplicate
//! keys, and exact numeric spellings are preserved verbatim.

use thiserror::Error;

use crate::abi::TEXT_RESULT_MAX_BYTES;

/// Maximum nesting depth of objects and arrays; bounds the iterative container stack so deeply
/// nested inputs cannot exhaust memory or blow a call stack.
pub const JSON_MAX_DEPTH: usize = 512;

/// Number of spaces per indentation level in formatted JSON, matching standard JS/JSON formatters.
pub const JSON_INDENT: usize = 2;

/// Errors returned when validating, formatting, or minifying JSON text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum JsonError {
    /// The input is not a single valid RFC 8259 JSON value.
    #[error("invalid JSON")]
    Invalid,
    /// Container nesting exceeded [`JSON_MAX_DEPTH`].
    #[error("JSON nesting depth exceeded")]
    DepthExceeded,
    /// The output would exceed [`TEXT_RESULT_MAX_BYTES`].
    #[error("JSON output too large")]
    TooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Format,
    Minify,
    OneLine { max_chars: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    Object { empty: bool },
    Array { empty: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    Value,
    ObjectKeyOrEnd,
    ObjectColon,
    ObjectCommaOrEnd,
    ArrayValueOrEnd,
    ArrayCommaOrEnd,
    Done,
}

struct Emitter<'a> {
    out: &'a mut String,
    mode: Mode,
    written_chars: usize,
    truncated: bool,
    max_bytes: usize,
}

impl<'a> Emitter<'a> {
    fn new(out: &'a mut String, mode: Mode) -> Self {
        Self {
            out,
            mode,
            written_chars: 0,
            truncated: false,
            max_bytes: TEXT_RESULT_MAX_BYTES,
        }
    }

    fn push_str(&mut self, s: &str) -> Result<(), JsonError> {
        match self.mode {
            Mode::Format | Mode::Minify => {
                if self.out.len().saturating_add(s.len()) > self.max_bytes {
                    return Err(JsonError::TooLarge);
                }
                self.out.push_str(s);
            }
            Mode::OneLine { max_chars } => {
                if self.truncated {
                    return Ok(());
                }
                for ch in s.chars() {
                    if self.written_chars >= max_chars {
                        self.truncated = true;
                        self.out.push('…');
                        return Ok(());
                    }
                    self.out.push(ch);
                    self.written_chars += 1;
                }
            }
        }
        Ok(())
    }

    fn push_indent(&mut self, depth: usize) -> Result<(), JsonError> {
        // Push in chunks to avoid per-byte capacity checks on deep structures.
        const SPACES: &str = "                                ";
        let spaces = depth.saturating_mul(JSON_INDENT);
        if self.out.len().saturating_add(spaces) > self.max_bytes {
            return Err(JsonError::TooLarge);
        }
        let mut remaining = spaces;
        while remaining >= SPACES.len() {
            self.out.push_str(SPACES);
            remaining -= SPACES.len();
        }
        if remaining > 0 {
            self.out.push_str(&SPACES[..remaining]);
        }
        Ok(())
    }

    fn push_newline_indent(&mut self, depth: usize) -> Result<(), JsonError> {
        self.push_str("\n")?;
        self.push_indent(depth)
    }
}

/// Formats one RFC 8259 JSON value with two-space indentation and LF line breaks into `out`.
pub fn format_json(input: &str, out: &mut String) -> Result<(), JsonError> {
    let start_len = out.len();
    let res = reformat(input, out, Mode::Format);
    if res.is_err() {
        out.truncate(start_len);
    }
    res
}

/// Minifies one RFC 8259 JSON value by dropping all whitespace outside strings into `out`.
pub fn minify_json(input: &str, out: &mut String) -> Result<(), JsonError> {
    let start_len = out.len();
    let res = reformat(input, out, Mode::Minify);
    if res.is_err() {
        out.truncate(start_len);
    }
    res
}

/// Formats one RFC 8259 JSON value in one-line preview style bounded to `max_chars` into `out`.
pub fn preview_json(input: &str, max_chars: usize, out: &mut String) -> Result<(), JsonError> {
    let start_len = out.len();
    let res = reformat(input, out, Mode::OneLine { max_chars });
    if res.is_err() {
        out.truncate(start_len);
    }
    res
}

/// Validates that `input` is a single RFC 8259 JSON object (`{ ... }`).
pub(crate) fn validate_json_object(input: &str) -> Result<(), JsonError> {
    let stripped = strip_bom(input);
    let trimmed = skip_ws(stripped.as_bytes(), 0);
    if stripped.as_bytes().get(trimmed) != Some(&b'{') {
        return Err(JsonError::Invalid);
    }
    let mut discard = String::new();
    reformat(input, &mut discard, Mode::OneLine { max_chars: 0 })
}

fn strip_bom(input: &str) -> &str {
    input.strip_prefix('\u{FEFF}').unwrap_or(input)
}

fn is_json_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while pos < bytes.len() && is_json_ws(bytes[pos]) {
        pos += 1;
    }
    pos
}

fn after_value(stack: &[Container]) -> Expect {
    match stack.last() {
        None => Expect::Done,
        Some(Container::Object { .. }) => Expect::ObjectCommaOrEnd,
        Some(Container::Array { .. }) => Expect::ArrayCommaOrEnd,
    }
}

fn reformat(input: &str, out: &mut String, mode: Mode) -> Result<(), JsonError> {
    let s = strip_bom(input);
    let bytes = s.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<Container> = Vec::new();
    let mut expect = Expect::Value;
    let mut emit = Emitter::new(out, mode);

    loop {
        pos = skip_ws(bytes, pos);
        match expect {
            Expect::Value | Expect::ArrayValueOrEnd => {
                expect = step_value(s, &mut pos, &mut stack, expect, &mut emit)?;
            }
            Expect::ObjectKeyOrEnd => {
                expect = step_object_key_or_end(s, &mut pos, &mut stack, &mut emit)?;
            }
            Expect::ObjectColon => {
                if bytes.get(pos) != Some(&b':') {
                    return Err(JsonError::Invalid);
                }
                pos += 1;
                match mode {
                    Mode::Format | Mode::OneLine { .. } => emit.push_str(": ")?,
                    Mode::Minify => emit.push_str(":")?,
                }
                expect = Expect::Value;
            }
            Expect::ObjectCommaOrEnd => {
                expect = step_object_comma_or_end(s, &mut pos, &mut stack, &mut emit)?;
            }
            Expect::ArrayCommaOrEnd => {
                expect = step_array_comma_or_end(bytes, &mut pos, &mut stack, &mut emit)?;
            }
            Expect::Done => {
                if pos != bytes.len() {
                    return Err(JsonError::Invalid);
                }
                return Ok(());
            }
        }
    }
}

fn step_value(
    s: &str,
    pos: &mut usize,
    stack: &mut Vec<Container>,
    expect: Expect,
    emit: &mut Emitter<'_>,
) -> Result<Expect, JsonError> {
    let bytes = s.as_bytes();
    let &b = bytes.get(*pos).ok_or(JsonError::Invalid)?;
    if expect == Expect::ArrayValueOrEnd && b == b']' {
        *pos += 1;
        stack.pop();
        emit.push_str("]")?;
        return Ok(after_value(stack));
    }
    if expect == Expect::ArrayValueOrEnd {
        if let Some(Container::Array { empty }) = stack.last_mut() {
            *empty = false;
        }
        if emit.mode == Mode::Format {
            emit.push_newline_indent(stack.len())?;
        }
    }
    match b {
        b'{' => {
            if stack.len() >= JSON_MAX_DEPTH {
                return Err(JsonError::DepthExceeded);
            }
            *pos += 1;
            stack.push(Container::Object { empty: true });
            emit.push_str("{")?;
            Ok(Expect::ObjectKeyOrEnd)
        }
        b'[' => {
            if stack.len() >= JSON_MAX_DEPTH {
                return Err(JsonError::DepthExceeded);
            }
            *pos += 1;
            stack.push(Container::Array { empty: true });
            emit.push_str("[")?;
            Ok(Expect::ArrayValueOrEnd)
        }
        b'"' => {
            let end = scan_string(bytes, *pos)?;
            emit.push_str(&s[*pos..end])?;
            *pos = end;
            Ok(after_value(stack))
        }
        b't' | b'f' | b'n' => {
            let lit = scan_literal(bytes, *pos)?;
            emit.push_str(lit)?;
            *pos += lit.len();
            Ok(after_value(stack))
        }
        b'-' | b'0'..=b'9' => {
            let end = scan_number(bytes, *pos)?;
            emit.push_str(&s[*pos..end])?;
            *pos = end;
            Ok(after_value(stack))
        }
        _ => Err(JsonError::Invalid),
    }
}

fn step_object_key_or_end(
    s: &str,
    pos: &mut usize,
    stack: &mut Vec<Container>,
    emit: &mut Emitter<'_>,
) -> Result<Expect, JsonError> {
    let bytes = s.as_bytes();
    let &b = bytes.get(*pos).ok_or(JsonError::Invalid)?;
    if b == b'}' {
        *pos += 1;
        stack.pop();
        emit.push_str("}")?;
        return Ok(after_value(stack));
    }
    if b != b'"' {
        return Err(JsonError::Invalid);
    }
    if let Some(Container::Object { empty }) = stack.last_mut() {
        *empty = false;
    }
    match emit.mode {
        Mode::Format => emit.push_newline_indent(stack.len())?,
        Mode::OneLine { .. } => emit.push_str(" ")?,
        Mode::Minify => {}
    }
    let end = scan_string(bytes, *pos)?;
    emit.push_str(&s[*pos..end])?;
    *pos = end;
    Ok(Expect::ObjectColon)
}

fn step_object_comma_or_end(
    s: &str,
    pos: &mut usize,
    stack: &mut Vec<Container>,
    emit: &mut Emitter<'_>,
) -> Result<Expect, JsonError> {
    let bytes = s.as_bytes();
    let &b = bytes.get(*pos).ok_or(JsonError::Invalid)?;
    match b {
        b',' => {
            *pos += 1;
            *pos = skip_ws(bytes, *pos);
            if bytes.get(*pos) != Some(&b'"') {
                return Err(JsonError::Invalid);
            }
            match emit.mode {
                Mode::Format => {
                    emit.push_str(",")?;
                    emit.push_newline_indent(stack.len())?;
                }
                Mode::Minify => emit.push_str(",")?,
                Mode::OneLine { .. } => emit.push_str(", ")?,
            }
            let end = scan_string(bytes, *pos)?;
            emit.push_str(&s[*pos..end])?;
            *pos = end;
            Ok(Expect::ObjectColon)
        }
        b'}' => {
            *pos += 1;
            stack.pop();
            match emit.mode {
                Mode::Format => {
                    emit.push_newline_indent(stack.len())?;
                    emit.push_str("}")?;
                }
                Mode::Minify => emit.push_str("}")?,
                Mode::OneLine { .. } => emit.push_str(" }")?,
            }
            Ok(after_value(stack))
        }
        _ => Err(JsonError::Invalid),
    }
}

fn step_array_comma_or_end(
    bytes: &[u8],
    pos: &mut usize,
    stack: &mut Vec<Container>,
    emit: &mut Emitter<'_>,
) -> Result<Expect, JsonError> {
    let &b = bytes.get(*pos).ok_or(JsonError::Invalid)?;
    match b {
        b',' => {
            *pos += 1;
            match emit.mode {
                Mode::Format => {
                    emit.push_str(",")?;
                    emit.push_newline_indent(stack.len())?;
                }
                Mode::Minify => emit.push_str(",")?,
                Mode::OneLine { .. } => emit.push_str(", ")?,
            }
            Ok(Expect::Value)
        }
        b']' => {
            *pos += 1;
            stack.pop();
            match emit.mode {
                Mode::Format => {
                    emit.push_newline_indent(stack.len())?;
                    emit.push_str("]")?;
                }
                Mode::Minify | Mode::OneLine { .. } => emit.push_str("]")?,
            }
            Ok(after_value(stack))
        }
        _ => Err(JsonError::Invalid),
    }
}

fn scan_string(bytes: &[u8], start: usize) -> Result<usize, JsonError> {
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Ok(i + 1);
        }
        if b < 0x20 {
            return Err(JsonError::Invalid);
        }
        if b == b'\\' {
            i += 1;
            let esc = *bytes.get(i).ok_or(JsonError::Invalid)?;
            match esc {
                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => i += 1,
                b'u' => {
                    i += 1;
                    let hex = bytes.get(i..i + 4).ok_or(JsonError::Invalid)?;
                    if !hex.iter().all(u8::is_ascii_hexdigit) {
                        return Err(JsonError::Invalid);
                    }
                    i += 4;
                }
                _ => return Err(JsonError::Invalid),
            }
            continue;
        }
        i += 1;
    }
    Err(JsonError::Invalid)
}

fn scan_literal(bytes: &[u8], start: usize) -> Result<&'static str, JsonError> {
    if bytes[start..].starts_with(b"true") {
        Ok("true")
    } else if bytes[start..].starts_with(b"false") {
        Ok("false")
    } else if bytes[start..].starts_with(b"null") {
        Ok("null")
    } else {
        Err(JsonError::Invalid)
    }
}

fn scan_number(bytes: &[u8], start: usize) -> Result<usize, JsonError> {
    let mut i = start;
    if bytes.get(i) == Some(&b'-') {
        i += 1;
    }
    match bytes.get(i) {
        Some(b'0') => {
            i += 1;
        }
        Some(b'1'..=b'9') => {
            i += 1;
            while matches!(bytes.get(i), Some(b'0'..=b'9')) {
                i += 1;
            }
        }
        _ => return Err(JsonError::Invalid),
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while matches!(bytes.get(i), Some(b'0'..=b'9')) {
            i += 1;
        }
        if i == frac_start {
            return Err(JsonError::Invalid);
        }
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let exp_start = i;
        while matches!(bytes.get(i), Some(b'0'..=b'9')) {
            i += 1;
        }
        if i == exp_start {
            return Err(JsonError::Invalid);
        }
    }
    Ok(i)
}

#[cfg(test)]
mod tests {
    use super::{
        JSON_MAX_DEPTH, JsonError, format_json, minify_json, preview_json, validate_json_object,
    };
    use crate::abi::TEXT_INPUT_MAX_BYTES;

    #[test]
    fn format_standard_document() {
        let mut out = String::new();
        format_json(r#"{"a":1,"b":[true,null,"x"],"c":{}}"#, &mut out).unwrap();
        assert_eq!(
            out,
            "{\n  \"a\": 1,\n  \"b\": [\n    true,\n    null,\n    \"x\"\n  ],\n  \"c\": {}\n}"
        );
    }

    #[test]
    fn minify_drops_outer_whitespace() {
        let mut out = String::new();
        minify_json(r#"{ "a" : 1 , "b" : [ 1 , 2 ] }"#, &mut out).unwrap();
        assert_eq!(out, r#"{"a":1,"b":[1,2]}"#);
    }

    #[test]
    fn preserves_key_order_duplicates_and_exact_numbers() {
        let src = r#"{"b":1,"a":2,"b":3,"n":1.0e+3,"id":12345678901234567890123}"#;
        let mut formatted = String::new();
        format_json(src, &mut formatted).unwrap();
        assert_eq!(
            formatted,
            "{\n  \"b\": 1,\n  \"a\": 2,\n  \"b\": 3,\n  \"n\": 1.0e+3,\n  \"id\": 12345678901234567890123\n}"
        );
        let mut minified = String::new();
        minify_json(&formatted, &mut minified).unwrap();
        assert_eq!(minified, src);
    }

    #[test]
    fn preserves_unicode_and_escapes() {
        let mut out = String::new();
        format_json("\"é\\n\\u0041\"", &mut out).unwrap();
        assert_eq!(out, "\"é\\n\\u0041\"");
    }

    #[test]
    fn accepts_leading_bom() {
        let mut out = String::new();
        format_json("\u{FEFF}{\"a\":1}", &mut out).unwrap();
        assert_eq!(out, "{\n  \"a\": 1\n}");
    }

    #[test]
    fn rejects_invalid_inputs() {
        let cases = [
            "",
            "   ",
            r#"{"a":1,}"#,
            "[01]",
            "{'a':1}",
            "[1] [2]",
            "\"\t\"",
            "\"\x00\"",
            "NaN",
            "Infinity",
            "[1,]",
            r#"{"a":\u123}"#,
            r#""\x41""#,
            "1.",
            "1e",
            "-",
            "+1",
            "tru",
        ];
        for bad in cases {
            let mut out = String::new();
            assert_eq!(format_json(bad, &mut out), Err(JsonError::Invalid), "{bad}");
            assert_eq!(out, "");
        }
    }

    #[test]
    fn enforces_max_depth() {
        let ok_in = format!(
            "{}{}",
            "[".repeat(JSON_MAX_DEPTH),
            "]".repeat(JSON_MAX_DEPTH)
        );
        let mut out = String::new();
        assert!(minify_json(&ok_in, &mut out).is_ok());

        let too_deep = format!(
            "{}{}",
            "[".repeat(JSON_MAX_DEPTH + 1),
            "]".repeat(JSON_MAX_DEPTH + 1)
        );
        out.clear();
        assert_eq!(
            minify_json(&too_deep, &mut out),
            Err(JsonError::DepthExceeded)
        );
    }

    #[test]
    fn refuses_output_past_result_cap() {
        // 500 nested arrays wrapping enough elements to blow past 3 MiB when indented.
        let mut src = "[".repeat(500);
        for i in 0..4_000 {
            if i > 0 {
                src.push(',');
            }
            src.push('0');
        }
        src.push_str(&"]".repeat(500));
        let mut out = String::new();
        assert_eq!(format_json(&src, &mut out), Err(JsonError::TooLarge));
        assert_eq!(out, "");
    }

    #[test]
    fn handles_one_mib_document_without_panic() {
        let mut src = String::with_capacity(TEXT_INPUT_MAX_BYTES);
        src.push('[');
        while src.len() + 6 < TEXT_INPUT_MAX_BYTES {
            if src.len() > 1 {
                src.push(',');
            }
            src.push_str("12345");
        }
        src.push(']');
        let mut formatted = String::new();
        format_json(&src, &mut formatted).unwrap();
        let mut minified = String::new();
        minify_json(&formatted, &mut minified).unwrap();
        assert_eq!(minified, src);
    }

    #[test]
    fn format_of_minify_equals_format() {
        let fixtures = [
            r#"{"a":1,"b":[true,false,null,"hi"]}"#,
            r#"[  { "k" : [ ] } , { } , -0.5e-2 ]"#,
            r#"{"nested":{"x":{"y":"z"}}}"#,
        ];
        for src in fixtures {
            let mut f1 = String::new();
            format_json(src, &mut f1).unwrap();
            let mut m = String::new();
            minify_json(src, &mut m).unwrap();
            let mut f2 = String::new();
            format_json(&m, &mut f2).unwrap();
            assert_eq!(f1, f2);
        }
    }

    #[test]
    fn one_line_preview_matches_expected_style() {
        let mut out = String::new();
        preview_json(r#"{"a":1,"b":[true]}"#, 120, &mut out).unwrap();
        assert_eq!(out, r#"{ "a": 1, "b": [true] }"#);

        let mut cut = String::new();
        preview_json(r#"{"a":1,"b":[true]}"#, 10, &mut cut).unwrap();
        assert_eq!(cut, "{ \"a\": 1, …");
    }

    #[test]
    fn validate_object_accepts_objects_only() {
        assert!(validate_json_object(r#"{"alg":"HS256"}"#).is_ok());
        assert_eq!(validate_json_object("[1,2]"), Err(JsonError::Invalid));
        assert_eq!(validate_json_object("\"hi\""), Err(JsonError::Invalid));
    }
}
