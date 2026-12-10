//! Shared sync quotas, retention windows and request/response batch caps.
//!
//! Both the desktop core and the cloud server import these constants so neither side restates a
//! limit independently.

/// Longest key form (`plugin_settings/windows/` plus a 65-byte plugin id) with room to grow.
pub const ITEM_KEY_BYTES: usize = 256;

/// 64 KiB cap per item value, matching the local snippet text cap.
pub const ITEM_VALUE_BYTES: usize = 65_536;

/// Per-account cap across live items and retained conflict copies (tombstones excluded).
pub const ACCOUNT_ITEMS: u32 = 5_000;

/// 10 MiB per-account cap on key plus value bytes across live items and retained conflict copies.
pub const ACCOUNT_BYTES: u64 = 10_485_760;

/// Sustained per-account write rate; one write is one applied change or one created conflict copy.
pub const WRITES_PER_MINUTE: u32 = 120;

/// Durable token-bucket depth so an initial full upload or import fits without rate-limiting.
pub const WRITE_BURST: u32 = 5_000;

/// Days a losing version is retained under conflicting items before cleanup removes it.
pub const CONFLICT_KEEP_DAYS: u32 = 30;

/// Days a deletion tombstone is retained so an offline device catches up incrementally before
/// requiring a full resync.
pub const TOMBSTONE_KEEP_DAYS: u32 = 180;

/// Maximum changes per push request so each push stays one short transaction.
pub const PUSH_ITEMS: usize = 500;

/// 2 MiB push body cap: 32 maximum-size items with room for JSON escaping.
pub const PUSH_BODY_BYTES: usize = 2_097_152;

/// Maximum items returned in one pull page, matching the push batch size.
pub const PULL_ITEMS: usize = 500;

/// 2 MiB pull page cap: the server stops adding items before passing it, while always sending at
/// least one item.
pub const PULL_BODY_BYTES: usize = 2_097_152;
