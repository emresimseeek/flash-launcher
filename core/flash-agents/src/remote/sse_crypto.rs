//! Dedicated per-SSE-stream forward-secret `X25519` handshake and strict monotonic AEAD framing.

use std::fmt;

use flash_plugin_host::secret::SecretBytes;
use ring::agreement::{EphemeralPrivateKey, X25519};
use ring::digest::{self, SHA256};
use ring::hkdf::{self, HKDF_SHA256};
use ring::rand::SystemRandom;
use serde::{Deserialize, Serialize};

use crate::AgentError;
use crate::remote::crypto::{
    HANDSHAKE_SKEW_MS, MAX_SESSION_FRAMES, MachineIdentity, PeerKeyMaterial, aead_open, aead_seal,
    counter_nonce, hkdf_expand_secret, split_key_iv, verify_ed25519, x25519_agree,
};
use crate::remote::encoding::{
    b64url_decode, b64url_decode_32, b64url_encode, fill_random, hex_encode,
};

const SSE_C2S_DOMAIN: &[u8] = b"flash-sparks-sse-open-c2s-v1";
const SSE_S2C_DOMAIN: &[u8] = b"flash-sparks-sse-open-s2c-v1";
const SSE_TRANSCRIPT_DOMAIN: &[u8] = b"flash-sparks-sse-stream-v1";

/// Wire request sent to open a dedicated forward-secret SSE stream (`POST /sparks/v1/events/open`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SseOpenRequest {
    /// Client environment ID.
    pub client_env_id: String,
    /// Target host environment ID.
    pub host_env_id: String,
    /// Outbox sequence cursor to replay from (`seq > since_seq`).
    pub since_seq: i64,
    /// Fresh client ephemeral `X25519` public key for this SSE stream (base64url).
    pub client_eph_pk: String,
    /// 16-byte random client nonce (base64url).
    pub client_nonce: String,
    /// Client wall-clock timestamp in Unix milliseconds.
    pub ts_ms: i64,
    /// Client's `Ed25519` signature (base64url).
    pub client_sig: String,
}

/// Wire reply returned by host when opening an SSE stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SseOpenResponse {
    /// Opaque one-time stream identifier used in `GET /sparks/v1/events/{stream_id}`.
    pub stream_id: String,
    /// Host environment ID.
    pub host_env_id: String,
    /// Fresh host ephemeral `X25519` public key for this SSE stream (base64url).
    pub host_eph_pk: String,
    /// 16-byte random host nonce (base64url).
    pub host_nonce: String,
    /// Host's `Ed25519` signature (base64url).
    pub host_sig: String,
}

/// Client-side ephemeral state between `POST /events/open` and receiving `SseOpenResponse`.
pub struct PendingClientSse {
    client_env_id: String,
    host_env_id: String,
    since_seq: i64,
    client_eph_sk: EphemeralPrivateKey,
    client_eph_pk: [u8; 32],
    client_nonce: [u8; 16],
}

/// Encrypted SSE frame transmitted in `data:` lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedSseFrame {
    /// Protocol version (`1`).
    pub v: u32,
    /// Stream identifier.
    pub sid: String,
    /// Strictly monotonic per-stream frame sequence starting at `0`.
    pub seq: u64,
    /// Base64url-encoded `ChaCha20-Poly1305` ciphertext + tag.
    pub ct: String,
}

/// Forward-secret per-SSE-stream AEAD key material with strict monotonic sequence enforcement.
pub struct SseStreamKeys {
    stream_id: String,
    client_env_id: String,
    host_env_id: String,
    s2c_key: SecretBytes,
    s2c_iv: [u8; 4],
    next_seq: u64,
}

impl fmt::Debug for SseStreamKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SseStreamKeys")
            .field("stream_id", &self.stream_id)
            .field("client_env_id", &self.client_env_id)
            .field("next_seq", &self.next_seq)
            .finish_non_exhaustive()
    }
}

impl SseStreamKeys {
    /// Stream identifier.
    #[must_use]
    pub fn stream_id(&self) -> &str {
        &self.stream_id
    }

    /// Authenticated client environment ID.
    #[must_use]
    pub fn client_env_id(&self) -> &str {
        &self.client_env_id
    }

    /// Encrypts the next SSE frame (`Host -> Client`) with strict monotonic `seq`.
    pub fn encrypt_frame(&mut self, plaintext: &[u8]) -> Result<EncryptedSseFrame, AgentError> {
        if self.next_seq >= MAX_SESSION_FRAMES {
            return Err(AgentError::PolicyDenied {
                reason: "SSE stream frame limit reached".into(),
            });
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        let aad = build_sse_aad(&self.stream_id, &self.client_env_id, &self.host_env_id, seq);
        let nonce = counter_nonce(self.s2c_iv, seq);
        let ct = aead_seal(self.s2c_key.as_bytes(), nonce, &aad, plaintext)?;
        Ok(EncryptedSseFrame {
            v: 1,
            sid: self.stream_id.clone(),
            seq,
            ct: b64url_encode(&ct),
        })
    }

    /// Decrypts the next SSE frame (`Client`), rejecting ANY gap, duplicate, or out-of-order `seq`.
    pub fn decrypt_frame(&mut self, frame: &EncryptedSseFrame) -> Result<Vec<u8>, AgentError> {
        if frame.v != 1 || frame.sid != self.stream_id {
            return Err(AgentError::PolicyDenied {
                reason: "invalid SSE frame header".into(),
            });
        }
        if frame.seq != self.next_seq {
            return Err(AgentError::PolicyDenied {
                reason: "SSE frame sequence gap or replay detected".into(),
            });
        }
        let aad = build_sse_aad(
            &self.stream_id,
            &self.client_env_id,
            &self.host_env_id,
            frame.seq,
        );
        let nonce = counter_nonce(self.s2c_iv, frame.seq);
        let raw_ct = b64url_decode(&frame.ct)?;
        let pt = aead_open(self.s2c_key.as_bytes(), nonce, &aad, &raw_ct)?;
        self.next_seq = self.next_seq.saturating_add(1);
        Ok(pt)
    }
}

/// Initiates a fresh forward-secret SSE stream handshake on the client.
pub fn open_sse_stream(
    identity: &MachineIdentity,
    host_env_id: &str,
    since_seq: i64,
    now_ms: i64,
) -> Result<(SseOpenRequest, PendingClientSse), AgentError> {
    let rng = SystemRandom::new();
    let eph_sk = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| AgentError::InvalidInput("X25519 keygen failed".into()))?;
    let client_eph_pk: [u8; 32] = eph_sk
        .compute_public_key()
        .map_err(|_| AgentError::InvalidInput("X25519 pubkey failed".into()))?
        .as_ref()
        .try_into()
        .map_err(|_| AgentError::InvalidInput("unexpected X25519 key length".into()))?;
    let mut client_nonce = [0u8; 16];
    fill_random(&mut client_nonce)?;

    let msg = build_sse_c2s_msg(
        identity.env_id(),
        host_env_id,
        since_seq,
        &client_eph_pk,
        &client_nonce,
        now_ms,
    );
    let sig = identity.sign(&msg);
    Ok((
        SseOpenRequest {
            client_env_id: identity.env_id().to_owned(),
            host_env_id: host_env_id.to_owned(),
            since_seq,
            client_eph_pk: b64url_encode(&client_eph_pk),
            client_nonce: b64url_encode(&client_nonce),
            ts_ms: now_ms,
            client_sig: b64url_encode(&sig),
        },
        PendingClientSse {
            client_env_id: identity.env_id().to_owned(),
            host_env_id: host_env_id.to_owned(),
            since_seq,
            client_eph_sk: eph_sk,
            client_eph_pk,
            client_nonce,
        },
    ))
}

/// Accepts an `SseOpenRequest` on the host and derives per-stream AEAD keys.
pub fn accept_sse_stream(
    host_identity: &MachineIdentity,
    peer: &PeerKeyMaterial,
    req: &SseOpenRequest,
    now_ms: i64,
) -> Result<(SseOpenResponse, SseStreamKeys), AgentError> {
    if req.client_env_id != peer.peer_env_id || req.host_env_id != host_identity.env_id() {
        return Err(AgentError::PolicyDenied {
            reason: "SSE handshake environment mismatch".into(),
        });
    }
    if now_ms.saturating_sub(req.ts_ms).abs() > HANDSHAKE_SKEW_MS {
        return Err(AgentError::PolicyDenied {
            reason: "SSE handshake timestamp outside allowed skew".into(),
        });
    }
    let client_eph_pk = b64url_decode_32(&req.client_eph_pk)?;
    let client_nonce: [u8; 16] = b64url_decode(&req.client_nonce)?
        .try_into()
        .map_err(|_| AgentError::InvalidInput("client nonce must be 16 bytes".into()))?;
    let client_sig = b64url_decode(&req.client_sig)?;
    let c2s_msg = build_sse_c2s_msg(
        &req.client_env_id,
        &req.host_env_id,
        req.since_seq,
        &client_eph_pk,
        &client_nonce,
        req.ts_ms,
    );
    verify_ed25519(&peer.peer_ed25519_pk, &c2s_msg, &client_sig)?;

    let rng = SystemRandom::new();
    let host_eph_priv = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| AgentError::InvalidInput("X25519 keygen failed".into()))?;
    let host_eph_pk: [u8; 32] = host_eph_priv
        .compute_public_key()
        .map_err(|_| AgentError::InvalidInput("X25519 pubkey failed".into()))?
        .as_ref()
        .try_into()
        .map_err(|_| AgentError::InvalidInput("unexpected X25519 key length".into()))?;
    let mut host_nonce = [0u8; 16];
    fill_random(&mut host_nonce)?;
    let mut sid_bytes = [0u8; 16];
    fill_random(&mut sid_bytes)?;
    let stream_id = hex_encode(&sid_bytes);

    let s2c_msg = build_sse_s2c_msg(
        &stream_id,
        &req.client_env_id,
        host_identity.env_id(),
        req.since_seq,
        &client_eph_pk,
        &host_eph_pk,
        &client_nonce,
        &host_nonce,
    );
    let host_sig = host_identity.sign(&s2c_msg);

    let dh = x25519_agree(host_eph_priv, &client_eph_pk)?;
    let keys = derive_sse_keys(
        stream_id.clone(),
        req.client_env_id.clone(),
        host_identity.env_id().to_owned(),
        &client_eph_pk,
        &host_eph_pk,
        &client_nonce,
        &host_nonce,
        &dh,
        &peer.pairing_secret,
    )?;

    Ok((
        SseOpenResponse {
            stream_id,
            host_env_id: host_identity.env_id().to_owned(),
            host_eph_pk: b64url_encode(&host_eph_pk),
            host_nonce: b64url_encode(&host_nonce),
            host_sig: b64url_encode(&host_sig),
        },
        keys,
    ))
}

/// Completes the per-stream SSE handshake on the client after verifying `SseOpenResponse`.
pub fn complete_sse_stream(
    pending: PendingClientSse,
    peer: &PeerKeyMaterial,
    reply: &SseOpenResponse,
) -> Result<SseStreamKeys, AgentError> {
    if reply.host_env_id != peer.peer_env_id || reply.host_env_id != pending.host_env_id {
        return Err(AgentError::PolicyDenied {
            reason: "SSE host handshake environment mismatch".into(),
        });
    }
    let host_eph_pk = b64url_decode_32(&reply.host_eph_pk)?;
    let host_nonce: [u8; 16] = b64url_decode(&reply.host_nonce)?
        .try_into()
        .map_err(|_| AgentError::InvalidInput("host nonce must be 16 bytes".into()))?;
    let host_sig = b64url_decode(&reply.host_sig)?;

    let s2c_msg = build_sse_s2c_msg(
        &reply.stream_id,
        &pending.client_env_id,
        &reply.host_env_id,
        pending.since_seq,
        &pending.client_eph_pk,
        &host_eph_pk,
        &pending.client_nonce,
        &host_nonce,
    );
    verify_ed25519(&peer.peer_ed25519_pk, &s2c_msg, &host_sig)?;

    let dh = x25519_agree(pending.client_eph_sk, &host_eph_pk)?;
    derive_sse_keys(
        reply.stream_id.clone(),
        pending.client_env_id,
        reply.host_env_id.clone(),
        &pending.client_eph_pk,
        &host_eph_pk,
        &pending.client_nonce,
        &host_nonce,
        &dh,
        &peer.pairing_secret,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "SSE stream key derivation binds all ephemeral handshake inputs explicitly"
)]
fn derive_sse_keys(
    stream_id: String,
    client_env_id: String,
    host_env_id: String,
    client_eph_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    dh: &SecretBytes,
    pairing_secret: &SecretBytes,
) -> Result<SseStreamKeys, AgentError> {
    let mut th = digest::Context::new(&SHA256);
    th.update(SSE_TRANSCRIPT_DOMAIN);
    th.update(stream_id.as_bytes());
    th.update(client_env_id.as_bytes());
    th.update(host_env_id.as_bytes());
    th.update(client_eph_pk);
    th.update(host_eph_pk);
    th.update(client_nonce);
    th.update(host_nonce);
    let transcript = th.finish();

    let mut ikm = SecretBytes::zeroed(dh.len() + pairing_secret.len());
    ikm.as_mut_slice()[..dh.len()].copy_from_slice(dh.as_bytes());
    ikm.as_mut_slice()[dh.len()..].copy_from_slice(pairing_secret.as_bytes());

    let salt = hkdf::Salt::new(HKDF_SHA256, transcript.as_ref());
    let prk = salt.extract(ikm.as_bytes());
    let s2c = hkdf_expand_secret(&prk, b"flash-sparks-s2c-sse-v1", 36)?;
    let (s2c_key, s2c_iv) = split_key_iv(&s2c);

    Ok(SseStreamKeys {
        stream_id,
        client_env_id,
        host_env_id,
        s2c_key,
        s2c_iv,
        next_seq: 0,
    })
}

fn build_sse_c2s_msg(
    client_env_id: &str,
    host_env_id: &str,
    since_seq: i64,
    client_eph_pk: &[u8; 32],
    client_nonce: &[u8; 16],
    ts_ms: i64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(SSE_C2S_DOMAIN);
    out.push(0);
    out.extend_from_slice(client_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(host_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(&since_seq.to_be_bytes());
    out.extend_from_slice(client_eph_pk);
    out.extend_from_slice(client_nonce);
    out.extend_from_slice(&ts_ms.to_be_bytes());
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "SSE handshake signature binds all transcript fields"
)]
fn build_sse_s2c_msg(
    stream_id: &str,
    client_env_id: &str,
    host_env_id: &str,
    since_seq: i64,
    client_eph_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(192);
    out.extend_from_slice(SSE_S2C_DOMAIN);
    out.push(0);
    out.extend_from_slice(stream_id.as_bytes());
    out.push(0);
    out.extend_from_slice(client_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(host_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(&since_seq.to_be_bytes());
    out.extend_from_slice(client_eph_pk);
    out.extend_from_slice(host_eph_pk);
    out.extend_from_slice(client_nonce);
    out.extend_from_slice(host_nonce);
    out
}

fn build_sse_aad(stream_id: &str, client_env_id: &str, host_env_id: &str, seq: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(110);
    out.extend_from_slice(b"flash-sparks-sse-v1\0");
    out.extend_from_slice(stream_id.as_bytes());
    out.push(0);
    out.extend_from_slice(client_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(host_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(&seq.to_be_bytes());
    out
}
