//! Account sync C ABI types (`FlashSyncRecord`, `FlashSyncConflictRecord`, and enums).

use super::core::FlashTextRef;

/// Lifecycle state of account sync. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSyncState {
    /// Sync is disabled or signed out.
    Off = 0,
    /// Enabled and waiting for the next change or pull trigger.
    Idle = 1,
    /// Actively pushing or pulling on the cloud worker.
    Syncing = 2,
    /// Paused (storage full or rate limited).
    Paused = 3,
    /// Last sync attempt failed; will retry on the next trigger.
    Error = 4,
}

/// Why sync is paused, stopped, or errored. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSyncReason {
    /// No error.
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

/// Explicit sync request passed to `flash_sync_request`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSyncRequest {
    /// Launcher opened: pulls if last pull is older than 15 minutes.
    Shown = 1,
    /// User pressed Sync Now: runs a full cycle (rate-limited).
    Now = 2,
    /// User opened Conflicting Items: fetches the conflict list into RAM.
    Conflicts = 3,
    /// User confirmed Delete Synced Data: erases server data and turns sync off.
    Erase = 4,
}

/// Action on one conflict copy passed to `flash_sync_resolve_conflict`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSyncConflictAction {
    /// Pushes the conflict copy's value as the new head and deletes the copy.
    Restore = 1,
    /// Deletes the conflict copy from the server.
    Delete = 2,
}

/// Category of a conflicting sync item. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSyncItemKind {
    /// Item kind newer than this build.
    Unknown = 0,
    /// A `config.toml` setting key.
    Setting = 1,
    /// A plugin settings table.
    PluginSettings = 2,
    /// A snippet.
    Snippet = 3,
    /// A quicklink.
    Quicklink = 4,
    /// An installed Store plugin.
    Plugin = 5,
    /// A first-party local Markdown note.
    Note = 6,
    /// A first-party local Flash task.
    Task = 7,
}

/// Sync flag bit: `[sync] enabled` is true.
pub const FLASH_SYNC_FLAG_ENABLED: u32 = 1;
/// Sync flag bit: `[sync] settings` is true.
pub const FLASH_SYNC_FLAG_SETTINGS: u32 = 2;
/// Sync flag bit: `[sync] snippets` is true.
pub const FLASH_SYNC_FLAG_SNIPPETS: u32 = 4;
/// Sync flag bit: `[sync] quicklinks` is true.
pub const FLASH_SYNC_FLAG_QUICKLINKS: u32 = 8;
/// Sync flag bit: `[sync] plugins` is true.
pub const FLASH_SYNC_FLAG_PLUGINS: u32 = 16;
/// Sync flag bit: conflict list has been fetched into RAM at least once this session.
pub const FLASH_SYNC_FLAG_CONFLICTS_LOADED: u32 = 32;
/// Sync flag bit: opt-in client-side E2EE (`[sync_e2ee] enabled`) is active.
pub const FLASH_SYNC_FLAG_E2EE: u32 = 64;

/// Conflict record flag bit: the current head on the server is a deletion.
pub const FLASH_SYNC_CONFLICT_FLAG_CURRENT_DELETED: u32 = 1;

/// One sync status record in a `FLASH_LIST_KIND_SYNC` block (72 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSyncRecord {
    /// A `FlashSyncState` value.
    pub state: u32,
    /// A `FlashSyncReason` value.
    pub reason: u32,
    /// `FLASH_SYNC_FLAG_*` bits.
    pub flags: u32,
    /// OS status number when `reason == FLASH_SYNC_REASON_SECRET_STORE`, else 0.
    pub host_status: i32,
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
    /// Named padding; always 0.
    pub padding: u32,
}

/// One conflict copy record in a `FLASH_LIST_KIND_SYNC_CONFLICTS` block (64 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSyncConflictRecord {
    /// Server-assigned conflict copy id.
    pub id: i64,
    /// Effective change time of the losing version in Unix seconds.
    pub changed_at: i64,
    /// When the conflict occurred in Unix seconds.
    pub lost_at: i64,
    /// When the conflict copy expires in Unix seconds.
    pub kept_until: i64,
    /// A `FlashSyncItemKind` value.
    pub kind: u32,
    /// `FLASH_SYNC_CONFLICT_FLAG_*` bits.
    pub flags: u32,
    /// Portable item key, UTF-8.
    pub item_key: FlashTextRef,
    /// Display title, UTF-8.
    pub title: FlashTextRef,
    /// Display preview, UTF-8.
    pub preview: FlashTextRef,
}

const _: () = assert!(std::mem::size_of::<FlashSyncRecord>() == 72);
const _: () = assert!(std::mem::align_of::<FlashSyncRecord>() == 8);
const _: () = assert!(std::mem::size_of::<FlashSyncConflictRecord>() == 64);
const _: () = assert!(std::mem::align_of::<FlashSyncConflictRecord>() == 8);
