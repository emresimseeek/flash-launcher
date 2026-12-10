//! Lazy background rates worker (`flash.rates`), `RatesService` facade, and `HostGate` shutdown.

mod fetch;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use arc_swap::ArcSwap;
use flash_http::{ProxyChoice, ProxySetting};
use tracing::warn;

use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult, read_proxy_choice};
use crate::error::Error;
use crate::sync::lock;

use super::cache_file::{CacheData, CacheReadOutcome, load_cache, save_cache};
use super::client::{LiveRatesTransport, RatesTransport};
use super::ecb;
use super::factor::RatesNeed;
use super::fresh::{ecb_next_due, last_expected_ecb_date, retry_deadline};
use super::store::{
    COINGECKO_KEYCHAIN_KEY, RATES_FLAG_HOST_SERVICES, RATES_FLAG_KEY_REJECTED,
    RATES_FLAG_KEY_STORED, RATES_FLAG_KEYLESS_LIMITED, RATES_FLAG_ONLINE, RatesReason,
    RatesSecretKey, RatesSnapshot, RatesStatus, SourceState,
};

/// Debounce settle window before firing a network fetch (300 ms).
pub const FETCH_SETTLE_MS: u64 = 300;
/// Idle timeout before the rates worker clears RAM-only state and exits (60 s).
pub const RATES_WORKER_IDLE_MS: u64 = 60_000;

/// Error returned by [`RatesService::set_key`].
#[derive(Debug)]
pub enum RatesKeyError {
    /// Invalid key text.
    Invalid(&'static str),
    /// Rates disabled or app did not provide host services.
    NotFound,
    /// Shutdown has started.
    Cancelled,
    /// Keychain denied access, with OS status number.
    PermissionDenied(i32),
    /// Keychain I/O failure, with OS status number.
    Io(i32),
}

pub(super) struct HostGate {
    pub(super) closing: AtomicBool,
    pub(super) call_lock: Mutex<()>,
    pub(super) host: Option<Arc<dyn HostServices>>,
}

impl HostGate {
    pub(super) fn new(host: Option<Arc<dyn HostServices>>) -> Self {
        Self {
            closing: AtomicBool::new(false),
            call_lock: Mutex::new(()),
            host,
        }
    }

    pub(super) fn has_host(&self) -> bool {
        self.host.is_some()
    }

    pub(super) fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    pub(super) fn read_proxy(
        &self,
        setting: &ProxySetting,
        host_name: &str,
    ) -> Option<ProxyChoice> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        match &self.host {
            Some(h) => Some(read_proxy_choice(h.as_ref(), setting, host_name)),
            None => Some(ProxyChoice::Direct { auto_only: false }),
        }
    }

    pub(super) fn secret_read(&self, key: &str) -> Option<SecretReadResult> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        let h = self.host.as_ref()?;
        Some(h.secret_read(key))
    }

    pub(super) fn secret_write(
        &self,
        key: &str,
        value: &[u8],
    ) -> Option<Result<(), (HostStatus, i32)>> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        let h = self.host.as_ref()?;
        Some(h.secret_write(key, value))
    }

    pub(super) fn secret_delete(&self, key: &str) -> Option<Result<(), (HostStatus, i32)>> {
        let _guard = lock(&self.call_lock);
        if self.is_closing() {
            return None;
        }
        let h = self.host.as_ref()?;
        Some(h.secret_delete(key))
    }

    pub(super) fn close_and_drain(&self) {
        self.closing.store(true, Ordering::Release);
        let _guard = lock(&self.call_lock);
    }
}

#[derive(Default)]
pub(super) struct WantSlot {
    pub(super) need: RatesNeed,
    pub(super) query_no: u64,
    pub(super) is_worker_running: bool,
    pub(super) closing: bool,
}

/// Callback invoked when new rates or IP data is published so the search thread refreshes.
pub type StaleCallback = Arc<dyn Fn() + Send + Sync>;

/// Counters exposed for idle-cost and test verification.
#[derive(Debug, Default)]
pub struct RatesStats {
    /// Total `flash.rates` worker threads started.
    pub threads_started: AtomicUsize,
    /// Total disk cache file reads attempted.
    pub cache_reads: AtomicUsize,
    /// Total invalid cache files deleted.
    pub cache_invalid: AtomicUsize,
    /// Total HTTP requests sent.
    pub requests_sent: AtomicUsize,
    /// Total wants posted from search.
    pub wants_posted: AtomicUsize,
    /// Total proxy reads performed.
    pub proxy_reads: AtomicUsize,
}

pub(super) struct Inner {
    pub(super) cache_path: PathBuf,
    pub(super) clock: Arc<CoreClock>,
    pub(super) gate: HostGate,
    pub(super) transport: Arc<dyn RatesTransport>,
    pub(super) snapshot: ArcSwap<RatesSnapshot>,
    pub(super) snap_lock: Mutex<()>,
    pub(super) cache_lock: Mutex<()>,
    pub(super) slot: Mutex<WantSlot>,
    pub(super) wake: Condvar,
    pub(super) latest_query: Arc<AtomicU64>,
    pub(super) key_generation: AtomicU64,
    pub(super) on_stale: StaleCallback,
    pub(super) online_rates: AtomicBool,
    pub(super) proxy_setting: Mutex<ProxySetting>,
    pub(super) settle_ms: u64,
    pub(super) idle_ms: u64,
    pub(super) stats: RatesStats,
}

/// Configuration for creating a [`RatesService`].
pub struct RatesServiceConfig {
    /// Core data directory (cache lives at `<data_dir>/rates/cache.json`).
    pub data_dir: PathBuf,
    /// Core clock.
    pub clock: Arc<CoreClock>,
    /// Optional app-supplied host services (keychain + proxy).
    pub host: Option<Arc<dyn HostServices>>,
    /// Shared search `latest` query counter for dropping superseded wants.
    pub latest_query: Arc<AtomicU64>,
    /// Callback invoked after publishing a snapshot update.
    pub on_stale: StaleCallback,
    /// `User-Agent` header value (`Flash/<build_version>`).
    pub user_agent: String,
    /// Initial `[calculator] online_rates` setting.
    pub online_rates: bool,
    /// Initial `[network] proxy` setting.
    pub proxy_setting: ProxySetting,
}

/// Manages cached rates, the lazy `flash.rates` worker thread, and the `CoinGecko` API key.
pub struct RatesService {
    inner: Arc<Inner>,
}

impl RatesService {
    /// Creates a production [`RatesService`]. Starts no threads and reads no files at creation.
    #[must_use]
    pub fn new(cfg: RatesServiceConfig) -> Self {
        let transport: Arc<dyn RatesTransport> =
            Arc::new(LiveRatesTransport::new(cfg.user_agent.clone()));
        Self::with_transport(cfg, transport, FETCH_SETTLE_MS, RATES_WORKER_IDLE_MS)
    }

    /// Creates a [`RatesService`] with a custom transport and timing windows (for tests).
    #[must_use]
    pub fn with_transport(
        cfg: RatesServiceConfig,
        transport: Arc<dyn RatesTransport>,
        settle_ms: u64,
        idle_ms: u64,
    ) -> Self {
        let cache_path = cfg.data_dir.join("rates").join("cache.json");
        let inner = Arc::new(Inner {
            cache_path,
            clock: cfg.clock,
            gate: HostGate::new(cfg.host),
            transport,
            snapshot: ArcSwap::from_pointee(RatesSnapshot::default()),
            snap_lock: Mutex::new(()),
            cache_lock: Mutex::new(()),
            slot: Mutex::new(WantSlot::default()),
            wake: Condvar::new(),
            latest_query: cfg.latest_query,
            key_generation: AtomicU64::new(0),
            on_stale: cfg.on_stale,
            online_rates: AtomicBool::new(cfg.online_rates),
            proxy_setting: Mutex::new(cfg.proxy_setting),
            settle_ms,
            idle_ms,
            stats: RatesStats::default(),
        });
        Self { inner }
    }

    /// Lock-free read of the current rates snapshot (safe on the search thread).
    #[must_use]
    pub fn snapshot(&self) -> Arc<RatesSnapshot> {
        self.inner.snapshot.load_full()
    }

    /// Whether `[calculator] online_rates` is currently enabled.
    #[must_use]
    pub fn is_online(&self) -> bool {
        self.inner.online_rates.load(Ordering::Acquire)
    }

    /// Updates `[calculator] online_rates`.
    pub fn set_online_rates(&self, enabled: bool) {
        self.inner.online_rates.store(enabled, Ordering::Release);
    }

    /// Updates `[network] proxy`.
    pub fn set_proxy_setting(&self, setting: ProxySetting) {
        *lock(&self.inner.proxy_setting) = setting;
    }

    /// Posts a background fetch need tagged with the search thread's current query number.
    pub fn want_current(&self, need: RatesNeed) {
        let query_no = self.inner.latest_query.load(Ordering::Acquire);
        self.want(need, query_no);
    }

    /// Posts a background fetch need from the search thread. Never allocates or performs I/O.
    pub fn want(&self, need: RatesNeed, query_no: u64) {
        if need.is_empty() || !self.is_online() || self.inner.gate.is_closing() {
            return;
        }
        let now_s = self.inner.now_s();
        let snap = self.inner.snapshot.load();
        let filtered = filter_need(need, &snap, now_s);
        if filtered.is_empty() {
            return;
        }
        self.inner
            .stats
            .wants_posted
            .fetch_add(1, Ordering::Relaxed);
        let should_spawn = {
            let mut slot = lock(&self.inner.slot);
            if slot.closing {
                return;
            }
            slot.need.merge(filtered);
            slot.query_no = query_no;
            if slot.is_worker_running {
                self.inner.wake.notify_one();
                false
            } else {
                slot.is_worker_running = true;
                true
            }
        };
        if should_spawn {
            self.spawn_worker(filtered, now_s);
        }
    }

    fn spawn_worker(&self, failed_need: RatesNeed, now_s: i64) {
        let inner = Arc::clone(&self.inner);
        let res = thread::Builder::new()
            .name("flash.rates".to_owned())
            .spawn(move || fetch::run_worker(&inner));
        if res.is_ok() {
            self.inner
                .stats
                .threads_started
                .fetch_add(1, Ordering::Relaxed);
        } else {
            warn!(target: "flash::rates", "failed to spawn rates worker thread");
            let mut slot = lock(&self.inner.slot);
            slot.is_worker_running = false;
            slot.need = RatesNeed::default();
            drop(slot);
            let retry_at = retry_deadline(now_s, None);
            self.inner.update_snapshot(|s| {
                if failed_need.ecb {
                    s.ecb_state = SourceState::Failed {
                        reason: RatesReason::Server,
                        retry_at,
                    };
                }
                if failed_need.frankfurter {
                    s.frankfurter_state = SourceState::Failed {
                        reason: RatesReason::Server,
                        retry_at,
                    };
                }
                if failed_need.crypto.is_some() {
                    s.coingecko_state = SourceState::Failed {
                        reason: RatesReason::Server,
                        retry_at,
                    };
                }
                if failed_need.public_ip {
                    s.public_ip_state = SourceState::Failed {
                        reason: RatesReason::Server,
                        retry_at,
                    };
                }
            });
        }
    }

    /// Reads the current rates status (loading the disk cache once if not yet loaded).
    ///
    /// Blocking (may read the cache file once); never call on the UI thread.
    pub fn status(&self) -> Result<RatesStatus, Error> {
        if self.inner.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        self.inner.ensure_cache_loaded(false);
        let snap = self.inner.snapshot.load();
        let mut flags = 0_u32;
        if self.is_online() {
            flags |= RATES_FLAG_ONLINE;
        }
        if self.inner.gate.has_host() {
            flags |= RATES_FLAG_HOST_SERVICES;
        }
        if snap.coingecko_key_stored {
            flags |= RATES_FLAG_KEY_STORED;
        }
        if snap.coingecko_key_rejected {
            flags |= RATES_FLAG_KEY_REJECTED;
        }
        if snap.keyless_limited {
            flags |= RATES_FLAG_KEYLESS_LIMITED;
        }
        Ok(RatesStatus {
            flags,
            fiat_date: snap.newest_fiat_date_unix_s(),
        })
    }

    /// Stores or deletes the user's optional `CoinGecko` Demo API key in the OS keychain.
    ///
    /// Blocking; never call on the UI thread.
    pub fn set_key(&self, key: Option<&str>) -> Result<(), RatesKeyError> {
        if self.inner.gate.is_closing() {
            return Err(RatesKeyError::Cancelled);
        }
        if !self.inner.gate.has_host() {
            return Err(RatesKeyError::NotFound);
        }
        let parsed = match key {
            Some(raw) if !raw.is_empty() => {
                Some(RatesSecretKey::parse(raw).map_err(RatesKeyError::Invalid)?)
            }
            _ => None,
        };
        let host_res = match &parsed {
            Some(k) => self
                .inner
                .gate
                .secret_write(COINGECKO_KEYCHAIN_KEY, k.as_str().as_bytes()),
            None => self.inner.gate.secret_delete(COINGECKO_KEYCHAIN_KEY),
        };
        let Some(outcome) = host_res else {
            return Err(RatesKeyError::Cancelled);
        };
        if let Err((status, os_code)) = outcome {
            return Err(match status {
                HostStatus::Denied => RatesKeyError::PermissionDenied(os_code),
                _ => RatesKeyError::Io(os_code),
            });
        }
        self.inner.ensure_cache_loaded(false);
        let stored = parsed.is_some();
        self.inner.key_generation.fetch_add(1, Ordering::AcqRel);
        self.inner.update_snapshot(|s| {
            s.coingecko_key_stored = stored;
            s.coingecko_key_rejected = false;
            if matches!(
                s.coingecko_state,
                SourceState::Failed {
                    reason: RatesReason::Limited | RatesReason::Blocked | RatesReason::KeyRejected,
                    ..
                }
            ) {
                s.coingecko_state = SourceState::Idle;
            }
        });
        self.inner.save_current_cache();
        Ok(())
    }

    /// Test hook: parses `ecb_xml`, stamps it as the latest expected publication for the core clock
    /// (`unchanged = true`), writes the cache file, and publishes it.
    pub fn seed_ecb(&self, ecb_xml: &[u8]) -> Result<(), Error> {
        if self.inner.gate.is_closing() {
            return Err(Error::ShuttingDown);
        }
        let parsed =
            ecb::parse_raw(ecb_xml).map_err(|_| Error::InvalidArgument { what: "ecb_xml" })?;
        self.inner.ensure_cache_loaded(false);
        let now_s = self.inner.now_s();
        let date = last_expected_ecb_date(now_s);
        let next_due = ecb_next_due(date, now_s, true);
        let table = super::store::EcbTable {
            date,
            fetched_at: now_s,
            checked_at: now_s,
            unchanged: true,
            next_due,
            rates: parsed.rates,
        };
        self.inner.update_snapshot(|s| {
            s.is_loaded = true;
            s.ecb = Some(table);
            s.ecb_state = SourceState::Idle;
        });
        self.inner.save_current_cache();
        Ok(())
    }

    /// Marks closing, wakes the worker, and waits only for an in-flight host call (never network).
    pub fn shutdown(&self) {
        {
            let mut slot = lock(&self.inner.slot);
            slot.closing = true;
            slot.need = RatesNeed::default();
            self.inner.wake.notify_all();
        }
        self.inner.gate.close_and_drain();
    }

    /// Exposes internal counters for idle-cost and worker tests.
    #[must_use]
    pub fn stats(&self) -> &RatesStats {
        &self.inner.stats
    }

    /// Wakes the worker condvar (used in tests after advancing the fake clock).
    pub fn wake_for_test(&self) {
        let _guard = lock(&self.inner.slot);
        self.inner.wake.notify_all();
    }
}

fn filter_need(need: RatesNeed, snap: &RatesSnapshot, now_s: i64) -> RatesNeed {
    let mut out = RatesNeed::default();
    if need.ecb && can_fetch(snap.ecb_state, now_s) {
        out.ecb = true;
    }
    if need.frankfurter && can_fetch(snap.frankfurter_state, now_s) {
        out.frankfurter = true;
    }
    if let Some(pair) = need.crypto
        && can_fetch(snap.coingecko_state, now_s)
    {
        out.crypto = Some(pair);
    }
    if need.public_ip && can_fetch(snap.public_ip_state, now_s) {
        out.public_ip = true;
    }
    out
}

fn can_fetch(state: SourceState, now_s: i64) -> bool {
    match state {
        SourceState::Idle => true,
        SourceState::Fetching => false,
        SourceState::Failed { retry_at, .. } => now_s >= retry_at,
    }
}

impl Inner {
    pub(super) fn now_s(&self) -> i64 {
        self.clock.now_ms().div_euclid(1000)
    }

    pub(super) fn update_snapshot(&self, f: impl FnOnce(&mut RatesSnapshot)) {
        let _guard = lock(&self.snap_lock);
        let mut next = (**self.snapshot.load()).clone();
        f(&mut next);
        self.snapshot.store(Arc::new(next));
    }

    pub(super) fn ensure_cache_loaded(&self, notify_if_loaded: bool) {
        if self.snapshot.load().is_loaded {
            return;
        }
        let _cache_guard = lock(&self.cache_lock);
        if self.snapshot.load().is_loaded {
            return;
        }
        self.stats.cache_reads.fetch_add(1, Ordering::Relaxed);
        let outcome = load_cache(&self.cache_path);
        let loaded_any = match outcome {
            CacheReadOutcome::Missing => {
                self.update_snapshot(|s| s.is_loaded = true);
                false
            }
            CacheReadOutcome::InvalidDeleted => {
                self.stats.cache_invalid.fetch_add(1, Ordering::Relaxed);
                warn!(target: "flash::rates", "rates_cache_invalid=1");
                self.update_snapshot(|s| s.is_loaded = true);
                false
            }
            CacheReadOutcome::Loaded(data) => {
                let has_data = data.ecb.is_some() || data.frankfurter.is_some();
                self.update_snapshot(|s| {
                    s.is_loaded = true;
                    s.ecb = data.ecb;
                    s.frankfurter = data.frankfurter;
                    s.coingecko_key_stored = data.coingecko_key;
                    s.coingecko_key_rejected = data.coingecko_key_rejected;
                });
                has_data
            }
        };
        if notify_if_loaded && loaded_any && !self.gate.is_closing() {
            (self.on_stale)();
        }
    }

    pub(super) fn save_current_cache(&self) {
        if self.gate.is_closing() {
            return;
        }
        let _cache_guard = lock(&self.cache_lock);
        if self.gate.is_closing() {
            return;
        }
        let snap = self.snapshot.load();
        let data = CacheData {
            ecb: snap.ecb.clone(),
            frankfurter: snap.frankfurter.clone(),
            coingecko_key: snap.coingecko_key_stored,
            coingecko_key_rejected: snap.coingecko_key_rejected,
        };
        if save_cache(&self.cache_path, &data).is_err() {
            warn!(target: "flash::rates", "failed to write rates cache");
        }
    }

    pub(super) fn notify_stale(&self) {
        if !self.gate.is_closing() {
            (self.on_stale)();
        }
    }
}
