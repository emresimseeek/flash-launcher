//! RFC 3986 percent-encoding and decoding shared by developer tools and quicklinks.

use percent_encoding::{
    AsciiSet, NON_ALPHANUMERIC, percent_decode_str, percent_encode_byte, utf8_percent_encode,
};
use thiserror::Error;

use crate::abi::TEXT_RESULT_MAX_BYTES;

/// RFC 3986 unreserved characters stay literal; every other byte is percent-encoded with
/// upper-case hex. Shared with quicklinks so URL encoding has one definition.
pub const UNRESERVED_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Errors returned when URL-encoding or decoding text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UrlError {
    /// Decoded bytes are not valid UTF-8 text.
    #[error("percent-decoded bytes are not UTF-8")]
    NotText,
    /// Encoded or decoded output would exceed [`TEXT_RESULT_MAX_BYTES`].
    #[error("URL output too large")]
    TooLarge,
}

/// Whether `input` contains any byte that [`encode_url`] would percent-encode.
#[must_use]
pub fn url_needs_encode(input: &str) -> bool {
    input.bytes().any(|b| !is_unreserved(b))
}

fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Percent-encodes UTF-8 bytes of `input` using [`UNRESERVED_ENCODE_SET`] into `out`.
pub fn encode_url(input: &str, out: &mut String) -> Result<(), UrlError> {
    let start_len = out.len();
    for piece in utf8_percent_encode(input, UNRESERVED_ENCODE_SET) {
        if out.len().saturating_add(piece.len()) > TEXT_RESULT_MAX_BYTES {
            out.truncate(start_len);
            return Err(UrlError::TooLarge);
        }
        out.push_str(piece);
    }
    Ok(())
}

/// Writes the bounded `max_chars` prefix of [`encode_url`] without encoding the rest of `input`.
pub fn encode_url_preview(input: &str, max_chars: usize, out: &mut String) {
    let mut written = 0usize;
    let mut truncated = false;
    for b in input.bytes() {
        if is_unreserved(b) {
            if written >= max_chars {
                truncated = true;
                break;
            }
            out.push(char::from(b));
            written += 1;
        } else {
            for ch in percent_encode_byte(b).chars() {
                if written >= max_chars {
                    truncated = true;
                    break;
                }
                out.push(ch);
                written += 1;
            }
            if truncated {
                break;
            }
        }
    }
    if truncated {
        out.push('…');
    }
}

/// Percent-decodes `input` into UTF-8 text in `out`, keeping `+` and malformed `%` sequences
/// literal.
pub fn decode_url(input: &str, out: &mut String) -> Result<(), UrlError> {
    let decoded = percent_decode_str(input)
        .decode_utf8()
        .map_err(|_| UrlError::NotText)?;
    if out.len().saturating_add(decoded.len()) > TEXT_RESULT_MAX_BYTES {
        return Err(UrlError::TooLarge);
    }
    out.push_str(&decoded);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{UrlError, decode_url, encode_url, encode_url_preview, url_needs_encode};
    use crate::abi::{TEXT_INPUT_MAX_BYTES, TEXT_RESULT_MAX_BYTES};

    #[test]
    fn encode_and_decode_expected_values() {
        let mut out = String::new();
        encode_url("a b&c=é/~", &mut out).unwrap();
        assert_eq!(out, "a%20b%26c%3D%C3%A9%2F~");

        out.clear();
        decode_url("a%20b%2Bc+d", &mut out).unwrap();
        assert_eq!(out, "a b+c+d");
    }

    #[test]
    fn decode_rejects_non_utf8_and_keeps_malformed_percent_literal() {
        let mut out = String::new();
        assert_eq!(decode_url("%E9", &mut out), Err(UrlError::NotText));

        out.clear();
        decode_url("100% ok %2 %ZZ %20", &mut out).unwrap();
        assert_eq!(out, "100% ok %2 %ZZ  ");
    }

    #[test]
    fn needs_encode_scans_unreserved_bytes() {
        assert!(!url_needs_encode("ABCxyz0129-._~"));
        assert!(url_needs_encode("hello world"));
        assert!(url_needs_encode("a/b"));
        assert!(url_needs_encode("é"));
    }

    #[test]
    fn preview_matches_full_encoded_prefix() {
        let src = "a b/c?d=e&f=g ".repeat(20);
        let mut full = String::new();
        encode_url(&src, &mut full).unwrap();
        let mut prev = String::new();
        encode_url_preview(&src, 120, &mut prev);
        assert_eq!(prev, format!("{}…", &full[..120]));
    }

    #[test]
    fn one_mib_of_reserved_bytes_hits_exact_cap() {
        let src = " ".repeat(TEXT_INPUT_MAX_BYTES);
        let mut out = String::new();
        encode_url(&src, &mut out).unwrap();
        assert_eq!(out.len(), TEXT_RESULT_MAX_BYTES);
    }
}
