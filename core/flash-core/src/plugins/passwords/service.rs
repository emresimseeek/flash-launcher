//! Shared password-manager runtime: per-provider run queues, secret requests, Bitwarden session,
//! and background load/fetch/unlock/lock orchestration.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwap;
use flash_plugin_host::{RunStop, SecretBytes};

use crate::abi::{SecretKind, VaultState, VaultStatus};
use crate::clock::CoreClock;
use crate::dangling::Dangling;
use crate::error::Error;
use crate::program_runs::ProgramRuns;
use crate::ranking::Ranking;
use crate::search::Shared;
use crate::settings::Table;
pub(super) use crate::sync::lock;
use flash_store::WriteOp;

use super::bitwarden::{self, BW_QUIT_LOCK_WAIT, MAX_MASTER_PASSWORD_BYTES};
use super::settings::{
    DEFAULT_CLEAR_AFTER_S, DEFAULT_LOCK_AFTER_MIN, read_clear_after_s, read_enabled,
    read_lock_after_min,
};
use super::view::{PasswordCatalog, PasswordView, StatusAction, StatusRow};
use super::words;
use super::{MAX_QUEUED_PASSWORD_RUNS, MAX_SECRET_REQUESTS, Provider, SECRET_REQUEST_TTL_MS};

/// Callback used to send ranking delete ops to the core's writer thread.
pub(crate) type WriteSender = Arc<dyn Fn(Vec<WriteOp>) + Send + Sync>;

pub(super) struct SecretRequest {
    pub(super) id: u64,
    pub(super) provider: Provider,
    pub(super) account_id: String,
    pub(super) vault_id: String,
    pub(super) item_id: String,
    pub(super) kind: SecretKind,
    pub(super) created_ms: i64,
}

impl fmt::Debug for SecretRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretRequest(***)")
    }
}

pub(super) struct BitwardenSession {
    pub(super) key: SecretBytes,
    pub(super) lock_at_ms: i64,
}

impl fmt::Debug for BitwardenSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BitwardenSession(***)")
    }
}

enum QueuedJob {
    LoadOp,
    FetchSecret { run_id: u64, req: SecretRequest },
    LoadBwStatus,
    LoadBwItems { sync_first: bool },
    UnlockBw { run_id: u64, master: SecretBytes },
    LockBw,
}

impl fmt::Debug for QueuedJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueuedJob(***)")
    }
}

pub(super) struct ProviderQueue {
    pub(super) running: bool,
    pub(super) active_stop: Option<Arc<RunStop>>,
    waiting: VecDeque<QueuedJob>,
    pub(super) override_program: Option<PathBuf>,
    pub(super) cached_program: Option<PathBuf>,
}

impl ProviderQueue {
    fn new() -> Self {
        Self {
            running: false,
            active_stop: None,
            waiting: VecDeque::new(),
            override_program: None,
            cached_program: None,
        }
    }
}

pub(super) struct ProviderConfig {
    pub(super) feature_enabled: bool,
    pub(super) switch_enabled: bool,
    pub(super) clear_after_s: u32,
    pub(super) lock_after_min: u32,
    pub(super) loaded_once: bool,
}

pub(super) struct Inner {
    pub(super) op_cfg: ProviderConfig,
    pub(super) bw_cfg: ProviderConfig,
    pub(super) op_queue: ProviderQueue,
    pub(super) bw_queue: ProviderQueue,
    pub(super) requests: VecDeque<SecretRequest>,
    pub(super) bw_session: Option<BitwardenSession>,
    pub(super) bw_unlock_in_flight: bool,
}

impl Inner {
    pub(super) fn cfg(&self, provider: Provider) -> &ProviderConfig {
        match provider {
            Provider::OnePassword => &self.op_cfg,
            Provider::Bitwarden => &self.bw_cfg,
        }
    }

    pub(super) fn cfg_mut(&mut self, provider: Provider) -> &mut ProviderConfig {
        match provider {
            Provider::OnePassword => &mut self.op_cfg,
            Provider::Bitwarden => &mut self.bw_cfg,
        }
    }

    pub(super) fn queue_mut(&mut self, provider: Provider) -> &mut ProviderQueue {
        match provider {
            Provider::OnePassword => &mut self.op_queue,
            Provider::Bitwarden => &mut self.bw_queue,
        }
    }
}

struct Attached {
    ranking: Arc<Ranking>,
    dangling: Arc<Dangling>,
    send_writes: WriteSender,
}

/// Shared service backing both the 1Password and Bitwarden plugins and the password FFI exports.
pub(crate) struct Passwords {
    pub(super) core_id: u64,
    pub(super) clock: Arc<CoreClock>,
    pub(super) is_closing: Arc<AtomicBool>,
    pub(super) search: Arc<Shared>,
    pub(super) runs: Arc<ProgramRuns>,
    attached: OnceLock<Attached>,
    next_request_id: AtomicU64,
    op_catalog: ArcSwap<PasswordCatalog>,
    bw_catalog: ArcSwap<PasswordCatalog>,
    pub(super) inner: Mutex<Inner>,
}

impl Passwords {
    pub(crate) fn new(
        core_id: u64,
        clock: Arc<CoreClock>,
        is_closing: Arc<AtomicBool>,
        search: Arc<Shared>,
        runs: Arc<ProgramRuns>,
        op_feature: bool,
        bw_feature: bool,
    ) -> Self {
        let op_off = StatusRow {
            title: words::provider_off(Provider::OnePassword).to_owned(),
            action: StatusAction::OpenSettings,
        };
        let bw_off = StatusRow {
            title: words::provider_off(Provider::Bitwarden).to_owned(),
            action: StatusAction::OpenSettings,
        };
        Self {
            core_id,
            clock,
            is_closing,
            search,
            runs,
            attached: OnceLock::new(),
            next_request_id: AtomicU64::new(1),
            op_catalog: ArcSwap::from_pointee(PasswordCatalog::empty(
                Provider::OnePassword,
                Some(op_off),
            )),
            bw_catalog: ArcSwap::from_pointee(PasswordCatalog::empty(
                Provider::Bitwarden,
                Some(bw_off),
            )),
            inner: Mutex::new(Inner {
                op_cfg: ProviderConfig {
                    feature_enabled: op_feature,
                    switch_enabled: false,
                    clear_after_s: DEFAULT_CLEAR_AFTER_S,
                    lock_after_min: DEFAULT_LOCK_AFTER_MIN,
                    loaded_once: false,
                },
                bw_cfg: ProviderConfig {
                    feature_enabled: bw_feature,
                    switch_enabled: false,
                    clear_after_s: DEFAULT_CLEAR_AFTER_S,
                    lock_after_min: DEFAULT_LOCK_AFTER_MIN,
                    loaded_once: false,
                },
                op_queue: ProviderQueue::new(),
                bw_queue: ProviderQueue::new(),
                requests: VecDeque::new(),
                bw_session: None,
                bw_unlock_in_flight: false,
            }),
        }
    }

    pub(crate) fn attach(
        &self,
        ranking: Arc<Ranking>,
        dangling: Arc<Dangling>,
        send_writes: WriteSender,
    ) {
        let _ = self.attached.set(Attached {
            ranking,
            dangling,
            send_writes,
        });
    }

    pub(crate) fn is_feature_enabled(&self, provider: Provider) -> bool {
        lock(&self.inner).cfg(provider).feature_enabled
    }

    pub(crate) fn is_enabled(&self, provider: Provider) -> bool {
        let g = lock(&self.inner);
        let cfg = g.cfg(provider);
        cfg.feature_enabled && cfg.switch_enabled
    }

    pub(crate) fn catalog(&self, provider: Provider) -> Arc<PasswordCatalog> {
        match provider {
            Provider::OnePassword => self.op_catalog.load_full(),
            Provider::Bitwarden => self.bw_catalog.load_full(),
        }
    }

    pub(super) fn store_catalog(&self, provider: Provider, catalog: PasswordCatalog) {
        match provider {
            Provider::OnePassword => self.op_catalog.store(Arc::new(catalog)),
            Provider::Bitwarden => self.bw_catalog.store(Arc::new(catalog)),
        }
    }

    pub(crate) fn view(&self, provider: Provider, in_scope: bool) -> Arc<PasswordView> {
        let (enabled, bw_unlocked) = {
            let g = lock(&self.inner);
            let cfg = g.cfg(provider);
            (
                cfg.feature_enabled && cfg.switch_enabled,
                g.bw_session.is_some(),
            )
        };
        Arc::new(PasswordView {
            catalog: self.catalog(provider),
            in_scope,
            enabled,
            bw_unlocked,
        })
    }

    pub(crate) fn set_test_program(&self, provider: Provider, path: PathBuf) {
        let mut g = lock(&self.inner);
        let q = g.queue_mut(provider);
        q.override_program = Some(path);
        q.cached_program = None;
    }

    pub(crate) fn apply_settings(self: &Arc<Self>, provider: Provider, values: &Table) {
        let enabled = read_enabled(values);
        let clear_after_s = read_clear_after_s(values);
        let lock_after_min = read_lock_after_min(values);
        let (turned_off, turned_on, changed_enabled) = {
            let mut g = lock(&self.inner);
            let cfg = g.cfg_mut(provider);
            let was = cfg.switch_enabled;
            cfg.switch_enabled = enabled;
            cfg.clear_after_s = clear_after_s;
            if provider == Provider::Bitwarden {
                cfg.lock_after_min = lock_after_min;
            }
            (was && !enabled, !was && enabled, was != enabled)
        };

        if turned_off {
            self.turn_provider_off(provider);
        } else if turned_on {
            // Provider turned on: clear the "off" status so scope entry triggers a fresh load.
            let mut g = lock(&self.inner);
            g.cfg_mut(provider).loaded_once = false;
            drop(g);
            self.store_catalog(
                provider,
                PasswordCatalog::empty(
                    provider,
                    Some(StatusRow {
                        title: words::loading(provider).to_owned(),
                        action: StatusAction::None,
                    }),
                ),
            );
        }
        if changed_enabled {
            if let Some(attached) = self.attached.get() {
                attached.dangling.recount();
            }
            self.search.mark_stale();
        }
    }

    fn turn_provider_off(self: &Arc<Self>, provider: Provider) {
        if provider == Provider::Bitwarden {
            let _ = self.lock_bitwarden();
        }
        let dropped = {
            let mut g = lock(&self.inner);
            g.cfg_mut(provider).loaded_once = false;
            g.requests.retain(|r| r.provider != provider);
            Self::drain_provider_queue(&mut g, provider)
        };
        self.cancel_dropped_jobs(dropped);
        self.store_catalog(
            provider,
            PasswordCatalog::empty(
                provider,
                Some(StatusRow {
                    title: words::provider_off(provider).to_owned(),
                    action: StatusAction::OpenSettings,
                }),
            ),
        );
        if let Some(attached) = self.attached.get() {
            attached
                .ranking
                .forget_plugin_prefix(provider.name(), "item.", |ops| (attached.send_writes)(ops));
        }
    }

    /// Registers a secret request when the user picks Copy Password or Copy One-Time Code.
    pub(crate) fn register_secret_request(
        &self,
        provider: Provider,
        account_id: &str,
        vault_id: &str,
        item_id: &str,
        kind: SecretKind,
    ) -> u64 {
        let now = self.clock.now_ms();
        let id = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        let mut g = lock(&self.inner);
        prune_expired_requests(&mut g.requests, now);
        while g.requests.len() >= MAX_SECRET_REQUESTS {
            g.requests.pop_front();
        }
        g.requests.push_back(SecretRequest {
            id,
            provider,
            account_id: account_id.to_owned(),
            vault_id: vault_id.to_owned(),
            item_id: item_id.to_owned(),
            kind,
            created_ms: now,
        });
        id
    }

    /// Called by `Core::fetch_secret` to perform `COPY_SECRET`.
    pub(crate) fn fetch_secret(self: &Arc<Self>, arg: &str) -> Result<u64, Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let any_feature = {
            let g = lock(&self.inner);
            g.op_cfg.feature_enabled || g.bw_cfg.feature_enabled
        };
        if !any_feature {
            return Err(Error::InvalidArgument { what: "passwords" });
        }
        let Ok(req_id) = arg.parse::<u64>() else {
            return Err(Error::NotFound {
                what: "secret_request",
            });
        };
        let now = self.clock.now_ms();
        let req = {
            let mut g = lock(&self.inner);
            prune_expired_requests(&mut g.requests, now);
            let pos = g.requests.iter().position(|r| r.id == req_id);
            let Some(idx) = pos else {
                return Err(Error::NotFound {
                    what: "secret_request",
                });
            };
            let req = g.requests.remove(idx).ok_or(Error::NotFound {
                what: "secret_request",
            })?;
            let cfg = g.cfg(req.provider);
            if !cfg.feature_enabled || !cfg.switch_enabled {
                return Err(Error::NotFound {
                    what: "secret_request",
                });
            }
            req
        };
        let run_id = self.runs.next_run_id();
        let provider = req.provider;
        let kind = req.kind;
        if !self.enqueue(provider, QueuedJob::FetchSecret { run_id, req }) {
            self.post_secret_failed(run_id, kind, words::busy(provider).to_owned());
        }
        Ok(run_id)
    }

    /// Called by `Core::unlock_bitwarden`.
    pub(crate) fn unlock_bitwarden(self: &Arc<Self>, master_password: &[u8]) -> Result<u64, Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        if master_password.is_empty() || master_password.len() > MAX_MASTER_PASSWORD_BYTES {
            return Err(Error::InvalidArgument {
                what: "master_password",
            });
        }
        let mut master = SecretBytes::from_slice(master_password);
        {
            let mut g = lock(&self.inner);
            if !g.bw_cfg.feature_enabled {
                master.clear();
                return Err(Error::InvalidArgument { what: "bitwarden" });
            }
            if g.bw_unlock_in_flight {
                master.clear();
                return Err(Error::InvalidArgument {
                    what: "unlock_in_flight",
                });
            }
            g.bw_unlock_in_flight = true;
        }
        let run_id = self.runs.next_run_id();
        if !self.enqueue(Provider::Bitwarden, QueuedJob::UnlockBw { run_id, master }) {
            lock(&self.inner).bw_unlock_in_flight = false;
            self.post_vault_state(VaultState {
                status: VaultStatus::Locked,
                run_id,
                message: words::busy(Provider::Bitwarden).to_owned(),
                lock_after_ms: 0,
            });
        }
        Ok(run_id)
    }

    /// Called by `Core::lock_bitwarden` and the `bitwarden.lock` root command.
    pub(crate) fn lock_bitwarden(self: &Arc<Self>) -> Result<(), Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let (was_unlocked, dropped) = {
            let mut g = lock(&self.inner);
            if !g.bw_cfg.feature_enabled {
                return Err(Error::InvalidArgument { what: "bitwarden" });
            }
            let had_session = g.bw_session.take().is_some();
            if !had_session {
                return Ok(());
            }
            g.bw_cfg.loaded_once = false;
            g.requests.retain(|r| r.provider != Provider::Bitwarden);
            let dropped = Self::drain_provider_queue(&mut g, Provider::Bitwarden);
            (true, dropped)
        };
        self.cancel_dropped_jobs(dropped);
        if was_unlocked {
            self.store_catalog(
                Provider::Bitwarden,
                PasswordCatalog::empty(
                    Provider::Bitwarden,
                    Some(StatusRow {
                        title: words::BW_LOCKED.to_owned(),
                        action: StatusAction::AskMasterPassword,
                    }),
                ),
            );
            let _ = self.enqueue(Provider::Bitwarden, QueuedJob::LockBw);
            self.post_vault_state(VaultState {
                status: VaultStatus::Locked,
                run_id: 0,
                message: String::new(),
                lock_after_ms: 0,
            });
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Called by `Core::expire_bitwarden` when the app's lock timer fires.
    pub(crate) fn expire_bitwarden(self: &Arc<Self>) -> Result<(), Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        let now = self.clock.now_ms();
        let remaining_ms = {
            let g = lock(&self.inner);
            if !g.bw_cfg.feature_enabled {
                return Err(Error::InvalidArgument { what: "bitwarden" });
            }
            let Some(session) = &g.bw_session else {
                return Ok(());
            };
            session.lock_at_ms.saturating_sub(now)
        };
        if remaining_ms <= 0 {
            self.lock_bitwarden()
        } else {
            self.post_vault_state(VaultState {
                status: VaultStatus::Unlocked,
                run_id: 0,
                message: String::new(),
                lock_after_ms: u64::try_from(remaining_ms).unwrap_or(0),
            });
            Ok(())
        }
    }

    /// Runs `bw lock` synchronously within `BW_QUIT_LOCK_WAIT` before `Core::shutdown` stops
    /// other programs, then wipes the session key in RAM either way.
    pub(crate) fn shutdown_bitwarden_lock(&self) {
        let had_session = {
            let mut g = lock(&self.inner);
            g.bw_session.take().is_some()
        };
        if !had_session {
            return;
        }
        let Some(program) = self.resolve_program(Provider::Bitwarden) else {
            return;
        };
        let spec = bitwarden::lock_spec(&program, BW_QUIT_LOCK_WAIT);
        let stop = RunStop::new();
        let _ = self.runs.execute_sync(&spec, &stop);
    }

    /// Triggered by the search worker after delivering a password scope's first block.
    pub(crate) fn on_scope_entered(self: &Arc<Self>, provider: Provider, force_retry: bool) {
        let (should_load, bw_unlocked) = {
            let mut g = lock(&self.inner);
            let cfg = g.cfg_mut(provider);
            if !cfg.feature_enabled || !cfg.switch_enabled {
                return;
            }
            if cfg.loaded_once && !force_retry {
                return;
            }
            cfg.loaded_once = true;
            (true, g.bw_session.is_some())
        };
        if !should_load {
            return;
        }
        self.store_catalog(
            provider,
            PasswordCatalog::empty(
                provider,
                Some(StatusRow {
                    title: words::loading(provider).to_owned(),
                    action: StatusAction::None,
                }),
            ),
        );
        self.search.mark_stale();
        let job = match provider {
            Provider::OnePassword => QueuedJob::LoadOp,
            Provider::Bitwarden if bw_unlocked => QueuedJob::LoadBwItems { sync_first: false },
            Provider::Bitwarden => QueuedJob::LoadBwStatus,
        };
        if !self.enqueue(provider, job) {
            self.store_catalog(
                provider,
                PasswordCatalog::empty(
                    provider,
                    Some(StatusRow {
                        title: words::busy(provider).to_owned(),
                        action: StatusAction::Retry,
                    }),
                ),
            );
            self.search.mark_stale();
        }
    }

    /// Triggered by the search worker when leaving a password scope.
    pub(crate) fn on_scope_left(&self, provider: Provider) {
        if provider == Provider::Bitwarden {
            // Bitwarden keeps its unlocked metadata list until lock, but a locked/error status
            // (e.g. before installing `bw` or running `bw login`) must re-check on next entry.
            let mut g = lock(&self.inner);
            if g.bw_session.is_none() {
                g.bw_cfg.loaded_once = false;
            }
            return;
        }
        let enabled = {
            let mut g = lock(&self.inner);
            g.op_cfg.loaded_once = false;
            g.op_cfg.feature_enabled && g.op_cfg.switch_enabled
        };
        let status = if enabled {
            StatusRow {
                title: words::loading(Provider::OnePassword).to_owned(),
                action: StatusAction::None,
            }
        } else {
            StatusRow {
                title: words::provider_off(Provider::OnePassword).to_owned(),
                action: StatusAction::OpenSettings,
            }
        };
        self.store_catalog(
            Provider::OnePassword,
            PasswordCatalog::empty(Provider::OnePassword, Some(status)),
        );
    }

    fn enqueue(self: &Arc<Self>, provider: Provider, job: QueuedJob) -> bool {
        let should_spawn = {
            let mut g = lock(&self.inner);
            let q = g.queue_mut(provider);
            if q.running {
                if q.waiting.len() >= MAX_QUEUED_PASSWORD_RUNS {
                    return false;
                }
                q.waiting.push_back(job);
                false
            } else {
                q.running = true;
                q.waiting.push_back(job);
                true
            }
        };
        if should_spawn {
            let svc = Arc::clone(self);
            let spawn = self.runs.spawn_task("flash-passwords", move || {
                svc.drain_queue(provider);
            });
            if spawn.is_err() {
                let mut g = lock(&self.inner);
                let q = g.queue_mut(provider);
                q.running = false;
                q.waiting.clear();
                return false;
            }
        }
        true
    }

    fn drain_queue(self: &Arc<Self>, provider: Provider) {
        loop {
            if self.is_closing.load(Ordering::Acquire) {
                let mut g = lock(&self.inner);
                let q = g.queue_mut(provider);
                q.running = false;
                q.active_stop = None;
                q.waiting.clear();
                return;
            }
            let next = {
                let mut g = lock(&self.inner);
                let q = g.queue_mut(provider);
                if let Some(job) = q.waiting.pop_front() {
                    Some(job)
                } else {
                    q.running = false;
                    q.active_stop = None;
                    None
                }
            };
            let Some(job) = next else {
                return;
            };
            self.run_job(provider, job);
        }
    }

    fn drain_provider_queue(g: &mut Inner, provider: Provider) -> Vec<QueuedJob> {
        let q = g.queue_mut(provider);
        let dropped: Vec<QueuedJob> = q.waiting.drain(..).collect();
        if let Some(stop) = q.active_stop.take() {
            stop.stop();
        }
        if dropped
            .iter()
            .any(|job| matches!(job, QueuedJob::UnlockBw { .. }))
        {
            g.bw_unlock_in_flight = false;
        }
        dropped
    }

    fn cancel_dropped_jobs(&self, jobs: Vec<QueuedJob>) {
        if self.is_closing.load(Ordering::Acquire) {
            return;
        }
        for job in jobs {
            match job {
                QueuedJob::FetchSecret { run_id, req } => {
                    self.post_secret_failed(run_id, req.kind, words::CANCELLED.to_owned());
                }
                QueuedJob::UnlockBw { run_id, .. } => {
                    self.post_vault_state(VaultState {
                        status: VaultStatus::Locked,
                        run_id,
                        message: String::new(),
                        lock_after_ms: 0,
                    });
                }
                QueuedJob::LoadOp
                | QueuedJob::LoadBwStatus
                | QueuedJob::LoadBwItems { .. }
                | QueuedJob::LockBw => {}
            }
        }
    }

    fn run_job(&self, provider: Provider, job: QueuedJob) {
        match job {
            QueuedJob::LoadOp => self.do_load_op(),
            QueuedJob::FetchSecret { run_id, req } => self.do_fetch_secret(run_id, &req),
            QueuedJob::LoadBwStatus => self.do_load_bw_status(),
            QueuedJob::LoadBwItems { sync_first } => self.do_load_bw_items(sync_first),
            QueuedJob::UnlockBw { run_id, master } => self.do_unlock_bw(run_id, master),
            QueuedJob::LockBw => self.do_lock_bw(),
        }
        let _ = provider;
    }
}

fn prune_expired_requests(requests: &mut VecDeque<SecretRequest>, now_ms: i64) {
    requests.retain(|r| now_ms.saturating_sub(r.created_ms) <= SECRET_REQUEST_TTL_MS);
}
