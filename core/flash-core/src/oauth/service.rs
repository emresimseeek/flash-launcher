//! Core OAuth engine service (`OAuthService`) shared by external plugins and native features.
//!
//! No long-lived threads, no timers, no keychain reads while idle. Authorizations run on
//! short-lived `flash.oauth.authorize` (+ `flash.oauth.listen`) threads; revocations run on
//! `flash.oauth.revoke`; refreshes run on the caller's worker thread behind a per-grant mutex.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use arc_swap::ArcSwap;
use flash_http::ProxyChoice;
use tracing::{info, warn};

use crate::clock::CoreClock;
use crate::cloud::gated_host::GatedHost;
use crate::cloud::{HostServices, Origin};
use crate::net::device_poll::needs_proactive_refresh;
use crate::sync::lock;

use super::authorize::AUTHORIZATIONS_MAX;
use super::exchange::{
    FirstPartyOAuthTransport, OAuthTransport, refresh_token, resolve_revoke_url, resolve_token_url,
    revoke_token,
};
use super::grants::{GrantIndex, GrantIndexEntry, client_fingerprint, load_index, save_index};
use super::outcome::{GrantError, OAUTH_FLAG_REVOKE_UNREACHED, OAuthReason, OAuthState};
use super::pkce::generate_grant_id;
use super::registry::{CustomRegistration, Registration, registration_by_id};
use super::revoke::RevokeThreads;
use super::service_flows::{
    base_flags, build_idle_progress, effective_sep, resolve_client_id, scopes_cover,
    setup_redirect_for, split_scopes,
};
use super::store::{TokenValue, delete_token, read_token, write_token};

/// Minimum gap between forced token refreshes for the same grant (60 s).
pub const FORCED_REFRESH_MIN_GAP_S: i64 = 60;
/// Polling granularity while waiting on an authorization channel with a test clock.
pub(super) const AUTH_WAIT_SLICE_MS: u64 = 100;

/// Handle returned by [`OAuthService::begin`] identifying one authorization attempt.
#[derive(Clone, PartialEq, Eq)]
pub struct GrantTicket {
    /// Owner key (`"plugin:<id>"` or `"native:<feature>"`).
    pub owner: String,
    /// Ephemeral attempt identifier (redacted in `Debug`).
    pub(crate) attempt_id: String,
}

impl fmt::Debug for GrantTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrantTicket")
            .field("owner", &self.owner)
            .field("attempt_id", &"***")
            .finish()
    }
}

/// Snapshot of an owner's OAuth state, published via `ArcSwap` for lock-free UI reads.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct AuthorizationProgress {
    /// Lifecycle state.
    pub state: OAuthState,
    /// Last failure or sign-out reason.
    pub reason: OAuthReason,
    /// `OAUTH_FLAG_*` bitmask.
    pub flags: u32,
    /// OS status number when `reason == OAuthReason::SecretStore`, else 0.
    pub host_status: i32,
    /// Unix timestamp in seconds when signed in, else 0.
    pub signed_in_at: i64,
    /// Unix timestamp in seconds when the current browser/device authorization expires, else 0.
    pub code_expires_at: i64,
    /// Provider display name ("Spotify", "GitHub", ...).
    pub provider_name: String,
    /// URL the app should open in the browser (redacted in `Debug`).
    pub open_url: String,
    /// Scheme-stripped verification URI for device flow.
    pub shown_uri: String,
    /// Device-flow user code (redacted in `Debug`).
    pub user_code: String,
    /// Portless redirect URI to configure in user-owned apps (Spotify / custom).
    pub setup_redirect_uri: String,
    /// Provider page where the user can revoke Flash manually.
    pub manage_url: String,
}

impl fmt::Debug for AuthorizationProgress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizationProgress")
            .field("state", &self.state)
            .field("reason", &self.reason)
            .field("flags", &self.flags)
            .field("host_status", &self.host_status)
            .field("signed_in_at", &self.signed_in_at)
            .field("code_expires_at", &self.code_expires_at)
            .field("provider_name", &self.provider_name)
            .field("open_url", &"***")
            .field("shown_uri", &self.shown_uri)
            .field("user_code", &"***")
            .field("setup_redirect_uri", &self.setup_redirect_uri)
            .field("manage_url", &self.manage_url)
            .finish()
    }
}

/// Short-lived (or long-lived) access token handed to a plugin or native caller (RAM only).
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken {
    /// Raw access token string.
    pub access_token: String,
    /// Expiry timestamp in Unix seconds, or `None` for a long-lived token.
    pub expires_at: Option<i64>,
    /// Granted scopes.
    pub scopes: Vec<String>,
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessToken")
            .field("access_token", &"***")
            .field("expires_at", &self.expires_at)
            .field("scopes", &"***")
            .finish()
    }
}

/// Parameters for starting an authorization or evaluating/refreshing a grant.
#[derive(Clone)]
pub struct GrantSpec {
    /// Owner key (`"plugin:<id>"` or `"native:<feature>"`).
    pub owner: String,
    /// Registration id from the compiled-in table (`"spotify"`, `"github"`, `"custom"`, ...).
    pub registration_id: String,
    /// Requested scopes.
    pub scopes: Vec<String>,
    /// User-supplied Client ID (required for `spotify` or `custom` with `clientIdSetting`).
    pub user_client_id: Option<String>,
    /// Custom registration details when `registration_id == "custom"`.
    pub custom: Option<CustomRegistration>,
    /// Whether developer mode is currently enabled.
    pub developer_mode: bool,
    /// Active Flash Cloud API origin (needed for relay rows such as Notion).
    pub api_origin: Option<Origin>,
}

/// Factory creating an [`OAuthTransport`] for a single HTTP call (dropped after the call).
pub type OAuthTransportBuilder = Arc<
    dyn Fn(
            Vec<String>,
            Option<u16>,
            bool,
            ProxyChoice,
        ) -> Result<Box<dyn OAuthTransport>, flash_http::FirstPartyError>
        + Send
        + Sync,
>;

/// Listener invoked whenever an owner's [`AuthorizationProgress`] snapshot is updated.
pub type ProgressCallback = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone)]
pub(super) struct CachedAccessToken {
    pub(super) access_token: String,
    pub(super) expires_at: Option<i64>,
    pub(super) scopes: Vec<String>,
    pub(super) last_forced_refresh_at: Option<i64>,
}

pub(super) struct ActiveAuth {
    pub(super) attempt_seq: u64,
    pub(super) cancel_tx: Sender<()>,
}

pub(super) struct ServiceState {
    pub(super) index_loaded: bool,
    pub(super) index: GrantIndex,
    pub(super) corrupt_count: u64,
    pub(super) snapshots: HashMap<String, Arc<ArcSwap<AuthorizationProgress>>>,
    pub(super) active_auths: HashMap<String, ActiveAuth>,
    pub(super) next_attempt_seq: u64,
    pub(super) latest_attempt_seq: HashMap<String, u64>,
    pub(super) grant_locks: HashMap<String, Arc<Mutex<()>>>,
    pub(super) ram_cache: HashMap<String, CachedAccessToken>,
    pub(super) source_override: Option<String>,
}

impl ServiceState {
    fn new() -> Self {
        Self {
            index_loaded: false,
            index: GrantIndex::default(),
            corrupt_count: 0,
            snapshots: HashMap::new(),
            active_auths: HashMap::new(),
            next_attempt_seq: 0,
            latest_attempt_seq: HashMap::new(),
            grant_locks: HashMap::new(),
            ram_cache: HashMap::new(),
            source_override: None,
        }
    }

    pub(super) fn ensure_loaded(&mut self, data_dir: &Path) {
        if self.index_loaded {
            return;
        }
        let loaded = load_index(data_dir);
        self.index = loaded.index;
        if loaded.was_corrupt {
            self.corrupt_count += 1;
        }
        self.index_loaded = true;
    }

    pub(super) fn snapshot_cell(&mut self, owner: &str) -> Arc<ArcSwap<AuthorizationProgress>> {
        self.snapshots
            .entry(owner.to_owned())
            .or_insert_with(|| Arc::new(ArcSwap::from_pointee(AuthorizationProgress::default())))
            .clone()
    }

    pub(super) fn grant_lock(&mut self, grant_id: &str) -> Arc<Mutex<()>> {
        self.grant_locks
            .entry(grant_id.to_owned())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}

/// Core OAuth engine managing authorizations, chunked keychain tokens, refreshes, and removals.
pub struct OAuthService {
    pub(super) data_dir: PathBuf,
    clock: Arc<CoreClock>,
    /// The app's callbacks behind `host_gate`, so every call is refused once closing starts.
    pub(super) host: Option<Arc<dyn HostServices>>,
    host_gate: Option<Arc<GatedHost>>,
    pub(super) transport_builder: OAuthTransportBuilder,
    on_change: Mutex<Option<ProgressCallback>>,
    on_grant_removed: Mutex<Option<ProgressCallback>>,
    pub(super) closing: Arc<AtomicBool>,
    pub(super) state: Mutex<ServiceState>,
    pub(super) revokes: RevokeThreads,
}

impl OAuthService {
    /// Creates a new [`OAuthService`] without opening disk files or spawning threads.
    #[must_use]
    pub fn new(
        data_dir: PathBuf,
        clock: Arc<CoreClock>,
        host: Option<Arc<dyn HostServices>>,
    ) -> Arc<Self> {
        let transport_builder: OAuthTransportBuilder =
            Arc::new(|hosts, port, allow_http, proxy| {
                let t = FirstPartyOAuthTransport::new(hosts, port, allow_http, proxy)?;
                Ok(Box::new(t))
            });
        Self::with_transport_builder(data_dir, clock, host, transport_builder)
    }

    /// Creates a new [`OAuthService`] with a custom transport builder (used by loopback TLS tests).
    #[must_use]
    pub fn with_transport_builder(
        data_dir: PathBuf,
        clock: Arc<CoreClock>,
        host: Option<Arc<dyn HostServices>>,
        transport_builder: OAuthTransportBuilder,
    ) -> Arc<Self> {
        let host_gate = host.map(|h| Arc::new(GatedHost::new(h)));
        Arc::new(Self {
            data_dir,
            clock,
            host: host_gate.clone().map(|gate| gate as Arc<dyn HostServices>),
            host_gate,
            transport_builder,
            on_change: Mutex::new(None),
            on_grant_removed: Mutex::new(None),
            closing: Arc::new(AtomicBool::new(false)),
            state: Mutex::new(ServiceState::new()),
            revokes: RevokeThreads::new(),
        })
    }

    /// Registers a callback invoked with `owner` after each snapshot publication.
    pub fn set_on_change(&self, cb: ProgressCallback) {
        *lock(&self.on_change) = Some(cb);
    }

    /// Registers a callback invoked with `owner` on user-initiated grant removal (not expiration).
    pub fn set_on_grant_removed(&self, cb: ProgressCallback) {
        *lock(&self.on_grant_removed) = Some(cb);
    }

    /// Sets or clears the test OAuth source base URL (`http://127.0.0.1:<port>`).
    pub fn set_source_override(&self, base: Option<String>) {
        let mut st = lock(&self.state);
        st.source_override = base.filter(|s| !s.is_empty());
    }

    /// Returns whether a test source override is currently active.
    #[must_use]
    pub fn has_source_override(&self) -> bool {
        lock(&self.state).source_override.is_some()
    }

    /// Returns true if the grant index has been opened from disk at least once.
    #[must_use]
    pub fn index_was_loaded(&self) -> bool {
        lock(&self.state).index_loaded
    }

    /// Returns the number of corrupt grant index files renamed aside.
    #[must_use]
    pub fn corrupt_index_count(&self) -> u64 {
        lock(&self.state).corrupt_count
    }

    /// Evaluates the current grant status for `spec` from the index alone (never reads keychain)
    /// and publishes/returns its [`AuthorizationProgress`].
    pub fn evaluate(self: &Arc<Self>, spec: &GrantSpec) -> AuthorizationProgress {
        self.finish_pending_removals(spec);
        let mut st = lock(&self.state);
        st.ensure_loaded(&self.data_dir);
        let override_active = st.source_override.is_some();

        if st.active_auths.contains_key(&spec.owner) {
            return (**st.snapshot_cell(&spec.owner).load()).clone();
        }
        if let Some(cell) = st.snapshots.get(&spec.owner) {
            let cur = cell.load();
            if cur.state == OAuthState::SigningOut {
                return (**cur).clone();
            }
        }

        let prev_flags = st
            .snapshots
            .get(&spec.owner)
            .map_or(0, |c| c.load().flags & OAUTH_FLAG_REVOKE_UNREACHED);
        let prev_reason = st
            .snapshots
            .get(&spec.owner)
            .map_or((OAuthReason::None, 0), |c| {
                let snap = c.load();
                if snap.state == OAuthState::SignedOut {
                    (snap.reason, snap.host_status)
                } else {
                    (OAuthReason::None, 0)
                }
            });

        let progress = build_idle_progress(
            spec,
            st.index.find_by_owner(&spec.owner),
            override_active,
            prev_flags,
            prev_reason,
        );
        let cell = st.snapshot_cell(&spec.owner);
        cell.store(Arc::new(progress.clone()));
        progress
    }

    /// Returns the last published snapshot for `owner` lock-free if initialized.
    #[must_use]
    pub fn snapshot(&self, owner: &str) -> Option<Arc<AuthorizationProgress>> {
        let cell = lock(&self.state).snapshots.get(owner).cloned()?;
        Some(cell.load_full())
    }

    /// Begins an authorization for `spec` on a short-lived worker thread.
    pub fn begin(self: &Arc<Self>, spec: GrantSpec) -> Result<GrantTicket, GrantError> {
        if self.closing.load(Ordering::Acquire) {
            return Err(GrantError::Unavailable);
        }
        let Some(reg) = registration_by_id(&spec.registration_id) else {
            return Err(GrantError::Unavailable);
        };
        if self.host.is_none() {
            return Err(GrantError::SecretStore(0));
        }
        self.finish_pending_removals(&spec);

        let mut st = lock(&self.state);
        st.ensure_loaded(&self.data_dir);
        let override_active = st.source_override.is_some();

        if st.active_auths.contains_key(&spec.owner) {
            return Ok(GrantTicket {
                owner: spec.owner,
                attempt_id: "in-flight".to_owned(),
            });
        }

        let (client_id, is_dev) = match resolve_client_id(reg, &spec, override_active) {
            Ok(pair) => pair,
            Err(err) => {
                let (reason, host_status) = err.to_reason();
                let snap =
                    build_idle_progress(&spec, None, override_active, 0, (reason, host_status));
                st.snapshot_cell(&spec.owner).store(Arc::new(snap));
                drop(st);
                self.notify(&spec.owner);
                return Err(err);
            }
        };

        if let Some(entry) = st.index.find_by_owner(&spec.owner)
            && entry.client == client_fingerprint(&client_id)
            && scopes_cover(
                entry.effective_requested_scopes(),
                &spec.scopes,
                effective_sep(reg, &spec),
            )
        {
            return Ok(GrantTicket {
                owner: spec.owner,
                attempt_id: entry.id.clone(),
            });
        }

        if st.active_auths.len() >= AUTHORIZATIONS_MAX {
            return Err(GrantError::RateLimited);
        }

        let attempt_id = generate_grant_id().ok_or(GrantError::Relay)?;
        st.next_attempt_seq = st.next_attempt_seq.wrapping_add(1);
        let attempt_seq = st.next_attempt_seq;
        st.latest_attempt_seq
            .insert(spec.owner.clone(), attempt_seq);
        let (cancel_tx, cancel_rx) = mpsc::channel();
        st.active_auths.insert(
            spec.owner.clone(),
            ActiveAuth {
                attempt_seq,
                cancel_tx,
            },
        );
        let base_override = st.source_override.clone();

        let starting = starting_progress(reg, &spec, &client_id, is_dev);
        st.snapshot_cell(&spec.owner).store(Arc::new(starting));
        drop(st);
        self.notify(&spec.owner);

        let svc = Arc::clone(self);
        let owner_for_ticket = spec.owner.clone();
        let attempt_for_ticket = attempt_id.clone();
        let spawn_res = thread::Builder::new()
            .name("flash.oauth.authorize".to_owned())
            .spawn(move || {
                svc.run_authorize(
                    attempt_seq,
                    reg,
                    &spec,
                    &client_id,
                    is_dev,
                    base_override.as_deref(),
                    &cancel_rx,
                );
            });
        if spawn_res.is_err() {
            self.abort_unspawned(&owner_for_ticket, attempt_seq, reg);
            return Err(GrantError::Relay);
        }

        Ok(GrantTicket {
            owner: owner_for_ticket,
            attempt_id: attempt_for_ticket,
        })
    }

    fn abort_unspawned(&self, owner: &str, attempt_seq: u64, reg: &Registration) {
        let should_publish = {
            let mut st = lock(&self.state);
            if st
                .active_auths
                .get(owner)
                .is_some_and(|a| a.attempt_seq == attempt_seq)
            {
                st.active_auths.remove(owner);
                true
            } else {
                false
            }
        };
        if should_publish {
            self.publish_failure(owner, reg, &GrantError::Relay);
        }
    }

    /// Cancels any in-flight authorization for `owner`.
    pub fn cancel(&self, owner: &str) {
        let tx = lock(&self.state)
            .active_auths
            .remove(owner)
            .map(|a| a.cancel_tx);
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
    }

    /// Returns a valid access token for `spec.owner`, refreshing on the caller's thread if needed.
    pub fn access_token(
        self: &Arc<Self>,
        spec: &GrantSpec,
        force_refresh: bool,
    ) -> Result<AccessToken, GrantError> {
        let reg = registration_by_id(&spec.registration_id).ok_or(GrantError::Unavailable)?;
        let host = self.host.as_ref().ok_or(GrantError::SecretStore(0))?;
        self.finish_pending_removals(spec);

        let (entry, grant_lock, base_override, client_id) = {
            let mut st = lock(&self.state);
            st.ensure_loaded(&self.data_dir);
            let override_active = st.source_override.is_some();
            let (client_id, _) = resolve_client_id(reg, spec, override_active)?;
            let entry = st
                .index
                .find_by_owner(&spec.owner)
                .cloned()
                .ok_or(GrantError::Expired)?;
            if entry.client != client_fingerprint(&client_id) {
                return Err(GrantError::ClientIdChanged);
            }
            if !scopes_cover(
                entry.effective_requested_scopes(),
                &spec.scopes,
                effective_sep(reg, spec),
            ) {
                return Err(GrantError::ScopesChanged);
            }
            let grant_lock = st.grant_lock(&entry.id);
            (entry, grant_lock, st.source_override.clone(), client_id)
        };

        let _guard = lock(&grant_lock);
        let now_s = self.now_unix_s();

        if let Some(cached) = lock(&self.state).ram_cache.get(&entry.id).cloned() {
            let forced_blocked = force_refresh
                && cached
                    .last_forced_refresh_at
                    .is_some_and(|t| now_s.saturating_sub(t) < FORCED_REFRESH_MIN_GAP_S);
            let still_fresh = cached
                .expires_at
                .is_none_or(|exp| !needs_proactive_refresh(exp, now_s));
            if (!force_refresh && still_fresh) || forced_blocked {
                return Ok(AccessToken {
                    access_token: cached.access_token,
                    expires_at: cached.expires_at,
                    scopes: cached.scopes,
                });
            }
        }

        let stored = match read_token(host.as_ref(), &entry.id) {
            Ok(v) => v,
            Err(GrantError::Expired) => {
                self.drop_expired_grant(&entry.id, &spec.owner, reg, spec);
                return Err(GrantError::Expired);
            }
            Err(err) => return Err(err),
        };

        let sep = effective_sep(reg, spec);
        let scopes = split_scopes(&entry.scopes, sep);

        match stored {
            TokenValue::LongLived(tok) => {
                let cached = CachedAccessToken {
                    access_token: tok.as_str().to_owned(),
                    expires_at: None,
                    scopes: scopes.clone(),
                    last_forced_refresh_at: force_refresh.then_some(now_s),
                };
                {
                    let mut st = lock(&self.state);
                    if st.index.find_by_id(&entry.id).is_none_or(|g| g.removing) {
                        return Err(GrantError::Expired);
                    }
                    st.ram_cache.insert(entry.id.clone(), cached);
                }
                Ok(AccessToken {
                    access_token: tok.as_str().to_owned(),
                    expires_at: None,
                    scopes,
                })
            }
            TokenValue::Refresh(refresh_tok) => self.refresh_and_cache(
                reg,
                spec,
                &entry,
                &client_id,
                &refresh_tok,
                base_override.as_deref(),
                force_refresh,
            ),
        }
    }

    /// Signals shutdown, cancels all in-flight authorizations and stops new revocations. Returns
    /// once no host call runs and none can start, waiting for a running host call but never for
    /// the network.
    pub fn close(&self) {
        self.closing.store(true, Ordering::Release);
        let txs: Vec<Sender<()>> = lock(&self.state)
            .active_auths
            .drain()
            .map(|(_, a)| a.cancel_tx)
            .collect();
        for tx in txs {
            let _ = tx.send(());
        }
        if let Some(gate) = &self.host_gate {
            gate.close_and_drain();
        }
        self.revokes.close_and_join();
    }

    #[cfg(test)]
    pub(super) fn join_revokes_for_test(&self) {
        self.revokes.join_all();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "refresh coordinates grant state, transport, and cache"
    )]
    fn refresh_and_cache(
        &self,
        reg: &Registration,
        spec: &GrantSpec,
        entry: &GrantIndexEntry,
        client_id: &str,
        current_refresh: &str,
        base_override: Option<&str>,
        force_refresh: bool,
    ) -> Result<AccessToken, GrantError> {
        let host = self.host.as_ref().ok_or(GrantError::SecretStore(0))?;
        let token_url = resolve_token_url(
            reg,
            spec.custom.as_ref(),
            spec.api_origin.as_ref(),
            base_override,
        )?;
        let allow_http = base_override.is_some()
            || (reg.is_relay() && spec.api_origin.as_ref().is_some_and(|o| o.scheme == "http"));

        let reply = self.fetch_refresh_reply(
            reg,
            spec,
            entry,
            client_id,
            current_refresh,
            &token_url,
            allow_http,
        )?;

        let still_active = lock(&self.state)
            .index
            .find_by_id(&entry.id)
            .is_some_and(|g| !g.removing);
        if !still_active {
            if let Some(ref new_refresh) = reply.refresh_token {
                self.revoke_rotated_refresh(reg, spec, base_override, allow_http, new_refresh);
            }
            return Err(GrantError::Expired);
        }

        if let Some(ref new_refresh) = reply.refresh_token {
            match self.write_rotated_refresh(&entry.id, new_refresh) {
                Some(Ok(_)) => {}
                None => return Err(GrantError::Unavailable),
                Some(Err(err)) => {
                    self.revoke_rotated_refresh(reg, spec, base_override, allow_http, new_refresh);
                    self.drop_expired_grant(&entry.id, &spec.owner, reg, spec);
                    return Err(err);
                }
            }
        }

        let now_s = self.now_unix_s();
        let expires_at = reply
            .expires_in
            .map(|ttl| now_s.saturating_add(i64::try_from(ttl).unwrap_or(i64::MAX)));
        let sep = effective_sep(reg, spec);
        let scopes = reply.scope.as_deref().map_or_else(
            || split_scopes(&entry.scopes, sep),
            |s| split_scopes(s, sep),
        );

        let cached = CachedAccessToken {
            access_token: reply.access_token.clone(),
            expires_at,
            scopes: scopes.clone(),
            last_forced_refresh_at: force_refresh.then_some(now_s),
        };
        let committed = {
            let mut st = lock(&self.state);
            if st.index.find_by_id(&entry.id).is_some_and(|g| !g.removing) {
                st.ram_cache.insert(entry.id.clone(), cached);
                true
            } else {
                false
            }
        };
        if !committed {
            if let Some(ref new_refresh) = reply.refresh_token {
                self.revoke_rotated_refresh(reg, spec, base_override, allow_http, new_refresh);
            }
            let _ = delete_token(host.as_ref(), &entry.id);
            return Err(GrantError::Expired);
        }
        info!(
            op = "refresh",
            registration = reg.id,
            "oauth token refreshed"
        );

        Ok(AccessToken {
            access_token: reply.access_token,
            expires_at,
            scopes,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "refresh helper passes registration, spec, grant entry, client, and endpoint"
    )]
    fn fetch_refresh_reply(
        &self,
        reg: &Registration,
        spec: &GrantSpec,
        entry: &GrantIndexEntry,
        client_id: &str,
        current_refresh: &str,
        token_url: &str,
        allow_http: bool,
    ) -> Result<super::exchange::TokenReply, GrantError> {
        let mut attempt = 0u8;
        loop {
            // Once closing began, a rotated token in the reply could not be stored and the grant
            // would die with it; the next start refreshes instead.
            if self.is_closing() {
                return Err(GrantError::Unavailable);
            }
            attempt += 1;
            let transport = self.build_transport(token_url, allow_http)?;
            match refresh_token(
                transport.as_ref(),
                reg,
                token_url,
                client_id,
                current_refresh,
            ) {
                Ok(r) => return Ok(r),
                Err(GrantError::Expired) => {
                    self.drop_expired_grant(&entry.id, &spec.owner, reg, spec);
                    return Err(GrantError::Expired);
                }
                Err(GrantError::Offline | GrantError::Relay) if attempt == 1 => {
                    warn!(
                        op = "refresh",
                        registration = reg.id,
                        retry = 1,
                        "retrying lost refresh reply"
                    );
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// Stores a rotated refresh token as one run of keychain calls, so closing never leaves new
    /// chunks behind the old head, which would read as an expired grant. `None` means closing
    /// refused the run before its first call: the old token is still whole and may still work,
    /// so the caller neither revokes the new one nor drops the grant, and the next start
    /// refreshes with the old token.
    fn write_rotated_refresh(
        &self,
        grant_id: &str,
        new_refresh: &str,
    ) -> Option<Result<usize, GrantError>> {
        let held = self.host_gate.as_ref()?.hold()?;
        Some(write_token(
            &held,
            grant_id,
            &TokenValue::Refresh(flash_plugin_host::SecretString::from_text(new_refresh)),
        ))
    }

    fn revoke_rotated_refresh(
        &self,
        reg: &Registration,
        spec: &GrantSpec,
        base_override: Option<&str>,
        allow_http: bool,
        refresh_token_str: &str,
    ) {
        if let Some(revoke_url) = resolve_revoke_url(
            reg,
            spec.custom.as_ref(),
            spec.api_origin.as_ref(),
            base_override,
        ) && let Ok(t) = self.build_transport(&revoke_url, allow_http)
        {
            let _ = revoke_token(t.as_ref(), reg, &revoke_url, refresh_token_str, true);
        }
    }

    fn drop_expired_grant(
        &self,
        grant_id: &str,
        owner: &str,
        reg: &Registration,
        spec: &GrantSpec,
    ) {
        // A refresh cut short by closing proves nothing about the grant; the next start
        // decides with the token still in the keychain.
        if self.is_closing() {
            return;
        }
        if let Some(host) = self.host.as_ref() {
            let _ = delete_token(host.as_ref(), grant_id);
        }
        {
            let mut st = lock(&self.state);
            let override_active = st.source_override.is_some();
            st.index.remove_by_id(grant_id);
            let _ = save_index(&self.data_dir, &st.index);
            st.ram_cache.remove(grant_id);
            let snap =
                build_idle_progress(spec, None, override_active, 0, (OAuthReason::Expired, 0));
            st.snapshot_cell(owner).store(Arc::new(snap));
        }
        warn!(op = "refresh", registration = reg.id, reason = "expired");
        self.notify(owner);
    }

    pub(super) fn notify(&self, owner: &str) {
        let cb = lock(&self.on_change).clone();
        if let Some(cb) = cb {
            cb(owner);
        }
    }

    pub(super) fn notify_grant_removed(&self, owner: &str) {
        let cb = lock(&self.on_grant_removed).clone();
        if let Some(cb) = cb {
            cb(owner);
        }
    }

    pub(super) fn now_unix_s(&self) -> i64 {
        self.clock.now_ms() / 1000
    }
}

fn starting_progress(
    reg: &Registration,
    spec: &GrantSpec,
    client_id: &str,
    is_dev: bool,
) -> AuthorizationProgress {
    AuthorizationProgress {
        state: OAuthState::Starting,
        reason: OAuthReason::None,
        flags: base_flags(reg, spec, is_dev),
        host_status: 0,
        signed_in_at: 0,
        code_expires_at: 0,
        provider_name: reg.display_name.to_owned(),
        open_url: String::new(),
        shown_uri: String::new(),
        user_code: String::new(),
        setup_redirect_uri: setup_redirect_for(reg, spec),
        manage_url: reg.manage_url(Some(client_id)),
    }
}
