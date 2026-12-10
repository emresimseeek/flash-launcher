//! Password generation with uniform rejection sampling and guaranteed character classes.

use thiserror::Error;

use super::random::{ByteSource, draw_index_u8};

/// Shortest allowed generated password length: still holds every required character class.
pub const PASSWORD_MIN_LEN: usize = 8;
/// Longest allowed generated password length: bounds output size while covering long passkeys.
pub const PASSWORD_MAX_LEN: usize = 128;
/// Default generated password length: exceeds 100 bits of entropy with the default alphabet.
pub const PASSWORD_DEFAULT_LEN: usize = 20;
/// Maximum redraw attempts to satisfy all character classes before failing instead of weakening.
pub const PASSWORD_MAX_DRAWS: usize = 64;

const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &[u8] = b"0123456789";
/// Symbols accepted by sign-up forms that restrict punctuation, needing no shell or URL quoting.
pub const PASSWORD_SYMBOLS: &[u8] = b"!#$%&*+-=?@^_";

const ALPHABET_NO_SYMBOLS: &[u8] =
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const ALPHABET_WITH_SYMBOLS: &[u8] =
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&*+-=?@^_";

/// Why password generation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PasswordError {
    /// Requested length is outside `PASSWORD_MIN_LEN..=PASSWORD_MAX_LEN`.
    #[error("password length out of range")]
    InvalidLength,
    /// Exceeded `PASSWORD_MAX_DRAWS` without hitting every required character class.
    #[error("password draw exhausted")]
    Exhausted,
}

/// Generates a uniform password into `out` containing at least one lowercase letter, one uppercase
/// letter, one digit, and (when `include_symbols` is true) one symbol from `PASSWORD_SYMBOLS`.
pub(crate) fn generate_password(
    src: &mut impl ByteSource,
    len: usize,
    include_symbols: bool,
    out: &mut String,
) -> Result<(), PasswordError> {
    if !(PASSWORD_MIN_LEN..=PASSWORD_MAX_LEN).contains(&len) {
        return Err(PasswordError::InvalidLength);
    }
    let alphabet = if include_symbols {
        ALPHABET_WITH_SYMBOLS
    } else {
        ALPHABET_NO_SYMBOLS
    };
    let bound = u8::try_from(alphabet.len()).unwrap_or(u8::MAX);

    for _ in 0..PASSWORD_MAX_DRAWS {
        out.clear();
        let mut has_lower = false;
        let mut has_upper = false;
        let mut has_digit = false;
        let mut has_symbol = false;
        for _ in 0..len {
            let ch = alphabet[draw_index_u8(src, bound)];
            if LOWER.contains(&ch) {
                has_lower = true;
            } else if UPPER.contains(&ch) {
                has_upper = true;
            } else if DIGITS.contains(&ch) {
                has_digit = true;
            } else if PASSWORD_SYMBOLS.contains(&ch) {
                has_symbol = true;
            }
            out.push(char::from(ch));
        }
        if has_lower && has_upper && has_digit && (!include_symbols || has_symbol) {
            return Ok(());
        }
    }
    out.clear();
    Err(PasswordError::Exhausted)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{
        ALPHABET_WITH_SYMBOLS, DIGITS, LOWER, PASSWORD_DEFAULT_LEN, PASSWORD_MAX_LEN,
        PASSWORD_MIN_LEN, PASSWORD_SYMBOLS, PasswordError, UPPER, generate_password,
    };
    use crate::devtools::random::RandomStream;
    use crate::devtools::random::tests::{ScriptedSource, TEST_KEY};

    #[test]
    fn length_bounds_are_enforced() {
        let stream = RandomStream::new(TEST_KEY);
        let mut out = String::new();
        for bad in [0, 7, 129, 256] {
            let mut reader = stream.made_reader();
            assert_eq!(
                generate_password(&mut reader, bad, true, &mut out),
                Err(PasswordError::InvalidLength)
            );
        }
        for good in [PASSWORD_MIN_LEN, PASSWORD_DEFAULT_LEN, PASSWORD_MAX_LEN] {
            let mut reader = stream.made_reader();
            assert_eq!(generate_password(&mut reader, good, true, &mut out), Ok(()));
            assert_eq!(out.len(), good);
        }
    }

    #[test]
    fn every_class_present_at_min_length_over_10000_draws() {
        let stream = RandomStream::new(TEST_KEY);
        let mut out = String::new();
        for _ in 0..10_000 {
            let mut reader = stream.made_reader();
            generate_password(&mut reader, PASSWORD_MIN_LEN, true, &mut out).expect("password");
            let bytes = out.as_bytes();
            assert_eq!(bytes.len(), PASSWORD_MIN_LEN);
            assert!(bytes.iter().any(|b| LOWER.contains(b)));
            assert!(bytes.iter().any(|b| UPPER.contains(b)));
            assert!(bytes.iter().any(|b| DIGITS.contains(b)));
            assert!(bytes.iter().any(|b| PASSWORD_SYMBOLS.contains(b)));
        }
    }

    #[test]
    fn symbols_off_produces_only_letters_and_digits() {
        let stream = RandomStream::new(TEST_KEY);
        let mut out = String::new();
        for _ in 0..1_000 {
            let mut reader = stream.made_reader();
            generate_password(&mut reader, PASSWORD_DEFAULT_LEN, false, &mut out)
                .expect("password");
            let bytes = out.as_bytes();
            assert!(bytes.iter().any(|b| LOWER.contains(b)));
            assert!(bytes.iter().any(|b| UPPER.contains(b)));
            assert!(bytes.iter().any(|b| DIGITS.contains(b)));
            assert!(!bytes.iter().any(|b| PASSWORD_SYMBOLS.contains(b)));
        }
    }

    #[test]
    fn ten_thousand_password_chars_cover_every_alphabet_member() {
        let stream = RandomStream::new(TEST_KEY);
        let mut seen = HashSet::new();
        let mut out = String::new();
        // 500 * 20 = 10,000 characters.
        for _ in 0..500 {
            let mut reader = stream.made_reader();
            generate_password(&mut reader, PASSWORD_DEFAULT_LEN, true, &mut out).expect("password");
            for &b in out.as_bytes() {
                seen.insert(b);
            }
        }
        assert_eq!(seen.len(), ALPHABET_WITH_SYMBOLS.len());
    }

    #[test]
    fn exhausted_when_stream_never_yields_a_digit() {
        // Indices 0..52 are lowercase and uppercase letters only (no digits or symbols).
        let mut src = ScriptedSource::from_bytes((0..52).collect());
        let mut out = String::new();
        assert_eq!(
            generate_password(&mut src, PASSWORD_MIN_LEN, false, &mut out),
            Err(PasswordError::Exhausted)
        );
        assert_eq!(out, "");
    }
}
