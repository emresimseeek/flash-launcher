//! Wiped byte buffer for secrets captured from child processes or held in RAM.

use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::os;

/// Owns a byte buffer whose written bytes are overwritten with zeros on [`Self::clear`] and drop.
///
/// Pre-allocated with a fixed capacity for secret captures so appending up to that capacity never
/// reallocates or leaves an unwiped copy on the heap.
#[derive(Default, PartialEq, Eq)]
pub struct SecretBytes {
    bytes: Vec<u8>,
}

impl Clone for SecretBytes {
    fn clone(&self) -> Self {
        Self::from_slice(&self.bytes)
    }
}

impl SecretBytes {
    /// Creates an empty secret buffer with `capacity` bytes reserved up front.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity),
        }
    }

    /// Creates a secret buffer of `len` zero-initialized bytes.
    #[must_use]
    pub fn zeroed(len: usize) -> Self {
        Self {
            bytes: vec![0u8; len],
        }
    }

    /// Takes ownership of `bytes` without copying so its buffer is wiped on drop.
    #[must_use]
    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    /// Copies `slice` into a newly allocated secret buffer.
    #[must_use]
    pub fn from_slice(slice: &[u8]) -> Self {
        let mut out = Self::with_capacity(slice.len());
        out.bytes.extend_from_slice(slice);
        out
    }

    /// Returns the written bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Returns a mutable slice of the written bytes for in-place reads (for example FFI buffers).
    #[must_use]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    /// Shortens the buffer to `new_len` bytes, volatile-wiping any truncated tail bytes first.
    pub fn truncate_wipe(&mut self, new_len: usize) {
        if new_len < self.bytes.len() {
            os::wipe(&mut self.bytes[new_len..]);
            self.bytes.truncate(new_len);
        }
    }

    /// Returns the number of written bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// True when no bytes are written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Returns the reserved capacity in bytes.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }

    /// Returns the raw pointer to the underlying allocation (for no-reallocation tests).
    #[must_use]
    pub fn as_ptr(&self) -> *const u8 {
        self.bytes.as_ptr()
    }

    /// Appends up to `cap_bytes` total without exceeding capacity; returns `true` when `chunk`
    /// exceeded the remaining space.
    pub fn push_capped(&mut self, chunk: &[u8], cap_bytes: usize) -> bool {
        let limit = cap_bytes.min(self.bytes.capacity());
        let remaining = limit.saturating_sub(self.bytes.len());
        if chunk.len() > remaining {
            self.bytes.extend_from_slice(&chunk[..remaining]);
            true
        } else {
            self.bytes.extend_from_slice(chunk);
            false
        }
    }

    /// Removes at most one trailing LF (and a CR immediately before it) in place, wiping the
    /// trimmed bytes.
    pub fn trim_one_trailing_newline(&mut self) {
        if self.bytes.last() == Some(&b'\n') {
            let new_len = self.bytes.len() - 1;
            os::wipe(&mut self.bytes[new_len..]);
            self.bytes.truncate(new_len);
            if self.bytes.last() == Some(&b'\r') {
                let new_len = self.bytes.len() - 1;
                os::wipe(&mut self.bytes[new_len..]);
                self.bytes.truncate(new_len);
            }
        }
    }

    /// Overwrites every written byte with zero and resets the length to 0 while keeping capacity.
    pub fn clear(&mut self) {
        os::wipe(&mut self.bytes);
        self.bytes.clear();
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        os::wipe(&mut self.bytes);
    }
}

impl Deref for SecretBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretBytes(***)")
    }
}

/// Valid UTF-8 secret text backed by [`SecretBytes`], volatile-zeroed on [`Self::clear`] and drop.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretString(SecretBytes);

impl SecretString {
    /// Copies `text` into a newly allocated secret string.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self(SecretBytes::from_slice(text.as_bytes()))
    }

    /// Takes ownership of `text`'s heap buffer without copying so it is wiped on drop.
    #[must_use]
    pub fn from_string(text: String) -> Self {
        Self(SecretBytes::from_vec(text.into_bytes()))
    }

    /// Returns the underlying secret text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.0.as_bytes()).unwrap_or("")
    }

    /// Returns the UTF-8 byte slice.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    /// Returns the length in UTF-8 bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Volatile-zeroes all bytes and resets length to 0.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl Deref for SecretString {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for SecretString {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::from_string(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::from_text(value)
    }
}

impl PartialEq<str> for SecretString {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SecretString {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for SecretString {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl Serialize for SecretString {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_string(s))
    }
}

#[cfg(test)]
mod tests {
    use super::{SecretBytes, SecretString};

    #[test]
    fn debug_redacts_secret_bytes() {
        let secret = SecretBytes::from_slice(b"canary-secret-12345");
        let rendered = format!("{secret:?}");
        assert_eq!(rendered, "SecretBytes(***)");
        assert!(!rendered.contains("canary"));
    }

    #[test]
    fn secret_string_redacts_and_roundtrips_serde() {
        let secret = SecretString::from_text("canary-token-xyz");
        assert_eq!(format!("{secret:?}"), "***");
        assert_eq!(secret, "canary-token-xyz");
        let json = serde_json::to_string(&secret).unwrap();
        let decoded: SecretString = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, secret);
    }

    #[test]
    fn truncate_wipe_shrinks_and_wipes_tail() {
        let mut buf = SecretBytes::zeroed(16);
        buf.as_mut_slice()[..8].copy_from_slice(b"12345678");
        buf.truncate_wipe(4);
        assert_eq!(buf.as_bytes(), b"1234");
    }

    #[test]
    fn clear_wipes_written_bytes() {
        let mut secret = SecretBytes::from_slice(b"top-secret");
        secret.clear();
        assert!(secret.is_empty());
    }

    #[test]
    fn trim_one_trailing_newline_strips_crlf_or_lf_once() {
        let mut lf = SecretBytes::from_slice(b"pass\n\n");
        lf.trim_one_trailing_newline();
        assert_eq!(lf.as_bytes(), b"pass\n");

        let mut crlf = SecretBytes::from_slice(b"pass\r\n");
        crlf.trim_one_trailing_newline();
        assert_eq!(crlf.as_bytes(), b"pass");

        let mut plain = SecretBytes::from_slice(b"pass");
        plain.trim_one_trailing_newline();
        assert_eq!(plain.as_bytes(), b"pass");
    }
}
