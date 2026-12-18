//! Zero-dependency hex and URL-safe Base64 encoding helpers plus constant-time equality.

use flash_plugin_host::secret::SecretBytes;

use crate::AgentError;

/// Overwrites a stack or slice secret buffer with zeroes and inhibits dead-store elimination.
pub fn wipe_bytes(buf: &mut [u8]) {
    buf.fill(0);
    std::hint::black_box(buf);
}

/// Zeroizes a heap `String` containing sensitive encoded key material via [`SecretBytes`].
pub fn wipe_string(s: String) {
    drop(SecretBytes::from_vec(s.into_bytes()));
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const B64URL_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Constant-time equality comparison for authentication tags, digests, and MACs.
#[must_use]
pub fn ct_eq(lhs: &[u8], rhs: &[u8]) -> bool {
    if lhs.len() != rhs.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in lhs.iter().zip(rhs.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// Encodes `bytes` as lowercase hexadecimal.
#[must_use]
pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX_LOWER[(b >> 4) as usize]));
        out.push(char::from(HEX_LOWER[(b & 0x0f) as usize]));
    }
    out
}

/// Decodes a hexadecimal string into raw bytes.
pub fn hex_decode(input: &str) -> Result<Vec<u8>, AgentError> {
    let raw = input.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return Err(AgentError::InvalidInput("odd hex length".into()));
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    let (pairs, _) = raw.as_chunks::<2>();
    for pair in pairs {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Decodes a fixed-size 32-byte hexadecimal string.
pub fn hex_decode_32(input: &str) -> Result<[u8; 32], AgentError> {
    let bytes = hex_decode(input)?;
    bytes
        .try_into()
        .map_err(|_| AgentError::InvalidInput("expected 32-byte hex value".into()))
}

fn hex_nibble(byte: u8) -> Result<u8, AgentError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(AgentError::InvalidInput("invalid hex character".into())),
    }
}

/// Encodes `bytes` as unpadded URL-safe Base64 (RFC 4648 section 5).
#[must_use]
pub fn b64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (chunks, rem) = bytes.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(char::from(B64URL_ALPHABET[((n >> 18) & 0x3f) as usize]));
        out.push(char::from(B64URL_ALPHABET[((n >> 12) & 0x3f) as usize]));
        out.push(char::from(B64URL_ALPHABET[((n >> 6) & 0x3f) as usize]));
        out.push(char::from(B64URL_ALPHABET[(n & 0x3f) as usize]));
    }
    if rem.len() == 1 {
        let n = u32::from(rem[0]) << 16;
        out.push(char::from(B64URL_ALPHABET[((n >> 18) & 0x3f) as usize]));
        out.push(char::from(B64URL_ALPHABET[((n >> 12) & 0x3f) as usize]));
    } else if rem.len() == 2 {
        let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
        out.push(char::from(B64URL_ALPHABET[((n >> 18) & 0x3f) as usize]));
        out.push(char::from(B64URL_ALPHABET[((n >> 12) & 0x3f) as usize]));
        out.push(char::from(B64URL_ALPHABET[((n >> 6) & 0x3f) as usize]));
    }
    out
}

/// Decodes an unpadded (or `=`-padded) URL-safe Base64 string.
pub fn b64url_decode(input: &str) -> Result<Vec<u8>, AgentError> {
    let trimmed = input.trim_end_matches('=').as_bytes();
    if trimmed.len() % 4 == 1 {
        return Err(AgentError::InvalidInput("invalid base64url length".into()));
    }
    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    let (chunks, rem) = trimmed.as_chunks::<4>();
    for chunk in chunks {
        let s0 = u32::from(b64url_val(chunk[0])?);
        let s1 = u32::from(b64url_val(chunk[1])?);
        let s2 = u32::from(b64url_val(chunk[2])?);
        let s3 = u32::from(b64url_val(chunk[3])?);
        let packed = (s0 << 18) | (s1 << 12) | (s2 << 6) | s3;
        out.push(((packed >> 16) & 0xff) as u8);
        out.push(((packed >> 8) & 0xff) as u8);
        out.push((packed & 0xff) as u8);
    }
    if rem.len() == 2 {
        let a = u32::from(b64url_val(rem[0])?);
        let b = u32::from(b64url_val(rem[1])?);
        if (b & 0x0f) != 0 {
            return Err(AgentError::InvalidInput(
                "non-canonical base64url trailing bits".into(),
            ));
        }
        let n = (a << 18) | (b << 12);
        out.push(((n >> 16) & 0xff) as u8);
    } else if rem.len() == 3 {
        let a = u32::from(b64url_val(rem[0])?);
        let b = u32::from(b64url_val(rem[1])?);
        let c = u32::from(b64url_val(rem[2])?);
        if (c & 0x03) != 0 {
            return Err(AgentError::InvalidInput(
                "non-canonical base64url trailing bits".into(),
            ));
        }
        let n = (a << 18) | (b << 12) | (c << 6);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
    }
    Ok(out)
}

/// Decodes a URL-safe Base64 string into a fixed 16-byte array.
pub fn b64url_decode_16(input: &str) -> Result<[u8; 16], AgentError> {
    let bytes = b64url_decode(input)?;
    bytes
        .try_into()
        .map_err(|_| AgentError::InvalidInput("expected 16-byte base64url value".into()))
}

/// Decodes a URL-safe Base64 string into a fixed 32-byte array.
pub fn b64url_decode_32(input: &str) -> Result<[u8; 32], AgentError> {
    let bytes = b64url_decode(input)?;
    bytes
        .try_into()
        .map_err(|_| AgentError::InvalidInput("expected 32-byte base64url value".into()))
}

fn b64url_val(byte: u8) -> Result<u8, AgentError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'-' => Ok(62),
        b'_' => Ok(63),
        _ => Err(AgentError::InvalidInput(
            "invalid base64url character".into(),
        )),
    }
}

/// Fills `dest` with OS CSPRNG bytes via `getrandom`.
pub fn fill_random(dest: &mut [u8]) -> Result<(), AgentError> {
    getrandom::fill(dest)
        .map_err(|_| AgentError::InvalidInput("system random generator unavailable".into()))
}
