//! Pure Rust RFC 6238 TOTP generator, RFC 4648 Base32 decoder, and `otpauth://totp/...` parser.
//!
//! Uses `ring::hmac` (already a workspace dependency) and holds raw secret bytes in
//! `flash_plugin_host::SecretBytes` so seeds are wiped on drop and redacted in `Debug`.

use std::fmt;

use flash_plugin_host::SecretBytes;
use percent_encoding::percent_decode_str;
use ring::hmac;
use serde::{Deserialize, Serialize};

/// Default TOTP code width.
pub const DEFAULT_DIGITS: u8 = 6;
/// Minimum supported TOTP code width.
pub const MIN_DIGITS: u8 = 6;
/// Maximum supported TOTP code width.
pub const MAX_DIGITS: u8 = 8;
/// Default TOTP time step in seconds.
pub const DEFAULT_PERIOD_SECS: u64 = 30;
/// Minimum accepted TOTP period in seconds.
pub const MIN_PERIOD_SECS: u64 = 15;
/// Maximum accepted TOTP period in seconds.
pub const MAX_PERIOD_SECS: u64 = 300;
/// Maximum raw secret length accepted in bytes.
pub const MAX_SECRET_BYTES: usize = 128;

/// Supported HMAC digest algorithms for RFC 6238 TOTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum OtpAlgorithm {
    /// HMAC-SHA1 (RFC 6238 default).
    #[default]
    Sha1,
    /// HMAC-SHA256.
    Sha256,
    /// HMAC-SHA512.
    Sha512,
}

impl OtpAlgorithm {
    /// Canonical uppercase label used in `otpauth://` URIs and metadata.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha512 => "SHA512",
        }
    }

    /// Parses an `otpauth://` `algorithm=` query parameter (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("sha1") || trimmed.eq_ignore_ascii_case("sha-1") {
            Some(Self::Sha1)
        } else if trimmed.eq_ignore_ascii_case("sha256") || trimmed.eq_ignore_ascii_case("sha-256")
        {
            Some(Self::Sha256)
        } else if trimmed.eq_ignore_ascii_case("sha512") || trimmed.eq_ignore_ascii_case("sha-512")
        {
            Some(Self::Sha512)
        } else {
            None
        }
    }

    fn hmac_alg(self) -> hmac::Algorithm {
        match self {
            Self::Sha1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            Self::Sha256 => hmac::HMAC_SHA256,
            Self::Sha512 => hmac::HMAC_SHA512,
        }
    }
}

/// Errors produced when parsing a Base32 seed, `otpauth://` URI, or generating a TOTP code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtpError {
    /// URI did not start with `otpauth://totp/`.
    UnsupportedScheme,
    /// Required `secret` parameter was missing or empty.
    MissingSecret,
    /// Base32 input contained invalid characters or decoded to an empty/oversized secret.
    InvalidBase32,
    /// Unsupported HMAC algorithm name.
    InvalidAlgorithm,
    /// Digits parameter was outside `6..=8`.
    InvalidDigits,
    /// Period parameter was outside `15..=300` seconds.
    InvalidPeriod,
    /// URI label and issuer were both empty.
    MissingLabel,
}

impl fmt::Display for OtpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedScheme => f.write_str("URI must start with otpauth://totp/"),
            Self::MissingSecret => f.write_str("missing secret parameter"),
            Self::InvalidBase32 => f.write_str("secret is not valid Base32"),
            Self::InvalidAlgorithm => f.write_str("algorithm must be SHA1, SHA256, or SHA512"),
            Self::InvalidDigits => f.write_str("digits must be 6, 7, or 8"),
            Self::InvalidPeriod => f.write_str("period must be between 15 and 300 seconds"),
            Self::MissingLabel => f.write_str("missing account label"),
        }
    }
}

/// Parsed `otpauth://totp/...` provisioning URI. Secret bytes are zeroized on drop and redacted in
/// `Debug`.
#[derive(Clone)]
pub struct OtpUri {
    /// Issuer name (for example `"GitHub"`).
    pub issuer: String,
    /// Account label (for example `"user@example.com"`).
    pub label: String,
    /// Decoded raw secret bytes.
    pub secret: SecretBytes,
    /// Output code digits (6, 7, or 8).
    pub digits: u8,
    /// Time step period in seconds.
    pub period: u64,
    /// HMAC digest algorithm.
    pub algorithm: OtpAlgorithm,
}

impl fmt::Debug for OtpUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtpUri")
            .field("issuer", &self.issuer)
            .field("label", &self.label)
            .field("secret", &"***")
            .field("digits", &self.digits)
            .field("period", &self.period)
            .field("algorithm", &self.algorithm)
            .finish()
    }
}

impl OtpUri {
    /// Parses an `otpauth://totp/<label>?secret=...` provisioning URI.
    pub fn parse(raw: &str) -> Result<Self, OtpError> {
        let trimmed = raw.trim();
        let prefix = "otpauth://totp/";
        let rest = match trimmed.split_at_checked(prefix.len()) {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case(prefix) => rest,
            _ => return Err(OtpError::UnsupportedScheme),
        };
        let (raw_label, query) = rest.split_once('?').ok_or(OtpError::MissingSecret)?;

        let decoded_label = percent_decode_str(raw_label)
            .decode_utf8_lossy()
            .trim()
            .to_owned();
        let (label_issuer, account_label) = match decoded_label.split_once(':') {
            Some((iss, acc)) => (iss.trim().to_owned(), acc.trim().to_owned()),
            None => (String::new(), decoded_label),
        };

        let mut raw_secret: Option<String> = None;
        let mut query_issuer: Option<String> = None;
        let mut digits = DEFAULT_DIGITS;
        let mut period = DEFAULT_PERIOD_SECS;
        let mut algorithm = OtpAlgorithm::Sha1;

        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let decoded_val = percent_decode_str(value).decode_utf8_lossy();
            if key.eq_ignore_ascii_case("secret") {
                raw_secret = Some(decoded_val.into_owned());
            } else if key.eq_ignore_ascii_case("issuer") {
                let iss = decoded_val.trim();
                if !iss.is_empty() {
                    query_issuer = Some(iss.to_owned());
                }
            } else if key.eq_ignore_ascii_case("digits") {
                let parsed = decoded_val
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| OtpError::InvalidDigits)?;
                if !(MIN_DIGITS..=MAX_DIGITS).contains(&parsed) {
                    return Err(OtpError::InvalidDigits);
                }
                digits = parsed;
            } else if key.eq_ignore_ascii_case("period") {
                let parsed = decoded_val
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| OtpError::InvalidPeriod)?;
                if !(MIN_PERIOD_SECS..=MAX_PERIOD_SECS).contains(&parsed) {
                    return Err(OtpError::InvalidPeriod);
                }
                period = parsed;
            } else if key.eq_ignore_ascii_case("algorithm") {
                algorithm = OtpAlgorithm::parse(&decoded_val).ok_or(OtpError::InvalidAlgorithm)?;
            }
        }

        let secret_text = raw_secret.ok_or(OtpError::MissingSecret)?;
        if secret_text.trim().is_empty() {
            return Err(OtpError::MissingSecret);
        }
        let secret = decode_base32(&secret_text)?;

        let issuer = query_issuer.unwrap_or(label_issuer);
        let label = account_label;
        if issuer.is_empty() && label.is_empty() {
            return Err(OtpError::MissingLabel);
        }

        Ok(Self {
            issuer,
            label,
            secret,
            digits,
            period,
            algorithm,
        })
    }

    /// Human-readable display label (`"Issuer (account)"` or whichever is present).
    #[must_use]
    pub fn display_name(&self) -> String {
        format_account_display(&self.issuer, &self.label)
    }
}

/// Formats an account issuer and label into a concise display name.
#[must_use]
pub fn format_account_display(issuer: &str, label: &str) -> String {
    match (issuer.is_empty(), label.is_empty()) {
        (false, false) => format!("{issuer} ({label})"),
        (false, true) => issuer.to_owned(),
        (true, false) => label.to_owned(),
        (true, true) => "2FA Account".to_owned(),
    }
}

/// Decodes RFC 4648 Base32 (case-insensitive, ignoring ASCII whitespace and hyphens, optional `=`
/// padding) into wiped-on-drop [`SecretBytes`].
pub fn decode_base32(input: &str) -> Result<SecretBytes, OtpError> {
    let mut cleaned = Vec::with_capacity(input.len());
    let mut saw_pad = false;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() || byte == b'-' {
            continue;
        }
        if byte == b'=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            return Err(OtpError::InvalidBase32);
        }
        let val = match byte.to_ascii_uppercase() {
            b'A'..=b'Z' => byte.to_ascii_uppercase() - b'A',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => return Err(OtpError::InvalidBase32),
        };
        cleaned.push(val);
    }

    if cleaned.is_empty() || matches!(cleaned.len() % 8, 1 | 3 | 6) {
        wipe_vec(&mut cleaned);
        return Err(OtpError::InvalidBase32);
    }

    let mut decoded = Vec::with_capacity((cleaned.len() * 5) / 8);
    let mut buffer: u32 = 0;
    let mut bits_left: u32 = 0;
    for &val in &cleaned {
        buffer = (buffer << 5) | u32::from(val);
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            let byte = u8::try_from((buffer >> bits_left) & 0xff).unwrap_or(0);
            decoded.push(byte);
        }
    }
    wipe_vec(&mut cleaned);

    if decoded.is_empty() || decoded.len() > MAX_SECRET_BYTES {
        wipe_vec(&mut decoded);
        return Err(OtpError::InvalidBase32);
    }
    Ok(SecretBytes::from_vec(decoded))
}

fn wipe_vec(buf: &mut Vec<u8>) {
    for b in buf.iter_mut() {
        *b = 0;
    }
    buf.clear();
}

/// One generated TOTP code with its remaining validity window in seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpCode {
    /// Zero-padded decimal OTP code (for example `"123456"`).
    pub code: String,
    /// Seconds remaining before the next counter step (`1..=period`).
    pub remaining_secs: u64,
}

/// Computes an RFC 6238 TOTP code for `secret` at Unix timestamp `now_secs`.
pub fn generate_totp(
    secret: &[u8],
    now_secs: u64,
    digits: u8,
    period: u64,
    algorithm: OtpAlgorithm,
) -> Result<TotpCode, OtpError> {
    if secret.is_empty() {
        return Err(OtpError::MissingSecret);
    }
    if !(MIN_DIGITS..=MAX_DIGITS).contains(&digits) {
        return Err(OtpError::InvalidDigits);
    }
    if !(MIN_PERIOD_SECS..=MAX_PERIOD_SECS).contains(&period) {
        return Err(OtpError::InvalidPeriod);
    }

    let counter = now_secs / period;
    let remaining_secs = period - (now_secs % period);
    let msg = counter.to_be_bytes();
    let key = hmac::Key::new(algorithm.hmac_alg(), secret);
    let tag = hmac::sign(&key, &msg);
    let digest = tag.as_ref();

    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let slice = &digest[offset..offset + 4];
    let binary = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) & 0x7fff_ffff;
    let modulo = 10_u32.pow(u32::from(digits));
    let value = binary % modulo;
    let width = usize::from(digits);
    let code = format!("{value:0width$}");

    Ok(TotpCode {
        code,
        remaining_secs,
    })
}

/// Formats a decimal OTP code with a mid-code space for readability (`"123456"` -> `"123 456"`).
#[must_use]
pub fn format_code_display(code: &str) -> String {
    let mid = match code.len() {
        6 | 7 => 3,
        8 => 4,
        _ => return code.to_owned(),
    };
    match code.split_at_checked(mid) {
        Some((head, tail)) => format!("{head} {tail}"),
        None => code.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{OtpError, OtpUri, format_code_display};

    #[test]
    fn uri_whose_scheme_cut_splits_a_letter_is_an_unsupported_scheme() {
        // Byte 15 falls inside the "ç" that replaces the slash.
        assert_eq!(
            OtpUri::parse("otpauth://totpçç?secret=JBSWY3DPEHPK3PXP").err(),
            Some(OtpError::UnsupportedScheme)
        );
    }

    #[test]
    fn six_byte_code_whose_middle_splits_a_letter_is_shown_as_typed() {
        // Byte 3 falls inside the "ş".
        assert_eq!(format_code_display("abşcd"), "abşcd");
    }

    #[test]
    fn eight_byte_code_whose_middle_splits_a_letter_is_shown_as_typed() {
        // Byte 4 falls inside the "ç".
        assert_eq!(format_code_display("abcçdef"), "abcçdef");
    }
}
