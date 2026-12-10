//! Lazy `flash.cloud` background worker thread, state transitions, and lock-free snapshot
//! publishing.

mod event_loop;
mod ops;
mod state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use arc_swap::ArcSwap;
use flash_http::{ProxyChoice, ProxySetting};

use crate::clock::CoreClock;
use crate::core::{Event, EventSink};
use crate::error::Error;
use crate::sync::lock;
use crate::sync_engine::{SyncConflictAction, SyncLocal, SyncRequestKind};

use super::api::{CloudTransportFactory, platform_client_id};
use super::origin::active_origins;
use super::session::{MarkerRead, SessionMarker, read_marker};
use super::{
    ACCOUNT_FLAG_STALE, AccountChange, AccountSnapshot, AccountState, CloudServiceConfig,
    HostServices, HostStatus, SecretReadResult, read_proxy_choice,
};

use self::event_loop::run_worker;
use self::state::base_snapshot;

/// Commands sent from `CloudService` entry points to the lazy `flash.cloud` thread.
enum Command {
    SignIn,
    SignOut,
    Refresh,
    SettingsChanged {
        developer_mode: bool,
        dev_origin: String,
        proxy_setting: ProxySetting,
    },
    SyncMarked,
    SyncRequest(SyncRequestKind),
    SyncResolveConflict {
        id: i64,
        action: SyncConflictAction,
    },
    SyncSettingsChanged,
    #[cfg(test)]
    Wake,
    Close,
}

/// Synchronizes shutdown against in-flight host callbacks and event callbacks without ever
/// blocking on the network.
struct HostGate {
    closing: AtomicBool,
    call_lock: Mutex<()>,
    host: Arc<dyn HostServices>,
    events: Option<EventSink>,
}

impl HostGate {
    fn new(host: Arc<dyn HostServices>, events: Option<EventSink>) -> Self {
        Self {
            closing: AtomicBool::new(false),
            call_lock: Mutex::new(()),
            host,
            events,
        }
    }

    fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    fn secret_read(&self, key: &str) -> Option<SecretReadResult> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        Some(self.host.secret_read(key))
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Option<Result<(), (HostStatus, i32)>> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        Some(self.host.secret_write(key, value))
    }

    fn secret_delete(&self, key: &str) -> Option<Result<(), (HostStatus, i32)>> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        Some(self.host.secret_delete(key))
    }

    fn read_proxy(&self, setting: &ProxySetting, target_host: &str) -> Option<ProxyChoice> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        Some(read_proxy_choice(self.host.as_ref(), setting, target_host))
    }

    fn emit(&self, change: AccountChange) {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return;
        }
        if let Some(sink) = &self.events {
            sink(Event::AccountChanged(change));
        }
    }

    fn emit_sync_changed(&self) {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return;
        }
        if let Some(sink) = &self.events {
            sink(Event::SyncChanged);
        }
    }

    /// Marks closing and waits only for any in-flight host or event callback to return.
    fn close_and_drain_callbacks(&self) {
        self.closing.store(true, Ordering::Release);
        let _guard = lock(&self.call_lock);
    }
}

struct SharedState {
    data_dir: PathBuf,
    clock: Arc<CoreClock>,
    gate: HostGate,
    transport: Arc<dyn CloudTransportFactory>,
    snapshot: ArcSwap<AccountSnapshot>,
    tx: Mutex<Option<mpsc::Sender<Command>>>,
    settings: Mutex<CloudSettingsState>,
    sync_local: Mutex<Option<Arc<SyncLocal>>>,
    threads_started: AtomicUsize,
    #[cfg(test)]
    marker_stats: AtomicUsize,
    #[cfg(test)]
    completed_polls: AtomicUsize,
}

#[derive(Clone)]
struct CloudSettingsState {
    developer_mode: bool,
    dev_origin: String,
    proxy_setting: ProxySetting,
}

/// Core-owned cloud account service. Starts zero threads while signed out.
pub struct CloudService {
    shared: Arc<SharedState>,
}

impl CloudService {
    /// Creates the service, performing at most one `stat`/read of `<data>/cloud/session.json`.
    /// If no marker matches the active origin, no thread starts and no host callback runs.
    #[must_use]
    pub fn new(cfg: CloudServiceConfig) -> Self {
        let origins = active_origins(cfg.developer_mode, &cfg.dev_origin);
        let mut initial = base_snapshot(origins.as_ref());
        let mut start_marker = None;
        #[cfg(test)]
        let marker_stats = AtomicUsize::new(1);

        if let Some(active) = &origins
            && let MarkerRead::Present(marker) = read_marker(&cfg.data_dir)
            && marker.api_origin == active.api.canonical()
        {
            initial.state = AccountState::SignedIn;
            initial.flags |= ACCOUNT_FLAG_STALE;
            start_marker = Some(marker);
        }

        let shared = Arc::new(SharedState {
            data_dir: cfg.data_dir,
            clock: cfg.clock,
            gate: HostGate::new(cfg.host, cfg.events),
            transport: cfg.transport,
            snapshot: ArcSwap::from_pointee(initial),
            tx: Mutex::new(None),
            settings: Mutex::new(CloudSettingsState {
                developer_mode: cfg.developer_mode,
                dev_origin: cfg.dev_origin,
                proxy_setting: cfg.proxy_setting,
            }),
            sync_local: Mutex::new(None),
            threads_started: AtomicUsize::new(0),
            #[cfg(test)]
            marker_stats,
            #[cfg(test)]
            completed_polls: AtomicUsize::new(0),
        });

        let service = Self { shared };
        if let Some(marker) = start_marker {
            service.ensure_worker(Some(marker));
        }
        service
    }

    /// Lock-free read of the current account snapshot.
    #[must_use]
    pub fn snapshot(&self) -> Arc<AccountSnapshot> {
        self.shared.snapshot.load_full()
    }

    /// Returns the current proxy choice for `target_host` (used by box plugins).
    #[must_use]
    pub fn proxy_choice_for(&self, target_host: &str) -> ProxyChoice {
        let setting = lock(&self.shared.settings).proxy_setting.clone();
        self.shared
            .gate
            .read_proxy(&setting, target_host)
            .unwrap_or_default()
    }

    /// Queues a device-code sign-in. Returns `NotFound` when no server is configured or this OS
    /// has no OAuth client id.
    pub fn sign_in(&self) -> Result<(), Error> {
        if self.shared.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        let origins = {
            let s = lock(&self.shared.settings);
            active_origins(s.developer_mode, &s.dev_origin)
        };
        if origins.is_none() {
            return Err(Error::NotFound {
                what: "no account server is configured",
            });
        }
        if platform_client_id().is_none() {
            return Err(Error::NotFound {
                what: "account sign-in is not supported on this platform",
            });
        }
        let tx = self.ensure_worker(None);
        let _ = tx.send(Command::SignIn);
        Ok(())
    }

    /// Cancels a sign-in in progress or signs out. No-op when already signed out.
    pub fn sign_out(&self) -> Result<(), Error> {
        if self.shared.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        let current = self.shared.snapshot.load().state;
        if current == AccountState::SignedOut {
            return Ok(());
        }
        let tx = lock(&self.shared.tx).clone();
        if let Some(tx) = tx {
            let _ = tx.send(Command::SignOut);
        }
        Ok(())
    }

    /// Requests an account read now (rate-limited inside the worker). No-op when signed out.
    pub fn refresh(&self) -> Result<(), Error> {
        if self.shared.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        let current = self.shared.snapshot.load().state;
        if current != AccountState::SignedIn {
            return Ok(());
        }
        let tx = self.ensure_worker(None);
        let _ = tx.send(Command::Refresh);
        Ok(())
    }

    /// Attaches the local sync engine handles to this cloud service.
    pub(crate) fn attach_sync(&self, local: Arc<SyncLocal>) {
        *lock(&self.shared.sync_local) = Some(local);
    }

    /// Notifies the cloud worker (if signed in) that a local sync mark was written.
    pub(crate) fn sync_marked(&self) {
        if let Some(tx) = lock(&self.shared.tx).clone() {
            let _ = tx.send(Command::SyncMarked);
        }
    }

    /// Queues an explicit sync request (`Shown`, `Now`, `Conflicts`, `Erase`).
    pub(crate) fn sync_request(&self, request: SyncRequestKind) -> Result<(), Error> {
        if self.shared.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        if self.shared.snapshot.load().state != AccountState::SignedIn {
            return Ok(());
        }
        if let Some(tx) = lock(&self.shared.tx).clone() {
            let _ = tx.send(Command::SyncRequest(request));
        }
        Ok(())
    }

    /// Queues restoring or deleting one conflict copy.
    pub(crate) fn sync_resolve_conflict(
        &self,
        id: i64,
        action: SyncConflictAction,
    ) -> Result<(), Error> {
        if self.shared.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        if self.shared.snapshot.load().state != AccountState::SignedIn {
            return Ok(());
        }
        if let Some(tx) = lock(&self.shared.tx).clone() {
            let _ = tx.send(Command::SyncResolveConflict { id, action });
        }
        Ok(())
    }

    /// Notifies the cloud worker that `[sync]` switches changed.
    pub(crate) fn sync_settings_changed(&self) {
        if let Some(tx) = lock(&self.shared.tx).clone() {
            let _ = tx.send(Command::SyncSettingsChanged);
        }
    }

    /// Applies updated `core.developer_mode`, `[cloud] origin`, or `[network] proxy` settings.
    pub fn settings_changed(
        &self,
        developer_mode: bool,
        dev_origin: String,
        proxy_setting: ProxySetting,
    ) {
        if self.shared.gate.is_closing() {
            return;
        }
        {
            let mut s = lock(&self.shared.settings);
            s.developer_mode = developer_mode;
            s.dev_origin.clone_from(&dev_origin);
            s.proxy_setting = proxy_setting.clone();
        }
        let tx = lock(&self.shared.tx).clone();
        if let Some(tx) = tx {
            let _ = tx.send(Command::SettingsChanged {
                developer_mode,
                dev_origin,
                proxy_setting,
            });
            return;
        }
        // No worker is running; update the signed-out snapshot's SERVER / DEVELOPMENT_SERVER flags
        // and check if the newly active origin has a saved marker on disk.
        let origins = active_origins(developer_mode, &dev_origin);
        let mut next = base_snapshot(origins.as_ref());
        let mut start_marker = None;
        if let Some(active) = &origins
            && let MarkerRead::Present(marker) = read_marker(&self.shared.data_dir)
            && marker.api_origin == active.api.canonical()
        {
            next.state = AccountState::SignedIn;
            next.flags |= ACCOUNT_FLAG_STALE;
            start_marker = Some(marker);
        }
        self.shared.snapshot.store(Arc::new(next));
        self.shared.gate.emit(AccountChange { notices: 0 });
        if let Some(marker) = start_marker {
            self.ensure_worker(Some(marker));
        }
    }

    /// Stops future host/event callbacks immediately and waits only for an in-flight host or event
    /// callback to return (never waits for the network).
    pub fn shutdown(&self) {
        let tx = lock(&self.shared.tx).take();
        if let Some(tx) = tx {
            let _ = tx.send(Command::Close);
        }
        self.shared.gate.close_and_drain_callbacks();
    }

    /// Test helper: wakes the worker immediately so fake-clock advances take effect without sleep.
    #[cfg(test)]
    pub(crate) fn wake(&self) {
        if let Some(tx) = lock(&self.shared.tx).clone() {
            let _ = tx.send(Command::Wake);
        }
    }

    /// Test helper: total cloud worker threads ever started by this service.
    #[cfg(test)]
    pub(crate) fn threads_started(&self) -> usize {
        self.shared.threads_started.load(Ordering::Acquire)
    }

    /// Test helper: total marker `stat`/reads at start-up.
    #[cfg(test)]
    pub(crate) fn marker_stats(&self) -> usize {
        self.shared.marker_stats.load(Ordering::Acquire)
    }

    /// Test helper: total completed device-code poll iterations.
    #[cfg(test)]
    pub(crate) fn completed_polls(&self) -> usize {
        self.shared.completed_polls.load(Ordering::Acquire)
    }

    /// Test helper: whether a worker thread is currently live.
    #[cfg(test)]
    pub(crate) fn has_live_worker(&self) -> bool {
        lock(&self.shared.tx).is_some()
    }

    fn ensure_worker(&self, startup_marker: Option<SessionMarker>) -> mpsc::Sender<Command> {
        let mut slot = lock(&self.shared.tx);
        if let Some(existing) = slot.as_ref() {
            return existing.clone();
        }
        let (tx, rx) = mpsc::channel();
        *slot = Some(tx.clone());
        let shared = Arc::clone(&self.shared);
        self.shared.threads_started.fetch_add(1, Ordering::AcqRel);
        let builder = thread::Builder::new().name("flash.cloud".to_owned());
        if builder
            .spawn(move || run_worker(&shared, &rx, startup_marker))
            .is_err()
        {
            *slot = None;
        }
        tx
    }
}
