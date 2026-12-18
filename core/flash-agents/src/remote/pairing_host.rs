//! Host-side pairing coordinator managing visual SAS windows, one-time `flash-link://` PSKs,
//! lockout enforcement, and interactive approval state (strictly RAM-only).

use std::collections::HashMap;

use flash_plugin_host::secret::SecretBytes;
use ring::agreement::{EphemeralPrivateKey, X25519};
use ring::rand::SystemRandom;

use crate::AgentError;
use crate::remote::crypto::{
    MachineIdentity, PeerKeyMaterial, derive_env_id, verify_ed25519, x25519_agree,
};
use crate::remote::encoding::{
    b64url_decode, b64url_decode_32, b64url_encode, ct_eq, fill_random, wipe_bytes,
};
use crate::remote::pairing::{
    FlashLinkBundle, MAX_PAIRING_ATTEMPTS, MAX_PENDING_PAIRS, PAIRING_LINK_TTL_MS,
    PAIRING_WINDOW_TTL_MS, PairChallengeResponse, PairCommitRequest, PairDecisionState,
    PairRevealRequest, PairStatusResponse, PendingHostPairView, build_pair_approve_msg,
    build_pair_c2s_msg, build_pair_s2c_msg, compute_commit_c, compute_psk_mac,
    derive_pair_sas_and_secret, sanitize_machine_label, sanitize_os_tag,
};

struct ActiveLinkPsk {
    psk: SecretBytes,
    expires_at_ms: i64,
}

struct HostPairSlot {
    pair_id: String,
    client_name: String,
    client_os: String,
    client_pk: [u8; 32],
    client_eph_pk: [u8; 32],
    commit_c: [u8; 32],
    host_eph_sk: Option<EphemeralPrivateKey>,
    host_eph_pk: [u8; 32],
    n_h: [u8; 32],
    host_sig: [u8; 64],
    expires_at_ms: i64,
    revealed: bool,
    sas_6: String,
    sas_8: String,
    transcript: [u8; 32],
    pairing_secret: Option<SecretBytes>,
    state: PairDecisionState,
    host_approval_sig: Option<String>,
}

/// Host-side coordinator managing pairing windows, one-time `flash-link://` PSKs, lockout,
/// and interactive SAS approvals (strictly RAM-only; never touches disk).
pub struct HostPairingCoordinator {
    host_name: String,
    host_os: String,
    window_expires_at_ms: i64,
    failed_attempts: u32,
    active_psk: Option<ActiveLinkPsk>,
    slots: HashMap<String, HostPairSlot>,
}

/// Tuple returned when pairing auto-approves on reveal: `(peer_key, client_name, client_os)`.
pub type AutoApprovedPeer = (PeerKeyMaterial, String, String);

/// Return value from [`HostPairingCoordinator::handle_reveal`].
pub type PairRevealOutcome = (PairStatusResponse, Option<AutoApprovedPeer>);

impl HostPairingCoordinator {
    /// Creates a closed coordinator (accepts zero pairing requests until explicitly opened).
    #[must_use]
    pub fn new(host_name: &str, host_os: &str) -> Self {
        Self {
            host_name: sanitize_machine_label(host_name),
            host_os: sanitize_os_tag(host_os),
            window_expires_at_ms: 0,
            failed_attempts: 0,
            active_psk: None,
            slots: HashMap::new(),
        }
    }

    /// Opens an interactive SAS pairing window for `PAIRING_WINDOW_TTL_MS` (120s).
    pub fn open_window(&mut self, now_ms: i64) -> i64 {
        self.prune_expired(now_ms);
        self.failed_attempts = 0;
        self.window_expires_at_ms = now_ms.saturating_add(PAIRING_WINDOW_TTL_MS);
        self.window_expires_at_ms
    }

    /// Generates a fresh single-use 256-bit `flash-link://` bundle (5-min TTL) and opens pairing.
    pub fn generate_flash_link(
        &mut self,
        endpoint_url: &str,
        identity: &MachineIdentity,
        now_ms: i64,
    ) -> Result<(FlashLinkBundle, i64), AgentError> {
        self.prune_expired(now_ms);
        let mut psk_raw = [0u8; 32];
        fill_random(&mut psk_raw)?;
        let expires_at_ms = now_ms.saturating_add(PAIRING_LINK_TTL_MS);
        self.failed_attempts = 0;
        self.window_expires_at_ms = self.window_expires_at_ms.max(expires_at_ms);
        let active_secret = SecretBytes::from_slice(&psk_raw);
        let bundle_secret = SecretBytes::from_slice(&psk_raw);
        wipe_bytes(&mut psk_raw);
        self.active_psk = Some(ActiveLinkPsk {
            psk: active_secret,
            expires_at_ms,
        });
        let bundle = FlashLinkBundle {
            endpoint_url: endpoint_url.to_owned(),
            host_fingerprint_hex: identity.fingerprint_hex().to_owned(),
            psk: bundle_secret,
        };
        Ok((bundle, expires_at_ms))
    }

    /// Closes the pairing window immediately and burns any active PSK.
    pub fn close_window(&mut self) {
        self.window_expires_at_ms = 0;
        self.active_psk = None;
        self.slots.clear();
    }

    /// Returns `true` when the Host is currently accepting new pairing commits.
    #[must_use]
    pub fn is_open(&self, now_ms: i64) -> bool {
        now_ms < self.window_expires_at_ms && self.failed_attempts < MAX_PAIRING_ATTEMPTS
    }

    /// Lists all revealed, awaiting-approval SAS requests for display on Host UI.
    #[must_use]
    pub fn pending_approvals(&self, now_ms: i64) -> Vec<PendingHostPairView> {
        self.slots
            .values()
            .filter(|s| {
                s.revealed && s.state == PairDecisionState::Pending && now_ms < s.expires_at_ms
            })
            .map(|s| PendingHostPairView {
                pair_id: s.pair_id.clone(),
                client_env_id: derive_env_id(&s.client_pk),
                client_name: s.client_name.clone(),
                client_os: s.client_os.clone(),
                sas_code: s.sas_6.clone(),
                sas_code_8: s.sas_8.clone(),
                expires_at_ms: s.expires_at_ms,
            })
            .collect()
    }

    /// Handles `POST /sparks/v1/pair/commit`.
    pub fn handle_commit(
        &mut self,
        host_identity: &MachineIdentity,
        req: &PairCommitRequest,
        now_ms: i64,
    ) -> Result<PairChallengeResponse, AgentError> {
        self.prune_expired(now_ms);
        if !self.is_open(now_ms) {
            return Err(AgentError::PolicyDenied {
                reason: "pairing window is closed".into(),
            });
        }
        if req.pair_id.is_empty() || req.pair_id.len() > 64 {
            return Err(AgentError::InvalidInput("invalid pair_id".into()));
        }
        if self.slots.contains_key(&req.pair_id) {
            return Err(AgentError::PolicyDenied {
                reason: "duplicate pair_id".into(),
            });
        }
        let active_pending = self
            .slots
            .values()
            .filter(|s| s.state == PairDecisionState::Pending)
            .count();
        if active_pending >= MAX_PENDING_PAIRS {
            return Err(AgentError::PolicyDenied {
                reason: "too many concurrent pairing requests".into(),
            });
        }

        let client_pk = b64url_decode_32(&req.client_ed25519_pk)?;
        let client_eph_pk = b64url_decode_32(&req.client_eph_pk)?;
        let commit_c = b64url_decode_32(&req.commit_c)?;

        let rng = SystemRandom::new();
        let host_eph_priv = EphemeralPrivateKey::generate(&X25519, &rng)
            .map_err(|_| AgentError::InvalidInput("X25519 keygen failed".into()))?;
        let host_eph_pk: [u8; 32] = host_eph_priv
            .compute_public_key()
            .map_err(|_| AgentError::InvalidInput("X25519 pubkey failed".into()))?
            .as_ref()
            .try_into()
            .map_err(|_| AgentError::InvalidInput("unexpected X25519 key length".into()))?;
        let mut n_h = [0u8; 32];
        fill_random(&mut n_h)?;

        let s2c_msg = build_pair_s2c_msg(
            &req.pair_id,
            &commit_c,
            host_identity.public_key(),
            &host_eph_pk,
            &n_h,
        );
        let host_sig = host_identity.sign(&s2c_msg);

        let slot = HostPairSlot {
            pair_id: req.pair_id.clone(),
            client_name: sanitize_machine_label(&req.client_name),
            client_os: sanitize_os_tag(&req.client_os),
            client_pk,
            client_eph_pk,
            commit_c,
            host_eph_sk: Some(host_eph_priv),
            host_eph_pk,
            n_h,
            host_sig,
            expires_at_ms: self.window_expires_at_ms,
            revealed: false,
            sas_6: String::new(),
            sas_8: String::new(),
            transcript: [0u8; 32],
            pairing_secret: None,
            state: PairDecisionState::Pending,
            host_approval_sig: None,
        };
        self.slots.insert(req.pair_id.clone(), slot);

        Ok(PairChallengeResponse {
            pair_id: req.pair_id.clone(),
            host_name: self.host_name.clone(),
            host_os: self.host_os.clone(),
            host_ed25519_pk: b64url_encode(host_identity.public_key()),
            host_eph_pk: b64url_encode(&host_eph_pk),
            n_h: b64url_encode(&n_h),
            host_sig: b64url_encode(&host_sig),
        })
    }

    /// Handles `POST /sparks/v1/pair/reveal`.
    ///
    /// Returns `(PairStatusResponse, Option<(PeerKeyMaterial, String, String)>)`; the second tuple
    /// element is `Some((peer_key, client_name, client_os))` when a valid `flash-link://` PSK
    /// auto-approved the pairing atomically.
    #[expect(
        clippy::too_many_lines,
        reason = "sequential Vaudenay reveal verification, X25519 agreement, and optional PSK auto-approval"
    )]
    pub fn handle_reveal(
        &mut self,
        host_identity: &MachineIdentity,
        req: &PairRevealRequest,
        now_ms: i64,
    ) -> Result<PairRevealOutcome, AgentError> {
        self.prune_expired(now_ms);
        if self.failed_attempts >= MAX_PAIRING_ATTEMPTS {
            self.close_window();
            return Err(AgentError::PolicyDenied {
                reason: "pairing locked after repeated invalid attempts".into(),
            });
        }
        let n_c = b64url_decode_32(&req.n_c)?;
        let client_sig = b64url_decode(&req.client_sig)?;

        let Some(slot) = self.slots.get_mut(&req.pair_id) else {
            self.record_failure();
            return Err(AgentError::PolicyDenied {
                reason: "unknown or expired pairing session".into(),
            });
        };
        if slot.revealed || now_ms >= slot.expires_at_ms {
            self.record_failure();
            return Err(AgentError::PolicyDenied {
                reason: "pairing session expired or already revealed".into(),
            });
        }

        let recomputed_commit = compute_commit_c(&slot.client_pk, &slot.client_eph_pk, &n_c);
        if !ct_eq(&recomputed_commit, &slot.commit_c) {
            self.slots.remove(&req.pair_id);
            self.record_failure();
            return Err(AgentError::PolicyDenied {
                reason: "pairing commitment mismatch".into(),
            });
        }

        let c2s_msg = build_pair_c2s_msg(
            &slot.pair_id,
            &slot.client_pk,
            host_identity.public_key(),
            &slot.client_eph_pk,
            &slot.host_eph_pk,
            &n_c,
            &slot.n_h,
            &slot.host_sig,
        );
        if verify_ed25519(&slot.client_pk, &c2s_msg, &client_sig).is_err() {
            self.slots.remove(&req.pair_id);
            self.record_failure();
            return Err(AgentError::PolicyDenied {
                reason: "invalid client pairing signature".into(),
            });
        }

        // Decode any provided `psk_mac` BEFORE mutating the slot so malformed input cannot
        // leave a failed `flash-link://` attempt stranded in `pending_approvals()`.
        let provided_mac = match req.psk_mac.as_deref() {
            Some(mac_b64) => match b64url_decode(mac_b64) {
                Ok(mac) => Some(mac),
                Err(err) => {
                    self.slots.remove(&req.pair_id);
                    self.record_failure();
                    return Err(err);
                }
            },
            None => None,
        };

        let Some(eph_sk) = slot.host_eph_sk.take() else {
            return Err(AgentError::PolicyDenied {
                reason: "pairing key already consumed".into(),
            });
        };
        let Ok(dh) = x25519_agree(eph_sk, &slot.client_eph_pk) else {
            self.slots.remove(&req.pair_id);
            self.record_failure();
            return Err(AgentError::PolicyDenied {
                reason: "X25519 key agreement failed".into(),
            });
        };
        let (transcript, sas_6, sas_8, pairing_secret) = match derive_pair_sas_and_secret(
            &slot.pair_id,
            &slot.client_pk,
            host_identity.public_key(),
            &slot.client_eph_pk,
            &slot.host_eph_pk,
            &n_c,
            &slot.n_h,
            &dh,
        ) {
            Ok(derived) => derived,
            Err(err) => {
                self.slots.remove(&req.pair_id);
                self.record_failure();
                return Err(err);
            }
        };

        if let Some(provided_mac) = provided_mac {
            let valid_psk = self.active_psk.as_ref().is_some_and(|active| {
                now_ms < active.expires_at_ms
                    && ct_eq(
                        &compute_psk_mac(active.psk.as_bytes(), &transcript),
                        &provided_mac,
                    )
            });
            if !valid_psk {
                self.slots.remove(&req.pair_id);
                self.record_failure();
                return Err(AgentError::PolicyDenied {
                    reason: "invalid or expired flash-link PSK".into(),
                });
            }
            slot.revealed = true;
            slot.sas_6 = sas_6;
            slot.sas_8 = sas_8;
            slot.transcript = transcript;
            slot.pairing_secret = Some(pairing_secret);
            self.active_psk = None;
            let (status, peer, cname, cos) =
                self.approve_slot_internal(host_identity, &req.pair_id)?;
            return Ok((status, Some((peer, cname, cos))));
        }

        slot.revealed = true;
        slot.sas_6 = sas_6;
        slot.sas_8 = sas_8;
        slot.transcript = transcript;
        slot.pairing_secret = Some(pairing_secret);

        Ok((
            PairStatusResponse {
                pair_id: req.pair_id.clone(),
                state: PairDecisionState::Pending,
                host_approval_sig: None,
            },
            None,
        ))
    }

    /// Host user clicks "Approve Link" after visually confirming the SAS code.
    pub fn approve_pending(
        &mut self,
        host_identity: &MachineIdentity,
        pair_id: &str,
        now_ms: i64,
    ) -> Result<(PeerKeyMaterial, String, String), AgentError> {
        self.prune_expired(now_ms);
        if self.failed_attempts >= MAX_PAIRING_ATTEMPTS {
            return Err(AgentError::PolicyDenied {
                reason: "pairing locked after repeated invalid attempts".into(),
            });
        }
        let (_, peer, cname, cos) = self.approve_slot_internal(host_identity, pair_id)?;
        Ok((peer, cname, cos))
    }

    /// Host user clicks "Reject" on a pending visual SAS request.
    pub fn reject_pending(&mut self, pair_id: &str) -> bool {
        if let Some(slot) = self.slots.get_mut(pair_id) {
            slot.state = PairDecisionState::Rejected;
            slot.pairing_secret = None;
            return true;
        }
        false
    }

    /// Handles `GET /sparks/v1/pair/status/{pair_id}`.
    #[must_use]
    pub fn handle_status(&mut self, pair_id: &str, now_ms: i64) -> PairStatusResponse {
        self.prune_expired(now_ms);
        match self.slots.get(pair_id) {
            Some(slot) => PairStatusResponse {
                pair_id: slot.pair_id.clone(),
                state: slot.state,
                host_approval_sig: slot.host_approval_sig.clone(),
            },
            None => PairStatusResponse {
                pair_id: pair_id.to_owned(),
                state: PairDecisionState::Expired,
                host_approval_sig: None,
            },
        }
    }

    fn approve_slot_internal(
        &mut self,
        host_identity: &MachineIdentity,
        pair_id: &str,
    ) -> Result<(PairStatusResponse, PeerKeyMaterial, String, String), AgentError> {
        let slot = self
            .slots
            .get_mut(pair_id)
            .ok_or_else(|| AgentError::InvalidInput("unknown pairing session".into()))?;
        if !slot.revealed || slot.state != PairDecisionState::Pending {
            return Err(AgentError::PolicyDenied {
                reason: "pairing session is not awaiting approval".into(),
            });
        }
        let psk = slot
            .pairing_secret
            .take()
            .ok_or_else(|| AgentError::InvalidInput("pairing secret already consumed".into()))?;
        let approve_msg = build_pair_approve_msg(&slot.transcript);
        let sig_b64 = b64url_encode(&host_identity.sign(&approve_msg));
        slot.state = PairDecisionState::Approved;
        slot.host_approval_sig = Some(sig_b64.clone());

        let peer_env_id = derive_env_id(&slot.client_pk);
        let peer = PeerKeyMaterial::new(peer_env_id, slot.client_pk, psk)?;
        let status = PairStatusResponse {
            pair_id: slot.pair_id.clone(),
            state: PairDecisionState::Approved,
            host_approval_sig: Some(sig_b64),
        };
        Ok((
            status,
            peer,
            slot.client_name.clone(),
            slot.client_os.clone(),
        ))
    }

    fn record_failure(&mut self) {
        self.failed_attempts = self.failed_attempts.saturating_add(1);
        if self.failed_attempts >= MAX_PAIRING_ATTEMPTS {
            self.window_expires_at_ms = 0;
            self.active_psk = None;
            self.slots.clear();
        }
    }

    fn prune_expired(&mut self, now_ms: i64) {
        if let Some(ref active) = self.active_psk
            && now_ms >= active.expires_at_ms
        {
            self.active_psk = None;
        }
        self.slots.retain(|_, s| {
            let grace = if s.state == PairDecisionState::Approved {
                60_000
            } else {
                0
            };
            now_ms < s.expires_at_ms.saturating_add(grace)
        });
    }
}
