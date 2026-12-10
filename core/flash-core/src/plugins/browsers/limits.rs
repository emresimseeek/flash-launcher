//! Named limits for browser history and bookmarks loading.

/// Maximum age of browser history visits included in Search Browser History (90 days).
pub const MAX_HISTORY_DAYS: i64 = 90;

/// Maximum history rows read per browser profile (newest first).
pub const MAX_HISTORY_ROWS_PER_PROFILE: usize = 5_000;

/// Maximum merged history rows kept in RAM across all sources while the scope is open.
pub const MAX_HISTORY_ROWS: usize = 20_000;

/// Maximum merged bookmark rows kept in RAM across all sources while the scope is open.
pub const MAX_BOOKMARKS: usize = 20_000;

/// Maximum bookmark records accepted in one `flash_bookmarks_supply` call.
pub const MAX_SUPPLIED_BOOKMARKS: usize = MAX_BOOKMARKS;

/// Maximum profiles scanned per browser source.
pub const MAX_PROFILES_PER_SOURCE: usize = 16;

/// Maximum size of a foreign browser SQLite database copied into Flash's private temp folder
/// (256 MiB), bounding copy time on platforms without copy-on-write cloning.
pub const MAX_FOREIGN_DB_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum UTF-8 byte length of a listed URL; longer URLs (such as `data:` URIs) are skipped.
pub const MAX_URL_BYTES: usize = 8_192;

/// Maximum UTF-8 byte length of a listed page or bookmark title; longer titles are cut on a
/// char boundary.
pub const MAX_TITLE_BYTES: usize = 1_024;

/// Maximum UTF-8 byte length of a supplied bookmark's stable id.
pub const MAX_BOOKMARK_ID_BYTES: usize = 256;

/// Maximum folder nesting depth walked in Chromium or Firefox bookmark trees.
pub const MAX_BOOKMARK_DEPTH: usize = 32;

/// Maximum UTF-8 byte length of the host+path search key so no key triggers greedy matching.
pub const MAX_KEY_URL_BYTES: usize = 512;

/// Maximum rows returned for one query in Search Browser History or Search Bookmarks.
pub const MAX_BROWSER_RESULTS: usize = 50;

/// Shared bounded-read limit for whole foreign state files (`Local State`, `Bookmarks`,
/// `profiles.ini`), reusing the single constant defined for foreign state files.
pub use crate::plugins::projects::limits::MAX_STATE_FILE_BYTES;
