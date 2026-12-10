//! Grant removal: provider revocation, keychain deletion and the `flash.oauth.revoke` threads.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tracing::{info, warn};

use crate::sync::lock;

use super::exchange::{resolve_revoke_url, revoke_token};
use super::grants::{GrantIndexEntry, save_index};
use super::outcome::{OAUTH_FLAG_REVOKE_UNREACHED, OAuthReason, OAuthState};
use super::registry::{Registration, registration_by_id};
use super::service::{GrantSpec, OAuthService};
use super::service_flows::build_idle_progress;
use super::store::{TokenValue, delete_token, read_token};

/// How long closing waits for revoke threads to wind down once host calls are refused. A thread
/// past its host calls ends within microseconds; one still waiting on a provider's reply is not
/// waited for, because freeing the core must never wait for the network.
const REVOKE_JOIN_WAIT: Duration = Duration::from_millis(100);

struct RevokeSlot {
    is_accepting: bool,
    running: usize,
    handles: Vec<JoinHandle<()>>,
}

struct RevokeShared {
    slot: Mutex<RevokeSlot>,
    done: Condvar,
}

/// Owns every `flash.oauth.revoke` thread so closing can stop new ones and join the rest.
pub(super) struct RevokeThreads {
    shared: Arc<RevokeShared>,
}

struct RunningRevoke(Arc<RevokeShared>);

impl Drop for RunningRevoke {
    fn drop(&mut self) {
        let mut slot = lock(&self.0.slot);
        slot.running = slot.running.saturating_sub(1);
        self.0.done.notify_all();
    }
}

impl RevokeThreads {
    pub(super) fn new() -> Self {
        Self {
            shared: Arc::new(RevokeShared {
                slot: Mutex::new(RevokeSlot {
                    is_accepting: true,
                    running: 0,
                    handles: Vec::new(),
                }),
                done: Condvar::new(),
            }),
        }
    }

    /// Runs `work` on a new revoke thread unless closing has begun. The check and the spawn
    /// share one lock with [`Self::close_and_join`], so no thread starts after closing took the
    /// handles.
    fn spawn(&self, work: impl FnOnce() + Send + 'static) -> bool {
        let mut slot = lock(&self.shared.slot);
        if !slot.is_accepting {
            return false;
        }
        let (finished, running): (Vec<_>, Vec<_>) =
            slot.handles.drain(..).partition(JoinHandle::is_finished);
        slot.handles = running;
        for handle in finished {
            let _ = handle.join();
        }
        let shared = Arc::clone(&self.shared);
        let spawned = thread::Builder::new()
            .name("flash.oauth.revoke".to_owned())
            .spawn(move || {
                let _running = RunningRevoke(shared);
                work();
            });
        match spawned {
            Ok(handle) => {
                slot.running = slot.running.saturating_add(1);
                slot.handles.push(handle);
                true
            }
            Err(_) => false,
        }
    }

    /// Refuses new revoke threads and joins the running ones within [`REVOKE_JOIN_WAIT`]. Call
    /// it after host calls are refused, so a thread left running can no longer reach the app.
    pub(super) fn close_and_join(&self) {
        let mut slot = lock(&self.shared.slot);
        slot.is_accepting = false;
        let (mut slot, _) = self
            .shared
            .done
            .wait_timeout_while(slot, REVOKE_JOIN_WAIT, |s| s.running > 0)
            .unwrap_or_else(PoisonError::into_inner);
        let all_done = slot.running == 0;
        let handles = std::mem::take(&mut slot.handles);
        let (joinable, left): (Vec<_>, Vec<_>) = handles
            .into_iter()
            .partition(|h| all_done || h.is_finished());
        slot.handles = left;
        let left_count = slot.handles.len();
        drop(slot);
        for handle in joinable {
            let _ = handle.join();
        }
        if left_count > 0 {
            warn!(
                op = "remove",
                left = left_count,
                "oauth revoke still waiting on the network at close"
            );
        }
    }

    #[cfg(test)]
    pub(super) fn join_all(&self) {
        let handles = std::mem::take(&mut lock(&self.shared.slot).handles);
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl OAuthService {
    /// Cancels any in-flight authorization or removes the stored grant on `flash.oauth.revoke`.
    /// After [`OAuthService::close`] the grant stays marked for removal and the next start
    /// finishes it.
    pub fn remove(self: &Arc<Self>, spec: GrantSpec) {
        self.cancel(&spec.owner);
        let Some(reg) = registration_by_id(&spec.registration_id) else {
            return;
        };
        let Some(grant_entry) = self.mark_removing(&spec, true) else {
            return;
        };
        self.notify(&spec.owner);

        let svc = Arc::clone(self);
        let _ = self.revokes.spawn(move || {
            svc.finish_removal(reg, &spec, &grant_entry, true);
        });
    }

    /// Synchronously removes a grant (used during plugin removal / kill-list withdrawal).
    pub fn remove_blocking(self: &Arc<Self>, spec: &GrantSpec) {
        self.cancel(&spec.owner);
        let Some(reg) = registration_by_id(&spec.registration_id) else {
            return;
        };
        let Some(grant_entry) = self.mark_removing(spec, false) else {
            return;
        };
        self.finish_removal(reg, spec, &grant_entry, true);
    }

    /// Persists the removal intent before any host or network call, so a removal cut short by a
    /// crash or by closing is finished on the next start.
    fn mark_removing(&self, spec: &GrantSpec, show_signing_out: bool) -> Option<GrantIndexEntry> {
        let mut st = lock(&self.state);
        st.ensure_loaded(&self.data_dir);
        let entry = st.index.find_by_owner(&spec.owner).cloned()?;
        st.index.mark_removing(&entry.id);
        let _ = save_index(&self.data_dir, &st.index);
        st.ram_cache.remove(&entry.id);
        if show_signing_out {
            let cell = st.snapshot_cell(&spec.owner);
            let mut signing_out = (**cell.load()).clone();
            signing_out.state = OAuthState::SigningOut;
            signing_out.reason = OAuthReason::None;
            cell.store(Arc::new(signing_out));
        }
        Some(entry)
    }

    pub(super) fn finish_pending_removals(self: &Arc<Self>, spec: &GrantSpec) {
        let pending: Vec<GrantIndexEntry> = {
            let mut st = lock(&self.state);
            st.ensure_loaded(&self.data_dir);
            st.index
                .grants
                .iter()
                .filter(|g| g.owner == spec.owner && g.removing)
                .cloned()
                .collect()
        };
        if pending.is_empty() {
            return;
        }
        let Some(reg) = registration_by_id(&spec.registration_id) else {
            return;
        };
        for entry in pending {
            self.finish_removal(reg, spec, &entry, false);
        }
    }

    fn finish_removal(
        &self,
        reg: &Registration,
        spec: &GrantSpec,
        entry: &GrantIndexEntry,
        publish: bool,
    ) {
        let (grant_lock, base_override) = {
            let mut st = lock(&self.state);
            (st.grant_lock(&entry.id), st.source_override.clone())
        };
        let _guard = lock(&grant_lock);
        let mut revoked = false;
        if let Some(host) = self.host.as_ref() {
            if let Some(revoke_url) = resolve_revoke_url(
                reg,
                spec.custom.as_ref(),
                spec.api_origin.as_ref(),
                base_override.as_deref(),
            ) && let Ok(token_val) = read_token(host.as_ref(), &entry.id)
                && !self.is_closing()
            {
                let (tok, is_refresh) = match &token_val {
                    TokenValue::Refresh(t) => (t.as_str(), true),
                    TokenValue::LongLived(t) => (t.as_str(), false),
                };
                if let Ok(transport) =
                    self.build_transport(&revoke_url, base_override.is_some() || reg.is_relay())
                {
                    revoked = revoke_token(transport.as_ref(), reg, &revoke_url, tok, is_refresh);
                }
            }
            // A delete refused by closing keeps the grant marked for removal: dropping it from
            // the index now would leave its token in the keychain with nothing pointing at it.
            if delete_token(host.as_ref(), &entry.id).is_err() && self.is_closing() {
                return;
            }
        }
        self.notify_grant_removed(&spec.owner);
        {
            let mut st = lock(&self.state);
            st.index.remove_by_id(&entry.id);
            let _ = save_index(&self.data_dir, &st.index);
            st.ram_cache.remove(&entry.id);
            if publish {
                let extra_flags = if revoked {
                    0
                } else {
                    OAUTH_FLAG_REVOKE_UNREACHED
                };
                let snap = build_idle_progress(
                    spec,
                    None,
                    base_override.is_some(),
                    extra_flags,
                    (OAuthReason::None, 0),
                );
                st.snapshot_cell(&spec.owner).store(Arc::new(snap));
            }
        }
        info!(
            op = "remove",
            registration = reg.id,
            revoked,
            "oauth grant removed"
        );
        if publish {
            self.notify(&spec.owner);
        }
    }

    pub(super) fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }
}
