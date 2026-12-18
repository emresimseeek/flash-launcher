//! Lazy OS Keychain / Windows Credential Manager storage for Flash Sparks remote keys via
//! [`GatedHost`].
//!
//! - Uses one compact entry per secret (`<= 256 B`, well below Windows Credential Manager's
//!   `2048 B` `SECRET_VALUE_BYTES` limit):
//!   - `sparks.env.identity.v1` — local `Ed25519` PKCS#8 v2 machine identity
//!   - `sparks.env.peer.<peer_env_id>.v1` — pinned peer `Ed25519` public key + 256-bit `pairing_secret`
//! - Never touches the OS keychain at startup when zero remote environments exist and the remote
//!   daemon is disabled.
//! - Falls back gracefully to an in-memory map in headless unit tests when no [`HostServices`]
//!   adapter is attached.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use flash_agents::remote::{MachineIdentity, PeerKeyMaterial};
use flash_plugin_host::secret::SecretBytes;

use crate::cloud::gated_host::GatedHost;
use crate::cloud::{HostServices, SecretReadResult};
use crate::error::Error;
use crate::sync::lock;

const IDENTITY_SECRET_KEY: &str = "sparks.env.identity.v1";

fn peer_secret_key(peer_env_id: &str) -> String {
    format!("sparks.env.peer.{peer_env_id}.v1")
}

/// Manages Flash Sparks' local `Ed25519` machine identity and paired peer secrets cleanly behind
/// [`GatedHost`] (or a test-only in-memory store when `host_gate` is absent).
pub(super) struct RemoteKeyStore {
    host_gate: Mutex<Option<Arc<GatedHost>>>,
    identity_init_lock: Mutex<()>,
    cached_identity: Mutex<Option<Arc<MachineIdentity>>>,
    memory_peers: Mutex<HashMap<String, PeerKeyMaterial>>,
}

impl RemoteKeyStore {
    #[must_use]
    pub(super) fn new() -> Self {
        Self {
            host_gate: Mutex::new(None),
            identity_init_lock: Mutex::new(()),
            cached_identity: Mutex::new(None),
            memory_peers: Mutex::new(HashMap::new()),
        }
    }

    /// Attaches a [`GatedHost`] wrapper for OS Keychain / Credential Manager persistence.
    pub(super) fn attach_host(&self, gate: Option<Arc<GatedHost>>) {
        *lock(&self.host_gate) = gate;
    }

    fn current_host(&self) -> Option<Arc<GatedHost>> {
        lock(&self.host_gate).clone()
    }

    /// Loads or lazily generates and persists this machine's `Ed25519` identity.
    pub(super) fn get_or_create_identity(&self) -> Result<Arc<MachineIdentity>, Error> {
        {
            let guard = lock(&self.cached_identity);
            if let Some(id) = guard.as_ref() {
                return Ok(Arc::clone(id));
            }
        }

        // Serialize initial Keychain load / generation / persist so concurrent callers cannot
        // generate two keypairs and overwrite OS Keychain with a discarded identity.
        let _init_guard = lock(&self.identity_init_lock);
        {
            let guard = lock(&self.cached_identity);
            if let Some(id) = guard.as_ref() {
                return Ok(Arc::clone(id));
            }
        }

        let host_opt = self.current_host();
        let loaded = if let Some(host) = &host_opt {
            match host.secret_read(IDENTITY_SECRET_KEY) {
                SecretReadResult::Found(bytes) => {
                    let sec = SecretBytes::from_vec(bytes);
                    let id =
                        MachineIdentity::from_pkcs8_bytes(sec).map_err(|_| Error::Internal {
                            message: "corrupt Sparks machine identity in OS keystore".to_owned(),
                        })?;
                    Some(id)
                }
                SecretReadResult::NotFound => None,
                SecretReadResult::Denied(_)
                | SecretReadResult::TooLarge(_)
                | SecretReadResult::Failed(_) => {
                    return Err(Error::Internal {
                        message: "failed reading Sparks machine identity from OS keystore"
                            .to_owned(),
                    });
                }
            }
        } else {
            None
        };

        let identity = if let Some(id) = loaded {
            id
        } else {
            let fresh = MachineIdentity::generate().map_err(|_| Error::Internal {
                message: "failed generating Sparks Ed25519 identity".to_owned(),
            })?;
            if let Some(host) = &host_opt {
                host.secret_write(IDENTITY_SECRET_KEY, fresh.pkcs8_bytes())
                    .map_err(|_| Error::Internal {
                        message: "failed saving Sparks machine identity to OS keystore".to_owned(),
                    })?;
            }
            fresh
        };

        let arc = Arc::new(identity);
        *lock(&self.cached_identity) = Some(Arc::clone(&arc));
        Ok(arc)
    }

    /// Persists one paired peer's key material into OS Keychain / DPAPI and RAM cache.
    pub(super) fn save_peer(&self, peer: &PeerKeyMaterial) -> Result<(), Error> {
        let encoded = peer.to_secret_json().map_err(|_| Error::Internal {
            message: "failed serializing paired peer key material".to_owned(),
        })?;
        if let Some(host) = self.current_host() {
            let key = peer_secret_key(&peer.peer_env_id);
            host.secret_write(&key, encoded.as_ref())
                .map_err(|_| Error::Internal {
                    message: "failed saving paired peer secret to OS keystore".to_owned(),
                })?;
        }
        lock(&self.memory_peers).insert(peer.peer_env_id.clone(), peer.clone());
        Ok(())
    }

    /// Loads one paired peer's key material (RAM cache first, then OS Keychain / DPAPI).
    pub(super) fn load_peer(&self, peer_env_id: &str) -> Result<Option<PeerKeyMaterial>, Error> {
        if let Some(cached) = lock(&self.memory_peers).get(peer_env_id).cloned() {
            return Ok(Some(cached));
        }
        let Some(host) = self.current_host() else {
            return Ok(None);
        };
        let key = peer_secret_key(peer_env_id);
        match host.secret_read(&key) {
            SecretReadResult::Found(bytes) => {
                let sec = SecretBytes::from_vec(bytes);
                let peer =
                    PeerKeyMaterial::from_secret_json(&sec).map_err(|_| Error::Internal {
                        message: "corrupt paired peer key material in OS keystore".to_owned(),
                    })?;
                lock(&self.memory_peers).insert(peer.peer_env_id.clone(), peer.clone());
                Ok(Some(peer))
            }
            SecretReadResult::NotFound => Ok(None),
            SecretReadResult::Denied(_)
            | SecretReadResult::TooLarge(_)
            | SecretReadResult::Failed(_) => Err(Error::Internal {
                message: "failed reading paired peer secret from OS keystore".to_owned(),
            }),
        }
    }

    /// Loads all paired peers listed in `peer_ids`, silently skipping any missing entry.
    pub(super) fn load_peers(&self, peer_ids: &[String]) -> Vec<PeerKeyMaterial> {
        let mut out = Vec::new();
        for id in peer_ids {
            if let Ok(Some(peer)) = self.load_peer(id) {
                out.push(peer);
            }
        }
        out
    }

    /// Deletes one paired peer's key material from RAM and OS Keychain / DPAPI.
    pub(super) fn delete_peer(&self, peer_env_id: &str) {
        lock(&self.memory_peers).remove(peer_env_id);
        if let Some(host) = self.current_host() {
            let key = peer_secret_key(peer_env_id);
            let _ = host.secret_delete(&key);
        }
    }

    /// Drains and closes the underlying [`GatedHost`] during `AgentsService::shutdown()`.
    pub(super) fn close_and_drain(&self) {
        let host = lock(&self.host_gate).take();
        if let Some(h) = host {
            h.close_and_drain();
        }
    }
}
