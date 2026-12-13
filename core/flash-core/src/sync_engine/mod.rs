//! Account sync engine running on the `flash.cloud` worker thread. Records are encrypted at rest on
//! Flash's servers by default, and when opt-in `[sync_e2ee] enabled = true` is configured, record
//! payloads are also encrypted client-side with ChaCha20-Poly1305 (per-item HKDF-SHA256 subkeys
//! from a Keychain-resident 256-bit Master Key) before upload.
//!
//! Nothing here logs item keys, record ids, names, keywords, texts, links, fragments, digests,
//! `account_ref`, conflict titles/previews, or response bodies.

pub mod api;
pub mod apply;
pub mod cycle;
pub mod e2ee;
#[cfg(test)]
mod e2ee_tests;
#[cfg(test)]
pub(crate) mod fake_api;
pub mod ids;
pub mod list_block;
pub mod notes;
mod push_pull;
#[cfg(test)]
mod tests;
pub mod values;
pub mod worker_glue;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

use arc_swap::ArcSwap;
use flash_store::WriteOp;
use flash_types::sync::ItemKind;
use flash_types::sync::limits::{ACCOUNT_BYTES, ACCOUNT_ITEMS};

use crate::clock::CoreClock;
use crate::dangling::Dangling;
use crate::devtools::random::RandomStream;
use crate::error::Error;
use crate::plugins::quicklinks::QuicklinksPlugin;
use crate::plugins::snippets::SnippetsPlugin;
use crate::search::Shared;
use crate::settings::{SettingsService, SyncSettings};
use crate::shortcuts::Shortcuts;
use crate::writer::WriterHandle;

/// Item-kind format version this build understands; bumped when a new item kind is added so older
/// cursors run one full resync for the new kind.
pub const SYNC_FORMAT_VERSION: u32 = 2;

/// Quiet window after the last local edit before pushing (coalesces bursts into one push).
pub const SYNC_PUSH_QUIET_S: i64 = 3;

/// Maximum wait after the first pending edit before pushing (steady typing still syncs).
pub const SYNC_PUSH_MAX_WAIT_S: i64 = 30;

/// Minimum seconds between launcher-open (`Shown`) pull nudges (15 minutes).
pub const SYNC_SHOWN_GAP_S: i64 = 900;

/// Minimum seconds between explicit `Sync Now` or `Conflicts` fetches.
pub const SYNC_NOW_MIN_GAP_S: i64 = 10;

/// Maximum preview characters for a conflict copy's snippet first line or setting fragment.
pub const CONFLICT_PREVIEW_CHARS: usize = 120;

/// Sync flag bit: `[sync] enabled` is true.
pub const SYNC_FLAG_ENABLED: u32 = 1;
/// Sync flag bit: `[sync] settings` is true.
pub const SYNC_FLAG_SETTINGS: u32 = 2;
/// Sync flag bit: `[sync] snippets` is true.
pub const SYNC_FLAG_SNIPPETS: u32 = 4;
/// Sync flag bit: `[sync] quicklinks` is true.
pub const SYNC_FLAG_QUICKLINKS: u32 = 8;
/// Sync flag bit: `[sync] plugins` is true.
pub const SYNC_FLAG_PLUGINS: u32 = 16;
/// Sync flag bit: conflict list has been fetched into RAM at least once this session.
pub const SYNC_FLAG_CONFLICTS_LOADED: u32 = 32;
/// Sync flag bit: opt-in client-side E2EE (`[sync_e2ee] enabled`) is active.
pub const SYNC_FLAG_E2EE: u32 = 64;

/// Lifecycle state of account sync (`FlashSyncState`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncState {
    /// Sync is disabled or signed out.
    #[default]
    Off = 0,
    /// Enabled and waiting for the next change or pull trigger.
    Idle = 1,
    /// Actively pushing or pulling on the cloud worker.
    Syncing = 2,
    /// Paused (for example storage full or rate limited).
    Paused = 3,
    /// Last sync attempt failed; will retry on the next trigger.
    Error = 4,
}

impl SyncState {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Off),
            1 => Some(Self::Idle),
            2 => Some(Self::Syncing),
            3 => Some(Self::Paused),
            4 => Some(Self::Error),
            _ => None,
        }
    }
}

/// Why sync is paused, stopped, or errored (`FlashSyncReason`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncReason {
    /// No error.
    #[default]
    None = 0,
    /// Server unreachable.
    Offline = 1,
    /// Proxy refused `CONNECT`.
    Proxy = 2,
    /// OS reports automatic proxy configuration only.
    ProxyAutoUnsupported = 3,
    /// TLS certificate was not trusted.
    Tls = 4,
    /// Unexpected server response or protocol error.
    Server = 5,
    /// Rate limited by the server (HTTP 429).
    RateLimited = 6,
    /// Account storage quota exceeded (HTTP 413 `sync_storage_full`).
    StorageFull = 7,
    /// Synced data was deleted from another device; sync turned off locally.
    GenerationChanged = 8,
    /// Signed in to a different account; sync turned off locally.
    AccountSwitched = 9,
    /// Session ended on the server.
    SessionEnded = 10,
    /// Keychain access failed or denied.
    SecretStore = 11,
    /// Synced data was deleted from this device.
    Erased = 12,
    /// Client-side E2EE is enabled or an encrypted record arrived, but the Recovery Key is missing
    /// or mismatched on this device.
    E2eeKeyMissing = 13,
}

impl SyncReason {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Offline),
            2 => Some(Self::Proxy),
            3 => Some(Self::ProxyAutoUnsupported),
            4 => Some(Self::Tls),
            5 => Some(Self::Server),
            6 => Some(Self::RateLimited),
            7 => Some(Self::StorageFull),
            8 => Some(Self::GenerationChanged),
            9 => Some(Self::AccountSwitched),
            10 => Some(Self::SessionEnded),
            11 => Some(Self::SecretStore),
            12 => Some(Self::Erased),
            13 => Some(Self::E2eeKeyMissing),
            _ => None,
        }
    }
}

/// Explicit sync request passed to `flash_sync_request`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncRequestKind {
    /// Launcher opened: pulls if last pull is older than `SYNC_SHOWN_GAP_S`.
    Shown = 1,
    /// User pressed Sync Now: runs a full cycle (rate-limited to `SYNC_NOW_MIN_GAP_S`).
    Now = 2,
    /// User opened Conflicting Items: fetches the conflict list into RAM.
    Conflicts = 3,
    /// User confirmed Delete Synced Data: calls `DELETE /v1/sync` and turns sync off.
    Erase = 4,
}

impl SyncRequestKind {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Self::Shown),
            2 => Some(Self::Now),
            3 => Some(Self::Conflicts),
            4 => Some(Self::Erase),
            _ => None,
        }
    }
}

/// Action on one conflict copy (`flash_sync_resolve_conflict`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncConflictAction {
    /// Pushes the conflict copy's value as the new head and deletes the copy.
    Restore = 1,
    /// Deletes the conflict copy from the server.
    Delete = 2,
}

impl SyncConflictAction {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Self::Restore),
            2 => Some(Self::Delete),
            _ => None,
        }
    }
}

/// Why a pulled item was held in `sync_held` instead of applied immediately.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldReason {
    /// References a snippet or quicklink record id that has not arrived yet.
    MissingRef = 1,
    /// Setting key unknown to this build.
    UnknownSetting = 2,
    /// Local validator refused the value.
    RejectedValue = 3,
    /// Local record cap reached.
    LocalCap = 4,
    /// Encrypted record arrived before the client-side E2EE Recovery Key was unlocked on this device.
    E2eeKeyMissing = 5,
}

/// Lock-free status snapshot exposed by `flash_sync_get`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSnapshot {
    /// Current sync lifecycle state.
    pub state: SyncState,
    /// Why sync is paused, stopped, or errored.
    pub reason: SyncReason,
    /// `SYNC_FLAG_*` bits.
    pub flags: u32,
    /// Last completed sync timestamp in Unix seconds, or 0.
    pub last_synced_at: i64,
    /// Live items plus conflict copies used on the server.
    pub items_used: u32,
    /// Per-account item quota.
    pub items_limit: u32,
    /// Stored bytes used on the server.
    pub bytes_used: u64,
    /// Per-account byte quota.
    pub bytes_limit: u64,
    /// Number of retained conflict copies on the server.
    pub conflicts_count: u32,
    /// Local items exceeding the per-item byte cap.
    pub too_large_count: u32,
    /// Remote items held locally until references or rules resolve.
    pub held_count: u32,
    /// Remote plugin or native-feature offers waiting in the Store.
    pub offered_count: u32,
    /// Local pending edits waiting to push.
    pub pending_count: u32,
    /// OS status number when `reason == SecretStore`, else 0.
    pub host_status: i32,
}

impl Default for SyncSnapshot {
    fn default() -> Self {
        Self {
            state: SyncState::Off,
            reason: SyncReason::None,
            flags: 0,
            last_synced_at: 0,
            items_used: 0,
            items_limit: ACCOUNT_ITEMS,
            bytes_used: 0,
            bytes_limit: ACCOUNT_BYTES,
            conflicts_count: 0,
            too_large_count: 0,
            held_count: 0,
            offered_count: 0,
            pending_count: 0,
            host_status: 0,
        }
    }
}

/// One retained conflict copy held in RAM while the Conflicting Items sheet is used.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncConflictEntry {
    /// Server-assigned conflict copy id.
    pub id: i64,
    /// Portable item key (`setting/...`, `snippet/...`, etc.).
    pub item_key: String,
    /// Category of the conflicting item.
    pub kind: ItemKind,
    /// Display title (setting key path, snippet/quicklink name, or plugin id).
    pub title: String,
    /// Display preview (fragment, snippet first line up to 120 chars, link, or `"Installed"`).
    pub preview: String,
    /// Effective change time of the losing version in Unix seconds.
    pub changed_at: i64,
    /// When the conflict occurred in Unix seconds.
    pub lost_at: i64,
    /// When the conflict copy expires in Unix seconds.
    pub kept_until: i64,
    /// Whether the current head is a deletion.
    pub current_deleted: bool,
    /// Raw JSON value text used when restoring this copy.
    pub raw_value: String,
}

impl fmt::Debug for SyncConflictEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncConflictEntry")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("title", &"***")
            .field("preview", &"***")
            .field("changed_at", &self.changed_at)
            .field("lost_at", &self.lost_at)
            .field("kept_until", &self.kept_until)
            .field("current_deleted", &self.current_deleted)
            .field("raw_value", &"***")
            .finish_non_exhaustive()
    }
}

/// Shared lock-free sync state read on the UI/caller threads and updated by the cloud worker.
pub struct SyncShared {
    snapshot: ArcSwap<SyncSnapshot>,
    conflicts: ArcSwap<Vec<SyncConflictEntry>>,
    enabled: AtomicBool,
    kind_mask: AtomicU32,
    last_pull_at: AtomicI64,
}

impl SyncShared {
    /// Creates initial shared state matching `settings`.
    #[must_use]
    pub(crate) fn new(settings: SyncSettings) -> Self {
        let snap = SyncSnapshot {
            flags: settings_to_flags(settings),
            ..SyncSnapshot::default()
        };
        Self {
            snapshot: ArcSwap::from_pointee(snap),
            conflicts: ArcSwap::from_pointee(Vec::new()),
            enabled: AtomicBool::new(settings.enabled),
            kind_mask: AtomicU32::new(settings_to_flags(settings)),
            last_pull_at: AtomicI64::new(0),
        }
    }

    /// Lock-free read of the current sync snapshot.
    #[must_use]
    pub fn snapshot(&self) -> Arc<SyncSnapshot> {
        self.snapshot.load_full()
    }

    /// Lock-free read of the RAM-only conflict list.
    #[must_use]
    pub fn conflicts(&self) -> Arc<Vec<SyncConflictEntry>> {
        self.conflicts.load_full()
    }

    /// Fast atomic check whether sync is enabled (single relaxed load when off).
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Fast atomic check whether `flag` (`SYNC_FLAG_SETTINGS`, etc.) is enabled while sync is on.
    #[must_use]
    pub fn is_kind_enabled(&self, flag: u32) -> bool {
        self.is_enabled() && (self.kind_mask.load(Ordering::Relaxed) & flag) != 0
    }

    /// Fast atomic check whether a launcher-open pull nudge is due.
    #[must_use]
    pub fn shown_pull_due(&self, now_s: i64) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let last = self.last_pull_at.load(Ordering::Relaxed);
        last == 0 || now_s.saturating_sub(last) >= SYNC_SHOWN_GAP_S
    }

    pub(crate) fn set_last_pull_at(&self, now_s: i64) {
        self.last_pull_at.store(now_s, Ordering::Relaxed);
    }

    pub(crate) fn update_settings(&self, settings: SyncSettings) {
        let flags = settings_to_flags(settings);
        self.enabled.store(settings.enabled, Ordering::Relaxed);
        self.kind_mask.store(flags, Ordering::Relaxed);
        let mut snap = (*self.snapshot.load_full()).clone();
        snap.flags = (snap.flags & SYNC_FLAG_CONFLICTS_LOADED) | flags;
        if !settings.enabled {
            snap.state = SyncState::Off;
        }
        self.snapshot.store(Arc::new(snap));
    }

    pub(crate) fn store_snapshot(&self, snap: SyncSnapshot) {
        self.snapshot.store(Arc::new(snap));
    }

    pub(crate) fn store_conflicts(&self, list: Vec<SyncConflictEntry>) {
        self.conflicts.store(Arc::new(list));
    }

    pub(crate) fn clear_conflicts(&self) {
        self.conflicts.store(Arc::new(Vec::new()));
    }
}

/// Converts [`SyncSettings`] into `SYNC_FLAG_*` bits.
#[must_use]
pub(crate) fn settings_to_flags(s: SyncSettings) -> u32 {
    let mut flags = 0;
    if s.enabled {
        flags |= SYNC_FLAG_ENABLED;
    }
    if s.settings {
        flags |= SYNC_FLAG_SETTINGS;
    }
    if s.snippets {
        flags |= SYNC_FLAG_SNIPPETS;
    }
    if s.quicklinks {
        flags |= SYNC_FLAG_QUICKLINKS;
    }
    if s.plugins {
        flags |= SYNC_FLAG_PLUGINS;
    }
    flags
}

/// Local core dependencies used by the sync engine on the cloud worker thread.
pub(crate) struct SyncLocal {
    pub(crate) db_dir: PathBuf,
    pub(crate) writer: Arc<WriterHandle>,
    pub(crate) settings: Arc<SettingsService>,
    pub(crate) snippets: Option<Arc<SnippetsPlugin>>,
    pub(crate) quicklinks: Option<Arc<QuicklinksPlugin>>,
    pub(crate) notes: Option<Arc<crate::notes::NotesService>>,
    pub(crate) shortcuts: Arc<Shortcuts>,
    pub(crate) dangling: Arc<Dangling>,
    pub(crate) search: Arc<Shared>,
    pub(crate) random: Arc<RandomStream>,
    pub(crate) clock: Arc<CoreClock>,
    pub(crate) shared: Arc<SyncShared>,
    pub(crate) host: Option<Arc<dyn crate::cloud::HostServices>>,
}

impl SyncLocal {
    /// Loads the Cloud Sync E2EE master key from OS Keychain for `api_origin`, if available.
    pub(crate) fn load_e2ee_key(
        &self,
        api_origin: Option<&str>,
    ) -> Result<Option<e2ee::E2eeMasterKey>, e2ee::E2eeError> {
        let Some(host) = &self.host else {
            return Ok(None);
        };
        e2ee::load_master_key(host, api_origin)
    }

    /// Returns whether opt-in `[sync_e2ee] enabled` is true in live settings.
    #[must_use]
    pub(crate) fn e2ee_enabled(&self) -> bool {
        crate::settings::SyncE2eeSettings::from_snapshot(&self.settings.snapshot()).enabled
    }

    /// Commits a batch of SQLite write ops synchronously on the single writer thread.
    pub(crate) fn commit(&self, ops: Vec<WriteOp>) -> Result<(), Error> {
        if ops.is_empty() {
            return Ok(());
        }
        self.writer.commit(ops)
    }

    /// Opens a read-only SQLite connection for loading sync tables.
    pub(crate) fn open_reader(&self) -> Result<flash_store::ReaderConn, Error> {
        flash_store::open_reader(&self.db_dir).map_err(Error::from)
    }

    /// Current Unix seconds from the core clock.
    #[must_use]
    pub(crate) fn now_s(&self) -> i64 {
        self.clock.now_ms() / 1000
    }

    /// Builds a bidirectional `(local_id <-> sync_id)` map from live snippets and quicklinks.
    #[must_use]
    pub(crate) fn record_id_map(&self) -> ids::RecordIdMap {
        let mut map = ids::RecordIdMap::default();
        if let Some(snippets) = &self.snippets {
            for row in snippets.sync_rows() {
                if let Some(sid) = row.sync_id {
                    map.insert_snippet(row.id, sid);
                }
            }
        }
        if let Some(quicklinks) = &self.quicklinks {
            for row in quicklinks.sync_rows() {
                if let Some(sid) = row.sync_id {
                    map.insert_quicklink(row.id, sid);
                }
            }
        }
        map
    }

    /// Collects all item keys currently named by shortcuts, pins, fallbacks, or disabled lists.
    #[must_use]
    pub(crate) fn named_item_keys(&self) -> Vec<String> {
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        crate::core::named_item_keys(&shortcuts, &settings)
            .map(str::to_owned)
            .collect()
    }
}

/// Computes the pure push deadline: `min(last_mark + QUIET, first_mark + MAX_WAIT)`, clamped at
/// `retry_not_before` when rate-limited. Returns `None` when nothing is pending.
#[must_use]
pub fn push_deadline(
    first_mark_at: Option<i64>,
    last_mark_at: Option<i64>,
    retry_not_before: Option<i64>,
) -> Option<i64> {
    let first = first_mark_at?;
    let last = last_mark_at.unwrap_or(first);
    let quiet = last.saturating_add(SYNC_PUSH_QUIET_S);
    let max_wait = first.saturating_add(SYNC_PUSH_MAX_WAIT_S);
    let target = quiet.min(max_wait);
    Some(match retry_not_before {
        Some(after) => target.max(after),
        None => target,
    })
}
