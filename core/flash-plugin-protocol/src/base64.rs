//! Strict RFC 4648 standard base64 encoder and decoder.
//!
//! Refuses whitespace, missing padding, invalid alphabet bytes, and non-zero trailing bits.

use std::fmt;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const DECODE_TABLE: [u8; 256] = {
    let mut table = [0xFFu8; 256];
    let mut i: u8 = 0;
    while i < 64 {
        table[ALPHABET[i as usize] as usize] = i;
        i += 1;
    }
    table
};

const URL_DECODE_TABLE: [u8; 256] = {
    let mut table = [0xFFu8; 256];
    let mut i: u8 = 0;
    while i < 64 {
        table[URL_ALPHABET[i as usize] as usize] = i;
        i += 1;
    }
    table
};

/// Why base64 decoding failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base64Error {
    /// Input length is not a multiple of 4.
    InvalidLength,
    /// Input contains a byte outside the standard alphabet or misplaced padding.
    InvalidByte,
    /// The final quantum has non-zero unused trailing bits.
    NonZeroTrailingBits,
}

impl fmt::Display for Base64Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Base64Error::InvalidLength => f.write_str("base64 length is not a multiple of 4"),
            Base64Error::InvalidByte => f.write_str("invalid base64 character or padding"),
            Base64Error::NonZeroTrailingBits => f.write_str("non-zero trailing bits in base64"),
        }
    }
}

impl std::error::Error for Base64Error {}

/// Encodes `input` using the standard RFC 4648 alphabet with `=` padding.
#[must_use]
pub fn encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let out_len = input.len().div_ceil(3) * 4;
    let mut out = Vec::with_capacity(out_len);
    let (chunks, remainder) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize]);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize]);
        out.push(ALPHABET[((n >> 6) & 0x3F) as usize]);
        out.push(ALPHABET[(n & 0x3F) as usize]);
    }
    match remainder {
        [a] => {
            let n = u32::from(*a) << 16;
            out.push(ALPHABET[((n >> 18) & 0x3F) as usize]);
            out.push(ALPHABET[((n >> 12) & 0x3F) as usize]);
            out.push(b'=');
            out.push(b'=');
        }
        [a, b] => {
            let n = (u32::from(*a) << 16) | (u32::from(*b) << 8);
            out.push(ALPHABET[((n >> 18) & 0x3F) as usize]);
            out.push(ALPHABET[((n >> 12) & 0x3F) as usize]);
            out.push(ALPHABET[((n >> 6) & 0x3F) as usize]);
            out.push(b'=');
        }
        _ => {}
    }
    // Every pushed byte is ASCII from ALPHABET or '='.
    String::from_utf8(out).unwrap_or_default()
}

/// Decodes strict RFC 4648 standard base64 with mandatory `=` padding.
pub fn decode(input: &str) -> Result<Vec<u8>, Base64Error> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err(Base64Error::InvalidLength);
    }
    let (chunks, _) = bytes.as_chunks::<4>();
    let groups = chunks.len();
    let mut out = Vec::with_capacity(groups * 3);
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == groups;
        decode_group(chunk, is_last, &mut out)?;
    }
    Ok(out)
}

fn decode_group(chunk: &[u8], is_last: bool, out: &mut Vec<u8>) -> Result<(), Base64Error> {
    let a = DECODE_TABLE[usize::from(chunk[0])];
    let b = DECODE_TABLE[usize::from(chunk[1])];
    if a == 0xFF || b == 0xFF {
        return Err(Base64Error::InvalidByte);
    }
    if chunk[2] == b'=' {
        if !is_last || chunk[3] != b'=' {
            return Err(Base64Error::InvalidByte);
        }
        if (b & 0x0F) != 0 {
            return Err(Base64Error::NonZeroTrailingBits);
        }
        out.push((a << 2) | (b >> 4));
        return Ok(());
    }
    let c = DECODE_TABLE[usize::from(chunk[2])];
    if c == 0xFF {
        return Err(Base64Error::InvalidByte);
    }
    if chunk[3] == b'=' {
        if !is_last {
            return Err(Base64Error::InvalidByte);
        }
        if (c & 0x03) != 0 {
            return Err(Base64Error::NonZeroTrailingBits);
        }
        out.push((a << 2) | (b >> 4));
        out.push((b << 4) | (c >> 2));
        return Ok(());
    }
    let d = DECODE_TABLE[usize::from(chunk[3])];
    if d == 0xFF {
        return Err(Base64Error::InvalidByte);
    }
    out.push((a << 2) | (b >> 4));
    out.push((b << 4) | (c >> 2));
    out.push((c << 6) | d);
    Ok(())
}

/// Encodes `input` using the RFC 4648 URL-safe alphabet without `=` padding.
#[must_use]
pub fn encode_url_nopad(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let out_len = (input.len() * 4).div_ceil(3);
    let mut out = Vec::with_capacity(out_len);
    let (chunks, remainder) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(URL_ALPHABET[((n >> 18) & 0x3F) as usize]);
        out.push(URL_ALPHABET[((n >> 12) & 0x3F) as usize]);
        out.push(URL_ALPHABET[((n >> 6) & 0x3F) as usize]);
        out.push(URL_ALPHABET[(n & 0x3F) as usize]);
    }
    match remainder {
        [a] => {
            let n = u32::from(*a) << 16;
            out.push(URL_ALPHABET[((n >> 18) & 0x3F) as usize]);
            out.push(URL_ALPHABET[((n >> 12) & 0x3F) as usize]);
        }
        [a, b] => {
            let n = (u32::from(*a) << 16) | (u32::from(*b) << 8);
            out.push(URL_ALPHABET[((n >> 18) & 0x3F) as usize]);
            out.push(URL_ALPHABET[((n >> 12) & 0x3F) as usize]);
            out.push(URL_ALPHABET[((n >> 6) & 0x3F) as usize]);
        }
        _ => {}
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Decodes strict RFC 4648 URL-safe base64 without `=` padding.
pub fn decode_url_nopad(input: &str) -> Result<Vec<u8>, Base64Error> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() % 4 == 1 {
        return Err(Base64Error::InvalidLength);
    }
    let mut out = Vec::with_capacity((bytes.len() * 3) / 4);
    let (chunks, remainder) = bytes.as_chunks::<4>();
    for chunk in chunks {
        let a = URL_DECODE_TABLE[usize::from(chunk[0])];
        let b = URL_DECODE_TABLE[usize::from(chunk[1])];
        let c = URL_DECODE_TABLE[usize::from(chunk[2])];
        let d = URL_DECODE_TABLE[usize::from(chunk[3])];
        if (a | b | c | d) == 0xFF {
            return Err(Base64Error::InvalidByte);
        }
        out.push((a << 2) | (b >> 4));
        out.push((b << 4) | (c >> 2));
        out.push((c << 6) | d);
    }
    match remainder {
        [c0, c1] => {
            let a = URL_DECODE_TABLE[usize::from(*c0)];
            let b = URL_DECODE_TABLE[usize::from(*c1)];
            if (a | b) == 0xFF {
                return Err(Base64Error::InvalidByte);
            }
            if (b & 0x0F) != 0 {
                return Err(Base64Error::NonZeroTrailingBits);
            }
            out.push((a << 2) | (b >> 4));
        }
        [c0, c1, c2] => {
            let a = URL_DECODE_TABLE[usize::from(*c0)];
            let b = URL_DECODE_TABLE[usize::from(*c1)];
            let c = URL_DECODE_TABLE[usize::from(*c2)];
            if (a | b | c) == 0xFF {
                return Err(Base64Error::InvalidByte);
            }
            if (c & 0x03) != 0 {
                return Err(Base64Error::NonZeroTrailingBits);
            }
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        }
        _ => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4648_test_vectors() {
        let vectors: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in vectors {
            assert_eq!(encode(plain), *encoded);
            assert_eq!(decode(encoded), Ok(plain.to_vec()));
        }
    }

    #[test]
    fn strict_decode_rejects_bad_inputs() {
        assert_eq!(decode("Zg"), Err(Base64Error::InvalidLength));
        assert_eq!(decode("Zg="), Err(Base64Error::InvalidLength));
        assert_eq!(decode("Zm9v\n"), Err(Base64Error::InvalidLength));
        assert_eq!(decode(" Zm9"), Err(Base64Error::InvalidByte));
        assert_eq!(decode("Zm 9"), Err(Base64Error::InvalidByte));
        assert_eq!(decode("Zg==Zg=="), Err(Base64Error::InvalidByte));
        assert_eq!(decode("Zm8=Zm8="), Err(Base64Error::InvalidByte));
        assert_eq!(decode("Zg=A"), Err(Base64Error::InvalidByte));
        assert_eq!(decode("===="), Err(Base64Error::InvalidByte));
        // Non-zero trailing bits in 1-byte and 2-byte padded groups.
        assert_eq!(decode("Zh=="), Err(Base64Error::NonZeroTrailingBits));
        assert_eq!(decode("Zm9="), Err(Base64Error::NonZeroTrailingBits));
    }

    #[test]
    fn round_trips_all_byte_values() {
        let all: Vec<u8> = (0u8..=255).collect();
        let encoded = encode(&all);
        assert_eq!(decode(&encoded), Ok(all));
    }
}
