//! Just enough of a Swift lexer for the rules: comments and string literals blanked, then
//! identifiers, numbers and punctuation with their line.

use super::words::CONVERSIONS;
use crate::names::is_ident;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Ident(String),
    Num(f64),
    Punct(char),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    pub(super) tok: Tok,
    pub(super) line: usize,
    /// Whitespace or a line break comes right before it.
    pub(super) is_spaced: bool,
    /// A number written as a floating-point literal (`12.0`, `1e9`) or wrapped in a floating-point
    /// conversion (`CGFloat(12)`): an integer constant is a count far more often than a metric.
    pub(super) is_float: bool,
}

/// Replaces comments and string literals with spaces, keeping every line break, so the rules see
/// only code and line numbers stay right.
pub(super) fn blank(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        i = if c == '/' && next == Some('/') {
            skip_line_comment(&chars, i, &mut out)
        } else if c == '/' && next == Some('*') {
            skip_block_comment(&chars, i, &mut out)
        } else if c == '#' && next == Some('"') || c == '"' {
            skip_string(&chars, i, &mut out)
        } else {
            out.push(c);
            i + 1
        };
    }
    out
}

/// A blank for `c`: a line break stays one, so line numbers stay right.
fn blank_of(c: char) -> char {
    if c == '\n' { '\n' } else { ' ' }
}

/// Blanks the line comment at `i` up to its line break; returns the index of that break.
fn skip_line_comment(chars: &[char], mut i: usize, out: &mut String) -> usize {
    while i < chars.len() && chars[i] != '\n' {
        out.push(' ');
        i += 1;
    }
    i
}

/// Blanks the block comment at `i`, whose nested comments close with it (Swift block comments
/// nest); returns the index after it.
fn skip_block_comment(chars: &[char], mut i: usize, out: &mut String) -> usize {
    let mut depth = 0usize;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            out.push_str("  ");
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            out.push_str("  ");
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            out.push(blank_of(chars[i]));
            i += 1;
        }
    }
    i
}

/// Blanks the string literal at `i` (plain, raw `#"..."#` or triple-quoted); returns the index
/// after it.
fn skip_string(chars: &[char], i: usize, out: &mut String) -> usize {
    let is_raw = chars[i] == '#';
    let start = if is_raw { i + 1 } else { i };
    let is_triple = chars.get(start + 1) == Some(&'"') && chars.get(start + 2) == Some(&'"');
    let open = if is_triple { 3 } else { 1 };
    for _ in 0..(start - i + open) {
        out.push(' ');
    }
    let mut i = start + open;
    while i < chars.len() {
        let is_closing = if is_triple {
            chars[i] == '"' && chars.get(i + 1) == Some(&'"') && chars.get(i + 2) == Some(&'"')
        } else {
            chars[i] == '"'
        };
        if !is_raw && chars[i] == '\\' {
            out.push(' ');
            if let Some(&escaped) = chars.get(i + 1) {
                out.push(blank_of(escaped));
            }
            i += 2;
            continue;
        }
        if is_closing && (!is_raw || chars.get(i + open) == Some(&'#')) {
            let close = open + usize::from(is_raw);
            for _ in 0..close {
                out.push(' ');
            }
            return i + close;
        }
        out.push(blank_of(chars[i]));
        i += 1;
    }
    i
}

pub(super) fn lex(code: &str) -> Vec<Token> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    let mut is_spaced = true;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            is_spaced = true;
            continue;
        } else if c.is_whitespace() {
            i += 1;
            is_spaced = true;
            continue;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && is_ident(chars[i]) {
                i += 1;
            }
            out.push(Token {
                tok: Tok::Ident(chars[start..i].iter().collect()),
                line,
                is_spaced,
                is_float: false,
            });
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '_'
                    || (chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)))
            {
                i += 1;
            }
            let text: String = chars[start..i].iter().filter(|c| **c != '_').collect();
            let hex = text.strip_prefix("0x");
            let value = hex.map_or_else(
                || text.parse().unwrap_or(f64::NAN),
                |hex| u32::from_str_radix(hex, 16).map_or(f64::NAN, f64::from),
            );
            out.push(Token {
                tok: Tok::Num(value),
                line,
                is_spaced,
                is_float: hex.is_none() && text.contains(['.', 'e', 'E']),
            });
        } else {
            out.push(Token {
                tok: Tok::Punct(c),
                line,
                is_spaced,
                is_float: false,
            });
            i += 1;
        }
        is_spaced = false;
    }
    out
}

/// Replaces `CGFloat(12)` and `Double(-4)` by the bare number, so every rule that looks at a
/// number sees one written through a conversion as well; the adapter converts each token this
/// way, so writing the number in place of the token name keeps that shape.
pub(super) fn unwrap_conversions(tokens: &[Token]) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let Some((sign, at)) = conversion_at(tokens, i) else {
            out.push(tokens[i].clone());
            i += 1;
            continue;
        };
        let is_spaced = tokens[i].is_spaced;
        if sign == 1 {
            out.push(Token {
                is_spaced,
                ..tokens[i + 2].clone()
            });
        }
        out.push(Token {
            is_spaced: is_spaced && sign == 0,
            is_float: true,
            ..tokens[at].clone()
        });
        i = at + 2;
    }
    out
}

/// A conversion of a number starts at `i` (`CGFloat(12)`, `Double(-4)`): how many sign tokens
/// precede the number (0 or 1) and the number's index.
fn conversion_at(tokens: &[Token], i: usize) -> Option<(usize, usize)> {
    let is_conversion = ident(tokens.get(i)).is_some_and(|n| CONVERSIONS.contains(&n))
        && is_punct(tokens.get(i + 1), '(');
    if !is_conversion {
        return None;
    }
    let sign = usize::from(is_sign(tokens.get(i + 2)));
    let at = i + 2 + sign;
    (number(tokens.get(at)).is_some() && is_punct(tokens.get(at + 1), ')')).then_some((sign, at))
}

pub(super) fn ident(token: Option<&Token>) -> Option<&str> {
    match token {
        Some(Token {
            tok: Tok::Ident(name),
            ..
        }) => Some(name),
        _ => None,
    }
}

pub(super) fn is_punct(token: Option<&Token>, wanted: char) -> bool {
    matches!(token, Some(Token { tok: Tok::Punct(c), .. }) if *c == wanted)
}

/// A `-` or `+` before a number.
pub(super) fn is_sign(token: Option<&Token>) -> bool {
    is_punct(token, '-') || is_punct(token, '+')
}

pub(super) fn number(token: Option<&Token>) -> Option<f64> {
    match token {
        Some(Token {
            tok: Tok::Num(value),
            ..
        }) => Some(*value),
        _ => None,
    }
}
