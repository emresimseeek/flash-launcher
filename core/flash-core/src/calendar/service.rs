//! Calendar service coordinator and lazy `flash.calendar` worker thread.
//!
//! Zero background polling timers: the worker starts only on an explicit command (panel shown
//! past gap, My Schedule open past gap, Refresh, connect/remove/set) and exits 30 seconds after
//! its queue empties.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwap;
use flash_store::{CalendarAccountRow, CalendarEventRow, CalendarSourceRow, WriteOp};

use crate::clock::CoreClock;
use crate::cloud::HostServices;
use crate::cloud::gated_host::GatedHost;
use crate::error::Error;
use crate::oauth::OAuthService;
use crate::plugins::calculator::zones::{Zone, zone_by_id};
use crate::sync::lock;
use crate::writer::WriterHandle;

use super::model::{
    CALDAV_PASSWORD_BYTES, CALENDAR_ACCOUNTS_MAX, CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN,
    CALENDAR_NOTICE_OPEN_SETTINGS, CALENDAR_SCOPE_REFRESH_GAP_S, CALENDAR_SHOW_REFRESH_GAP_S,
    CalendarAccount, CalendarAccountState, CalendarProvider, CalendarReason, CalendarSnapshot,
    CalendarSource, DEFAULT_UPCOMING_MINUTES, is_valid_email,
};
use super::pages::CalendarPages;
use super::window::{
    account_row_to_public, build_snapshot_from_rows, compute_sync_window, source_row_to_public,
};
use super::worker_thread::{WorkerThread, join_worker};
use super::write_types::CalendarWriteJob;

/// Callback invoked when calendar accounts, calendars, or cached events change.
pub type CalendarChangeCallback = Arc<dyn Fn(u32, bool) + Send + Sync>;
/// Callback invoked to emit a [`crate::notice::Notice`] for native calendar pages/messages.
pub(crate) type CalendarNoticeCallback = Arc<dyn Fn(crate::notice::Notice) + Send + Sync>;

pub(super) enum WorkerCmd {
    SyncAll,
    LoadAccountsOnly,
    ConnectOAuth {
        account_id: i64,
        provider: CalendarProvider,
    },
    ConnectIcloud {
        account_id: i64,
        user: String,
        password: String,
    },
    OAuthProgress {
        account_id: i64,
    },
    RemoveAccount {
        account_id: i64,
    },
    SetCalendarFlags {
        account_id: u64,
        calendar_id: u64,
        flags: u32,
    },
    Write(CalendarWriteJob),
    DisableClearEvents,
    Close,
}

pub(super) struct MutableState {
    pub(super) loaded_from_disk: bool,
    pub(super) accounts: Vec<CalendarAccountRow>,
    pub(super) persisted_accounts: HashSet<i64>,
    pub(super) next_account_id: i64,
    pub(super) sources: Vec<CalendarSourceRow>,
    pub(super) next_source_id: i64,
    pub(super) events: Vec<CalendarEventRow>,
    pub(super) authorize_urls: HashMap<i64, String>,
    pub(super) source_video_support: HashMap<i64, bool>,
    pub(super) fixture_source: Option<PathBuf>,
    pub(super) local_tz_id: Option<String>,
    pub(super) hour_12: bool,
    pub(super) upcoming_minutes: i64,
    pub(super) developer_mode: bool,
    pub(super) worker_tx: Option<Sender<WorkerCmd>>,
    pub(super) worker_thread: Option<WorkerThread>,
    pub(super) worker_gen: u64,
}

impl MutableState {
    fn new() -> Self {
        Self {
            loaded_from_disk: false,
            accounts: Vec::new(),
            persisted_accounts: HashSet::new(),
            next_account_id: 1,
            sources: Vec::new(),
            next_source_id: 1,
            events: Vec::new(),
            authorize_urls: HashMap::new(),
            source_video_support: HashMap::new(),
            fixture_source: None,
            local_tz_id: None,
            hour_12: false,
            upcoming_minutes: DEFAULT_UPCOMING_MINUTES,
            developer_mode: false,
            worker_tx: None,
            worker_thread: None,
            worker_gen: 0,
        }
    }
}

/// Core calendar service owning the RAM snapshot, accounts/sources cache, and lazy worker.
pub struct CalendarService {
    pub(super) db_dir: PathBuf,
    clock: Arc<CoreClock>,
    writer: OnceLock<WriterHandle>,
    pub(super) host: Option<Arc<dyn HostServices>>,
    /// The gate `host` goes through, kept so shutdown can close it.
    host_gate: Option<Arc<GatedHost>>,
    oauth: OnceLock<Arc<OAuthService>>,
    on_change: Mutex<Option<CalendarChangeCallback>>,
    pub(super) on_notice: Mutex<Option<CalendarNoticeCallback>>,
    pub(super) pages: CalendarPages,
    write_seq: AtomicU64,
    enabled: AtomicBool,
    closing: AtomicBool,
    last_sync_s: AtomicI64,
    has_any_account: AtomicBool,
    pub(super) worker_live_count: AtomicUsize,
    pub(super) worker_spawn_count: AtomicUsize,
    snapshot: ArcSwap<CalendarSnapshot>,
    public_accounts: ArcSwap<Vec<CalendarAccount>>,
    public_sources: ArcSwap<Vec<CalendarSource>>,
    pub(super) state: Mutex<MutableState>,
}

impl CalendarService {
    /// Creates a new [`CalendarService`] without starting any thread or touching the database.
    #[must_use]
    pub fn new(
        db_dir: PathBuf,
        clock: Arc<CoreClock>,
        host: Option<Arc<dyn HostServices>>,
    ) -> Arc<Self> {
        let host_gate = host.map(|h| Arc::new(GatedHost::new(h)));
        Arc::new(Self {
            db_dir,
            clock,
            writer: OnceLock::new(),
            host: host_gate.clone().map(|gate| gate as Arc<dyn HostServices>),
            host_gate,
            oauth: OnceLock::new(),
            on_change: Mutex::new(None),
            on_notice: Mutex::new(None),
            pages: CalendarPages::new(),
            write_seq: AtomicU64::new(1),
            enabled: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            last_sync_s: AtomicI64::new(0),
            has_any_account: AtomicBool::new(false),
            worker_live_count: AtomicUsize::new(0),
            worker_spawn_count: AtomicUsize::new(0),
            snapshot: ArcSwap::from_pointee(CalendarSnapshot::default()),
            public_accounts: ArcSwap::from_pointee(Vec::new()),
            public_sources: ArcSwap::from_pointee(Vec::new()),
            state: Mutex::new(MutableState::new()),
        })
    }

    /// Attaches the core writer handle during startup.
    pub(crate) fn attach_writer(&self, writer: WriterHandle) {
        let _ = self.writer.set(writer);
    }

    /// Attaches the shared OAuth service during startup.
    pub(crate) fn attach_oauth(&self, oauth: Arc<OAuthService>) {
        let _ = self.oauth.set(oauth);
    }

    pub(super) fn send_write(&self, op: WriteOp) {
        if let Some(w) = self.writer.get() {
            w.send(op);
        }
    }

    pub(super) fn oauth_service(&self) -> Option<&Arc<OAuthService>> {
        self.oauth.get()
    }

    /// Registers the event callback invoked as `(calendar_change_notices, results_stale)`.
    pub fn set_on_change(&self, cb: CalendarChangeCallback) {
        *lock(&self.on_change) = Some(cb);
    }

    /// Registers the notice callback used for native `native.calendar` page and status events.
    pub(crate) fn set_on_notice(&self, cb: CalendarNoticeCallback) {
        *lock(&self.on_notice) = Some(cb);
    }

    pub(super) fn next_write_seq(&self) -> u64 {
        self.write_seq.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn enqueue_write(self: &Arc<Self>, job: CalendarWriteJob) {
        self.enqueue(WorkerCmd::Write(job));
    }

    /// Validates and queues a plugin-originated event create (`ctx.calendar.create`).
    /// Resolves the default writable calendar when `draft.calendar_id == 0`.
    pub(crate) fn queue_plugin_create(
        self: &Arc<Self>,
        mut draft: super::write_types::EventDraft,
    ) -> Result<(), Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        let calendars = self.calendars(0);
        if draft.calendar_id == 0 {
            let target = calendars
                .iter()
                .find(|c| c.writable && (c.flags & CALENDAR_FLAG_DEFAULT) != 0)
                .or_else(|| calendars.iter().find(|c| c.writable && c.is_primary))
                .or_else(|| calendars.iter().find(|c| c.writable))
                .ok_or(Error::NotFound {
                    what: "writable calendar",
                })?;
            draft.calendar_id = target.calendar_id;
        } else {
            let cal = calendars
                .iter()
                .find(|c| c.calendar_id == draft.calendar_id)
                .ok_or(Error::NotFound { what: "calendar" })?;
            if !cal.writable {
                return Err(Error::InvalidArgument {
                    what: "calendar is read-only",
                });
            }
        }
        self.enqueue_write(CalendarWriteJob::Create { page_no: 0, draft });
        Ok(())
    }

    /// Returns whether `[calendar] enabled` is currently true.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Returns whether core shutdown has started.
    #[must_use]
    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    /// Returns the lock-free RAM snapshot of visible events.
    #[must_use]
    pub fn snapshot(&self) -> Arc<CalendarSnapshot> {
        self.snapshot.load_full()
    }

    /// Returns the lock-free published account list (safe on UI thread and inside callbacks).
    #[must_use]
    pub fn accounts(&self) -> Arc<Vec<CalendarAccount>> {
        self.public_accounts.load_full()
    }

    /// Returns the lock-free published calendar source list filtered by `account_id` (`0` = all).
    #[must_use]
    pub fn calendars(&self, account_id: u64) -> Vec<CalendarSource> {
        if !self.is_enabled() {
            return Vec::new();
        }
        let all = self.public_sources.load();
        if account_id == 0 {
            (**all).clone()
        } else {
            all.iter()
                .filter(|c| c.account_id == account_id)
                .cloned()
                .collect()
        }
    }

    /// Returns the current configured `upcoming_minutes` value.
    #[must_use]
    pub fn upcoming_minutes(&self) -> i64 {
        lock(&self.state).upcoming_minutes
    }

    /// Updates locale time zone and hour-cycle formatting preferences.
    pub fn set_locale(&self, tz_id: Option<String>, hour_12: bool) {
        let mut st = lock(&self.state);
        st.local_tz_id = tz_id;
        st.hour_12 = hour_12;
        drop(st);
        if self.is_enabled() {
            let zone = self.current_zone();
            self.rebuild_snapshot_only(zone.as_ref());
        }
    }

    /// Returns `(current_zone, hour_12)` from cached locale settings.
    #[must_use]
    pub(crate) fn locale_parts(&self) -> (Option<Zone>, bool) {
        let st = lock(&self.state);
        let zone = st.local_tz_id.as_deref().and_then(zone_by_id);
        (zone, st.hour_12)
    }

    /// Returns the current local [`Zone`], if configured.
    #[must_use]
    pub(crate) fn current_zone(&self) -> Option<Zone> {
        lock(&self.state)
            .local_tz_id
            .as_deref()
            .and_then(zone_by_id)
    }

    /// Returns the current core clock Unix timestamp in seconds.
    #[must_use]
    pub fn now_secs(&self) -> i64 {
        self.clock.now_ms().div_euclid(1_000)
    }

    /// Returns current worker thread diagnostics `(live_threads, total_spawns)` for idle tests.
    #[must_use]
    pub fn worker_stats(&self) -> (usize, usize) {
        (
            self.worker_live_count.load(Ordering::Acquire),
            self.worker_spawn_count.load(Ordering::Acquire),
        )
    }

    /// Updates `[core] developer_mode` for OAuth grants created by the calendar worker.
    pub fn set_developer_mode(&self, on: bool) {
        lock(&self.state).developer_mode = on;
    }

    /// Updates `[calendar]` settings (`enabled`, `upcoming_minutes`) and optionally `developer_mode`.
    ///
    /// When turning on with no accounts connected, posts `CALENDAR_NOTICE_OPEN_SETTINGS` once.
    /// When turning off, drops all cached events while keeping accounts and secrets intact.
    pub fn apply_settings(
        self: &Arc<Self>,
        enabled: bool,
        upcoming_minutes: i64,
        developer_mode: Option<bool>,
        from_start: bool,
    ) {
        let prev = self.enabled.swap(enabled, Ordering::AcqRel);
        {
            let mut st = lock(&self.state);
            st.upcoming_minutes = upcoming_minutes;
            if let Some(dev) = developer_mode {
                st.developer_mode = dev;
            }
        }
        if enabled && !prev {
            if from_start {
                self.load_state_from_disk(true);
            } else {
                self.load_state_from_disk(true);
                let notices = if self.has_any_account.load(Ordering::Acquire) {
                    0
                } else {
                    CALENDAR_NOTICE_OPEN_SETTINGS
                };
                self.publish_and_notify(notices, true);
                if self.has_any_account.load(Ordering::Acquire) {
                    self.enqueue(WorkerCmd::SyncAll);
                }
            }
        } else if !enabled && prev {
            self.snapshot.store(Arc::new(CalendarSnapshot::default()));
            self.public_sources.store(Arc::new(Vec::new()));
            self.last_sync_s.store(0, Ordering::Release);
            self.enqueue(WorkerCmd::DisableClearEvents);
            self.publish_and_notify(0, true);
        } else if enabled {
            self.publish_and_notify(0, true);
        }
    }

    /// App event: panel finished showing its first frame (called off the UI thread).
    ///
    /// Never blocks on I/O: performs an atomic check and queues a sync only when Calendar is on,
    /// at least one account exists, and the last sync is older than 120 s or on an earlier day.
    pub fn panel_shown(self: &Arc<Self>) {
        if !self.is_enabled() || self.is_closing() || !self.has_any_account.load(Ordering::Acquire)
        {
            return;
        }
        let now_s = self.now_secs();
        let last = self.last_sync_s.load(Ordering::Acquire);
        let date_changed = self.local_date_changed(now_s);
        if date_changed || last == 0 || now_s.saturating_sub(last) >= CALENDAR_SHOW_REFRESH_GAP_S {
            self.enqueue(WorkerCmd::SyncAll);
        }
    }

    /// App event: My Schedule scope opened (or Calendar window opened).
    pub fn scope_opened(self: &Arc<Self>) {
        if !self.is_enabled() || self.is_closing() || !self.has_any_account.load(Ordering::Acquire)
        {
            return;
        }
        let now_s = self.now_secs();
        let last = self.last_sync_s.load(Ordering::Acquire);
        let date_changed = self.local_date_changed(now_s);
        if date_changed || last == 0 || now_s.saturating_sub(last) >= CALENDAR_SCOPE_REFRESH_GAP_S {
            self.enqueue(WorkerCmd::SyncAll);
        }
    }

    /// Queues an unconditional refresh when Calendar is on, or loads account rows only (no
    /// secrets, no network) when Calendar is off so Settings > Calendar can list connected accounts.
    pub fn refresh(self: &Arc<Self>) {
        if self.is_closing() {
            return;
        }
        if self.is_enabled() {
            self.enqueue(WorkerCmd::SyncAll);
        } else {
            self.enqueue(WorkerCmd::LoadAccountsOnly);
        }
    }

    /// Validates arguments and queues adding a Google or iCloud account.
    pub fn add_account(
        self: &Arc<Self>,
        provider: CalendarProvider,
        user: Option<&str>,
        password: Option<&str>,
    ) -> Result<(), Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        let (clean_user, clean_pass) = match provider {
            CalendarProvider::Google => {
                if user.is_some() || password.is_some() {
                    return Err(Error::InvalidArgument {
                        what: "oauth account takes no credentials",
                    });
                }
                (String::new(), String::new())
            }
            CalendarProvider::Microsoft => {
                return Err(Error::InvalidArgument {
                    what: "unsupported calendar provider",
                });
            }
            CalendarProvider::Icloud => {
                let u = user.map_or("", str::trim);
                let p = password.unwrap_or("");
                if !is_valid_email(u) {
                    return Err(Error::InvalidArgument {
                        what: "icloud email",
                    });
                }
                if p.is_empty()
                    || p.len() > CALDAV_PASSWORD_BYTES
                    || !p.bytes().all(|b| (0x21..=0x7E).contains(&b))
                {
                    return Err(Error::InvalidArgument {
                        what: "icloud password",
                    });
                }
                (u.to_owned(), p.to_owned())
            }
        };

        let account_id = {
            let mut st = lock(&self.state);
            let active_count = st.accounts.iter().filter(|a| !a.removing).count();
            if active_count >= CALENDAR_ACCOUNTS_MAX {
                return Err(Error::InvalidArgument {
                    what: "At most 10 calendar accounts",
                });
            }
            let id = st.next_account_id;
            st.next_account_id = st.next_account_id.saturating_add(1);
            let initial_state = match provider {
                CalendarProvider::Google | CalendarProvider::Microsoft => {
                    CalendarAccountState::Authorizing
                }
                CalendarProvider::Icloud => CalendarAccountState::Checking,
            };
            let row = CalendarAccountRow {
                id,
                provider: provider as u32,
                address: clean_user.clone(),
                grant_id: String::new(),
                principal: String::new(),
                home_url: String::new(),
                state: initial_state as u32,
                reason: CalendarReason::None as u32,
                host_status: 0,
                synced_at: 0,
                created_at: self.now_secs(),
                removing: false,
            };
            st.accounts.push(row);
            id
        };
        self.sync_public_accounts();
        self.publish_and_notify(0, false);

        match provider {
            CalendarProvider::Google | CalendarProvider::Microsoft => {
                self.enqueue(WorkerCmd::ConnectOAuth {
                    account_id,
                    provider,
                });
            }
            CalendarProvider::Icloud => {
                self.enqueue(WorkerCmd::ConnectIcloud {
                    account_id,
                    user: clean_user,
                    password: clean_pass,
                });
            }
        }
        Ok(())
    }

    /// Queues crash-safe removal of `account_id` (works whether Calendar is on or off).
    pub fn remove_account(self: &Arc<Self>, account_id: u64) -> Result<(), Error> {
        let id = i64::try_from(account_id).map_err(|_| Error::NotFound {
            what: "calendar account",
        })?;
        let found = {
            let mut st = lock(&self.state);
            if let Some(acc) = st.accounts.iter_mut().find(|a| a.id == id && !a.removing) {
                acc.removing = true;
                st.sources.retain(|s| s.account_id != id);
                let remaining_src: std::collections::HashSet<i64> =
                    st.sources.iter().map(|s| s.id).collect();
                st.events.retain(|e| remaining_src.contains(&e.source_id));
                st.authorize_urls.remove(&id);
                true
            } else {
                false
            }
        };
        if !found {
            return Err(Error::NotFound {
                what: "calendar account",
            });
        }
        if let Some(writer) = self.writer.get() {
            writer.send(WriteOp::CalendarAccountMarkRemoving { id });
        }
        let zone = self.current_zone();
        self.rebuild_snapshot_and_publish(zone.as_ref());
        self.enqueue(WorkerCmd::RemoveAccount { account_id: id });
        Ok(())
    }

    /// Updates visibility and default-target flags (`CALENDAR_FLAG_SHOWN`,
    /// `CALENDAR_FLAG_DEFAULT`) for one calendar. Setting `DEFAULT` on a non-writable calendar is
    /// rejected with `InvalidArgument`.
    pub fn set_calendar_flags(
        self: &Arc<Self>,
        account_id: u64,
        calendar_id: u64,
        flags: u32,
    ) -> Result<(), Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        let allowed = CALENDAR_FLAG_SHOWN | CALENDAR_FLAG_DEFAULT;
        if (flags & !allowed) != 0 {
            return Err(Error::InvalidArgument {
                what: "calendar flags",
            });
        }
        let acc_i64 =
            i64::try_from(account_id).map_err(|_| Error::NotFound { what: "calendar" })?;
        let cal_i64 =
            i64::try_from(calendar_id).map_err(|_| Error::NotFound { what: "calendar" })?;
        let writable = {
            let st = lock(&self.state);
            st.sources
                .iter()
                .find(|s| s.id == cal_i64 && s.account_id == acc_i64)
                .map(|s| s.writable)
        };
        let Some(is_writable) = writable else {
            return Err(Error::NotFound { what: "calendar" });
        };
        if (flags & CALENDAR_FLAG_DEFAULT) != 0 && !is_writable {
            return Err(Error::InvalidArgument {
                what: "default calendar must be writable",
            });
        }
        self.enqueue(WorkerCmd::SetCalendarFlags {
            account_id,
            calendar_id,
            flags,
        });
        Ok(())
    }

    /// Routes an `OAuthService` progress update for `native:calendar:<account_id>`.
    pub fn on_oauth_progress(self: &Arc<Self>, account_id: i64) {
        if !self.is_closing() {
            self.enqueue(WorkerCmd::OAuthProgress { account_id });
        }
    }

    /// Test hook: overrides provider transports with an offline fixture folder (empty clears).
    pub fn set_source_override(&self, folder: Option<PathBuf>) {
        lock(&self.state).fixture_source = folder;
    }

    /// Signals shutdown; the worker starts no new task, and the task it is running gets a bounded
    /// wait so a request stuck on the network never holds up quitting. Host calls keep working
    /// during that wait, and the gate closes after it, so a task that outlives the wait can no
    /// longer reach the app's callbacks.
    pub fn shutdown(&self) {
        self.closing.store(true, Ordering::Release);
        let (tx, worker) = {
            let mut st = lock(&self.state);
            (st.worker_tx.take(), st.worker_thread.take())
        };
        if let Some(tx) = tx {
            let _ = tx.send(WorkerCmd::Close);
        }
        if let Some(worker) = worker {
            join_worker(worker);
        }
        if let Some(gate) = &self.host_gate {
            gate.close_and_drain();
        }
    }

    pub(super) fn handle_worker_cmd(&self, cmd: WorkerCmd) -> bool {
        match cmd {
            WorkerCmd::Close => return false,
            WorkerCmd::LoadAccountsOnly => {
                self.load_state_from_disk(false);
                self.publish_and_notify(0, false);
            }
            WorkerCmd::SyncAll => {
                if !lock(&self.state).loaded_from_disk {
                    self.load_state_from_disk(true);
                }
                self.worker_sync_all();
            }
            WorkerCmd::ConnectOAuth {
                account_id,
                provider,
            } => {
                self.worker_connect_oauth(account_id, provider);
            }
            WorkerCmd::ConnectIcloud {
                account_id,
                user,
                password,
            } => {
                self.worker_connect_icloud(account_id, user, &password);
            }
            WorkerCmd::OAuthProgress { account_id } => {
                self.worker_handle_oauth_progress(account_id);
            }
            WorkerCmd::RemoveAccount { account_id } => {
                if let Some(acc) = self.account_row(account_id) {
                    self.finish_one_removal(&acc);
                }
            }
            WorkerCmd::SetCalendarFlags {
                account_id,
                calendar_id,
                flags,
            } => {
                self.update_source_flags_work(account_id, calendar_id, flags);
            }
            WorkerCmd::Write(job) => {
                self.handle_write_job(job);
            }
            WorkerCmd::DisableClearEvents => {
                {
                    let mut st = lock(&self.state);
                    st.events.clear();
                    for s in &mut st.sources {
                        s.ctag.clear();
                        s.sync_token.clear();
                        s.synced_at = 0;
                        s.window_start.clear();
                    }
                }
                self.send_write(WriteOp::CalendarClearAllEvents);
                return false;
            }
        }
        true
    }

    fn local_date_changed(&self, now_s: i64) -> bool {
        let snap = self.snapshot.load();
        if snap.window_start.is_empty() {
            return true;
        }
        let zone = self.current_zone();
        let win = compute_sync_window(now_s, zone.as_ref());
        snap.window_start != win.start_date_ymd
    }

    pub(super) fn developer_mode(&self) -> bool {
        lock(&self.state).developer_mode
    }

    #[cfg(test)]
    pub(super) fn last_sync_secs(&self) -> i64 {
        self.last_sync_s.load(Ordering::Acquire)
    }

    pub(super) fn has_fixture_source(&self) -> bool {
        lock(&self.state).fixture_source.is_some()
    }

    pub(super) fn fixture_source_dir(&self) -> Option<PathBuf> {
        lock(&self.state).fixture_source.clone()
    }

    pub(super) fn replace_loaded_state(
        &self,
        accounts: Vec<CalendarAccountRow>,
        next_acc: i64,
        sources: Vec<CalendarSourceRow>,
        next_src: i64,
        events: Vec<CalendarEventRow>,
    ) {
        let zone = self.current_zone();
        {
            let mut st = lock(&self.state);
            st.loaded_from_disk = true;
            st.persisted_accounts = accounts.iter().map(|a| a.id).collect();
            st.accounts = accounts;
            st.next_account_id = st.next_account_id.max(next_acc);
            st.sources = sources;
            st.next_source_id = st.next_source_id.max(next_src);
            st.events = events;
        }
        self.sync_public_accounts();
        if self.is_enabled() {
            self.rebuild_snapshot_only(zone.as_ref());
        }
    }

    pub(super) fn removing_accounts(&self) -> Vec<CalendarAccountRow> {
        lock(&self.state)
            .accounts
            .iter()
            .filter(|a| a.removing)
            .cloned()
            .collect()
    }

    pub(super) fn active_account_rows(&self) -> Vec<CalendarAccountRow> {
        lock(&self.state)
            .accounts
            .iter()
            .filter(|a| !a.removing)
            .cloned()
            .collect()
    }

    pub(super) fn account_row(&self, id: i64) -> Option<CalendarAccountRow> {
        lock(&self.state)
            .accounts
            .iter()
            .find(|a| a.id == id)
            .cloned()
    }

    pub(super) fn drop_account_in_memory(&self, id: i64) {
        let mut st = lock(&self.state);
        st.accounts.retain(|a| a.id != id);
        st.persisted_accounts.remove(&id);
        let removed_sources: HashSet<i64> = st
            .sources
            .iter()
            .filter(|s| s.account_id == id)
            .map(|s| s.id)
            .collect();
        st.sources.retain(|s| s.account_id != id);
        if !removed_sources.is_empty() {
            st.events
                .retain(|e| !removed_sources.contains(&e.source_id));
        }
        st.authorize_urls.remove(&id);
        drop(st);
        self.sync_public_accounts();
    }

    pub(super) fn set_authorize_url(&self, account_id: i64, url: String) {
        let mut st = lock(&self.state);
        if url.is_empty() {
            st.authorize_urls.remove(&account_id);
        } else {
            st.authorize_urls.insert(account_id, url);
        }
    }

    pub(super) fn sync_public_accounts(&self) {
        let (accs, srcs) = {
            let st = lock(&self.state);
            let accs: Vec<CalendarAccount> = st
                .accounts
                .iter()
                .filter(|a| !a.removing)
                .map(|a| {
                    let url = st.authorize_urls.get(&a.id).cloned().unwrap_or_default();
                    account_row_to_public(a, url)
                })
                .collect();
            let mut srcs: Vec<CalendarSource> =
                st.sources.iter().map(source_row_to_public).collect();
            srcs.sort_by_key(|s| (s.account_id, !s.is_primary, s.calendar_id));
            (accs, srcs)
        };
        self.has_any_account
            .store(!accs.is_empty(), Ordering::Release);
        self.public_accounts.store(Arc::new(accs));
        self.public_sources.store(Arc::new(srcs));
    }

    fn rebuild_snapshot_only(&self, zone: Option<&Zone>) {
        let snap = {
            let st = lock(&self.state);
            build_snapshot_from_rows(&st.accounts, &st.sources, &st.events, zone)
        };
        self.last_sync_s
            .store(snap.oldest_sync_s, Ordering::Release);
        self.snapshot.store(Arc::new(snap));
    }

    pub(super) fn rebuild_snapshot_and_publish(&self, zone: Option<&Zone>) {
        self.sync_public_accounts();
        self.rebuild_snapshot_only(zone);
        self.publish_and_notify(0, true);
    }

    pub(super) fn publish_and_notify(&self, notices: u32, results_stale: bool) {
        if self.is_closing() {
            return;
        }
        let cb = lock(&self.on_change).clone();
        if let Some(cb) = cb {
            cb(notices, results_stale);
        }
    }
}
