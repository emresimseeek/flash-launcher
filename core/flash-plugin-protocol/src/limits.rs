//! Every limit of protocol v1 in one place.
//!
//! The host checks the waits and rates through a [`Limits`] value, so tests scale them. The caps a
//! reply is decoded and cut with are constants, because they apply inside serde and never scale.
//!
//! How tests scale [`Limits`] (the only statement of it): [`Limits::tenth`] divides every wait
//! marked "1/10" below by ten and leaves every "fixed" one alone.
//!
//! | field | production | in tests |
//! |---|---|---|
//! | `start` | 3 s | fixed: a Node cold start under load does not scale |
//! | `soft` | 1 s | 1/10 |
//! | `loading_cap` | 10 s | 1/10 |
//! | `grace` | 1 s | 1/10 |
//! | `action` | 30 s | 1/10 |
//! | `script_run` | 60 s | 1/10 |
//! | `shutdown` | 2 s | 1/10 |
//! | `idle` | 60 s | 1/10 |
//! | `crash_window` | 5 min | 1/10 |
//! | `backoff_first`, `backoff_second` | 250 ms, 500 ms | 1/10 |
//! | `same_text` | 30 s | 1/10 |
//! | `message_bytes` | 1 MiB | fixed |
//! | `lines_per_window` | 2000 per `rate_window` | fixed: a rate, not a wait |
//! | `rate_window` | 1 s | fixed |
//! | `stderr_line_bytes`, `stderr_bytes_per_window` | 4 KiB, 64 KiB | fixed |
//! | `log_bytes_per_day`, `log_days_kept` | 4 MiB, 7 | fixed |
//! | `loading_ms` | 50 ms | 1/10 |
//! | `retry` | 250 ms | 1/10 |
//! | `probe` | 5 s | 1/10 |
//! | `version_check` | 3 s | 1/10 |
//! | `reap_poll` | 10 ms | fixed: an interval, not a wait |
//! | `reprobe` | 10 s | 1/10 |
//! | `quit_margin` | 100 ms | fixed: a margin inside the core's quit cap |
//! | `secrets_wait` | 2 s | 1/10 |

use std::time::Duration;

/// The highest id either side may use: JavaScript numbers hold integers exactly up to here.
pub const MAX_ID: u64 = (1 << 53) - 1;
/// Rows kept per reply; later elements are skipped without being decoded.
pub const ROWS_PER_REPLY: usize = 500;
/// Actions kept per row; later elements are skipped without being decoded.
pub const ACTIONS_PER_ROW: usize = 20;
/// Semantic badge pills kept per row.
pub const BADGES_PER_ROW: usize = 4;
/// Maximum UTF-8 bytes of one row badge label.
pub const BADGE_TEXT_BYTES: usize = 32;
/// Maximum options in a list header filter dropdown.
pub const FILTER_OPTIONS: usize = 64;
/// Maximum filter groups in a multi-filter header.
pub const FILTER_GROUPS: usize = 4;
/// Maximum items in a horizontal visual strip.
pub const STRIP_ITEMS: usize = 24;
/// Maximum UTF-8 bytes of a visual primitive label.
pub const VISUAL_LABEL_BYTES: usize = 64;
/// Maximum UTF-8 bytes of a row or action section heading.
pub const SECTION_NAME_BYTES: usize = 64;
/// Maximum ASCII bytes of a semantic token icon name.
pub const ICON_NAME_BYTES: usize = 48;
/// Maximum UTF-8 bytes of a confirmation dialog message.
pub const CONFIRM_TEXT_BYTES: usize = 256;
/// Maximum UTF-8 bytes of a toast identifier.
pub const TOAST_ID_BYTES: usize = 64;
/// Maximum UTF-8 bytes of a toast heading.
pub const TOAST_TITLE_BYTES: usize = 128;
/// Maximum UTF-8 bytes of a toast secondary message.
pub const TOAST_MESSAGE_BYTES: usize = 256;
/// Maximum UTF-8 bytes of a floating HUD title.
pub const HUD_TITLE_BYTES: usize = 128;
/// Maximum UTF-8 bytes of a pagination cursor token.
pub const CURSOR_BYTES: usize = 256;
/// Maximum UTF-8 bytes of one dashboard metric value.
pub const METRIC_VALUE_BYTES: usize = 64;
/// Maximum normalized samples in one metric sparkline.
pub const SPARKLINE_POINTS: usize = 32;
/// Minimum card columns in a dashboard layout.
pub const DASHBOARD_MIN_COLUMNS: u32 = 2;
/// Maximum card columns in a dashboard layout (expanded from 4 to 6).
pub const DASHBOARD_MAX_COLUMNS: u32 = 6;
/// Default card columns in a dashboard layout.
pub const DASHBOARD_DEFAULT_COLUMNS: u32 = 3;
/// Maximum columns in a grid layout (expanded from 8 to 12 for 11-step color scales).
pub const GRID_MAX_COLUMNS: u32 = 12;
/// Maximum UTF-8 bytes of one grid glyph symbol.
pub const GLYPH_BYTES: usize = 16;
/// Titles, subtitles, accessories and action titles are cut to this many bytes.
pub const TEXT_BYTES: usize = 4 * 1024;
/// A row id longer than this drops the row.
pub const ROW_ID_BYTES: usize = 512;
/// The longest `openUrl` url.
pub const URL_BYTES: usize = 8 * 1024;
/// The longest `openFile` or `revealFile` path.
pub const PATH_BYTES: usize = 4096;
/// The longest `copyText` or `pasteText` text.
pub const CLIP_TEXT_BYTES: usize = 256 * 1024;
/// The longest `setQuery` text, which is also the longest single-line query text Flash sends.
pub const QUERY_TEXT_BYTES: usize = 1024;
/// Maximum UTF-8 bytes sent in a multiline input plugin scope.
pub const QUERY_TEXT_MULTILINE_BYTES: usize = 16 * 1024;
/// The longest `run` id.
pub const RUN_ID_BYTES: usize = 128;
/// The longest `run` data, serialized.
pub const RUN_DATA_BYTES: usize = 4 * 1024;
/// An error message a plugin answers is cut to this many bytes before it reaches the plugin log.
pub const ERROR_MESSAGE_BYTES: usize = 4 * 1024;
/// The largest plugin.json read.
pub const MANIFEST_BYTES: usize = 64 * 1024;
/// Maximum number of settings a single plugin manifest may declare.
pub const MAX_SETTINGS: usize = 32;
/// Maximum byte length of a `text` setting value.
pub const SETTING_TEXT_BYTES: usize = TEXT_BYTES;
/// Maximum byte length of a `secret` setting value (matches Windows `CRED_MAX_CREDENTIAL_BLOB_SIZE`).
pub const SECRET_VALUE_BYTES: usize = 2560;
/// Maximum byte length of a setting's `description` field.
pub const SETTING_DESCRIPTION_BYTES: usize = 256;
/// Maximum byte length of a setting's `placeholder` field.
pub const SETTING_PLACEHOLDER_BYTES: usize = 64;
/// Maximum milliseconds to wait for the app to provide plugin secrets before spawning.
pub const SECRETS_WAIT_MS: u64 = 2_000;
/// Largest request body (`net.fetch` body or `files.write` data) before base64 encoding.
pub const CAP_REQUEST_BODY_BYTES: usize = 512 * 1024;
/// Largest reply body (`net.fetch` response or `files.read` data) before base64 encoding.
pub const CAP_REPLY_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Largest capability reply line written to a plugin (4 MiB base64 plus headers).
pub const CAP_REPLY_LINE_BYTES: usize = 6 * 1024 * 1024;
/// Maximum byte length of a `storage` or `cache` key.
pub const CAP_KEY_MAX_BYTES: usize = 256;
/// Maximum byte length of a `storage` or `cache` UTF-8 string value.
pub const CAP_VALUE_MAX_BYTES: usize = 512 * 1024;
/// Maximum concurrent `net.fetch` requests in flight per plugin.
pub const CAP_MAX_FETCHES: usize = 4;
/// Maximum queued lane operations (`storage`, `cache`, `files`) per plugin.
pub const CAP_MAX_LANE_QUEUE: usize = 16;
/// Maximum disk bytes a plugin's lane may write per rolling minute.
pub const CAP_WRITE_BYTES_PER_MIN: u64 = 64 * 1024 * 1024;
/// Maximum total bytes in a plugin's durable storage file.
pub const STORAGE_BYTES: usize = 1024 * 1024;
/// Maximum number of keys in a plugin's durable storage.
pub const STORAGE_MAX_KEYS: usize = 1000;
/// Maximum total bytes in a plugin's evictable cache.
pub const CACHE_BYTES: u64 = 10 * 1024 * 1024;
/// Maximum total bytes in a plugin's files folder.
pub const FILES_BYTES: u64 = 50 * 1024 * 1024;
/// Maximum total entries in a plugin's files folder.
pub const FILES_COUNT: usize = 1000;
/// Maximum image file size accepted by `copyImage`.
pub const COPY_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
/// Maximum `update` notifications accepted per in-flight query.
pub const UPDATES_PER_QUERY: usize = 8;
/// Maximum `update` notifications accepted per in-flight query for plugins with `permissions.measure`.
pub const UPDATES_PER_QUERY_MEASURE: usize = 20;
/// Minimum interval in milliseconds between accepted `update` notifications for a query.
pub const UPDATE_GAP_MS: u64 = 100;
/// Maximum size of a WebAssembly component `.wasm` file accepted by `flash-box compile`.
pub const BOX_WASM_BYTES: usize = 16 * 1024 * 1024;
/// Maximum size of a precompiled `.cwasm` artifact.
pub const BOX_CWASM_BYTES: usize = 64 * 1024 * 1024;
/// Default guest linear memory cap in MiB summed across all memories of a box instance.
pub const BOX_MEMORY_MIB: usize = 32;
/// Default guest CPU budget per entry in milliseconds.
pub const BOX_CPU_MS: u64 = 1000;
/// Default total guest CPU budget per export call in milliseconds.
pub const BOX_CALL_CPU_MS: u64 = 3000;
/// Maximum single `sleep` duration in milliseconds inside the box helper.
pub const BOX_SLEEP_MS: u32 = 30_000;
/// Maximum time in milliseconds for one `flash-box compile` job.
pub const BOX_COMPILE_MS: u64 = 60_000;
/// Maximum number of declared hosts in `permissions.network`.
pub const NET_MAX_HOSTS: usize = 32;
/// Maximum total declared `host:port` endpoints across `permissions.localNetwork` (`loopback` + `lan`).
pub const NET_MAX_LOCAL_ENDPOINTS: usize = 16;
/// Maximum HTTP redirects followed by `flash-http`.
pub const NET_REDIRECTS: usize = 5;
/// Connect timeout in milliseconds for plugin HTTPS requests.
pub const NET_CONNECT_MS: u64 = 5_000;
/// End-to-end timeout in milliseconds for plugin HTTPS requests.
pub const NET_TOTAL_MS: u64 = 15_000;
/// Maximum number of request headers in `net.fetch`.
pub const NET_MAX_HEADERS: usize = 64;
/// Maximum total byte length of request header names and values in `net.fetch`.
pub const NET_MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum pages held on one plugin's page stack.
pub const PAGE_STACK_DEPTH: usize = 8;
/// Maximum compiled bytes across all pages of one stack (8 MiB).
pub const PAGE_STACK_BYTES: usize = 8 * 1024 * 1024;
/// Maximum byte length of a page id.
pub const PAGE_ID_BYTES: usize = 128;
/// Maximum inline page nesting depth inside `push` actions.
pub const PAGE_NEST_DEPTH: usize = 2;
/// Maximum metadata, header, or attachment entries per page.
pub const METADATA_ENTRIES: usize = 32;
/// Maximum runs in one compiled document.
pub const DOC_RUNS: usize = 20_000;
/// Maximum UTF-8 bytes of text in one compiled document (1 MiB).
pub const DOC_TEXT_BYTES: usize = 1024 * 1024;
/// Maximum list/quote nesting depth in a compiled document.
pub const DOC_DEPTH: usize = 16;
/// Maximum open HTML elements during reading-view parsing.
pub const HTML_DEPTH: usize = 64;
/// Maximum images per compiled document or reading page.
pub const DOC_IMAGES: usize = 64;
/// Maximum fields in one form page.
pub const FORM_FIELDS: usize = 64;
/// Maximum choices in one `choice` or `tags` field.
pub const FIELD_CHOICES: usize = 256;
/// Maximum characters in a `textArea` field value.
pub const TEXT_AREA_CHARS: usize = 100_000;
/// Maximum recipients in one `recipients` field.
pub const RECIPIENTS: usize = 100;
/// Maximum attachments in one `attachments` field.
pub const ATTACHMENTS: usize = 10;
/// Maximum total bytes of attachments per submit (25 MiB).
pub const ATTACH_BYTES: u64 = 25 * 1024 * 1024;
/// Maximum suggestion items kept from one `suggest` reply.
pub const SUGGESTIONS: usize = 20;
/// Maximum milliseconds for one `submit` request before cancel.
pub const SUBMIT_MS: u64 = 240_000;
/// Maximum total bytes of a `bodyParts` upload request (36 MiB).
pub const NET_UPLOAD_BYTES: u64 = 36 * 1024 * 1024;
/// Maximum milliseconds for an upload request carrying file parts.
pub const NET_UPLOAD_TOTAL_MS: u64 = 180_000;
/// Maximum parts in one `net.fetch` `bodyParts` array.
pub const NET_UPLOAD_MAX_PARTS: usize = 64;
/// Chunk size (64 KiB) reused for streaming `net.transfer` downloads and uploads without full-body allocation.
pub const TRANSFER_CHUNK_BYTES: usize = 64 * 1024;
/// Maximum payload bytes requested or uploaded in a single `net.transfer` call (100 MB).
pub const TRANSFER_BYTES_MAX: u64 = 100_000_000;
/// Sliding 60-second byte budget across all `net.transfer` calls per plugin process (1 GB/min).
pub const TRANSFER_BYTES_PER_MINUTE: u64 = 1_000_000_000;
/// Maximum bytes returned for raw joined `Server-Timing` header values in `net.transfer` (1 KiB).
pub const TRANSFER_SERVER_TIMING_MAX_BYTES: usize = 1024;
/// Maximum byte size of an image file opened for a row, grid cell, or document (8 MiB).
pub const ROW_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum concurrent image fetches per plugin.
pub const IMAGE_FETCHES: usize = 4;
/// Maximum disk bytes in one plugin's fetched image cache (32 MiB).
pub const IMAGE_CACHE_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum stdout bytes captured for a `fullOutput` script command (256 KiB).
pub const FULL_OUTPUT_BYTES: usize = 256 * 1024;
/// Seconds a hidden launcher keeps an open plugin page stack or web panel before freeing it:
/// long enough to look something up in another app and come back, short enough that a kept view
/// never becomes a hidden resident.
pub const HIDDEN_PANEL_KEEP_SECS: u64 = 120;
/// Seconds a hidden panel keeps an open page stack before freeing it.
pub const PAGE_KEEP_SECS: u64 = HIDDEN_PANEL_KEEP_SECS;
/// Minimum allowed `menuBar.intervalMinutes` (5 minutes keeps periodic background runs bounded).
pub const MENU_INTERVAL_MIN_MINUTES: u32 = 5;
/// Maximum allowed `menuBar.intervalMinutes` (one day).
pub const MENU_INTERVAL_MAX_MINUTES: u32 = 1440;
/// Maximum total items in one `menuBar` reply, submenu children included.
pub const MENU_ITEMS_MAX: usize = 64;
/// Maximum UTF-8 bytes for a menu-bar status title beside the icon.
pub const MENU_TITLE_BYTES: usize = 64;
/// Maximum UTF-8 bytes for menu item titles, subtitles, and section headers.
pub const MENU_TEXT_BYTES: usize = 256;
/// Maximum UTF-8 bytes for a menu-bar hover tooltip.
pub const MENU_TOOLTIP_BYTES: usize = 256;
/// Maximum UTF-8 bytes for invoke-time plugin input (matches copy/paste cap).
pub const PLUGIN_INPUT_MAX_BYTES: usize = 256 * 1024;
/// Minimum seconds between `"open"` menu-bar refreshes for one plugin.
pub const MENU_OPEN_REFRESH_GAP_SECS: u64 = 10;
/// Delay after core start before overdue scheduled menu-bar refreshes fire.
pub const MENU_LAUNCH_DELAY_SECS: u64 = 10;
/// Slack window in seconds for coalescing scheduled menu-bar refreshes into one wakeup.
pub const MENU_REFRESH_SLACK_SECS: u64 = 60;
/// Maximum byte length of a plugin's `help.md` file (64 KiB).
pub const HELP_BYTES: usize = 64 * 1024;
/// Maximum byte length of a `message` carried on an `action` or `submit` reply.
pub const REPLY_MESSAGE_BYTES: usize = 512;

/// The waits and rates the host enforces. [`Limits::default`] is production.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Spawn to the `start` reply.
    pub start: Duration,
    /// A query to its result or its `loading`.
    pub soft: Duration,
    /// A query after `loading`, before `cancel`.
    pub loading_cap: Duration,
    /// After a `cancel` at a deadline, the wait for any answer before the kill.
    pub grace: Duration,
    /// An action to its result, before `cancel`.
    pub action: Duration,
    /// A one-shot script command run before the tree kill.
    pub script_run: Duration,
    /// `shutdown` to the exit, before the tree kill.
    pub shutdown: Duration,
    /// No query or action sent for this long stops the plugin.
    pub idle: Duration,
    /// The window `crashes_to_disable` crashes must fall in.
    pub crash_window: Duration,
    /// Crashes inside `crash_window` that disable the plugin.
    pub crashes_to_disable: u32,
    /// The earliest respawn after the first crash in the window.
    pub backoff_first: Duration,
    /// The earliest respawn after the second crash in the window.
    pub backoff_second: Duration,
    /// The same text is not sent again while its last send is younger than this.
    pub same_text: Duration,
    /// The longest line a plugin may write on stdout.
    pub message_bytes: usize,
    /// Lines a plugin may write on stdout inside one `rate_window`.
    pub lines_per_window: u32,
    /// The sliding window of the line and stderr rates.
    pub rate_window: Duration,
    /// A stderr line or a `log` message longer than this is dropped.
    pub stderr_line_bytes: usize,
    /// stderr and `log` bytes kept inside one `rate_window`; the rest is dropped.
    pub stderr_bytes_per_window: usize,
    /// One plugin's log file holds at most this many bytes per UTC day.
    pub log_bytes_per_day: u64,
    /// Log files dated this many days or more before today are deleted.
    pub log_days_kept: u32,
    /// Sent in `start`: after this long unsettled, the TS runner sends `loading` itself.
    pub loading_ms: Duration,
    /// The quiet retry after a failed query.
    pub retry: Duration,
    /// The login-shell probe for Node.
    pub probe: Duration,
    /// `node --version`.
    pub version_check: Duration,
    /// How often a probe or `--version` child is polled for its exit.
    pub reap_poll: Duration,
    /// While Node is missing or too old, discovery runs at most once per this long.
    pub reprobe: Duration,
    /// At quit, plugins still alive this long before the shared deadline are killed.
    pub quit_margin: Duration,
    /// One `flash-box compile` job before the tree kill.
    pub box_compile: Duration,
    /// Minimum gap between accepted `update` notifications for one query.
    pub update_gap: Duration,
    /// Maximum wait for the app to supply a plugin's secrets before spawn.
    pub secrets_wait: Duration,
    /// A `submit` request to its result, before `cancel`.
    pub submit: Duration,
    /// End-to-end timeout for an upload request with file parts.
    pub net_upload_total: Duration,
    /// How long a hidden panel keeps an open page stack before freeing it.
    pub page_keep: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            start: Duration::from_secs(3),
            soft: Duration::from_secs(1),
            loading_cap: Duration::from_secs(10),
            grace: Duration::from_secs(1),
            action: Duration::from_secs(30),
            script_run: Duration::from_secs(60),
            shutdown: Duration::from_secs(2),
            idle: Duration::from_secs(60),
            crash_window: Duration::from_mins(5),
            crashes_to_disable: 3,
            backoff_first: Duration::from_millis(250),
            backoff_second: Duration::from_millis(500),
            same_text: Duration::from_secs(30),
            message_bytes: 1024 * 1024,
            lines_per_window: 2000,
            rate_window: Duration::from_secs(1),
            stderr_line_bytes: 4 * 1024,
            stderr_bytes_per_window: 64 * 1024,
            log_bytes_per_day: 4 * 1024 * 1024,
            log_days_kept: 7,
            loading_ms: Duration::from_millis(50),
            retry: Duration::from_millis(250),
            probe: Duration::from_secs(5),
            version_check: Duration::from_secs(3),
            reap_poll: Duration::from_millis(10),
            reprobe: Duration::from_secs(10),
            quit_margin: Duration::from_millis(100),
            box_compile: Duration::from_millis(BOX_COMPILE_MS),
            update_gap: Duration::from_millis(UPDATE_GAP_MS),
            secrets_wait: Duration::from_millis(SECRETS_WAIT_MS),
            submit: Duration::from_millis(SUBMIT_MS),
            net_upload_total: Duration::from_millis(NET_UPLOAD_TOTAL_MS),
            page_keep: Duration::from_secs(PAGE_KEEP_SECS),
        }
    }
}

impl Limits {
    /// The test scale: every "1/10" wait of the module table divided by ten, every "fixed" one kept.
    #[must_use]
    pub fn tenth() -> Limits {
        let p = Limits::default();
        Limits {
            soft: p.soft / 10,
            loading_cap: p.loading_cap / 10,
            grace: p.grace / 10,
            action: p.action / 10,
            script_run: p.script_run / 10,
            shutdown: p.shutdown / 10,
            idle: p.idle / 10,
            crash_window: p.crash_window / 10,
            backoff_first: p.backoff_first / 10,
            backoff_second: p.backoff_second / 10,
            same_text: p.same_text / 10,
            loading_ms: p.loading_ms / 10,
            retry: p.retry / 10,
            probe: p.probe / 10,
            version_check: p.version_check / 10,
            reprobe: p.reprobe / 10,
            box_compile: p.box_compile / 10,
            update_gap: p.update_gap / 10,
            secrets_wait: p.secrets_wait / 10,
            submit: p.submit / 10,
            net_upload_total: p.net_upload_total / 10,
            page_keep: p.page_keep / 10,
            ..p
        }
    }

    /// The `loadingMs` value sent in `start`, never below 1.
    #[must_use]
    pub fn loading_ms_wire(&self) -> u64 {
        u64::try_from(self.loading_ms.as_millis())
            .unwrap_or(u64::MAX)
            .max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_scale_divides_only_the_scaled_waits() {
        let p = Limits::default();
        let t = Limits::tenth();
        assert_eq!(t.soft, Duration::from_millis(100));
        assert_eq!(t.loading_cap, Duration::from_secs(1));
        assert_eq!(t.grace, Duration::from_millis(100));
        assert_eq!(t.backoff_first, Duration::from_millis(25));
        assert_eq!(t.backoff_second, Duration::from_millis(50));
        assert_eq!(t.idle, Duration::from_secs(6));
        assert_eq!(t.script_run, Duration::from_secs(6));
        assert_eq!(t.same_text, Duration::from_secs(3));
        assert_eq!(t.crash_window, Duration::from_secs(30));
        assert_eq!(t.secrets_wait, Duration::from_millis(200));
        assert_eq!(t.loading_ms_wire(), 5);
        assert_eq!(t.start, p.start);
        assert_eq!(t.message_bytes, p.message_bytes);
        assert_eq!(t.lines_per_window, p.lines_per_window);
        assert_eq!(t.stderr_bytes_per_window, p.stderr_bytes_per_window);
        assert_eq!(t.reap_poll, p.reap_poll);
        assert_eq!(t.quit_margin, p.quit_margin);
        assert_eq!(t.log_bytes_per_day, p.log_bytes_per_day);
    }

    #[test]
    fn the_largest_id_is_exact_in_javascript() {
        assert_eq!(MAX_ID, 9_007_199_254_740_991);
    }
}
