//! In-memory zero-persistence secret collection gate (`SecretGate`) and ephemeral `0600` temp
//! secret file helper for `request_secret` flows.
//!
//! Secret values are held exclusively in `SecretBytes` (zeroized on drop), never persisted to
//! SQLite, never written into `agent_events`, never logged, and never sent back to an LLM.

use std::collections::HashMap;
use std::fmt;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use flash_plugin_host::program::RunStop;
use flash_plugin_host::secret::SecretBytes;

use crate::AgentError;

const SECRET_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Result of waiting for a user-supplied secret via [`SecretGate`].
pub enum SecretResolution {
    /// User supplied a non-empty secret held in zeroizing memory.
    Fulfilled(SecretBytes),
    /// User declined to supply the secret.
    Denied,
    /// The run or gate was cancelled while waiting.
    Cancelled,
}

impl fmt::Debug for SecretResolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fulfilled(_) => f.write_str("SecretResolution::Fulfilled(***)"),
            Self::Denied => f.write_str("SecretResolution::Denied"),
            Self::Cancelled => f.write_str("SecretResolution::Cancelled"),
        }
    }
}

enum SecretSlot {
    Pending,
    Fulfilled(SecretBytes),
    Denied,
    Cancelled,
}

#[derive(Default)]
struct SecretGateState {
    pending: HashMap<String, SecretSlot>,
    cancelled: bool,
}

/// Thread-safe synchronization gate for blocking a run until the user submits or declines a
/// private secret in the Sparks Secret Card UI.
#[derive(Default)]
pub struct SecretGate {
    state: Mutex<SecretGateState>,
    cv: Condvar,
}

impl fmt::Debug for SecretGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f.debug_struct("SecretGate")
            .field("pending_count", &guard.pending.len())
            .field("cancelled", &guard.cancelled)
            .finish_non_exhaustive()
    }
}

impl SecretGate {
    /// Creates an empty active `SecretGate`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `request_id` as pending BEFORE publishing `AgentEvent::SecretRequested` so
    /// synchronous or racing UI submissions never miss the slot.
    pub fn register_pending(&self, request_id: &str) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard.cancelled {
            guard
                .pending
                .entry(request_id.to_owned())
                .or_insert(SecretSlot::Pending);
        }
    }

    /// Submits a private secret value for a pending `request_id` and wakes the waiting worker.
    ///
    /// Returns `true` when `request_id` was pending.
    pub fn submit(&self, request_id: &str, value: Vec<u8>) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(slot) = guard.pending.get_mut(request_id)
            && matches!(slot, SecretSlot::Pending)
        {
            *slot = SecretSlot::Fulfilled(SecretBytes::from_vec(value));
            self.cv.notify_all();
            return true;
        }
        false
    }

    /// Declines a pending `request_id` without supplying a secret.
    pub fn deny(&self, request_id: &str) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(slot) = guard.pending.get_mut(request_id)
            && matches!(slot, SecretSlot::Pending)
        {
            *slot = SecretSlot::Denied;
            self.cv.notify_all();
            return true;
        }
        false
    }

    /// Cancels all pending secret requests and wakes waiting threads immediately.
    pub fn cancel_all(&self) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.cancelled = true;
        for slot in guard.pending.values_mut() {
            if matches!(slot, SecretSlot::Pending) {
                *slot = SecretSlot::Cancelled;
            }
        }
        self.cv.notify_all();
    }

    /// Returns `true` after [`Self::cancel_all`] has been called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cancelled
    }

    /// Returns currently pending secret request IDs.
    #[must_use]
    pub fn pending_ids(&self) -> Vec<String> {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .pending
            .iter()
            .filter(|(_, slot)| matches!(slot, SecretSlot::Pending))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Blocks until `request_id` is fulfilled, denied, or cancelled (`stop` or `cancel_all`).
    #[must_use]
    pub fn wait_for_secret(&self, request_id: &str, stop: &RunStop) -> SecretResolution {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stop.is_stopped() || guard.cancelled {
            guard.pending.remove(request_id);
            return SecretResolution::Cancelled;
        }
        guard
            .pending
            .entry(request_id.to_owned())
            .or_insert(SecretSlot::Pending);

        loop {
            if stop.is_stopped() || guard.cancelled {
                guard.pending.remove(request_id);
                return SecretResolution::Cancelled;
            }
            if !matches!(guard.pending.get(request_id), Some(SecretSlot::Pending)) {
                return match guard.pending.remove(request_id) {
                    Some(SecretSlot::Fulfilled(bytes)) => SecretResolution::Fulfilled(bytes),
                    Some(SecretSlot::Denied) => SecretResolution::Denied,
                    _ => SecretResolution::Cancelled,
                };
            }
            let (next_guard, _) = self
                .cv
                .wait_timeout(guard, SECRET_POLL_INTERVAL)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard = next_guard;
        }
    }
}

/// Ephemeral `0600` file for `SecretDelivery::File` that overwrites its contents with zeroes and
/// unlinks itself on drop.
pub struct TempSecretFile {
    path: PathBuf,
    byte_len: usize,
}

impl fmt::Debug for TempSecretFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TempSecretFile")
            .field("path", &"***")
            .field("byte_len", &self.byte_len)
            .finish()
    }
}

impl TempSecretFile {
    /// Creates a uniquely named `0600` temp file containing `secret` bytes.
    pub fn create(secret: &SecretBytes) -> Result<Self, AgentError> {
        let dir = std::env::temp_dir();
        for _ in 0..8 {
            let mut raw = [0u8; 16];
            getrandom::fill(&mut raw).map_err(|_| AgentError::Io {
                context: "generating temporary secret filename",
                source: std::io::Error::other("OS random generator failed"),
            })?;
            let mut hex = String::with_capacity(32);
            for b in raw {
                let _ = write!(hex, "{b:02x}");
            }
            let path = dir.join(format!("flash-sparks-sec-{hex}.tmp"));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&path) {
                Ok(mut file) => {
                    let bytes = secret.as_bytes();
                    if let Err(source) = file.write_all(bytes).and_then(|()| file.flush()) {
                        drop(file);
                        let _ = std::fs::remove_file(&path);
                        return Err(AgentError::Io {
                            context: "writing temporary secret file",
                            source,
                        });
                    }
                    return Ok(Self {
                        path,
                        byte_len: bytes.len(),
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => {
                    return Err(AgentError::Io {
                        context: "creating temporary secret file",
                        source,
                    });
                }
            }
        }
        Err(AgentError::Io {
            context: "creating temporary secret file",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "failed to allocate unique temporary secret file",
            ),
        })
    }

    /// Filesystem path of the ephemeral secret file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempSecretFile {
    fn drop(&mut self) {
        if let Ok(mut file) = OpenOptions::new().write(true).open(&self.path) {
            let zeros = vec![0u8; self.byte_len.min(64 * 1024)];
            let _ = file.write_all(&zeros);
            let _ = file.flush();
            drop(file);
        }
        let _ = std::fs::remove_file(&self.path);
    }
}
