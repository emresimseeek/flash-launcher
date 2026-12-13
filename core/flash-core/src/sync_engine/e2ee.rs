//! Opt-in client-side end-to-end encryption (E2EE) for Flash Cloud Sync.
//!
//! - Uses `ring::rand::SystemRandom` (256-bit Master Key), `ring::hkdf::HKDF_SHA256` (per-item
//!   subkey derivation), and `ring::aead::CHACHA20_POLY1305` (AEAD with item-key AAD).
//! - The 256-bit Master Key is held in volatile-zeroed [`SecretBytes`] and stored exclusively in
//!   the OS Keychain / Credential Manager via [`HostServices`]. It is NEVER written to
//!   `config.toml` and NEVER logged.
//! - User-exportable Recovery Keys use Crockford Base32 encoding of `32-byte key || 2-byte BLAKE3
//!   checksum` formatted as `FLSH-XXXX-XXXX-...` (14 groups of 4 chars).
//! - Wire blobs inside `Change.value` use `{"__flash_e2ee_v1":{"alg":"chacha20poly1305",...}}`,
//!   which fits transparently inside `flash-cloud`'s opaque UTF-8 `ITEM_VALUE_BYTES` (65,536 B)
//!   limit with zero server changes required.

use std::fmt;
use std::sync::Arc;

use flash_plugin_host::{SecretBytes, SecretString};
use flash_plugin_protocol::base64::{decode as b64_decode, encode as b64_encode};
use flash_types::sync::limits::ITEM_VALUE_BYTES;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::cloud::{HostServices, SecretReadResult};
use crate::error::Error;

/// Keychain prefix for the Cloud Sync E2EE 256-bit master key.
pub const E2EE_KEYCHAIN_PREFIX: &str = "flash.sync.e2ee.";
/// Recovery key human-readable prefix (`FLSH-XXXX-...`).
pub const RECOVERY_KEY_PREFIX: &str = "FLSH";

const MASTER_KEY_LEN: usize = 32;
const CHECKSUM_LEN: usize = 2;
const RECOVERY_RAW_LEN: usize = MASTER_KEY_LEN + CHECKSUM_LEN;
const NONCE_LEN: usize = 12;
const HKDF_SALT: &[u8] = b"flash-sync-e2ee-v1";
const KID_DOMAIN: &[u8] = b"flash-sync-e2ee-kid-v1:";
const CHECKSUM_DOMAIN: &[u8] = b"flash-sync-e2ee-rk-v1:";
const ENVELOPE_PREFIX: &str = "{\"__flash_e2ee_v1\":";
const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Error returned by client-side E2EE encrypt/decrypt/key operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum E2eeError {
    /// Master key is missing from OS Keychain.
    KeyMissing,
    /// Ciphertext `kid` does not match the active local master key.
    KeyMismatch,
    /// Ciphertext or recovery key failed authentication / checksum verification.
    InvalidOrCorrupted,
    /// Sealed ciphertext envelope exceeds `flash-cloud`'s 65,536-byte item limit.
    TooLarge,
    /// Cryptographic primitive or OS keychain failed.
    Internal,
}

impl E2eeError {
    /// Maps into a core [`Error`] without leaking any key material.
    #[must_use]
    pub fn into_core_error(self) -> Error {
        match self {
            Self::KeyMissing => Error::NotFound {
                what: "cloud sync encryption key not found in OS keychain",
            },
            Self::KeyMismatch => Error::InvalidArgument {
                what: "cloud sync encryption key does not match this record",
            },
            Self::InvalidOrCorrupted => Error::InvalidArgument {
                what: "invalid recovery key or corrupted encrypted sync record",
            },
            Self::TooLarge => Error::InvalidArgument {
                what: "encrypted sync record exceeds cloud item byte limit",
            },
            Self::Internal => Error::Internal {
                message: "cloud sync encryption error".to_owned(),
            },
        }
    }
}

/// 256-bit client-side Cloud Sync Master Key wrapped in volatile-zeroed [`SecretBytes`].
pub struct E2eeMasterKey {
    bytes: SecretBytes,
    kid: String,
}

impl fmt::Debug for E2eeMasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("E2eeMasterKey")
            .field("kid", &self.kid)
            .field("bytes", &"[redacted]")
            .finish()
    }
}

impl E2eeMasterKey {
    /// Generates a fresh cryptographically random 256-bit Master Key.
    pub fn generate() -> Result<Self, E2eeError> {
        let rng = SystemRandom::new();
        let mut raw = vec![0_u8; MASTER_KEY_LEN];
        rng.fill(&mut raw).map_err(|_| E2eeError::Internal)?;
        Self::from_bytes(SecretBytes::from_vec(raw))
    }

    /// Wraps an existing 32-byte key in `SecretBytes` and computes its non-secret 8-hex `kid`.
    pub fn from_bytes(bytes: SecretBytes) -> Result<Self, E2eeError> {
        if bytes.as_bytes().len() != MASTER_KEY_LEN {
            return Err(E2eeError::InvalidOrCorrupted);
        }
        let kid = compute_kid(bytes.as_bytes());
        Ok(Self { bytes, kid })
    }

    /// Non-secret 8-hex fingerprint of this master key (safe to store in `[sync_e2ee] key_fingerprint`).
    #[must_use]
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// Raw 32-byte slice (used only for Keychain persistence and HKDF derivation).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.as_bytes()
    }

    /// Encodes this 256-bit master key as a checksummed Crockford Base32 Recovery Key
    /// (`FLSH-XXXX-XXXX-...`, 14 groups of 4 chars) inside a volatile-zeroed [`SecretString`].
    #[must_use]
    pub fn to_recovery_key(&self) -> SecretString {
        let mut raw = [0_u8; RECOVERY_RAW_LEN];
        raw[..MASTER_KEY_LEN].copy_from_slice(self.bytes.as_bytes());
        let csum = recovery_checksum(self.bytes.as_bytes());
        raw[MASTER_KEY_LEN..].copy_from_slice(&csum);
        let encoded = encode_crockford_base32(&raw);
        // Zero local stack copy before returning.
        raw.fill(0);
        let mut formatted = String::with_capacity(RECOVERY_KEY_PREFIX.len() + 1 + 56 + 13);
        formatted.push_str(RECOVERY_KEY_PREFIX);
        for chunk in encoded.as_bytes().chunks(4) {
            formatted.push('-');
            for &ch in chunk {
                formatted.push(char::from(ch));
            }
        }
        SecretString::from_string(formatted)
    }

    /// Parses and verifies a user-entered Recovery Key (`FLSH-...` or `FLASH-...`, case-insensitive).
    pub fn from_recovery_key(input: &str) -> Result<Self, E2eeError> {
        let cleaned = strip_recovery_prefix_and_sep(input);
        let decoded = decode_crockford_base32(&cleaned)?;
        if decoded.len() != RECOVERY_RAW_LEN {
            return Err(E2eeError::InvalidOrCorrupted);
        }
        let key_slice = &decoded[..MASTER_KEY_LEN];
        let expected = recovery_checksum(key_slice);
        if decoded[MASTER_KEY_LEN..] != expected {
            return Err(E2eeError::InvalidOrCorrupted);
        }
        Self::from_bytes(SecretBytes::from_slice(key_slice))
    }

    /// Encrypts one sync record's plaintext JSON into a `{"__flash_e2ee_v1": ...}` wire envelope,
    /// optionally binding `base_rev` into the authenticated associated data to resist replay.
    pub fn encrypt_record(&self, item_key: &str, plaintext: &str) -> Result<String, E2eeError> {
        self.encrypt_record_with_base(item_key, plaintext, None)
    }

    /// Encrypts one sync record and binds `base_rev` into the AEAD AAD when provided.
    pub fn encrypt_record_with_base(
        &self,
        item_key: &str,
        plaintext: &str,
        base_rev: Option<i64>,
    ) -> Result<String, E2eeError> {
        let subkey = derive_item_key(self.bytes.as_bytes(), item_key)?;
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, subkey.as_bytes())
            .map_err(|_| E2eeError::Internal)?;
        let aead = LessSafeKey::new(unbound);

        let rng = SystemRandom::new();
        let mut nonce_bytes = [0_u8; NONCE_LEN];
        rng.fill(&mut nonce_bytes)
            .map_err(|_| E2eeError::Internal)?;
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);

        let auth_data = e2ee_aad(item_key, base_rev);
        let mut buf = plaintext.as_bytes().to_vec();
        aead.seal_in_place_append_tag(nonce, Aad::from(auth_data.as_bytes()), &mut buf)
            .map_err(|_| E2eeError::Internal)?;

        let envelope = WireEnvelope {
            inner: WireEnvelopeInner {
                alg: "chacha20poly1305".to_owned(),
                kid: self.kid.clone(),
                n: b64_encode(&nonce_bytes),
                ct: b64_encode(&buf),
                base_rev,
            },
        };
        let encoded = serde_json::to_string(&envelope).map_err(|_| E2eeError::Internal)?;
        if encoded.len() > ITEM_VALUE_BYTES {
            return Err(E2eeError::TooLarge);
        }
        Ok(encoded)
    }

    /// Decrypts a `{"__flash_e2ee_v1": ...}` wire envelope back into plaintext JSON.
    pub fn decrypt_record(&self, item_key: &str, raw: &str) -> Result<String, E2eeError> {
        self.decrypt_record_with_meta(item_key, raw)
            .map(|(plain, _)| plain)
    }

    /// Decrypts a `{"__flash_e2ee_v1": ...}` wire envelope and returns `(plaintext, base_rev)`.
    pub fn decrypt_record_with_meta(
        &self,
        item_key: &str,
        raw: &str,
    ) -> Result<(String, Option<i64>), E2eeError> {
        let envelope: WireEnvelope =
            serde_json::from_str(raw).map_err(|_| E2eeError::InvalidOrCorrupted)?;
        if envelope.inner.alg != "chacha20poly1305" {
            return Err(E2eeError::InvalidOrCorrupted);
        }
        if envelope.inner.kid != self.kid {
            return Err(E2eeError::KeyMismatch);
        }
        let nonce_vec = b64_decode(&envelope.inner.n).map_err(|_| E2eeError::InvalidOrCorrupted)?;
        let nonce_arr: [u8; NONCE_LEN] = nonce_vec
            .try_into()
            .map_err(|_| E2eeError::InvalidOrCorrupted)?;
        let mut ct = b64_decode(&envelope.inner.ct).map_err(|_| E2eeError::InvalidOrCorrupted)?;

        let subkey = derive_item_key(self.bytes.as_bytes(), item_key)?;
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, subkey.as_bytes())
            .map_err(|_| E2eeError::Internal)?;
        let aead = LessSafeKey::new(unbound);
        let nonce = Nonce::assume_unique_for_key(nonce_arr);
        let auth_data = e2ee_aad(item_key, envelope.inner.base_rev);
        let plain = aead
            .open_in_place(nonce, Aad::from(auth_data.as_bytes()), &mut ct)
            .map_err(|_| E2eeError::InvalidOrCorrupted)?;
        let text = String::from_utf8(plain.to_vec()).map_err(|_| E2eeError::InvalidOrCorrupted)?;
        Ok((text, envelope.inner.base_rev))
    }
}

fn e2ee_aad(item_key: &str, base_rev: Option<i64>) -> String {
    match base_rev {
        Some(rev) => format!("flash-sync-e2ee:v1:{item_key}:b:{rev}"),
        None => format!("flash-sync-e2ee:v1:{item_key}"),
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct WireEnvelope {
    #[serde(rename = "__flash_e2ee_v1")]
    inner: WireEnvelopeInner,
}

#[derive(Debug, Serialize, Deserialize)]
struct WireEnvelopeInner {
    alg: String,
    kid: String,
    n: String,
    ct: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_rev: Option<i64>,
}

/// Fast check whether a sync `Change.value` / `ItemState.value` carries an E2EE envelope.
#[must_use]
pub fn is_e2ee_envelope(raw: &str) -> bool {
    raw.trim_start().starts_with(ENVELOPE_PREFIX)
}

/// Computes the deterministic `SyncKnownRow` digest when E2EE is active with key `kid`, ensuring
/// unchanged items never re-encrypt while turning E2EE on or rotating keys triggers one upgrade.
#[must_use]
pub fn e2ee_known_digest(kid: &str, plaintext: &str) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"flash-sync-e2ee-known-v1:");
    hasher.update(kid.as_bytes());
    hasher.update(b":");
    hasher.update(plaintext.as_bytes());
    *hasher.finalize().as_bytes()
}

/// Computes the OS Keychain secret key name scoped to `origin_canonical` (or `"default"`).
#[must_use]
pub fn keychain_key_name(origin_canonical: Option<&str>) -> String {
    match origin_canonical.map(str::trim).filter(|s| !s.is_empty()) {
        Some(origin) => {
            let hash = blake3::hash(origin.as_bytes()).to_hex();
            format!("{E2EE_KEYCHAIN_PREFIX}{}", &hash[..8])
        }
        None => format!("{E2EE_KEYCHAIN_PREFIX}default"),
    }
}

/// Saves `key` into OS Keychain / Credential Manager via `host` (off the calling thread).
pub fn store_master_key(
    host: &Arc<dyn HostServices>,
    origin_canonical: Option<&str>,
    key: &E2eeMasterKey,
) -> Result<(), Error> {
    let secret_key = keychain_key_name(origin_canonical);
    let host = Arc::clone(host);
    let raw = key.as_bytes().to_vec();
    run_off_thread(move || host.secret_write(&secret_key, &raw))?.map_err(|_| Error::Internal {
        message: "could not save cloud sync encryption key to OS keychain".to_owned(),
    })
}

/// Loads the Cloud Sync E2EE master key from OS Keychain / Credential Manager, if present.
pub fn load_master_key(
    host: &Arc<dyn HostServices>,
    origin_canonical: Option<&str>,
) -> Result<Option<E2eeMasterKey>, E2eeError> {
    let secret_key = keychain_key_name(origin_canonical);
    let fallback_key = keychain_key_name(None);
    let host_c = Arc::clone(host);
    let read_res = run_off_thread(move || match host_c.secret_read(&secret_key) {
        SecretReadResult::NotFound if secret_key != fallback_key => {
            host_c.secret_read(&fallback_key)
        }
        other => other,
    })
    .map_err(|_| E2eeError::Internal)?;

    match read_res {
        SecretReadResult::Found(bytes) => {
            E2eeMasterKey::from_bytes(SecretBytes::from_vec(bytes)).map(Some)
        }
        SecretReadResult::NotFound => Ok(None),
        SecretReadResult::Denied(_)
        | SecretReadResult::TooLarge(_)
        | SecretReadResult::Failed(_) => Err(E2eeError::Internal),
    }
}

/// Deletes any stored Cloud Sync E2EE master key from OS Keychain / Credential Manager.
pub fn delete_master_key(
    host: &Arc<dyn HostServices>,
    origin_canonical: Option<&str>,
) -> Result<(), Error> {
    let secret_key = keychain_key_name(origin_canonical);
    let fallback_key = keychain_key_name(None);
    let host = Arc::clone(host);
    run_off_thread(move || {
        let _ = host.secret_delete(&secret_key);
        if secret_key != fallback_key {
            let _ = host.secret_delete(&fallback_key);
        }
    })?;
    Ok(())
}

struct SubkeyLen(usize);

impl KeyType for SubkeyLen {
    fn len(&self) -> usize {
        self.0
    }
}

fn derive_item_key(master: &[u8], item_key: &str) -> Result<SecretBytes, E2eeError> {
    let salt = Salt::new(HKDF_SALT_ALG, HKDF_SALT);
    let prk = salt.extract(master);
    let info = [item_key.as_bytes()];
    let okm = prk
        .expand(&info, SubkeyLen(MASTER_KEY_LEN))
        .map_err(|_| E2eeError::Internal)?;
    let mut out = vec![0_u8; MASTER_KEY_LEN];
    okm.fill(&mut out).map_err(|_| E2eeError::Internal)?;
    Ok(SecretBytes::from_vec(out))
}

const HKDF_SALT_ALG: ring::hkdf::Algorithm = HKDF_SHA256;

fn compute_kid(master: &[u8]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(KID_DOMAIN);
    h.update(master);
    h.finalize().to_hex()[..8].to_owned()
}

fn recovery_checksum(master: &[u8]) -> [u8; CHECKSUM_LEN] {
    let mut h = blake3::Hasher::new();
    h.update(CHECKSUM_DOMAIN);
    h.update(master);
    let digest = h.finalize();
    [digest.as_bytes()[0], digest.as_bytes()[1]]
}

fn encode_crockford_base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(56);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &b in bytes {
        buffer = (buffer << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buffer >> bits) & 0x1F) as usize;
            out.push(char::from(CROCKFORD_ALPHABET[idx]));
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 0x1F) as usize;
        out.push(char::from(CROCKFORD_ALPHABET[idx]));
    }
    // Pad to 56 chars (14 groups of 4) with trailing '0' (zero value in Crockford Base32).
    while out.len() < 56 {
        out.push('0');
    }
    out
}

fn strip_recovery_prefix_and_sep(input: &str) -> String {
    let trimmed = input.trim();
    let upper = trimmed.to_ascii_uppercase();
    let body = upper
        .strip_prefix("FLSH-")
        .or_else(|| upper.strip_prefix("FLASH-"))
        .or_else(|| upper.strip_prefix("FLSH"))
        .or_else(|| upper.strip_prefix("FLASH"))
        .unwrap_or(&upper);
    body.chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t' | '\n' | '\r'))
        .collect()
}

fn decode_crockford_base32(cleaned: &str) -> Result<Vec<u8>, E2eeError> {
    // 34 bytes = 272 bits = 55 Base32 symbols (plus optional 56th zero padding char).
    if cleaned.len() != 55 && cleaned.len() != 56 {
        return Err(E2eeError::InvalidOrCorrupted);
    }
    let slice = if cleaned.len() == 56 {
        if !cleaned.ends_with('0') && !cleaned.ends_with('O') {
            return Err(E2eeError::InvalidOrCorrupted);
        }
        &cleaned[..55]
    } else {
        cleaned
    };
    let mut out = Vec::with_capacity(RECOVERY_RAW_LEN);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for ch in slice.bytes() {
        let val = decode_crockford_char(ch).ok_or(E2eeError::InvalidOrCorrupted)?;
        buffer = (buffer << 5) | u32::from(val);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    if bits > 0 && (buffer & ((1 << bits) - 1)) != 0 {
        return Err(E2eeError::InvalidOrCorrupted);
    }
    Ok(out)
}

fn decode_crockford_char(ch: u8) -> Option<u8> {
    match ch {
        b'0' | b'O' => Some(0),
        b'1' | b'I' | b'L' => Some(1),
        b'2'..=b'9' => Some(ch - b'0'),
        b'A'..=b'H' => Some(ch - b'A' + 10),
        b'J' | b'K' => Some(ch - b'J' + 18),
        b'M' | b'N' => Some(ch - b'M' + 20),
        b'P'..=b'T' => Some(ch - b'P' + 22),
        b'V'..=b'Z' => Some(ch - b'V' + 27),
        _ => None,
    }
}

fn run_off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    std::thread::Builder::new()
        .name("flash-e2ee-keychain".to_owned())
        .spawn(f)
        .map_err(|source| Error::Io {
            context: "spawning sync e2ee keychain helper",
            source,
        })?
        .join()
        .map_err(|_| Error::Internal {
            message: "sync e2ee keychain helper panicked".to_owned(),
        })
}
