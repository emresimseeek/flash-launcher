//! RFC 4648 Base64 encoder and text decoder, plus strict base64url decoding for JWT parts.

use thiserror::Error;

use crate::abi::TEXT_RESULT_MAX_BYTES;

/// Input byte limit for Base64 previews: 90 bytes is a multiple of 3, producing 120 characters
/// that exactly match the prefix of the full encoded string.
pub const BASE64_PREVIEW_INPUT_BYTES: usize = 90;

const STANDARD_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Errors returned when encoding or decoding Base64.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Base64Error {
    /// Encountered a byte outside the accepted alphabet.
    #[error("invalid Base64 character")]
    InvalidChar,
    /// Input length leaves a single trailing character that cannot form a byte.
    #[error("invalid Base64 length")]
    InvalidLength,
    /// Padding appears mid-stream or does not complete the final four-character quantum.
    #[error("invalid Base64 padding")]
    InvalidPadding,
    /// Decoded bytes are not valid UTF-8 text.
    #[error("decoded bytes are not UTF-8")]
    NotText,
    /// Encoded or decoded output would exceed [`TEXT_RESULT_MAX_BYTES`].
    #[error("Base64 output too large")]
    TooLarge,
}

/// Encodes `input` using the RFC 4648 standard alphabet with `=` padding and no line breaks.
pub fn encode_base64(input: &[u8], out: &mut String) -> Result<(), Base64Error> {
    let encoded_len = input.len().div_ceil(3).saturating_mul(4);
    if out.len().saturating_add(encoded_len) > TEXT_RESULT_MAX_BYTES {
        return Err(Base64Error::TooLarge);
    }
    out.reserve(encoded_len);
    encode_bytes(input, out);
    Ok(())
}

/// Writes the bounded 120-character Base64 preview of `input` without encoding the rest.
pub fn encode_base64_preview(input: &[u8], out: &mut String) {
    let take = input.len().min(BASE64_PREVIEW_INPUT_BYTES);
    encode_bytes(&input[..take], out);
    if input.len() > BASE64_PREVIEW_INPUT_BYTES {
        out.push('…');
    }
}

fn encode_bytes(input: &[u8], out: &mut String) {
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(char::from(STANDARD_ALPHABET[((n >> 18) & 0x3F) as usize]));
        out.push(char::from(STANDARD_ALPHABET[((n >> 12) & 0x3F) as usize]));
        out.push(char::from(STANDARD_ALPHABET[((n >> 6) & 0x3F) as usize]));
        out.push(char::from(STANDARD_ALPHABET[(n & 0x3F) as usize]));
    }
    match rem.len() {
        1 => {
            let n = u32::from(rem[0]) << 16;
            out.push(char::from(STANDARD_ALPHABET[((n >> 18) & 0x3F) as usize]));
            out.push(char::from(STANDARD_ALPHABET[((n >> 12) & 0x3F) as usize]));
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
            out.push(char::from(STANDARD_ALPHABET[((n >> 18) & 0x3F) as usize]));
            out.push(char::from(STANDARD_ALPHABET[((n >> 12) & 0x3F) as usize]));
            out.push(char::from(STANDARD_ALPHABET[((n >> 6) & 0x3F) as usize]));
            out.push('=');
        }
        _ => {}
    }
}

/// Decodes Base64 text (standard or URL-safe alphabet, ignoring ASCII whitespace, optional trailing
/// padding) into UTF-8 text in `out`.
pub fn decode_base64(input: &str, out: &mut String) -> Result<(), Base64Error> {
    let mut bytes = Vec::with_capacity((input.len() / 4) * 3);
    decode_impl(input.as_bytes(), true, true, &mut bytes)?;
    if out.len().saturating_add(bytes.len()) > TEXT_RESULT_MAX_BYTES {
        return Err(Base64Error::TooLarge);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| Base64Error::NotText)?;
    out.push_str(text);
    Ok(())
}

/// Decodes strict URL-safe Base64 (no whitespace, no `+`/`/`, optional trailing padding) into raw
/// bytes in `out`.
pub(crate) fn decode_base64url_strict(input: &str, out: &mut Vec<u8>) -> Result<(), Base64Error> {
    let start_len = out.len();
    let res = decode_impl(input.as_bytes(), false, false, out);
    if res.is_err() {
        out.truncate(start_len);
    }
    res
}

fn decode_val(b: u8, allow_standard: bool) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        b'+' if allow_standard => Some(62),
        b'/' if allow_standard => Some(63),
        _ => None,
    }
}

fn decode_impl(
    bytes: &[u8],
    allow_standard: bool,
    ignore_ws: bool,
    out: &mut Vec<u8>,
) -> Result<(), Base64Error> {
    let mut quad = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad_count = 0usize;

    for &b in bytes {
        if ignore_ws && matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            continue;
        }
        if b == b'=' {
            pad_count += 1;
            continue;
        }
        if pad_count > 0 {
            return Err(Base64Error::InvalidPadding);
        }
        let val = decode_val(b, allow_standard).ok_or(Base64Error::InvalidChar)?;
        quad[qlen] = val;
        qlen += 1;
        if qlen == 4 {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            out.push((quad[1] << 4) | (quad[2] >> 2));
            out.push((quad[2] << 6) | quad[3]);
            qlen = 0;
        }
    }

    match (qlen, pad_count) {
        (0, 0) => Ok(()),
        (2, 0 | 2) => {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            Ok(())
        }
        (3, 0 | 1) => {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            out.push((quad[1] << 4) | (quad[2] >> 2));
            Ok(())
        }
        (1, 0) => Err(Base64Error::InvalidLength),
        _ => Err(Base64Error::InvalidPadding),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Base64Error, decode_base64, decode_base64url_strict, encode_base64, encode_base64_preview,
    };

    #[test]
    fn rfc_4648_test_vectors() {
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in vectors {
            let mut out = String::new();
            encode_base64(plain.as_bytes(), &mut out).unwrap();
            assert_eq!(out, encoded);

            let mut back = String::new();
            decode_base64(encoded, &mut back).unwrap();
            assert_eq!(back, plain);
        }
    }

    #[test]
    fn lenient_decode_accepts_unpadded_whitespace_and_url_safe() {
        let mut out = String::new();
        decode_base64("Zm9vYg", &mut out).unwrap();
        assert_eq!(out, "foob");

        out.clear();
        decode_base64("Zm9v\nYmFy", &mut out).unwrap();
        assert_eq!(out, "foobar");

        out.clear();
        decode_base64("Pz8-", &mut out).unwrap();
        assert_eq!(out, "??>");

        out.clear();
        decode_base64("Pz8+", &mut out).unwrap();
        assert_eq!(out, "??>");

        out.clear();
        decode_base64("Pz8_", &mut out).unwrap();
        assert_eq!(out, "???");

        out.clear();
        decode_base64("Pz8/", &mut out).unwrap();
        assert_eq!(out, "???");
    }

    #[test]
    fn rejects_invalid_base64_and_non_utf8() {
        let mut out = String::new();
        assert_eq!(
            decode_base64("Zm9vYg=", &mut out),
            Err(Base64Error::InvalidPadding)
        );
        assert_eq!(
            decode_base64("Zm9v==YmFy", &mut out),
            Err(Base64Error::InvalidPadding)
        );
        assert_eq!(
            decode_base64("a", &mut out),
            Err(Base64Error::InvalidLength)
        );
        assert_eq!(
            decode_base64("Zm9v!", &mut out),
            Err(Base64Error::InvalidChar)
        );
        assert_eq!(
            decode_base64("Zm9v-_8", &mut out),
            Err(Base64Error::NotText)
        );
        assert_eq!(decode_base64("test", &mut out), Err(Base64Error::NotText));
    }

    #[test]
    fn strict_base64url_rejects_whitespace_and_standard_chars() {
        let mut bytes = Vec::new();
        assert_eq!(
            decode_base64url_strict("Pz8+", &mut bytes),
            Err(Base64Error::InvalidChar)
        );
        assert_eq!(
            decode_base64url_strict("Zm9v YmFy", &mut bytes),
            Err(Base64Error::InvalidChar)
        );
        decode_base64url_strict("Pz8-", &mut bytes).unwrap();
        assert_eq!(bytes, b"??>");
    }

    #[test]
    fn roundtrip_every_length_up_to_300() {
        let source = "The quick brown fox jumps over the lazy dog. 0123456789! ".repeat(8);
        for len in 0..=300 {
            let slice = &source[..len];
            let mut enc = String::new();
            encode_base64(slice.as_bytes(), &mut enc).unwrap();
            let mut dec = String::new();
            decode_base64(&enc, &mut dec).unwrap();
            assert_eq!(dec, slice, "len {len}");
        }
    }

    #[test]
    fn preview_matches_full_prefix_and_truncates() {
        let short = "hello world";
        let mut p_short = String::new();
        encode_base64_preview(short.as_bytes(), &mut p_short);
        let mut full_short = String::new();
        encode_base64(short.as_bytes(), &mut full_short).unwrap();
        assert_eq!(p_short, full_short);

        let long = "a".repeat(200);
        let mut p_long = String::new();
        encode_base64_preview(long.as_bytes(), &mut p_long);
        let mut full_long = String::new();
        encode_base64(long.as_bytes(), &mut full_long).unwrap();
        assert_eq!(p_long, format!("{}…", &full_long[..120]));
    }
}
