//! Developer text-tool adapters wired into the text plugin's action table.

#[cfg(test)]
use std::cell::Cell;

use super::actions::{TextError, TextFlags};
use super::transforms::PREVIEW_MAX_CHARS;
use crate::devtools::base64::{decode_base64, encode_base64, encode_base64_preview};
use crate::devtools::hash::{
    HASH_PREVIEW_MAX_BYTES, md5_hex, sha1_hex, sha256_hex, sha384_hex, sha512_hex,
};
use crate::devtools::json::{format_json, minify_json, preview_json};
use crate::devtools::jwt::{decode_jwt, preview_jwt};
use crate::devtools::url::{decode_url, encode_url, encode_url_preview, url_needs_encode};

const MADE_ON_ENTER: &str = "Made on Enter";

#[cfg(test)]
thread_local! {
    static FULL_B64_ENCODE_CALLS: Cell<usize> = const { Cell::new(0) };
    static FULL_URL_ENCODE_CALLS: Cell<usize> = const { Cell::new(0) };
    static FULL_HASH_CALLS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_dev_full_call_counts() {
    FULL_B64_ENCODE_CALLS.with(|c| c.set(0));
    FULL_URL_ENCODE_CALLS.with(|c| c.set(0));
    FULL_HASH_CALLS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn dev_full_call_counts() -> (usize, usize, usize) {
    (
        FULL_B64_ENCODE_CALLS.with(Cell::get),
        FULL_URL_ENCODE_CALLS.with(Cell::get),
        FULL_HASH_CALLS.with(Cell::get),
    )
}

fn first_line_preview(text: &str) -> String {
    let line = match text.find('\n') {
        Some(pos) => text[..pos].strip_suffix('\r').unwrap_or(&text[..pos]),
        None => text,
    };
    if line.is_empty() {
        return "Empty".to_owned();
    }
    let mut out = String::new();
    for (count, ch) in line.chars().enumerate() {
        if count >= PREVIEW_MAX_CHARS {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    out
}

pub(crate) fn apply_json_format(text: &str, _: TextFlags) -> Result<String, TextError> {
    let mut out = String::new();
    format_json(text, &mut out).map_err(|_| TextError)?;
    if out == text {
        return Err(TextError);
    }
    Ok(out)
}

pub(crate) fn prev_json_format(text: &str, flags: TextFlags) -> Result<String, TextError> {
    let _ = apply_json_format(text, flags)?;
    let mut out = String::new();
    preview_json(text, PREVIEW_MAX_CHARS, &mut out).map_err(|_| TextError)?;
    Ok(out)
}

pub(crate) fn apply_json_minify(text: &str, _: TextFlags) -> Result<String, TextError> {
    let mut out = String::new();
    minify_json(text, &mut out).map_err(|_| TextError)?;
    if out == text {
        return Err(TextError);
    }
    Ok(out)
}

pub(crate) fn prev_json_minify(text: &str, flags: TextFlags) -> Result<String, TextError> {
    let _ = apply_json_minify(text, flags)?;
    let mut out = String::new();
    preview_json(text, PREVIEW_MAX_CHARS, &mut out).map_err(|_| TextError)?;
    Ok(out)
}

pub(crate) fn apply_base64_encode(text: &str, _: TextFlags) -> Result<String, TextError> {
    if text.is_empty() {
        return Err(TextError);
    }
    #[cfg(test)]
    FULL_B64_ENCODE_CALLS.with(|c| c.set(c.get() + 1));
    let mut out = String::new();
    encode_base64(text.as_bytes(), &mut out).map_err(|_| TextError)?;
    Ok(out)
}

pub(crate) fn prev_base64_encode(text: &str, _: TextFlags) -> Result<String, TextError> {
    if text.is_empty() {
        return Err(TextError);
    }
    let mut out = String::new();
    encode_base64_preview(text.as_bytes(), &mut out);
    Ok(out)
}

pub(crate) fn apply_base64_decode(text: &str, _: TextFlags) -> Result<String, TextError> {
    let mut out = String::new();
    decode_base64(text, &mut out).map_err(|_| TextError)?;
    if out.is_empty() || out == text {
        return Err(TextError);
    }
    Ok(out)
}

pub(crate) fn prev_base64_decode(text: &str, flags: TextFlags) -> Result<String, TextError> {
    let full = apply_base64_decode(text, flags)?;
    Ok(first_line_preview(&full))
}

pub(crate) fn apply_url_encode(text: &str, _: TextFlags) -> Result<String, TextError> {
    if !url_needs_encode(text) {
        return Err(TextError);
    }
    #[cfg(test)]
    FULL_URL_ENCODE_CALLS.with(|c| c.set(c.get() + 1));
    let mut out = String::new();
    encode_url(text, &mut out).map_err(|_| TextError)?;
    Ok(out)
}

pub(crate) fn prev_url_encode(text: &str, _: TextFlags) -> Result<String, TextError> {
    if !url_needs_encode(text) {
        return Err(TextError);
    }
    let mut out = String::new();
    encode_url_preview(text, PREVIEW_MAX_CHARS, &mut out);
    Ok(out)
}

pub(crate) fn apply_url_decode(text: &str, _: TextFlags) -> Result<String, TextError> {
    let mut out = String::new();
    decode_url(text, &mut out).map_err(|_| TextError)?;
    if out == text {
        return Err(TextError);
    }
    Ok(out)
}

pub(crate) fn prev_url_decode(text: &str, flags: TextFlags) -> Result<String, TextError> {
    let full = apply_url_decode(text, flags)?;
    Ok(first_line_preview(&full))
}

pub(crate) fn apply_jwt_decode(text: &str, _: TextFlags) -> Result<String, TextError> {
    let mut out = String::new();
    decode_jwt(text, &mut out).map_err(|_| TextError)?;
    Ok(out)
}

pub(crate) fn prev_jwt_decode(text: &str, flags: TextFlags) -> Result<String, TextError> {
    let mut out = String::new();
    preview_jwt(text, flags.now_ms, PREVIEW_MAX_CHARS, &mut out).map_err(|_| TextError)?;
    Ok(out)
}

fn apply_hash(text: &str, f: fn(&[u8], &mut String)) -> String {
    #[cfg(test)]
    FULL_HASH_CALLS.with(|c| c.set(c.get() + 1));
    let mut out = String::new();
    f(text.as_bytes(), &mut out);
    out
}

fn prev_hash(text: &str, f: fn(&[u8], &mut String)) -> String {
    if text.len() > HASH_PREVIEW_MAX_BYTES {
        return MADE_ON_ENTER.to_owned();
    }
    let mut out = apply_hash(text, f);
    if out.len() > PREVIEW_MAX_CHARS {
        out.truncate(PREVIEW_MAX_CHARS);
        out.push('…');
    }
    out
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn apply_md5(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(apply_hash(text, md5_hex))
}
#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn prev_md5(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(prev_hash(text, md5_hex))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn apply_sha1(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(apply_hash(text, sha1_hex))
}
#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn prev_sha1(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(prev_hash(text, sha1_hex))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn apply_sha256(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(apply_hash(text, sha256_hex))
}
#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn prev_sha256(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(prev_hash(text, sha256_hex))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn apply_sha384(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(apply_hash(text, sha384_hex))
}
#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn prev_sha384(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(prev_hash(text, sha384_hex))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn apply_sha512(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(apply_hash(text, sha512_hex))
}
#[expect(
    clippy::unnecessary_wraps,
    reason = "action table functions share a fallible signature"
)]
pub(crate) fn prev_sha512(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(prev_hash(text, sha512_hex))
}
