//! Sort Lines transform and single-pass preview for the text scope.

use std::cmp::Ordering;

use flash_search::fold;

use super::transforms::{PREVIEW_MAX_CHARS, PreviewBuf};

/// Splits `text` into lines and detects whether every line break was CRLF and whether the text
/// ended with a line break.
pub(crate) fn split_lines(text: &str) -> (Vec<&str>, &'static str, bool) {
    if text.is_empty() {
        return (Vec::new(), "\n", false);
    }
    let trailing = text.ends_with('\n');
    let body = if trailing {
        let without_lf = &text[..text.len() - 1];
        without_lf.strip_suffix('\r').unwrap_or(without_lf)
    } else {
        text
    };
    let mut lines = Vec::new();
    let mut has_break = trailing;
    let mut all_crlf = !trailing || text.ends_with("\r\n");

    let mut start = 0usize;
    for (idx, b) in body.bytes().enumerate() {
        if b == b'\n' {
            has_break = true;
            let raw = &body[start..idx];
            if let Some(stripped) = raw.strip_suffix('\r') {
                lines.push(stripped);
            } else {
                all_crlf = false;
                lines.push(raw);
            }
            start = idx + 1;
        }
    }
    lines.push(&body[start..]);

    let sep = if has_break && all_crlf { "\r\n" } else { "\n" };
    (lines, sep, trailing)
}

/// Compares two folded keys with natural numeric ordering on ASCII digit runs.
pub(crate) fn cmp_natural(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0usize;
    let mut j = 0usize;
    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let a_start = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let b_start = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let ord = cmp_digits(&ab[a_start..i], &bb[b_start..j]);
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ord = ab[i].cmp(&bb[j]);
            if ord != Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    (ab.len() - i).cmp(&(bb.len() - j))
}

fn cmp_digits(a: &[u8], b: &[u8]) -> Ordering {
    let a_trim = strip_leading_zeros(a);
    let b_trim = strip_leading_zeros(b);
    a_trim
        .len()
        .cmp(&b_trim.len())
        .then_with(|| a_trim.cmp(b_trim))
}

fn strip_leading_zeros(bytes: &[u8]) -> &[u8] {
    let first_nonzero = bytes.iter().position(|&b| b != b'0').unwrap_or(bytes.len());
    &bytes[first_nonzero..]
}

fn cmp_line_keys(a_key: &str, a_raw: &str, b_key: &str, b_raw: &str) -> Ordering {
    cmp_natural(a_key, b_key).then_with(|| a_raw.cmp(b_raw))
}

/// Sorts lines ascending by folded natural key, breaking ties by original code points.
#[must_use]
pub(crate) fn sort_lines(text: &str, descending: bool) -> String {
    let (lines, sep, trailing) = split_lines(text);
    if lines.is_empty() {
        return String::new();
    }
    let mut keyed: Vec<(&str, String)> = lines.into_iter().map(|l| (l, fold(l))).collect();
    keyed.sort_by(|(a_raw, a_key), (b_raw, b_key)| cmp_line_keys(a_key, a_raw, b_key, b_raw));
    if descending {
        keyed.reverse();
    }
    let mut out = String::with_capacity(text.len());
    for (idx, (line, _)) in keyed.iter().enumerate() {
        if idx > 0 {
            out.push_str(sep);
        }
        out.push_str(line);
    }
    if trailing {
        out.push_str(sep);
    }
    out
}

/// Single-pass preview of Sort Lines: finds the smallest (or largest for descending) line without
/// sorting the whole input.
#[must_use]
pub(crate) fn sort_preview(text: &str, descending: bool) -> String {
    if text.is_empty() {
        return "Empty".to_owned();
    }
    let trailing = text.ends_with('\n');
    let body = if trailing {
        let without_lf = &text[..text.len() - 1];
        without_lf.strip_suffix('\r').unwrap_or(without_lf)
    } else {
        text
    };

    let mut best: Option<(&str, String)> = None;
    let mut start = 0usize;
    let bytes = body.as_bytes();
    loop {
        let end = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(body.len(), |rel| start + rel);
        let raw = &body[start..end];
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let key = fold(line);
        let replace = match &best {
            None => true,
            Some((best_raw, best_key)) => {
                let ord = cmp_line_keys(&key, line, best_key, best_raw);
                if descending {
                    ord == Ordering::Greater
                } else {
                    ord == Ordering::Less
                }
            }
        };
        if replace {
            best = Some((line, key));
        }
        if end == body.len() {
            break;
        }
        start = end + 1;
    }

    let mut buf = PreviewBuf::new(PREVIEW_MAX_CHARS);
    if let Some((line, _)) = best {
        for c in line.chars() {
            if !buf.push(c) {
                break;
            }
        }
    }
    buf.finish()
}
