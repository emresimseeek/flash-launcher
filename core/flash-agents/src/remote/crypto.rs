//! Core identity, peer key material, and shared `ring 0.17` AEAD / X25519 / HKDF primitives.

use std::fmt;

use flash_plugin_host::secret::SecretBytes;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, X25519};
use ring::digest::{self, SHA256};
use ring::hkdf;
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};

use crate::AgentError;
use crate::remote::encoding::{
    b64url_decode_32, b64url_encode, hex_decode_32, hex_encode, wipe_bytes, wipe_string,
};

pub use crate::remote::session_crypto::{
    ClientHandshake, EncryptedRpcFrame, HostHandshake, PendingClientSession, SecretFrameMeta,
    SessionKeys, SessionRole, SlidingReplayWindow, accept_session_handshake,
    complete_session_handshake, initiate_session_handshake,
};
pub use crate::remote::sse_crypto::{
    EncryptedSseFrame, PendingClientSse, SseOpenRequest, SseOpenResponse, SseStreamKeys,
    accept_sse_stream, complete_sse_stream, open_sse_stream,
};

/// Maximum frames per session before mandatory re-handshake (`1_000_000`).
pub const MAX_SESSION_FRAMES: u64 = 1_000_000;

/// Proactive client rotation threshold (`800_000` frames).
pub const ROTATE_SESSION_FRAMES: u64 = 800_000;

/// Hard session wall-clock lifetime (`1 hour`).
pub const SESSION_TTL_MS: i64 = 3_600_000;

/// Proactive client session rotation wall-clock threshold (`50 minutes`).
pub const ROTATE_SESSION_TTL_MS: i64 = 3_000_000;

/// Allowed clock skew on signed handshakes (`±60 seconds`).
pub const HANDSHAKE_SKEW_MS: i64 = 60_000;

/// Maximum plaintext secret bytes accepted over the remote padded secret channel (`64 KiB`).
pub const MAX_REMOTE_SECRET_BYTES: usize = 64 * 1024;

const ENV_ID_DOMAIN: &[u8] = b"flash-env-id-v1:";

/// Long-term `Ed25519` machine identity stored in the OS secret vault (`HostServices`).
pub struct MachineIdentity {
    pkcs8: SecretBytes,
    keypair: Ed25519KeyPair,
    env_id: String,
    public_key: [u8; 32],
    fingerprint_hex: String,
}

impl fmt::Debug for MachineIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MachineIdentity")
            .field("env_id", &self.env_id)
            .field("fingerprint_prefix", &&self.fingerprint_hex[..16])
            .finish_non_exhaustive()
    }
}

impl MachineIdentity {
    /// Generates a fresh `Ed25519` machine identity from OS randomness.
    pub fn generate() -> Result<Self, AgentError> {
        let rng = SystemRandom::new();
        let doc = Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|_| AgentError::InvalidInput("failed to generate Ed25519 identity".into()))?;
        Self::from_pkcs8_bytes(SecretBytes::from_slice(doc.as_ref()))
    }

    /// Reconstructs a machine identity from PKCS#8 v2 bytes loaded from the OS secret store.
    pub fn from_pkcs8_bytes(pkcs8: SecretBytes) -> Result<Self, AgentError> {
        let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_bytes())
            .map_err(|_| AgentError::InvalidInput("corrupt Ed25519 identity PKCS#8".into()))?;
        let public_key: [u8; 32] =
            keypair.public_key().as_ref().try_into().map_err(|_| {
                AgentError::InvalidInput("unexpected Ed25519 public key length".into())
            })?;
        let env_id = derive_env_id(&public_key);
        let fingerprint_hex = sha256_hex(&public_key);
        Ok(Self {
            pkcs8,
            keypair,
            env_id,
            public_key,
            fingerprint_hex,
        })
    }

    /// Self-certifying environment identifier (`env_<16 b64url chars>`).
    #[must_use]
    pub fn env_id(&self) -> &str {
        &self.env_id
    }

    /// Raw 32-byte `Ed25519` public key.
    #[must_use]
    pub const fn public_key(&self) -> &[u8; 32] {
        &self.public_key
    }

    /// Lowercase hex `SHA-256` fingerprint of the public key (64 chars).
    #[must_use]
    pub fn fingerprint_hex(&self) -> &str {
        &self.fingerprint_hex
    }

    /// PKCS#8 v2 private key bytes for persistence in OS Keychain / Credential Manager.
    #[must_use]
    pub fn pkcs8_bytes(&self) -> &[u8] {
        self.pkcs8.as_bytes()
    }

    /// Signs `msg` with this machine's `Ed25519` private key.
    #[must_use]
    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        let sig = self.keypair.sign(msg);
        let mut out = [0u8; 64];
        out.copy_from_slice(sig.as_ref());
        out
    }
}

/// Derives the deterministic self-certifying `env_id` from a 32-byte `Ed25519` public key.
#[must_use]
pub fn derive_env_id(public_key: &[u8; 32]) -> String {
    let mut ctx = digest::Context::new(&SHA256);
    ctx.update(ENV_ID_DOMAIN);
    ctx.update(public_key);
    let d = ctx.finish();
    format!("env_{}", b64url_encode(&d.as_ref()[..12]))
}

/// Computes lowercase hex `SHA-256` digest of `data`.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let d = digest::digest(&SHA256, data);
    hex_encode(d.as_ref())
}

/// Verifies an `Ed25519` signature against a 32-byte public key.
pub fn verify_ed25519(public_key: &[u8; 32], msg: &[u8], sig: &[u8]) -> Result<(), AgentError> {
    if sig.len() != 64 {
        return Err(AgentError::PolicyDenied {
            reason: "invalid signature length".into(),
        });
    }
    let pk = ring::signature::UnparsedPublicKey::new(&ED25519, public_key);
    pk.verify(msg, sig).map_err(|_| AgentError::PolicyDenied {
        reason: "Ed25519 signature verification failed".into(),
    })
}

/// Pinned cryptographic material for one paired remote machine (~190 B serialized for Keychain/DPAPI).
#[derive(Clone)]
pub struct PeerKeyMaterial {
    /// Peer's self-certifying environment ID.
    pub peer_env_id: String,
    /// Peer's pinned 32-byte `Ed25519` public key.
    pub peer_ed25519_pk: [u8; 32],
    /// Pairwise 32-byte root pairing secret derived during pairing.
    pub pairing_secret: SecretBytes,
}

impl fmt::Debug for PeerKeyMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PeerKeyMaterial")
            .field("peer_env_id", &self.peer_env_id)
            .field("fingerprint_prefix", &&self.fingerprint_hex()[..16])
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
struct SerializedPeerKey {
    v: u8,
    env_id: String,
    pk_hex: String,
    psk_b64: String,
}

impl PeerKeyMaterial {
    /// Creates validated peer key material, ensuring `peer_env_id` matches `peer_ed25519_pk`.
    pub fn new(
        peer_env_id: String,
        peer_ed25519_pk: [u8; 32],
        pairing_secret: SecretBytes,
    ) -> Result<Self, AgentError> {
        if pairing_secret.len() != 32 {
            return Err(AgentError::InvalidInput(
                "pairing secret must be 32 bytes".into(),
            ));
        }
        let expected_id = derive_env_id(&peer_ed25519_pk);
        if peer_env_id != expected_id {
            return Err(AgentError::PolicyDenied {
                reason: "peer environment ID does not match public key".into(),
            });
        }
        Ok(Self {
            peer_env_id,
            peer_ed25519_pk,
            pairing_secret,
        })
    }

    /// Lowercase hex SHA-256 fingerprint of the peer's public key.
    #[must_use]
    pub fn fingerprint_hex(&self) -> String {
        sha256_hex(&self.peer_ed25519_pk)
    }

    /// Serializes into a compact wiped buffer (< 256 bytes, well under Windows 2048 B cap).
    pub fn to_secret_json(&self) -> Result<SecretBytes, AgentError> {
        let payload = SerializedPeerKey {
            v: 1,
            env_id: self.peer_env_id.clone(),
            pk_hex: hex_encode(&self.peer_ed25519_pk),
            psk_b64: b64url_encode(self.pairing_secret.as_bytes()),
        };
        let encoded = serde_json::to_vec(&payload);
        wipe_string(payload.psk_b64);
        let bytes = encoded
            .map_err(|_| AgentError::InvalidInput("failed to encode peer key material".into()))?;
        Ok(SecretBytes::from_vec(bytes))
    }

    /// Deserializes peer key material loaded from OS Keychain / Credential Manager.
    pub fn from_secret_json(raw: &SecretBytes) -> Result<Self, AgentError> {
        let parsed: SerializedPeerKey = serde_json::from_slice(raw.as_bytes())
            .map_err(|_| AgentError::InvalidInput("corrupt peer key material".into()))?;
        if parsed.v != 1 {
            wipe_string(parsed.psk_b64);
            return Err(AgentError::InvalidInput(
                "unsupported peer key material version".into(),
            ));
        }
        let pubkey_res = hex_decode_32(&parsed.pk_hex);
        let secret_res = b64url_decode_32(&parsed.psk_b64);
        wipe_string(parsed.psk_b64);
        let pk = pubkey_res?;
        let mut raw_psk = secret_res?;
        let secret = SecretBytes::from_slice(&raw_psk);
        wipe_bytes(&mut raw_psk);
        Self::new(parsed.env_id, pk, secret)
    }
}

pub(crate) fn x25519_agree(
    eph_sk: EphemeralPrivateKey,
    peer_pk: &[u8; 32],
) -> Result<SecretBytes, AgentError> {
    let peer = UnparsedPublicKey::new(&X25519, peer_pk);
    agreement::agree_ephemeral(eph_sk, &peer, SecretBytes::from_slice).map_err(|_| {
        AgentError::PolicyDenied {
            reason: "X25519 key agreement failed".into(),
        }
    })
}

struct ExactLen(usize);

impl hkdf::KeyType for ExactLen {
    fn len(&self) -> usize {
        self.0
    }
}

pub(crate) fn hkdf_expand_secret(
    prk: &hkdf::Prk,
    info: &[u8],
    len: usize,
) -> Result<SecretBytes, AgentError> {
    let info_slices = [info];
    let okm = prk
        .expand(&info_slices, ExactLen(len))
        .map_err(|_| AgentError::InvalidInput("HKDF expand failed".into()))?;
    let mut out = SecretBytes::zeroed(len);
    okm.fill(out.as_mut_slice())
        .map_err(|_| AgentError::InvalidInput("HKDF fill failed".into()))?;
    Ok(out)
}

pub(crate) fn split_key_iv(buf: &SecretBytes) -> (SecretBytes, [u8; 4]) {
    let key = SecretBytes::from_slice(&buf.as_bytes()[..32]);
    let mut iv = [0u8; 4];
    iv.copy_from_slice(&buf.as_bytes()[32..36]);
    (key, iv)
}

pub(crate) fn counter_nonce(iv_prefix: [u8; 4], seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..4].copy_from_slice(&iv_prefix);
    nonce[4..].copy_from_slice(&seq.to_be_bytes());
    nonce
}

pub(crate) fn aead_seal(
    key: &[u8],
    nonce: [u8; 12],
    aad: &[u8],
    pt: &[u8],
) -> Result<Vec<u8>, AgentError> {
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key)
        .map_err(|_| AgentError::InvalidInput("invalid AEAD key".into()))?;
    let less_safe = LessSafeKey::new(unbound);
    let mut in_out = Vec::with_capacity(pt.len() + CHACHA20_POLY1305.tag_len());
    in_out.extend_from_slice(pt);
    less_safe
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad),
            &mut in_out,
        )
        .map_err(|_| AgentError::InvalidInput("AEAD seal failed".into()))?;
    Ok(in_out)
}

pub(crate) fn aead_open(
    key: &[u8],
    nonce: [u8; 12],
    aad: &[u8],
    ct: &[u8],
) -> Result<Vec<u8>, AgentError> {
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key)
        .map_err(|_| AgentError::InvalidInput("invalid AEAD key".into()))?;
    let less_safe = LessSafeKey::new(unbound);
    let mut in_out = ct.to_vec();
    let plain = less_safe
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad),
            &mut in_out,
        )
        .map_err(|_| AgentError::PolicyDenied {
            reason: "AEAD authentication failed".into(),
        })?;
    let len = plain.len();
    in_out.truncate(len);
    Ok(in_out)
}

pub(crate) fn aead_open_in_place(
    key: &[u8],
    nonce: [u8; 12],
    aad: &[u8],
    buf: &mut SecretBytes,
) -> Result<usize, AgentError> {
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key)
        .map_err(|_| AgentError::InvalidInput("invalid AEAD key".into()))?;
    let less_safe = LessSafeKey::new(unbound);
    let pt_len = less_safe
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad),
            buf.as_mut_slice(),
        )
        .map_err(|_| AgentError::PolicyDenied {
            reason: "secret AEAD authentication failed".into(),
        })?
        .len();
    buf.truncate_wipe(pt_len);
    Ok(pt_len)
}
