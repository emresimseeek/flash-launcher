//! PKCE SHA-256 verifier/challenge, CSRF state, and grant id generation using `ring`.
//!
//! All secret values stay in RAM for the authorization's lifetime and are redacted in `Debug`.

use std::fmt;

use flash_plugin_protocol::base64::encode_url_nopad;
use ring::digest::{self, SHA256};
use ring::rand::{SecureRandom, SystemRandom};

/// Random bytes for a PKCE `code_verifier` (32 bytes -> 43 base64url chars, RFC 7636 section 4.1).
pub const VERIFIER_BYTES: usize = 32;
/// Random bytes for a transaction-specific `state` parameter (32 bytes -> 43 base64url chars).
pub const STATE_BYTES: usize = 32;
/// Random bytes for a grant identifier (16 bytes -> 32 lowercase hex chars).
pub const GRANT_ID_BYTES: usize = 16;

/// Ephemeral PKCE and CSRF secrets for one in-flight browser authorization.
#[derive(Clone, PartialEq, Eq)]
pub struct PkceSecrets {
    /// 43-character base64url verifier sent only on the token exchange.
    pub code_verifier: String,
    /// 43-character base64url SHA-256 challenge sent on the authorize URL.
    pub code_challenge: String,
    /// Transaction-specific CSRF state value.
    pub state: String,
}

impl fmt::Debug for PkceSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PkceSecrets")
            .field("code_verifier", &"***")
            .field("code_challenge", &"***")
            .field("state", &"***")
            .finish()
    }
}

/// Computes `BASE64URL-NOPAD(SHA256(ASCII(verifier)))` per RFC 7636 section 4.2.
#[must_use]
pub fn sha256_challenge(verifier: &str) -> String {
    let hash = digest::digest(&SHA256, verifier.as_bytes());
    encode_url_nopad(hash.as_ref())
}

/// Generates fresh PKCE SHA-256 secrets and a fresh `state` using OS CSPRNG (`ring::SystemRandom`).
#[must_use]
pub fn generate_pkce() -> Option<PkceSecrets> {
    let rng = SystemRandom::new();
    let mut verifier_raw = [0u8; VERIFIER_BYTES];
    let mut state_raw = [0u8; STATE_BYTES];
    rng.fill(&mut verifier_raw).ok()?;
    rng.fill(&mut state_raw).ok()?;
    let code_verifier = encode_url_nopad(&verifier_raw);
    let code_challenge = sha256_challenge(&code_verifier);
    let state = encode_url_nopad(&state_raw);
    Some(PkceSecrets {
        code_verifier,
        code_challenge,
        state,
    })
}

/// Generates a 32-character lowercase hex grant identifier.
#[must_use]
pub fn generate_grant_id() -> Option<String> {
    let rng = SystemRandom::new();
    let mut raw = [0u8; GRANT_ID_BYTES];
    rng.fill(&mut raw).ok()?;
    Some(hex_lower(&raw))
}

/// Constant-time byte-slice comparison for CSRF `state` verification.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Encodes `bytes` as lowercase hex.
#[must_use]
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0F)] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn rfc7636_appendix_b_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(sha256_challenge(verifier), expected);
    }

    #[test]
    fn generated_verifiers_and_states_are_unique_and_valid() {
        let mut verifiers = HashSet::with_capacity(10_000);
        let mut states = HashSet::with_capacity(10_000);
        for _ in 0..10_000 {
            let secrets = generate_pkce().expect("csprng");
            assert_eq!(secrets.code_verifier.len(), 43);
            assert_eq!(secrets.code_challenge.len(), 43);
            assert_eq!(secrets.state.len(), 43);
            assert!(
                secrets
                    .code_verifier
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            );
            assert!(verifiers.insert(secrets.code_verifier));
            assert!(states.insert(secrets.state));
        }
    }

    #[test]
    fn constant_time_eq_matches_and_rejects() {
        assert!(constant_time_eq(b"abc123", b"abc123"));
        assert!(!constant_time_eq(b"abc123", b"abc124"));
        assert!(!constant_time_eq(b"abc123", b"abc12"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn pkce_secrets_debug_redacts_all_fields() {
        let secrets = generate_pkce().expect("csprng");
        let dbg = format!("{secrets:?}");
        assert!(!dbg.contains(&secrets.code_verifier));
        assert!(!dbg.contains(&secrets.code_challenge));
        assert!(!dbg.contains(&secrets.state));
        assert!(dbg.contains("***"));
    }
}
