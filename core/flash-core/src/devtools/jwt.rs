//! RFC 7519 / RFC 7515 JWT decoder and previewer.
//!
//! Reads the header and payload of compact JWS tokens without verifying the signature; every
//! preview states that the signature is not checked.

use std::fmt::Write as _;

use thiserror::Error;

use crate::clock::{MS_PER_DAY, civil_date};
use crate::devtools::base64::decode_base64url_strict;
use crate::devtools::json::{JsonError, format_json, preview_json, validate_json_object};

/// Errors returned when decoding a JWT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum JwtError {
    /// Input does not have three dot-separated compact JWS parts.
    #[error("not a compact JWT")]
    NotJwt,
    /// Five-part JWE tokens cannot be decoded without their key.
    #[error("encrypted JWE tokens are not supported")]
    Encrypted,
    /// Header or payload is not valid strict base64url.
    #[error("invalid base64url in JWT")]
    InvalidBase64,
    /// Decoded header or payload is not valid UTF-8.
    #[error("JWT part is not UTF-8")]
    NotUtf8,
    /// Decoded header or payload is not valid JSON.
    #[error("JWT part is not valid JSON")]
    InvalidJson,
    /// Decoded header or payload is valid JSON but not an object.
    #[error("JWT part is not a JSON object")]
    NotObject,
    /// Decoded JSON output would exceed the result size cap.
    #[error("decoded JWT too large")]
    TooLarge,
}

struct DecodedParts {
    header: String,
    payload: String,
}

/// Decodes a compact JWT into a single formatted JSON document `{ "header": ..., "payload": ... }`.
pub fn decode_jwt(input: &str, out: &mut String) -> Result<(), JwtError> {
    let parts = parse_parts(input)?;
    format_combined(&parts, out)
}

/// Validates a compact JWT and writes its one-line preview (including `alg`, UTC `exp` with
/// expiry status against `now_ms`, an explicit unchecked-signature notice, and one-line payload).
pub fn preview_jwt(
    input: &str,
    now_ms: i64,
    max_chars: usize,
    out: &mut String,
) -> Result<(), JwtError> {
    let parts = parse_parts(input)?;
    // Verify the full activation output also fits within the result size cap.
    let mut check = String::new();
    format_combined(&parts, &mut check)?;

    let mut line = String::new();
    if let Some(alg) = extract_string_field(&parts.header, "alg") {
        line.push_str(&alg);
        line.push_str(" · ");
    }
    if let Some(exp_ms) = extract_numeric_date_ms(&parts.payload, "exp") {
        let d = civil_date(exp_ms);
        let day_ms = exp_ms.rem_euclid(MS_PER_DAY);
        let total_min = day_ms / 60_000;
        let hour = total_min / 60;
        let minute = total_min % 60;
        let _ = write!(
            line,
            "exp {:04}-{:02}-{:02} {:02}:{:02} UTC",
            d.year, d.month, d.day, hour, minute
        );
        if exp_ms <= now_ms {
            line.push_str(", expired");
        }
        line.push_str(" · ");
    }
    line.push_str("signature not checked · ");

    let mut payload_one_line = String::new();
    preview_json(&parts.payload, max_chars, &mut payload_one_line).map_err(map_json_err)?;
    line.push_str(&payload_one_line);

    truncate_chars(&line, max_chars, out);
    Ok(())
}

fn format_combined(parts: &DecodedParts, out: &mut String) -> Result<(), JwtError> {
    let h = parts
        .header
        .strip_prefix('\u{FEFF}')
        .unwrap_or(&parts.header);
    let p = parts
        .payload
        .strip_prefix('\u{FEFF}')
        .unwrap_or(&parts.payload);
    let mut combined = String::with_capacity(h.len() + p.len() + 24);
    combined.push_str("{\"header\":");
    combined.push_str(h);
    combined.push_str(",\"payload\":");
    combined.push_str(p);
    combined.push('}');
    format_json(&combined, out).map_err(map_json_err)
}

fn parse_parts(input: &str) -> Result<DecodedParts, JwtError> {
    let token = strip_bearer(input.trim());
    let mut iter = token.split('.');
    let header_b64 = iter.next().ok_or(JwtError::NotJwt)?;
    let payload_b64 = iter.next().ok_or(JwtError::NotJwt)?;
    let sig_b64 = iter.next().ok_or(JwtError::NotJwt)?;
    if iter.next().is_some() {
        if iter.next().is_some() && iter.next().is_none() {
            return Err(JwtError::Encrypted);
        }
        return Err(JwtError::NotJwt);
    }
    if header_b64.is_empty()
        || payload_b64.is_empty()
        || sig_b64.bytes().any(|b| b.is_ascii_whitespace())
    {
        return Err(JwtError::NotJwt);
    }
    let header = decode_json_object_part(header_b64)?;
    let payload = decode_json_object_part(payload_b64)?;
    Ok(DecodedParts { header, payload })
}

fn strip_bearer(s: &str) -> &str {
    if s.len() > 6
        && s.is_char_boundary(6)
        && s[..6].eq_ignore_ascii_case("bearer")
        && s.as_bytes()[6].is_ascii_whitespace()
    {
        s[6..].trim_start()
    } else {
        s
    }
}

fn decode_json_object_part(encoded: &str) -> Result<String, JwtError> {
    let mut raw = Vec::with_capacity((encoded.len() / 4) * 3);
    decode_base64url_strict(encoded, &mut raw).map_err(|_| JwtError::InvalidBase64)?;
    let text = String::from_utf8(raw).map_err(|_| JwtError::NotUtf8)?;
    validate_json_object(&text).map_err(|e| match e {
        JsonError::TooLarge => JwtError::TooLarge,
        JsonError::DepthExceeded => JwtError::InvalidJson,
        JsonError::Invalid => {
            let trimmed = text.strip_prefix('\u{FEFF}').unwrap_or(&text).trim_start();
            if trimmed.starts_with('{') {
                JwtError::InvalidJson
            } else {
                JwtError::NotObject
            }
        }
    })?;
    Ok(text)
}

fn map_json_err(err: JsonError) -> JwtError {
    match err {
        JsonError::TooLarge => JwtError::TooLarge,
        JsonError::Invalid | JsonError::DepthExceeded => JwtError::InvalidJson,
    }
}

fn truncate_chars(src: &str, max_chars: usize, out: &mut String) {
    for (count, ch) in src.chars().enumerate() {
        if count >= max_chars {
            out.push('…');
            return;
        }
        out.push(ch);
    }
}

fn extract_string_field(obj_json: &str, name: &str) -> Option<String> {
    let raw = extract_top_level_raw(obj_json, name)?;
    if !raw.starts_with('"') || !raw.ends_with('"') || raw.len() < 2 {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    // Simple string values (e.g. "HS256", "RS256") have no escapes.
    if !inner.contains('\\') {
        return Some(inner.to_owned());
    }
    None
}

fn extract_numeric_date_ms(obj_json: &str, name: &str) -> Option<i64> {
    let raw = extract_top_level_raw(obj_json, name)?;
    if raw.starts_with('"')
        || raw.starts_with('{')
        || raw.starts_with('[')
        || raw.starts_with('t')
        || raw.starts_with('f')
        || raw.starts_with('n')
    {
        return None;
    }
    let secs: f64 = raw.parse().ok()?;
    if !secs.is_finite() {
        return None;
    }
    let ms = (secs * 1000.0).trunc();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "bounded to i64 range by the finite check below"
    )]
    if (-9.0e18..=9.0e18).contains(&ms) {
        Some(ms as i64)
    } else {
        None
    }
}

fn extract_top_level_raw<'a>(obj_json: &'a str, target: &str) -> Option<&'a str> {
    let s = obj_json.strip_prefix('\u{FEFF}').unwrap_or(obj_json);
    let bytes = s.as_bytes();
    let mut pos = skip_ws(bytes, 0);
    if bytes.get(pos) != Some(&b'{') {
        return None;
    }
    pos += 1;
    loop {
        pos = skip_ws(bytes, pos);
        if bytes.get(pos) == Some(&b'}') || pos >= bytes.len() {
            return None;
        }
        let key_end = skip_string(bytes, pos)?;
        let key = &s[pos + 1..key_end - 1];
        pos = skip_ws(bytes, key_end);
        if bytes.get(pos) != Some(&b':') {
            return None;
        }
        pos = skip_ws(bytes, pos + 1);
        let val_start = pos;
        let val_end = skip_value(bytes, val_start)?;
        if key == target {
            return Some(&s[val_start..val_end]);
        }
        pos = skip_ws(bytes, val_end);
        match bytes.get(pos) {
            Some(b',') => pos += 1,
            _ => return None,
        }
    }
}

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t' | b'\n' | b'\r') {
        pos += 1;
    }
    pos
}

fn skip_string(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

fn skip_value(bytes: &[u8], start: usize) -> Option<usize> {
    match bytes.get(start)? {
        b'"' => skip_string(bytes, start),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut i = start;
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => i = skip_string(bytes, i)?,
                    b'{' | b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            return Some(i);
                        }
                    }
                    _ => i += 1,
                }
            }
            None
        }
        _ => {
            let mut i = start;
            while i < bytes.len()
                && !matches!(bytes[i], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
            {
                i += 1;
            }
            Some(i)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{JwtError, decode_jwt, preview_jwt};

    // RFC 7519 section 3.1 example token.
    const RFC_TOKEN: &str = "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9.\
eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.\
dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

    #[test]
    fn decodes_rfc_example_token_and_bearer_prefix() {
        let mut out = String::new();
        decode_jwt(RFC_TOKEN, &mut out).unwrap();
        assert_eq!(
            out,
            "{\n  \"header\": {\n    \"typ\": \"JWT\",\n    \"alg\": \"HS256\"\n  },\n  \"payload\": {\n    \"iss\": \"joe\",\n    \"exp\": 1300819380,\n    \"http://example.com/is_root\": true\n  }\n}"
        );

        let mut bearer_out = String::new();
        decode_jwt(&format!("  bearer   {RFC_TOKEN}  "), &mut bearer_out).unwrap();
        assert_eq!(bearer_out, out);
    }

    #[test]
    fn preview_formats_alg_exp_expiry_and_payload() {
        // Now after exp (1300819380s = 2011-03-22 18:43 UTC).
        let mut expired = String::new();
        preview_jwt(RFC_TOKEN, 1_700_000_000_000, 120, &mut expired).unwrap();
        assert_eq!(
            expired,
            "HS256 · exp 2011-03-22 18:43 UTC, expired · signature not checked · { \"iss\": \"joe\", \"exp\": 1300819380, \"http://example.c…"
        );

        // Now equal to exp is also expired.
        let mut at_exp = String::new();
        preview_jwt(RFC_TOKEN, 1_300_819_380_000, 120, &mut at_exp).unwrap();
        assert!(at_exp.contains("2011-03-22 18:43 UTC, expired"));

        // Now before exp is not expired.
        let mut active = String::new();
        preview_jwt(RFC_TOKEN, 1_300_819_379_000, 120, &mut active).unwrap();
        assert!(active.contains("2011-03-22 18:43 UTC · signature not checked"));
        assert!(!active.contains("expired"));
    }

    #[test]
    fn supports_fractional_numeric_date() {
        // {"alg":"HS256"} . {"exp":1300819380.5} . sig
        let token = "eyJhbGciOiJIUzI1NiJ9.eyJleHAiOjEzMDA4MTkzODAuNX0.sig";
        let mut prev = String::new();
        preview_jwt(token, 1_300_819_380_400, 120, &mut prev).unwrap();
        assert!(prev.contains("2011-03-22 18:43 UTC ·"));
        assert!(!prev.contains("expired"));

        prev.clear();
        preview_jwt(token, 1_300_819_380_500, 120, &mut prev).unwrap();
        assert!(prev.contains("2011-03-22 18:43 UTC, expired"));
    }

    #[test]
    fn rejects_jwe_non_object_and_malformed_tokens() {
        let mut out = String::new();
        assert_eq!(decode_jwt("a.b.c.d.e", &mut out), Err(JwtError::Encrypted));
        assert_eq!(decode_jwt("a.b", &mut out), Err(JwtError::NotJwt));
        // Header is JSON array `[1]` -> `WzFd`
        assert_eq!(
            decode_jwt("WzFd.eyJhIjoxfQ.sig", &mut out),
            Err(JwtError::NotObject)
        );
    }
}
