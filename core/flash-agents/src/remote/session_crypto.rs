//! Forward-secret 1-RTT `X25519` + `Ed25519` + `CHACHA20_POLY1305` RPC session keys,
//! 64-bit sliding anti-replay window, and fixed-bucket padded secret delivery with post-secret
//! key ratcheting.

use std::fmt;

use flash_plugin_host::secret::SecretBytes;
use ring::agreement::{EphemeralPrivateKey, X25519};
use ring::digest::{self, SHA256};
use ring::hkdf::{self, HKDF_SHA256};
use ring::rand::SystemRandom;
use serde::{Deserialize, Serialize};

use crate::AgentError;
use crate::remote::crypto::{
    HANDSHAKE_SKEW_MS, MAX_REMOTE_SECRET_BYTES, MAX_SESSION_FRAMES, MachineIdentity,
    PeerKeyMaterial, ROTATE_SESSION_FRAMES, ROTATE_SESSION_TTL_MS, SESSION_TTL_MS, aead_open,
    aead_open_in_place, aead_seal, counter_nonce, hkdf_expand_secret, split_key_iv, verify_ed25519,
    x25519_agree,
};
use crate::remote::encoding::{
    b64url_decode, b64url_decode_32, b64url_encode, fill_random, hex_encode,
};

const HS_C2S_DOMAIN: &[u8] = b"flash-sparks-hs-c2s-v1";
const HS_S2C_DOMAIN: &[u8] = b"flash-sparks-hs-s2c-v1";
const SESSION_TRANSCRIPT_DOMAIN: &[u8] = b"flash-sparks-session-v1";

/// Local role in an established session (`Client` initiates RPCs; `Host` serves RPCs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRole {
    /// Initiator sending RPC requests and receiving RPC responses.
    Client,
    /// Responder receiving RPC requests and sending RPC responses.
    Host,
}

/// Wire message sent by client to open a forward-secret RPC session (`POST /sparks/v1/session/handshake`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientHandshake {
    /// Client's self-certifying environment ID.
    pub client_env_id: String,
    /// Target host's environment ID (prevents misdirected replay).
    pub host_env_id: String,
    /// Client's 32-byte ephemeral `X25519` public key (base64url).
    pub client_eph_pk: String,
    /// 16-byte random client nonce (base64url).
    pub client_nonce: String,
    /// Client wall-clock timestamp in Unix milliseconds.
    pub ts_ms: i64,
    /// Client's 64-byte `Ed25519` signature over the handshake fields (base64url).
    pub client_sig: String,
}

/// Wire reply returned by host completing the 1-RTT session handshake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostHandshake {
    /// Server-allocated opaque session identifier (16B random hex).
    pub session_id: String,
    /// Host's self-certifying environment ID.
    pub host_env_id: String,
    /// Host's 32-byte ephemeral `X25519` public key (base64url).
    pub host_eph_pk: String,
    /// 16-byte random host nonce (base64url).
    pub host_nonce: String,
    /// Session expiry timestamp in Unix milliseconds.
    pub expires_at_ms: i64,
    /// Host's 64-byte `Ed25519` signature over the full handshake transcript (base64url).
    pub host_sig: String,
}

/// Client-side ephemeral state kept between sending `ClientHandshake` and receiving `HostHandshake`.
pub struct PendingClientSession {
    client_env_id: String,
    host_env_id: String,
    client_eph_sk: EphemeralPrivateKey,
    client_eph_pk: [u8; 32],
    client_nonce: [u8; 16],
    ts_ms: i64,
}

/// RFC 6479 style 64-bit sliding anti-replay window for concurrent RPC requests.
#[derive(Debug, Clone, Default)]
pub struct SlidingReplayWindow {
    initialized: bool,
    highest_seq: u64,
    bitmap: u64,
}

impl SlidingReplayWindow {
    /// Checks `seq` and marks it seen if valid. Returns `false` on duplicate or stale `seq`.
    pub fn check_and_mark(&mut self, seq: u64) -> bool {
        if !self.initialized {
            self.initialized = true;
            self.highest_seq = seq;
            self.bitmap = 1;
            return true;
        }
        if seq > self.highest_seq {
            let shift = seq - self.highest_seq;
            if shift >= 64 {
                self.bitmap = 1;
            } else {
                self.bitmap = (self.bitmap << shift) | 1;
            }
            self.highest_seq = seq;
            true
        } else {
            let diff = self.highest_seq - seq;
            if diff >= 64 {
                return false;
            }
            let mask = 1u64 << diff;
            if (self.bitmap & mask) != 0 {
                return false;
            }
            self.bitmap |= mask;
            true
        }
    }
}

/// Encrypted RPC request or response envelope transmitted over HTTP/1.1.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedRpcFrame {
    /// Protocol version (`1`).
    pub v: u32,
    /// Active session identifier.
    pub sid: String,
    /// Monotonic request sequence number (present on both request and bound response).
    pub req_seq: u64,
    /// Monotonic response sequence number (present on responses only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub res_seq: Option<u64>,
    /// Base64url-encoded `ChaCha20-Poly1305` ciphertext + 16-byte tag.
    pub ct: String,
}

/// Non-sensitive metadata accompanying a dedicated padded secret submission.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretFrameMeta {
    /// Target active run identifier on Host.
    pub run_id: String,
    /// Pending `SecretGate` request identifier on Host.
    pub request_id: String,
}

/// Active forward-secret RPC + padded secret session keys (strictly RAM-only).
pub struct SessionKeys {
    session_id: String,
    role: SessionRole,
    client_env_id: String,
    host_env_id: String,
    created_at_ms: i64,
    expires_at_ms: i64,
    c2s_key: SecretBytes,
    c2s_iv: [u8; 4],
    s2c_key: SecretBytes,
    s2c_iv: [u8; 4],
    secret_key: SecretBytes,
    secret_iv: [u8; 4],
    secret_rekey: SecretBytes,
    next_send_seq: u64,
    next_secret_seq: u64,
    recv_window: SlidingReplayWindow,
}

impl fmt::Debug for SessionKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionKeys")
            .field("session_id", &self.session_id)
            .field("role", &self.role)
            .field("client_env_id", &self.client_env_id)
            .field("host_env_id", &self.host_env_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

impl SessionKeys {
    /// Session identifier.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Authenticated client environment ID.
    #[must_use]
    pub fn client_env_id(&self) -> &str {
        &self.client_env_id
    }

    /// Authenticated host environment ID.
    #[must_use]
    pub fn host_env_id(&self) -> &str {
        &self.host_env_id
    }

    /// Wall-clock expiry timestamp in Unix milliseconds.
    #[must_use]
    pub const fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }

    /// True if the session has reached hard wall-clock or frame limits.
    #[must_use]
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
            || self.next_send_seq >= MAX_SESSION_FRAMES
            || self.next_secret_seq >= MAX_SESSION_FRAMES
    }

    /// True if the client should proactively rotate the session soon.
    #[must_use]
    pub fn should_rotate(&self, now_ms: i64) -> bool {
        now_ms.saturating_sub(self.created_at_ms) >= ROTATE_SESSION_TTL_MS
            || self.next_send_seq >= ROTATE_SESSION_FRAMES
            || self.next_secret_seq >= ROTATE_SESSION_FRAMES
    }

    /// Encrypts an outbound RPC request (`Client -> Host`) with canonical AAD.
    pub fn encrypt_rpc_request(
        &mut self,
        method: &str,
        path: &str,
        plaintext: &[u8],
        now_ms: i64,
    ) -> Result<EncryptedRpcFrame, AgentError> {
        if self.role != SessionRole::Client {
            return Err(AgentError::PolicyDenied {
                reason: "only client role may encrypt RPC requests".into(),
            });
        }
        if self.is_expired(now_ms) {
            return Err(AgentError::PolicyDenied {
                reason: "session expired".into(),
            });
        }
        let req_seq = self.next_send_seq;
        self.next_send_seq = self.next_send_seq.saturating_add(1);
        let aad = build_rpc_req_aad(
            &self.session_id,
            &self.client_env_id,
            &self.host_env_id,
            method,
            path,
            req_seq,
        );
        let nonce = counter_nonce(self.c2s_iv, req_seq);
        let ct = aead_seal(self.c2s_key.as_bytes(), nonce, &aad, plaintext)?;
        Ok(EncryptedRpcFrame {
            v: 1,
            sid: self.session_id.clone(),
            req_seq,
            res_seq: None,
            ct: b64url_encode(&ct),
        })
    }

    /// Decrypts and anti-replay checks an inbound RPC request (`Client -> Host`).
    pub fn decrypt_rpc_request(
        &mut self,
        method: &str,
        path: &str,
        frame: &EncryptedRpcFrame,
        now_ms: i64,
    ) -> Result<Vec<u8>, AgentError> {
        if self.role != SessionRole::Host {
            return Err(AgentError::PolicyDenied {
                reason: "only host role may decrypt RPC requests".into(),
            });
        }
        if self.is_expired(now_ms) || frame.v != 1 || frame.sid != self.session_id {
            return Err(AgentError::PolicyDenied {
                reason: "invalid or expired RPC session".into(),
            });
        }
        if frame.req_seq >= MAX_SESSION_FRAMES {
            return Err(AgentError::PolicyDenied {
                reason: "session frame ceiling reached".into(),
            });
        }
        let aad = build_rpc_req_aad(
            &self.session_id,
            &self.client_env_id,
            &self.host_env_id,
            method,
            path,
            frame.req_seq,
        );
        let nonce = counter_nonce(self.c2s_iv, frame.req_seq);
        let raw_ct = b64url_decode(&frame.ct)?;
        let pt = aead_open(self.c2s_key.as_bytes(), nonce, &aad, &raw_ct)?;
        if !self.recv_window.check_and_mark(frame.req_seq) {
            return Err(AgentError::PolicyDenied {
                reason: "replayed RPC sequence number".into(),
            });
        }
        Ok(pt)
    }

    /// Encrypts an outbound RPC response (`Host -> Client`) bound cryptographically to `req_seq`.
    pub fn encrypt_rpc_response(
        &mut self,
        method: &str,
        path: &str,
        req_seq: u64,
        plaintext: &[u8],
        now_ms: i64,
    ) -> Result<EncryptedRpcFrame, AgentError> {
        if self.role != SessionRole::Host {
            return Err(AgentError::PolicyDenied {
                reason: "only host role may encrypt RPC responses".into(),
            });
        }
        if self.is_expired(now_ms) {
            return Err(AgentError::PolicyDenied {
                reason: "session expired".into(),
            });
        }
        let reply_seq = self.next_send_seq;
        self.next_send_seq = self.next_send_seq.saturating_add(1);
        let aad = build_rpc_res_aad(
            &self.session_id,
            &self.client_env_id,
            &self.host_env_id,
            method,
            path,
            req_seq,
            reply_seq,
        );
        let nonce = counter_nonce(self.s2c_iv, reply_seq);
        let ct = aead_seal(self.s2c_key.as_bytes(), nonce, &aad, plaintext)?;
        Ok(EncryptedRpcFrame {
            v: 1,
            sid: self.session_id.clone(),
            req_seq,
            res_seq: Some(reply_seq),
            ct: b64url_encode(&ct),
        })
    }

    /// Decrypts an inbound RPC response (`Host -> Client`) verifying binding to `expected_req_seq`.
    pub fn decrypt_rpc_response(
        &mut self,
        method: &str,
        path: &str,
        expected_req_seq: u64,
        frame: &EncryptedRpcFrame,
        now_ms: i64,
    ) -> Result<Vec<u8>, AgentError> {
        if self.role != SessionRole::Client {
            return Err(AgentError::PolicyDenied {
                reason: "only client role may decrypt RPC responses".into(),
            });
        }
        if self.is_expired(now_ms)
            || frame.v != 1
            || frame.sid != self.session_id
            || frame.req_seq != expected_req_seq
        {
            return Err(AgentError::PolicyDenied {
                reason: "invalid or mismatched RPC response frame".into(),
            });
        }
        let res_seq = frame.res_seq.ok_or_else(|| AgentError::PolicyDenied {
            reason: "missing response sequence number".into(),
        })?;
        let aad = build_rpc_res_aad(
            &self.session_id,
            &self.client_env_id,
            &self.host_env_id,
            method,
            path,
            expected_req_seq,
            res_seq,
        );
        let nonce = counter_nonce(self.s2c_iv, res_seq);
        let raw_ct = b64url_decode(&frame.ct)?;
        let pt = aead_open(self.s2c_key.as_bytes(), nonce, &aad, &raw_ct)?;
        if !self.recv_window.check_and_mark(res_seq) {
            return Err(AgentError::PolicyDenied {
                reason: "replayed RPC response sequence number".into(),
            });
        }
        Ok(pt)
    }

    /// Encrypts a private secret into a fixed-bucket padded AEAD frame and ratchets the secret key
    /// immediately afterward for post-secret forward secrecy.
    pub fn encrypt_padded_secret(
        &mut self,
        run_id: &str,
        request_id: &str,
        secret: &SecretBytes,
        now_ms: i64,
    ) -> Result<EncryptedRpcFrame, AgentError> {
        if self.role != SessionRole::Client {
            return Err(AgentError::PolicyDenied {
                reason: "only client role may send secret frames".into(),
            });
        }
        if self.is_expired(now_ms) {
            return Err(AgentError::PolicyDenied {
                reason: "session expired".into(),
            });
        }
        if secret.len() > MAX_REMOTE_SECRET_BYTES {
            return Err(AgentError::InvalidInput("secret exceeds 64 KiB cap".into()));
        }
        let seq = self.next_secret_seq;
        let padded_len = padded_secret_bucket(secret.len());
        let mut padded = SecretBytes::zeroed(padded_len);
        let len_u32 = u32::try_from(secret.len())
            .map_err(|_| AgentError::InvalidInput("secret length overflow".into()))?;
        padded.as_mut_slice()[..4].copy_from_slice(&len_u32.to_be_bytes());
        padded.as_mut_slice()[4..4 + secret.len()].copy_from_slice(secret.as_bytes());
        if 4 + secret.len() < padded_len {
            fill_random(&mut padded.as_mut_slice()[4 + secret.len()..])?;
        }

        let aad = build_secret_aad(
            &self.session_id,
            &self.client_env_id,
            &self.host_env_id,
            run_id,
            request_id,
            seq,
        );
        let nonce = counter_nonce(self.secret_iv, seq);
        let ct = aead_seal(self.secret_key.as_bytes(), nonce, &aad, padded.as_bytes())?;

        self.next_secret_seq = self.next_secret_seq.saturating_add(1);
        self.ratchet_secret_key(seq)?;

        Ok(EncryptedRpcFrame {
            v: 1,
            sid: self.session_id.clone(),
            req_seq: seq,
            res_seq: None,
            ct: b64url_encode(&ct),
        })
    }

    /// Decrypts a fixed-bucket padded secret frame **in-place** directly into a `SecretBytes`
    /// buffer, wipes padding via `truncate_wipe`, and ratchets the secret key immediately.
    pub fn decrypt_padded_secret_in_place(
        &mut self,
        run_id: &str,
        request_id: &str,
        frame: &EncryptedRpcFrame,
        now_ms: i64,
    ) -> Result<SecretBytes, AgentError> {
        if self.role != SessionRole::Host {
            return Err(AgentError::PolicyDenied {
                reason: "only host role may decrypt secret frames".into(),
            });
        }
        if self.is_expired(now_ms) || frame.v != 1 || frame.sid != self.session_id {
            return Err(AgentError::PolicyDenied {
                reason: "invalid or expired secret session".into(),
            });
        }
        if frame.req_seq != self.next_secret_seq {
            return Err(AgentError::PolicyDenied {
                reason: "out-of-order or replayed secret frame".into(),
            });
        }
        let aad = build_secret_aad(
            &self.session_id,
            &self.client_env_id,
            &self.host_env_id,
            run_id,
            request_id,
            frame.req_seq,
        );
        let nonce = counter_nonce(self.secret_iv, frame.req_seq);
        let mut buf = SecretBytes::from_vec(b64url_decode(&frame.ct)?);
        let pt_len = aead_open_in_place(self.secret_key.as_bytes(), nonce, &aad, &mut buf)?;
        if pt_len < 4 {
            return Err(AgentError::PolicyDenied {
                reason: "truncated secret payload".into(),
            });
        }
        let mut len_bytes = [0u8; 4];
        len_bytes.copy_from_slice(&buf.as_bytes()[..4]);
        let secret_len = usize::try_from(u32::from_be_bytes(len_bytes)).map_err(|_| {
            AgentError::PolicyDenied {
                reason: "invalid secret length".into(),
            }
        })?;
        if secret_len > MAX_REMOTE_SECRET_BYTES || 4 + secret_len > pt_len {
            return Err(AgentError::PolicyDenied {
                reason: "invalid padded secret bounds".into(),
            });
        }
        buf.as_mut_slice().copy_within(4..4 + secret_len, 0);
        buf.truncate_wipe(secret_len);

        self.next_secret_seq = self.next_secret_seq.saturating_add(1);
        self.ratchet_secret_key(frame.req_seq)?;
        Ok(buf)
    }

    fn ratchet_secret_key(&mut self, used_seq: u64) -> Result<(), AgentError> {
        let salt = hkdf::Salt::new(HKDF_SHA256, &used_seq.to_be_bytes());
        let prk = salt.extract(self.secret_rekey.as_bytes());
        let next_key = hkdf_expand_secret(&prk, b"flash-sparks-post-secret-key-v1", 32)?;
        let next_rekey = hkdf_expand_secret(&prk, b"flash-sparks-post-secret-rekey-v1", 32)?;
        self.secret_key = next_key;
        self.secret_rekey = next_rekey;
        Ok(())
    }
}

/// Initiates a 1-RTT forward-secret RPC session handshake on the client.
pub fn initiate_session_handshake(
    identity: &MachineIdentity,
    host_env_id: &str,
    now_ms: i64,
) -> Result<(ClientHandshake, PendingClientSession), AgentError> {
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

    let msg = build_hs_c2s_msg(
        identity.env_id(),
        host_env_id,
        &client_eph_pk,
        &client_nonce,
        now_ms,
    );
    let sig = identity.sign(&msg);
    Ok((
        ClientHandshake {
            client_env_id: identity.env_id().to_owned(),
            host_env_id: host_env_id.to_owned(),
            client_eph_pk: b64url_encode(&client_eph_pk),
            client_nonce: b64url_encode(&client_nonce),
            ts_ms: now_ms,
            client_sig: b64url_encode(&sig),
        },
        PendingClientSession {
            client_env_id: identity.env_id().to_owned(),
            host_env_id: host_env_id.to_owned(),
            client_eph_sk: eph_sk,
            client_eph_pk,
            client_nonce,
            ts_ms: now_ms,
        },
    ))
}

/// Validates a `ClientHandshake` on the host and derives the active `SessionKeys`.
pub fn accept_session_handshake(
    host_identity: &MachineIdentity,
    peer: &PeerKeyMaterial,
    req: &ClientHandshake,
    now_ms: i64,
) -> Result<(HostHandshake, SessionKeys), AgentError> {
    if req.client_env_id != peer.peer_env_id || req.host_env_id != host_identity.env_id() {
        return Err(AgentError::PolicyDenied {
            reason: "session handshake environment mismatch".into(),
        });
    }
    if now_ms.saturating_sub(req.ts_ms).abs() > HANDSHAKE_SKEW_MS {
        return Err(AgentError::PolicyDenied {
            reason: "session handshake timestamp outside allowed skew".into(),
        });
    }
    let client_eph_pk = b64url_decode_32(&req.client_eph_pk)?;
    let client_nonce: [u8; 16] = b64url_decode(&req.client_nonce)?
        .try_into()
        .map_err(|_| AgentError::InvalidInput("client nonce must be 16 bytes".into()))?;
    let client_sig = b64url_decode(&req.client_sig)?;
    let c2s_msg = build_hs_c2s_msg(
        &req.client_env_id,
        &req.host_env_id,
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
    let session_id = hex_encode(&sid_bytes);
    let expires_at_ms = now_ms.saturating_add(SESSION_TTL_MS);

    let s2c_msg = build_hs_s2c_msg(
        &session_id,
        &req.client_env_id,
        host_identity.env_id(),
        &client_eph_pk,
        &host_eph_pk,
        &client_nonce,
        &host_nonce,
        expires_at_ms,
    );
    let host_sig = host_identity.sign(&s2c_msg);

    let dh = x25519_agree(host_eph_priv, &client_eph_pk)?;
    let keys = derive_session_keys(
        SessionRole::Host,
        session_id.clone(),
        req.client_env_id.clone(),
        host_identity.env_id().to_owned(),
        &client_eph_pk,
        &host_eph_pk,
        &client_nonce,
        &host_nonce,
        &dh,
        &peer.pairing_secret,
        now_ms,
        expires_at_ms,
    )?;

    Ok((
        HostHandshake {
            session_id,
            host_env_id: host_identity.env_id().to_owned(),
            host_eph_pk: b64url_encode(&host_eph_pk),
            host_nonce: b64url_encode(&host_nonce),
            expires_at_ms,
            host_sig: b64url_encode(&host_sig),
        },
        keys,
    ))
}

/// Completes a 1-RTT session handshake on the client after verifying `HostHandshake`.
pub fn complete_session_handshake(
    pending: PendingClientSession,
    peer: &PeerKeyMaterial,
    reply: &HostHandshake,
    now_ms: i64,
) -> Result<SessionKeys, AgentError> {
    if reply.host_env_id != peer.peer_env_id || reply.host_env_id != pending.host_env_id {
        return Err(AgentError::PolicyDenied {
            reason: "host handshake environment mismatch".into(),
        });
    }
    let host_eph_pk = b64url_decode_32(&reply.host_eph_pk)?;
    let host_nonce: [u8; 16] = b64url_decode(&reply.host_nonce)?
        .try_into()
        .map_err(|_| AgentError::InvalidInput("host nonce must be 16 bytes".into()))?;
    let host_sig = b64url_decode(&reply.host_sig)?;

    let s2c_msg = build_hs_s2c_msg(
        &reply.session_id,
        &pending.client_env_id,
        &reply.host_env_id,
        &pending.client_eph_pk,
        &host_eph_pk,
        &pending.client_nonce,
        &host_nonce,
        reply.expires_at_ms,
    );
    verify_ed25519(&peer.peer_ed25519_pk, &s2c_msg, &host_sig)?;

    let dh = x25519_agree(pending.client_eph_sk, &host_eph_pk)?;
    let effective_expiry = reply
        .expires_at_ms
        .min(now_ms.saturating_add(SESSION_TTL_MS));
    let _ = pending.ts_ms;
    derive_session_keys(
        SessionRole::Client,
        reply.session_id.clone(),
        pending.client_env_id,
        reply.host_env_id.clone(),
        &pending.client_eph_pk,
        &host_eph_pk,
        &pending.client_nonce,
        &host_nonce,
        &dh,
        &peer.pairing_secret,
        now_ms,
        effective_expiry,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "cryptographic key schedule binds all handshake transcript inputs explicitly"
)]
fn derive_session_keys(
    role: SessionRole,
    session_id: String,
    client_env_id: String,
    host_env_id: String,
    client_eph_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    dh: &SecretBytes,
    pairing_secret: &SecretBytes,
    created_at_ms: i64,
    expires_at_ms: i64,
) -> Result<SessionKeys, AgentError> {
    let mut th = digest::Context::new(&SHA256);
    th.update(SESSION_TRANSCRIPT_DOMAIN);
    th.update(session_id.as_bytes());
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

    let c2s = hkdf_expand_secret(&prk, b"flash-sparks-c2s-rpc-v1", 36)?;
    let s2c = hkdf_expand_secret(&prk, b"flash-sparks-s2c-rpc-v1", 36)?;
    let sec = hkdf_expand_secret(&prk, b"flash-sparks-c2s-secret-v1", 36)?;
    let secret_rekey = hkdf_expand_secret(&prk, b"flash-sparks-secret-rekey-v1", 32)?;

    let (c2s_key, c2s_iv) = split_key_iv(&c2s);
    let (s2c_key, s2c_iv) = split_key_iv(&s2c);
    let (secret_key, secret_iv) = split_key_iv(&sec);

    Ok(SessionKeys {
        session_id,
        role,
        client_env_id,
        host_env_id,
        created_at_ms,
        expires_at_ms,
        c2s_key,
        c2s_iv,
        s2c_key,
        s2c_iv,
        secret_key,
        secret_iv,
        secret_rekey,
        next_send_seq: 0,
        next_secret_seq: 0,
        recv_window: SlidingReplayWindow::default(),
    })
}

fn padded_secret_bucket(secret_len: usize) -> usize {
    let needed = secret_len.saturating_add(4);
    for bucket in [256, 1024, 4096, 16384, 65540] {
        if needed <= bucket {
            return bucket;
        }
    }
    needed
}

fn build_hs_c2s_msg(
    client_env_id: &str,
    host_env_id: &str,
    client_eph_pk: &[u8; 32],
    client_nonce: &[u8; 16],
    ts_ms: i64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(HS_C2S_DOMAIN);
    out.push(0);
    out.extend_from_slice(client_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(host_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(client_eph_pk);
    out.extend_from_slice(client_nonce);
    out.extend_from_slice(&ts_ms.to_be_bytes());
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "handshake signature binds all transcript fields"
)]
fn build_hs_s2c_msg(
    session_id: &str,
    client_env_id: &str,
    host_env_id: &str,
    client_eph_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    client_nonce: &[u8; 16],
    host_nonce: &[u8; 16],
    expires_at_ms: i64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(192);
    out.extend_from_slice(HS_S2C_DOMAIN);
    out.push(0);
    out.extend_from_slice(session_id.as_bytes());
    out.push(0);
    out.extend_from_slice(client_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(host_env_id.as_bytes());
    out.push(0);
    out.extend_from_slice(client_eph_pk);
    out.extend_from_slice(host_eph_pk);
    out.extend_from_slice(client_nonce);
    out.extend_from_slice(host_nonce);
    out.extend_from_slice(&expires_at_ms.to_be_bytes());
    out
}

fn push_len_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

fn build_rpc_req_aad(
    session_id: &str,
    client_env_id: &str,
    host_env_id: &str,
    method: &str,
    path: &str,
    req_seq: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(144);
    out.extend_from_slice(b"flash-sparks-rpc-req-v1\0");
    push_len_prefixed(&mut out, session_id.as_bytes());
    push_len_prefixed(&mut out, client_env_id.as_bytes());
    push_len_prefixed(&mut out, host_env_id.as_bytes());
    push_len_prefixed(&mut out, method.as_bytes());
    push_len_prefixed(&mut out, path.as_bytes());
    out.extend_from_slice(&req_seq.to_be_bytes());
    out
}

fn build_rpc_res_aad(
    session_id: &str,
    client_env_id: &str,
    host_env_id: &str,
    method: &str,
    path: &str,
    req_seq: u64,
    reply_seq: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(160);
    out.extend_from_slice(b"flash-sparks-rpc-res-v1\0");
    push_len_prefixed(&mut out, session_id.as_bytes());
    push_len_prefixed(&mut out, client_env_id.as_bytes());
    push_len_prefixed(&mut out, host_env_id.as_bytes());
    push_len_prefixed(&mut out, method.as_bytes());
    push_len_prefixed(&mut out, path.as_bytes());
    out.extend_from_slice(&req_seq.to_be_bytes());
    out.extend_from_slice(&reply_seq.to_be_bytes());
    out
}

fn build_secret_aad(
    session_id: &str,
    client_env_id: &str,
    host_env_id: &str,
    run_id: &str,
    request_id: &str,
    seq: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(160);
    out.extend_from_slice(b"flash-sparks-secret-v1\0");
    push_len_prefixed(&mut out, session_id.as_bytes());
    push_len_prefixed(&mut out, client_env_id.as_bytes());
    push_len_prefixed(&mut out, host_env_id.as_bytes());
    push_len_prefixed(&mut out, run_id.as_bytes());
    push_len_prefixed(&mut out, request_id.as_bytes());
    out.extend_from_slice(&seq.to_be_bytes());
    out
}
