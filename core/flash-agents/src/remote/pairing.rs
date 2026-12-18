//! Unified machine-to-machine pairing engine using `ring 0.17` only.
//!
//! Supports two attack-resistant modes over the exact same Vaudenay 3-message hash-committed
//! `X25519` + `Ed25519` handshake:
//! 1. **Interactive Desktop SAS (`XXX-XXX`):** Zero typing, zero clipboard secrets, zero offline
//!    brute-force surface; hash commitment prevents active MITM SAS grinding; user clicks
//!    "Approve Link" on Host.
//! 2. **Headless / One-Paste `flash-link://`:** Embeds endpoint, pinned Host Ed25519 fingerprint,
//!    and a single-use 256-bit CSPRNG PSK in `#fragment` (never sent in HTTP request lines),
//!    auto-approving on Host upon constant-time HMAC-SHA256 verification and atomic PSK burn.

use std::fmt;

use flash_plugin_host::secret::SecretBytes;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use ring::agreement::{EphemeralPrivateKey, X25519};
use ring::digest::{self, SHA256};
use ring::hkdf::{self, HKDF_SHA256};
use ring::hmac::{self, HMAC_SHA256};
use ring::rand::SystemRandom;
use serde::{Deserialize, Serialize};

use crate::AgentError;
use crate::remote::crypto::{
    MachineIdentity, PeerKeyMaterial, derive_env_id, hkdf_expand_secret, sha256_hex,
    verify_ed25519, x25519_agree,
};
use crate::remote::encoding::{
    b64url_decode, b64url_decode_32, b64url_encode, ct_eq, fill_random, hex_encode, wipe_bytes,
};
pub use crate::remote::pairing_host::HostPairingCoordinator;

/// Default TTL for an interactive Host pairing window (`120 seconds`).
pub const PAIRING_WINDOW_TTL_MS: i64 = 120_000;

/// Default TTL for a one-time `flash-link://` PSK bundle (`5 minutes`).
pub const PAIRING_LINK_TTL_MS: i64 = 300_000;

/// Maximum failed attempts before the active pairing window / PSK locks out and burns.
pub const MAX_PAIRING_ATTEMPTS: u32 = 5;

/// Maximum concurrent pending interactive pairing requests on Host.
pub const MAX_PENDING_PAIRS: usize = 3;

const PAIR_COMMIT_DOMAIN: &[u8] = b"flash-sparks-pair-commit-v1";
const PAIR_S2C_DOMAIN: &[u8] = b"flash-sparks-pair-s2c-v1";
const PAIR_C2S_DOMAIN: &[u8] = b"flash-sparks-pair-c2s-v1";
const PAIR_TRANSCRIPT_DOMAIN: &[u8] = b"flash-sparks-pair-v1";
const PAIR_APPROVE_DOMAIN: &[u8] = b"flash-sparks-pair-approve-v1";
const PAIR_PSK_MAC_DOMAIN: &[u8] = b"flash-sparks-pair-psk-mac-v1";

/// Step 1 (`Client -> Host`): commit to ephemeral `X25519` key and hidden 256-bit `N_C`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairCommitRequest {
    /// Client-chosen opaque pairing attempt ID (16B random hex).
    pub pair_id: String,
    /// Sanitized display name of the client machine.
    pub client_name: String,
    /// Client OS tag (`"macos"`, `"windows"`, `"linux"`).
    pub client_os: String,
    /// Client's 32-byte `Ed25519` public key (base64url).
    pub client_ed25519_pk: String,
    /// Client's 32-byte ephemeral `X25519` public key (base64url).
    pub client_eph_pk: String,
    /// `SHA-256(PAIR_COMMIT_DOMAIN || client_pk || client_eph_pk || n_c)` (base64url).
    pub commit_c: String,
}

/// Step 2 (`Host -> Client`): Host replies with its ephemeral key, `N_H`, and `Ed25519` signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairChallengeResponse {
    /// Matching pairing attempt ID.
    pub pair_id: String,
    /// Host display name.
    pub host_name: String,
    /// Host OS tag.
    pub host_os: String,
    /// Host's 32-byte `Ed25519` public key (base64url).
    pub host_ed25519_pk: String,
    /// Host's 32-byte ephemeral `X25519` public key (base64url).
    pub host_eph_pk: String,
    /// Host's 32-byte random commitment nonce `N_H` (base64url).
    pub n_h: String,
    /// Host's 64-byte `Ed25519` signature over the challenge transcript (base64url).
    pub host_sig: String,
}

/// Step 3 (`Client -> Host`): Client reveals `N_C`, signs full transcript, and optionally
/// provides a `flash-link://` 256-bit PSK MAC for automatic headless approval.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairRevealRequest {
    /// Matching pairing attempt ID.
    pub pair_id: String,
    /// Revealed 32-byte client random `N_C` (base64url).
    pub n_c: String,
    /// Client's 64-byte `Ed25519` signature over the full transcript (base64url).
    pub client_sig: String,
    /// Optional HMAC-SHA256(`link_psk`, `PAIR_PSK_MAC_DOMAIN` || transcript) for `flash-link://` auto-approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psk_mac: Option<String>,
}

/// State of an interactive or PSK pairing attempt queried via `GET /sparks/v1/pair/status/{pair_id}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairDecisionState {
    /// Waiting for Host user to compare SAS and click Approve.
    Pending,
    /// Approved by Host (either visually or via valid 256-bit `flash-link://` PSK).
    Approved,
    /// Explicitly rejected by Host user.
    Rejected,
    /// Expired or invalidated due to lockout.
    Expired,
}

/// Step 4 (`Host -> Client`): decision + Host approval signature when `Approved`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairStatusResponse {
    /// Matching pairing attempt ID.
    pub pair_id: String,
    /// Current decision state.
    pub state: PairDecisionState,
    /// Host's `Ed25519` signature over `PAIR_APPROVE_DOMAIN || transcript` when `Approved`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_approval_sig: Option<String>,
}

/// Non-sensitive summary displayed on the Host's "Approve Link" visual SAS modal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingHostPairView {
    /// Pairing attempt ID.
    pub pair_id: String,
    /// Derived client environment ID.
    pub client_env_id: String,
    /// Client machine display name.
    pub client_name: String,
    /// Client OS tag.
    pub client_os: String,
    /// Formatted 6-digit visual SAS (`XXX-XXX`).
    pub sas_code: String,
    /// Formatted 8-digit extended SAS (`XXXX-XXXX`).
    pub sas_code_8: String,
    /// Expiry timestamp in Unix milliseconds.
    pub expires_at_ms: i64,
}

/// Parsed one-time `flash-link://pair/v1?ep=<url>&fp=<sha256_pk>#<256bit_psk>` bundle.
pub struct FlashLinkBundle {
    /// Target host endpoint URL (`https://...` or private `http://...`).
    pub endpoint_url: String,
    /// Expected lowercase hex SHA-256 fingerprint of Host's `Ed25519` public key.
    pub host_fingerprint_hex: String,
    /// One-time 32-byte (256-bit) CSPRNG pre-shared secret carried in `#fragment`.
    pub psk: SecretBytes,
}

impl fmt::Debug for FlashLinkBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FlashLinkBundle")
            .field("endpoint_url", &self.endpoint_url)
            .field(
                "host_fingerprint_prefix",
                &&self.host_fingerprint_hex[..self.host_fingerprint_hex.len().min(16)],
            )
            .finish_non_exhaustive()
    }
}

impl FlashLinkBundle {
    /// Formats a `flash-link://` URI with the 256-bit PSK safely placed in `#fragment`.
    #[must_use]
    pub fn to_uri(&self) -> String {
        let ep = utf8_percent_encode(&self.endpoint_url, NON_ALPHANUMERIC).to_string();
        let psk_b64 = b64url_encode(self.psk.as_bytes());
        format!(
            "flash-link://pair/v1?ep={ep}&fp={}#{psk_b64}",
            self.host_fingerprint_hex
        )
    }

    /// Parses and validates a `flash-link://pair/v1?ep=...&fp=...#<psk>` URI.
    pub fn parse(uri: &str) -> Result<Self, AgentError> {
        let trimmed = uri.trim();
        let rest = trimmed
            .strip_prefix("flash-link://pair/v1?")
            .ok_or_else(|| AgentError::InvalidInput("invalid flash-link URI scheme".into()))?;
        let (query, frag) = rest
            .split_once('#')
            .ok_or_else(|| AgentError::InvalidInput("flash-link missing #psk fragment".into()))?;
        let mut psk_raw = b64url_decode_32(frag.trim())?;
        let psk = SecretBytes::from_slice(&psk_raw);
        wipe_bytes(&mut psk_raw);
        let mut endpoint_url: Option<String> = None;
        let mut fp_hex: Option<String> = None;
        for part in query.split('&') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            match k {
                "ep" => {
                    let decoded = percent_decode_str(v)
                        .decode_utf8()
                        .map_err(|_| AgentError::InvalidInput("invalid ep encoding".into()))?
                        .into_owned();
                    endpoint_url = Some(decoded);
                }
                "fp" => {
                    let clean = v.trim().to_ascii_lowercase();
                    if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
                        fp_hex = Some(clean);
                    }
                }
                _ => {}
            }
        }
        let endpoint_url =
            endpoint_url.ok_or_else(|| AgentError::InvalidInput("flash-link missing ep".into()))?;
        let host_fingerprint_hex =
            fp_hex.ok_or_else(|| AgentError::InvalidInput("flash-link missing valid fp".into()))?;
        Ok(Self {
            endpoint_url,
            host_fingerprint_hex,
            psk,
        })
    }
}

/// Client-side state held across the 3-step committed pairing flow.
pub struct PairingClientPending {
    pair_id: String,
    client_ed25519_pk: [u8; 32],
    client_eph_sk: Option<EphemeralPrivateKey>,
    client_eph_pk: [u8; 32],
    n_c: [u8; 32],
    // Populated after receiving PairChallengeResponse:
    host_name: Option<String>,
    host_os: Option<String>,
    host_ed25519_pk: Option<[u8; 32]>,
    transcript: Option<[u8; 32]>,
    sas_6: Option<String>,
    sas_8: Option<String>,
    pairing_secret: Option<SecretBytes>,
}

impl PairingClientPending {
    /// Pairing attempt identifier.
    #[must_use]
    pub fn pair_id(&self) -> &str {
        &self.pair_id
    }

    /// 6-digit visual SAS (`XXX-XXX`), available after `client_reveal_sas_pair`.
    #[must_use]
    pub fn sas_code(&self) -> Option<&str> {
        self.sas_6.as_deref()
    }

    /// 8-digit visual SAS (`XXXX-XXXX`), available after `client_reveal_sas_pair`.
    #[must_use]
    pub fn sas_code_8(&self) -> Option<&str> {
        self.sas_8.as_deref()
    }

    /// Host display name reported during challenge.
    #[must_use]
    pub fn host_name(&self) -> Option<&str> {
        self.host_name.as_deref()
    }

    /// Host OS tag reported during challenge.
    #[must_use]
    pub fn host_os(&self) -> Option<&str> {
        self.host_os.as_deref()
    }

    /// SHA-256 hex fingerprint of the Host's Ed25519 public key reported during challenge.
    #[must_use]
    pub fn host_fingerprint_hex(&self) -> Option<String> {
        self.host_ed25519_pk.as_ref().map(|pk| sha256_hex(pk))
    }
}

/// Step 1 (Client): builds `PairCommitRequest` with a cryptographic commitment to `N_C`.
pub fn client_begin_sas_pair(
    identity: &MachineIdentity,
    client_name: &str,
    client_os: &str,
) -> Result<(PairCommitRequest, PairingClientPending), AgentError> {
    let rng = SystemRandom::new();
    let eph_sk = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| AgentError::InvalidInput("X25519 keygen failed".into()))?;
    let client_eph_pk: [u8; 32] = eph_sk
        .compute_public_key()
        .map_err(|_| AgentError::InvalidInput("X25519 pubkey failed".into()))?
        .as_ref()
        .try_into()
        .map_err(|_| AgentError::InvalidInput("unexpected X25519 key length".into()))?;
    let mut n_c = [0u8; 32];
    fill_random(&mut n_c)?;
    let mut pair_bytes = [0u8; 16];
    fill_random(&mut pair_bytes)?;
    let pair_id = hex_encode(&pair_bytes);
    let commit = compute_commit_c(identity.public_key(), &client_eph_pk, &n_c);

    let req = PairCommitRequest {
        pair_id: pair_id.clone(),
        client_name: sanitize_machine_label(client_name),
        client_os: sanitize_os_tag(client_os),
        client_ed25519_pk: b64url_encode(identity.public_key()),
        client_eph_pk: b64url_encode(&client_eph_pk),
        commit_c: b64url_encode(&commit),
    };
    let pending = PairingClientPending {
        pair_id,
        client_ed25519_pk: *identity.public_key(),
        client_eph_sk: Some(eph_sk),
        client_eph_pk,
        n_c,
        host_name: None,
        host_os: None,
        host_ed25519_pk: None,
        transcript: None,
        sas_6: None,
        sas_8: None,
        pairing_secret: None,
    };
    Ok((req, pending))
}

/// Step 2 -> 3 (Client): verifies `PairChallengeResponse`, computes SAS + pairwise root secret,
/// and builds `PairRevealRequest` (optionally authenticated by a `flash-link://` PSK).
pub fn client_reveal_sas_pair(
    identity: &MachineIdentity,
    pending: &mut PairingClientPending,
    challenge: &PairChallengeResponse,
    expected_host_fp: Option<&str>,
    link_psk: Option<&SecretBytes>,
) -> Result<PairRevealRequest, AgentError> {
    if challenge.pair_id != pending.pair_id {
        return Err(AgentError::PolicyDenied {
            reason: "pairing challenge ID mismatch".into(),
        });
    }
    let host_pk = b64url_decode_32(&challenge.host_ed25519_pk)?;
    if let Some(expected_fp) = expected_host_fp {
        let actual_fp = sha256_hex(&host_pk);
        if !ct_eq(actual_fp.as_bytes(), expected_fp.as_bytes()) {
            return Err(AgentError::PolicyDenied {
                reason: "host fingerprint does not match flash-link bundle".into(),
            });
        }
    }
    let host_eph_pk = b64url_decode_32(&challenge.host_eph_pk)?;
    let n_h = b64url_decode_32(&challenge.n_h)?;
    let host_sig = b64url_decode(&challenge.host_sig)?;

    let commit_c = compute_commit_c(
        &pending.client_ed25519_pk,
        &pending.client_eph_pk,
        &pending.n_c,
    );
    let s2c_msg = build_pair_s2c_msg(&pending.pair_id, &commit_c, &host_pk, &host_eph_pk, &n_h);
    verify_ed25519(&host_pk, &s2c_msg, &host_sig)?;

    let c2s_msg = build_pair_c2s_msg(
        &pending.pair_id,
        &pending.client_ed25519_pk,
        &host_pk,
        &pending.client_eph_pk,
        &host_eph_pk,
        &pending.n_c,
        &n_h,
        &host_sig,
    );
    let client_sig = identity.sign(&c2s_msg);

    let eph_sk = pending
        .client_eph_sk
        .take()
        .ok_or_else(|| AgentError::InvalidInput("pairing reveal already executed".into()))?;
    let dh = x25519_agree(eph_sk, &host_eph_pk)?;
    let (transcript, sas_6, sas_8, pairing_secret) = derive_pair_sas_and_secret(
        &pending.pair_id,
        &pending.client_ed25519_pk,
        &host_pk,
        &pending.client_eph_pk,
        &host_eph_pk,
        &pending.n_c,
        &n_h,
        &dh,
    )?;

    let psk_mac = link_psk.map(|psk| b64url_encode(&compute_psk_mac(psk.as_bytes(), &transcript)));

    pending.host_name = Some(sanitize_machine_label(&challenge.host_name));
    pending.host_os = Some(sanitize_os_tag(&challenge.host_os));
    pending.host_ed25519_pk = Some(host_pk);
    pending.transcript = Some(transcript);
    pending.sas_6 = Some(sas_6);
    pending.sas_8 = Some(sas_8);
    pending.pairing_secret = Some(pairing_secret);

    Ok(PairRevealRequest {
        pair_id: pending.pair_id.clone(),
        n_c: b64url_encode(&pending.n_c),
        client_sig: b64url_encode(&client_sig),
        psk_mac,
    })
}

/// Step 4 (Client): verifies Host's `PairStatusResponse` approval signature and yields pinned
/// `PeerKeyMaterial` ready for OS Keychain / Credential Manager persistence.
pub fn client_finish_sas_pair(
    pending: PairingClientPending,
    status: &PairStatusResponse,
) -> Result<PeerKeyMaterial, AgentError> {
    if status.pair_id != pending.pair_id {
        return Err(AgentError::PolicyDenied {
            reason: "pairing status ID mismatch".into(),
        });
    }
    if status.state != PairDecisionState::Approved {
        return Err(AgentError::PolicyDenied {
            reason: format!("pairing not approved ({:?})", status.state),
        });
    }
    let sig_b64 = status
        .host_approval_sig
        .as_deref()
        .ok_or_else(|| AgentError::PolicyDenied {
            reason: "missing host approval signature".into(),
        })?;
    let host_pk = pending
        .host_ed25519_pk
        .ok_or_else(|| AgentError::InvalidInput("pairing challenge incomplete".into()))?;
    let transcript = pending
        .transcript
        .ok_or_else(|| AgentError::InvalidInput("pairing reveal incomplete".into()))?;
    let pairing_secret = pending
        .pairing_secret
        .ok_or_else(|| AgentError::InvalidInput("missing derived pairing secret".into()))?;

    let approve_msg = build_pair_approve_msg(&transcript);
    verify_ed25519(&host_pk, &approve_msg, &b64url_decode(sig_b64)?)?;
    let host_env_id = derive_env_id(&host_pk);
    PeerKeyMaterial::new(host_env_id, host_pk, pairing_secret)
}

/// Deterministically derives `(transcript_sha256, sas_6, sas_8, pairing_secret_32B)`.
#[expect(
    clippy::too_many_arguments,
    reason = "Vaudenay pairing derivation requires all committed transcript components"
)]
pub fn derive_pair_sas_and_secret(
    pair_id: &str,
    client_pk: &[u8; 32],
    host_pk: &[u8; 32],
    client_eph_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    n_c: &[u8; 32],
    n_h: &[u8; 32],
    dh: &SecretBytes,
) -> Result<([u8; 32], String, String, SecretBytes), AgentError> {
    let mut ctx = digest::Context::new(&SHA256);
    ctx.update(PAIR_TRANSCRIPT_DOMAIN);
    ctx.update(pair_id.as_bytes());
    ctx.update(client_pk);
    ctx.update(host_pk);
    ctx.update(client_eph_pk);
    ctx.update(host_eph_pk);
    ctx.update(n_c);
    ctx.update(n_h);
    let d = ctx.finish();
    let mut transcript = [0u8; 32];
    transcript.copy_from_slice(d.as_ref());

    let salt = hkdf::Salt::new(HKDF_SHA256, &transcript);
    let prk = salt.extract(dh.as_bytes());
    let sas_bytes = hkdf_expand_secret(&prk, b"flash-sparks-sas-v1", 8)?;
    let mut six_digit_bytes = [0u8; 4];
    six_digit_bytes.copy_from_slice(&sas_bytes.as_bytes()[..4]);
    let code6 = u32::from_be_bytes(six_digit_bytes) % 1_000_000;
    let sas_6 = format!("{:03}-{:03}", code6 / 1_000, code6 % 1_000);

    let mut eight_digit_bytes = [0u8; 4];
    eight_digit_bytes.copy_from_slice(&sas_bytes.as_bytes()[4..8]);
    let code8 = u32::from_be_bytes(eight_digit_bytes) % 100_000_000;
    let sas_8 = format!("{:04}-{:04}", code8 / 10_000, code8 % 10_000);

    let pairing_secret = hkdf_expand_secret(&prk, b"flash-sparks-psk-v1", 32)?;
    Ok((transcript, sas_6, sas_8, pairing_secret))
}

pub(crate) fn compute_commit_c(
    client_pk: &[u8; 32],
    client_eph_pk: &[u8; 32],
    n_c: &[u8; 32],
) -> [u8; 32] {
    let mut ctx = digest::Context::new(&SHA256);
    ctx.update(PAIR_COMMIT_DOMAIN);
    ctx.update(client_pk);
    ctx.update(client_eph_pk);
    ctx.update(n_c);
    let d = ctx.finish();
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

pub(crate) fn compute_psk_mac(psk: &[u8], transcript: &[u8; 32]) -> [u8; 32] {
    let key = hmac::Key::new(HMAC_SHA256, psk);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(PAIR_PSK_MAC_DOMAIN);
    ctx.update(transcript);
    let tag = ctx.sign();
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

pub(crate) fn build_pair_s2c_msg(
    pair_id: &str,
    commit_c: &[u8; 32],
    host_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    n_h: &[u8; 32],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(180);
    out.extend_from_slice(PAIR_S2C_DOMAIN);
    out.push(0);
    out.extend_from_slice(pair_id.as_bytes());
    out.push(0);
    out.extend_from_slice(commit_c);
    out.extend_from_slice(host_pk);
    out.extend_from_slice(host_eph_pk);
    out.extend_from_slice(n_h);
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "client pairing signature binds full Vaudenay transcript"
)]
pub(crate) fn build_pair_c2s_msg(
    pair_id: &str,
    client_pk: &[u8; 32],
    host_pk: &[u8; 32],
    client_eph_pk: &[u8; 32],
    host_eph_pk: &[u8; 32],
    n_c: &[u8; 32],
    n_h: &[u8; 32],
    host_sig: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(300);
    out.extend_from_slice(PAIR_C2S_DOMAIN);
    out.push(0);
    out.extend_from_slice(pair_id.as_bytes());
    out.push(0);
    out.extend_from_slice(client_pk);
    out.extend_from_slice(host_pk);
    out.extend_from_slice(client_eph_pk);
    out.extend_from_slice(host_eph_pk);
    out.extend_from_slice(n_c);
    out.extend_from_slice(n_h);
    out.extend_from_slice(host_sig);
    out
}

pub(crate) fn build_pair_approve_msg(transcript: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(PAIR_APPROVE_DOMAIN.len() + 33);
    out.extend_from_slice(PAIR_APPROVE_DOMAIN);
    out.push(0);
    out.extend_from_slice(transcript);
    out
}

pub(crate) fn sanitize_machine_label(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "Flash Machine".to_owned()
    } else {
        cleaned
    }
}

pub(crate) fn sanitize_os_tag(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "macos" | "darwin" => "macos".to_owned(),
        "windows" | "win32" => "windows".to_owned(),
        "linux" => "linux".to_owned(),
        _ => "unknown".to_owned(),
    }
}
