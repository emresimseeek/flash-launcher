//! On-demand `flash.store` background worker thread for store index checks, package installs,
//! background updates, kill-list revocations, source/listing fetches, and native switch writes.

mod actions;
#[cfg(test)]
mod auto_update_tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use flash_http::ProxyChoice;
use flash_types::signed_index::verify;
use flash_types::store::{BlobRef, Listing};
use tracing::{info, warn};

use crate::abi::{StoreNoticeEvent, StoreNoticeKind};
use crate::clock::CoreClock;
use crate::notice::Notice;
use crate::plugins::external::ExternalPlugins;
use crate::search::Shared;
use crate::settings::SettingsService;
use crate::store::catalog::{StoreCatalog, installed_store_versions, is_version_revoked};
use crate::store::fetch::{IndexFetchResult, StoreFixtureSource, fetch_index, resolve_root_keys};
use crate::store::install::{delete_store_plugin_code, sweep_staging};
use crate::store::native::current_os;
use crate::store::publish::PublishDraft;
use crate::store::schedule::{ScheduleAction, next_check};
use crate::store::source::SourceFileEntry;
use crate::store::state::{StoreState, index_path, load_state, save_state, store_dir};
use crate::sync::lock;

/// Maximum duration `flash_core_free` waits for `flash.store` to stop before detaching it.
const WORKER_STOP_WAIT: Duration = Duration::from_secs(2);
/// Maximum listing blob fetches per Store scope visit.
pub const STORE_LISTING_FETCHES: usize = 50;
/// Maximum store icon blob downloads per index apply / scope open pass.
pub const STORE_ICON_FETCHES: usize = 64;
/// Number of newly cached icons that trigger an immediate UI refresh batch.
pub const STORE_ICON_EMIT_BATCH: usize = 6;
/// Minimum interval between debounced `Notice::StoreChanged` emissions while fetching icons.
pub const STORE_ICON_EMIT_DEBOUNCE: Duration = Duration::from_millis(150);

/// Commands queued onto the `flash.store` worker.
#[derive(Debug, Clone)]
pub enum StoreCommand {
    /// Run a signed index check (`forced` ignores backoff and min-gap).
    Check { forced: bool },
    /// Load cached index into RAM catalog (and refresh if stale) when entering Store scope.
    OpenScope,
    /// Install or update a store plugin by id.
    InstallPlugin { id: String },
    /// Uninstall or remove a store plugin by id.
    RemovePlugin { id: String },
    /// Toggle a native integration's setting switch.
    SetNative { id: String, enabled: bool },
    /// Dismiss a notice by id.
    DismissNotice { notice_id: u64 },
    /// Fetch and decode a plugin's source bundle for `Scope::StoreSource`.
    FetchSource { id: String },
    /// Fetch a plugin version's listing blob (changelog) for the detail view.
    FetchListing { id: String },
    /// Fetch uncached verified PNG icon blobs referenced by the signed index.
    FetchIcons { requests: Vec<(String, BlobRef)> },
    /// Upload the prepared publish draft using an in-memory bearer token.
    UploadDraft { bearer_token: String },
    /// Refresh persisted submissions from the server using `bearer_token`.
    RefreshSubmissions { bearer_token: String },
    /// Re-evaluate schedule (e.g. after test clock advance or plugin list change).
    Wake,
    /// Stop the worker cleanly.
    Close,
}

/// Who started a package install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallTrigger {
    /// The user picked Install or Update.
    User,
    /// A background update check.
    Automatic,
}

/// Shared runtime state read lock-free / under short mutexes by the Store scope and `flash_home`.
pub struct StoreRuntime {
    pub data_dir: PathBuf,
    pub clock: Arc<CoreClock>,
    pub started_at_s: i64,
    pub has_box_helper: bool,
    pub native_features: crate::store::native::NativeFeatures,
    pub settings: OnceLock<Weak<SettingsService>>,
    pub commands: OnceLock<Weak<crate::plugins::commands::CommandsPlugin>>,
    pub proxy_resolver: OnceLock<crate::plugins::external::ProxyResolver>,
    pub external: Arc<ExternalPlugins>,
    pub search: Arc<Shared>,
    pub user_agent: String,
    pub closing: AtomicBool,
    pub has_home_notices: AtomicBool,
    pub fixture: Mutex<Option<StoreFixtureSource>>,
    pub state: Mutex<StoreState>,
    pub state_loaded: AtomicBool,
    pub catalog: Mutex<Option<Arc<StoreCatalog>>>,
    pub listings: Mutex<BTreeMap<String, Listing>>,
    pub source_files: Mutex<Option<(String, Vec<SourceFileEntry>)>>,
    pub draft: Mutex<Option<PublishDraft>>,
    pub status_line: Mutex<String>,
    pub downloading: Mutex<BTreeSet<String>>,
    pub listing_fetches_this_visit: Mutex<usize>,
    /// Verified on-disk PNG icon paths keyed by store plugin id (`author/name`).
    pub icon_paths: Mutex<BTreeMap<String, PathBuf>>,
    /// Icon blob SHA-256 digests already attempted during the current Store scope visit.
    pub icon_fetch_attempted: Mutex<BTreeSet<String>>,
    /// Offered `(version, build)` per plugin id whose automatic update was not installed because
    /// its package asks for more than the installed version; kept in RAM until the user installs.
    pub held_updates: Mutex<BTreeMap<String, (String, u32)>>,
    queue: Mutex<WorkerQueue>,
    pub(super) wake: Condvar,
}

#[derive(Default)]
struct WorkerQueue {
    tasks: VecDeque<StoreCommand>,
    running: bool,
    handle: Option<JoinHandle<()>>,
}

impl StoreRuntime {
    /// Creates a new `StoreRuntime` without starting any thread or touching `<data>/store/`.
    #[must_use]
    pub fn new(
        data_dir: PathBuf,
        clock: Arc<CoreClock>,
        has_box_helper: bool,
        native_features: crate::store::native::NativeFeatures,
        external: Arc<ExternalPlugins>,
        search: Arc<Shared>,
        user_agent: String,
    ) -> Arc<Self> {
        let started_at_s = clock.now_ms() / 1000;
        Arc::new(Self {
            data_dir,
            clock,
            started_at_s,
            has_box_helper,
            native_features,
            settings: OnceLock::new(),
            commands: OnceLock::new(),
            proxy_resolver: OnceLock::new(),
            external,
            search,
            user_agent,
            closing: AtomicBool::new(false),
            has_home_notices: AtomicBool::new(false),
            fixture: Mutex::new(None),
            state: Mutex::new(StoreState::default()),
            state_loaded: AtomicBool::new(false),
            catalog: Mutex::new(None),
            listings: Mutex::new(BTreeMap::new()),
            source_files: Mutex::new(None),
            draft: Mutex::new(None),
            status_line: Mutex::new(String::new()),
            downloading: Mutex::new(BTreeSet::new()),
            listing_fetches_this_visit: Mutex::new(0),
            icon_paths: Mutex::new(BTreeMap::new()),
            icon_fetch_attempted: Mutex::new(BTreeSet::new()),
            held_updates: Mutex::new(BTreeMap::new()),
            queue: Mutex::new(WorkerQueue::default()),
            wake: Condvar::new(),
        })
    }

    /// Attaches `SettingsService` once core startup has constructed it.
    pub fn attach_settings(&self, settings: Weak<SettingsService>) {
        let _ = self.settings.set(settings);
    }

    /// Attaches `CommandsPlugin` so `store.check` visibility tracks installed store plugins.
    pub fn attach_commands(&self, commands: Weak<crate::plugins::commands::CommandsPlugin>) {
        let hook_cmds = commands.clone();
        self.external.set_store_presence_hook(Arc::new(move |has| {
            if let Some(cmds) = hook_cmds.upgrade() {
                cmds.set_store_has_installed(has);
            }
        }));
        let _ = self.commands.set(commands);
        self.sync_store_check_command();
    }

    fn sync_store_check_command(&self) {
        if let Some(commands) = self.commands.get().and_then(Weak::upgrade) {
            commands.set_store_has_installed(self.external.has_store_plugins());
        }
    }

    /// Attaches the `[network] proxy` resolver once core startup has constructed cloud services.
    pub fn attach_proxy_resolver(&self, resolver: crate::plugins::external::ProxyResolver) {
        let _ = self.proxy_resolver.set(resolver);
    }

    pub(super) fn proxy_for(
        &self,
        origins: Option<&crate::cloud::origin::CloudOrigins>,
        api: bool,
    ) -> ProxyChoice {
        let host = origins.map_or("", |o| {
            if api {
                o.api.host.as_str()
            } else {
                o.store.host.as_str()
            }
        });
        if let Some(resolver) = self.proxy_resolver.get() {
            return resolver(host);
        }
        let setting = self
            .settings
            .get()
            .and_then(Weak::upgrade)
            .and_then(|s| {
                s.snapshot()
                    .section("network")
                    .and_then(|t| t.get("proxy"))
                    .and_then(crate::settings::Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let parsed = flash_http::parse_network_proxy_setting(&setting).unwrap_or_default();
        flash_http::resolve_proxy_choice(&parsed, None, host)
    }

    /// Starts the worker if at least one store plugin is installed at startup; otherwise does
    /// nothing (zero thread, zero disk reads).
    pub fn start_if_installed(self: &Arc<Self>) {
        if !self.external.has_store_plugins() {
            return;
        }
        self.ensure_state_loaded();
        let _ = self.hydrate_icons(None);
        sweep_staging(&self.data_dir);
        self.deliver_pending_revoked_notifications();
        self.enqueue(StoreCommand::Wake);
    }

    /// Loads `<data>/store/state.json` lazily once.
    pub fn ensure_state_loaded(&self) {
        if self.state_loaded.load(Ordering::Acquire) {
            return;
        }
        let loaded = load_state(&self.data_dir);
        let has_notices = !loaded.home_notices().is_empty();
        let revoked = loaded.revoked_ids.clone();
        *lock(&self.state) = loaded;
        self.state_loaded.store(true, Ordering::Release);
        self.has_home_notices.store(has_notices, Ordering::Release);
        if !revoked.is_empty() {
            self.external.set_store_revoked(revoked);
        }
    }

    /// Queues a command and starts the `flash.store` thread if it is not running.
    pub fn enqueue(self: &Arc<Self>, cmd: StoreCommand) {
        if self.closing.load(Ordering::Acquire) {
            return;
        }
        let mut q = lock(&self.queue);
        q.tasks.push_back(cmd);
        if !q.running {
            q.running = true;
            let rt = Arc::clone(self);
            match thread::Builder::new()
                .name("flash.store".to_owned())
                .spawn(move || rt.worker_loop())
            {
                Ok(handle) => q.handle = Some(handle),
                Err(_) => q.running = false,
            }
        }
        self.wake.notify_one();
    }

    /// Drops RAM-only catalog and source bytes when leaving Store scopes or hiding the panel.
    pub fn drop_ram_caches(&self) {
        *lock(&self.catalog) = None;
        *lock(&self.source_files) = None;
        *lock(&self.listing_fetches_this_visit) = 0;
        lock(&self.icon_fetch_attempted).clear();
    }

    /// Stops the `flash.store` thread with a bounded wait.
    pub fn stop(&self) {
        self.closing.store(true, Ordering::Release);
        let handle = {
            let mut q = lock(&self.queue);
            q.tasks.clear();
            q.tasks.push_back(StoreCommand::Close);
            self.wake.notify_all();
            q.handle.take()
        };
        if let Some(handle) = handle {
            let deadline = Instant::now() + WORKER_STOP_WAIT;
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    /// Returns whether the `flash.store` thread is currently alive (used by idle-cost tests).
    #[must_use]
    pub fn is_worker_running(&self) -> bool {
        lock(&self.queue).running
    }

    fn worker_loop(self: &Arc<Self>) {
        while let Some(cmd) = self.pop_or_wait() {
            self.handle_command(cmd);
        }
    }

    fn pop_or_wait(&self) -> Option<StoreCommand> {
        let mut q = lock(&self.queue);
        loop {
            if self.closing.load(Ordering::Acquire) {
                q.running = false;
                return None;
            }
            if let Some(cmd) = q.tasks.pop_front() {
                if matches!(cmd, StoreCommand::Close) {
                    q.running = false;
                    return None;
                }
                return Some(cmd);
            }
            let has_store = self.external.has_store_plugins();
            if !has_store {
                q.running = false;
                return None;
            }
            let now_s = self.clock.now_ms() / 1000;
            let action = {
                let st = lock(&self.state);
                next_check(&st, now_s, self.started_at_s, has_store, 0)
            };
            match action {
                ScheduleAction::Idle => {
                    q.running = false;
                    return None;
                }
                ScheduleAction::CheckNow => return Some(StoreCommand::Check { forced: false }),
                ScheduleAction::WaitUntil(target_s) => {
                    let wait_s = target_s.saturating_sub(now_s).max(1);
                    let wait = Duration::from_secs(u64::try_from(wait_s).unwrap_or(60));
                    q = self
                        .wake
                        .wait_timeout(q, wait)
                        .map_or_else(|e| e.into_inner().0, |(guard, _)| guard);
                }
            }
        }
    }

    fn handle_command(self: &Arc<Self>, cmd: StoreCommand) {
        match cmd {
            StoreCommand::Check { forced } => self.run_check(forced),
            StoreCommand::OpenScope => self.run_open_scope(),
            StoreCommand::InstallPlugin { id } => self.run_install(&id, InstallTrigger::User),
            StoreCommand::RemovePlugin { id } => self.run_remove(&id),
            StoreCommand::SetNative { id, enabled } => self.run_native_switch(&id, enabled),
            StoreCommand::DismissNotice { notice_id } => self.run_dismiss_notice(notice_id),
            StoreCommand::FetchSource { id } => self.run_fetch_source(&id),
            StoreCommand::FetchListing { id } => self.run_fetch_listing(&id),
            StoreCommand::FetchIcons { requests } => self.run_fetch_icons(requests),
            StoreCommand::UploadDraft { bearer_token } => self.upload_draft_now(&bearer_token),
            StoreCommand::RefreshSubmissions { bearer_token } => {
                self.refresh_submissions_now(&bearer_token);
            }
            StoreCommand::Wake | StoreCommand::Close => {}
        }
    }

    fn run_open_scope(self: &Arc<Self>) {
        self.ensure_state_loaded();
        let hydrated = self.rebuild_catalog_from_disk();
        let hydrated_installed = if lock(&self.catalog).is_none() {
            self.hydrate_icons(None).changed
        } else {
            false
        };
        if !hydrated.missing.is_empty() {
            self.enqueue(StoreCommand::FetchIcons {
                requests: hydrated.missing,
            });
        }
        let now_s = self.clock.now_ms() / 1000;
        let should_refresh = {
            let st = lock(&self.state);
            crate::store::schedule::needs_browse_refresh(&st, now_s)
        };
        if should_refresh {
            self.run_check(false);
        } else if hydrated.changed || hydrated_installed {
            self.emit_changed();
        }
    }

    fn run_check(self: &Arc<Self>, forced: bool) {
        self.ensure_state_loaded();
        let started = Instant::now();
        let now_s = self.clock.now_ms() / 1000;
        self.set_status("Checking the store\u{2026}");
        self.emit_changed();

        let (origins, dev_mode, dev_root, auto_update) = self.read_store_settings();
        let fixture = lock(&self.fixture).clone();
        let etag = if forced {
            None
        } else {
            lock(&self.state).etag.clone()
        };

        let proxy = self.proxy_for(origins.as_ref(), false);
        let fetched = fetch_index(
            fixture.as_ref(),
            origins.as_ref(),
            proxy,
            &self.user_agent,
            etag.as_deref(),
            &self.closing,
        );

        let roots = resolve_root_keys(fixture.as_ref(), origins.as_ref(), dev_mode, &dev_root);

        match fetched {
            Ok(IndexFetchResult::Unavailable) => {
                self.set_status("The store isn't available yet.");
                self.emit_changed();
            }
            Ok(IndexFetchResult::NotModified) => {
                let cached = fs::read(index_path(&self.data_dir)).ok();
                if let Some(bytes) = cached {
                    self.verify_and_apply_index(
                        &bytes,
                        None,
                        &roots,
                        now_s,
                        auto_update,
                        "304",
                        started,
                    );
                } else {
                    self.record_check_failure(now_s, "missing_cache", started);
                }
            }
            Ok(IndexFetchResult::Fetched { bytes, etag }) => {
                self.verify_and_apply_index(
                    &bytes,
                    etag,
                    &roots,
                    now_s,
                    auto_update,
                    "200",
                    started,
                );
            }
            Err(_) => {
                self.record_check_failure(now_s, "fetch_error", started);
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal helper applying verified index bytes and updating state"
    )]
    fn verify_and_apply_index(
        self: &Arc<Self>,
        raw_envelope: &[u8],
        new_etag: Option<String>,
        roots: &[[u8; 32]],
        now_s: i64,
        auto_update: bool,
        status_label: &str,
        started: Instant,
    ) {
        let current_trust = lock(&self.state).trust.clone();
        let verified = match verify(raw_envelope, roots, &current_trust, now_s) {
            Ok(ok) => ok,
            Err(reason) => {
                let ms = started.elapsed().as_millis();
                warn!(
                    target: "flash::store",
                    status = status_label,
                    bytes = raw_envelope.len(),
                    verify = %reason,
                    ms,
                    "store check rejected"
                );
                self.record_check_failure(now_s, "verify_rejected", started);
                return;
            }
        };

        let (verified_view, next_trust) = verified;
        if let Err(err) = write_index_file(&self.data_dir, raw_envelope) {
            warn!(target: "flash::store", kind = ?err.kind(), "store index write failed");
        }

        let bucket = if lock(&self.fixture).is_some() {
            0
        } else {
            lock(&self.state).ensure_rollout_bucket()
        };
        let local_ids = self.external.non_store_plugin_ids();
        let revoked_before = lock(&self.state).revoked_ids.clone();

        let catalog = match StoreCatalog::build_from_bytes(
            verified_view.index_bytes,
            current_os(),
            bucket,
            self.has_box_helper,
            &local_ids,
            &revoked_before,
        ) {
            Ok(cat) => Arc::new(cat),
            Err(reason) => {
                *lock(&self.status_line) = if reason == "unsupported index format" {
                    "Update Flash to see the newest store list".to_owned()
                } else {
                    "Can't reach the store. Showing what's built in.".to_owned()
                };
                self.emit_changed();
                return;
            }
        };

        let revoked_count = self.apply_kill_list(&catalog);
        {
            let mut st = lock(&self.state);
            st.trust = next_trust;
            if let Some(etag) = new_etag {
                st.etag = Some(etag);
            }
            st.checked_at_s = now_s;
            st.last_attempt_at_s = now_s;
            st.fetch_failures = 0;
            st.set_check_stale(false);
            let _ = save_state(&self.data_dir, &st);
            self.has_home_notices
                .store(!st.home_notices().is_empty(), Ordering::Release);
        }
        let entries = catalog.plugins.len();
        *lock(&self.catalog) = Some(Arc::clone(&catalog));
        let hydrated = self.hydrate_icons(Some(&catalog));
        if !hydrated.missing.is_empty() {
            self.enqueue(StoreCommand::FetchIcons {
                requests: hydrated.missing,
            });
        }
        *lock(&self.status_line) = String::new();

        let ms = started.elapsed().as_millis();
        info!(
            target: "flash::store",
            status = status_label,
            bytes = raw_envelope.len(),
            verify = "ok",
            entries,
            revoked_installed = revoked_count,
            ms,
            "store check"
        );

        self.deliver_pending_revoked_notifications();
        if auto_update {
            self.apply_auto_updates(&catalog);
        }
        self.emit_changed();
    }

    fn apply_kill_list(&self, catalog: &StoreCatalog) -> usize {
        let installed = installed_store_versions(&self.external.store_config_entries());
        let mut newly_revoked = Vec::new();
        for (id, (ver, _, _)) in &installed {
            if is_version_revoked(id, ver, &catalog.revoked) {
                let display_name = catalog
                    .find(id)
                    .map_or_else(|| id.clone(), |p| p.name.clone());
                newly_revoked.push((id.clone(), display_name));
            }
        }
        if newly_revoked.is_empty() {
            return 0;
        }
        // Persist revoked ids BEFORE stopping or deleting code so a crash never re-runs them.
        let updated_revoked = {
            let mut st = lock(&self.state);
            for (id, name) in &newly_revoked {
                st.revoked_ids.insert(id.clone());
                st.add_revoked_notice(id, name);
            }
            let _ = save_state(&self.data_dir, &st);
            self.has_home_notices
                .store(!st.home_notices().is_empty(), Ordering::Release);
            st.revoked_ids.clone()
        };
        self.external.set_store_revoked(updated_revoked);
        for (id, _) in &newly_revoked {
            delete_store_plugin_code(&self.data_dir, id);
        }
        newly_revoked.len()
    }

    fn deliver_pending_revoked_notifications(&self) {
        let event = {
            let mut st = lock(&self.state);
            let pending: Vec<(u64, String)> = st
                .notices
                .iter()
                .filter(|n| {
                    !n.dismissed && !n.notified && n.notice_kind() == Some(StoreNoticeKind::Revoked)
                })
                .map(|n| {
                    (
                        n.id,
                        n.plugin_name
                            .clone()
                            .or_else(|| n.plugin_id.clone())
                            .unwrap_or_else(|| "a store plugin".to_owned()),
                    )
                })
                .collect();
            if pending.is_empty() {
                return;
            }
            let notice_id = pending[0].0;
            let (title, body) = if pending.len() == 1 {
                (
                    format!("Flash turned off {}", pending[0].1),
                    "The store removed it for safety.".to_owned(),
                )
            } else {
                (
                    format!("Flash turned off {} store plugins", pending.len()),
                    "The store removed them for safety.".to_owned(),
                )
            };
            for notice in &mut st.notices {
                if notice.notice_kind() == Some(StoreNoticeKind::Revoked) && !notice.notified {
                    notice.notified = true;
                }
            }
            let _ = save_state(&self.data_dir, &st);
            StoreNoticeEvent {
                kind: StoreNoticeKind::Revoked,
                notice_id,
                title,
                body,
            }
        };
        self.search.post(Notice::StoreAlert(event));
    }

    fn apply_auto_updates(&self, catalog: &StoreCatalog) {
        let installed = self.installed_store_map();
        for (id, info) in &installed {
            if info.is_running {
                continue;
            }
            let Some(plugin) = catalog.find(id) else {
                continue;
            };
            if plugin.has_update(info)
                && !plugin.update_adds_rights(info)
                && !self.is_update_held(id, plugin.version_meta())
            {
                self.run_install(id, InstallTrigger::Automatic);
            }
        }
    }

    fn is_update_held(&self, id: &str, offered: &flash_types::store::IndexVersion) -> bool {
        lock(&self.held_updates)
            .get(id)
            .is_some_and(|(version, build)| *version == offered.version && *build == offered.build)
    }
}

fn write_index_file(data_dir: &Path, bytes: &[u8]) -> Result<(), std::io::Error> {
    let dir = store_dir(data_dir);
    fs::create_dir_all(&dir)?;
    let tmp = dir.join("index.tmp");
    let target = dir.join("index");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &target)?;
    Ok(())
}
