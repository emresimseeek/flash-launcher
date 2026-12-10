//! History and bookmark readers, URL validation, and cross-browser merging.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use flash_index::Blocked;
use flash_store::rusqlite::ErrorCode;
use flash_store::rusqlite::types::ValueRef;
use flash_store::{ForeignDbError, read_private_copy};

pub(super) fn map_prepare_error(err: flash_store::rusqlite::Error) -> ForeignDbError {
    if matches!(err.sqlite_error_code(), Some(ErrorCode::Unknown)) {
        ForeignDbError::UnknownSchema
    } else {
        ForeignDbError::Sqlite(err)
    }
}
use serde::Deserialize;

use super::limits::{
    MAX_BOOKMARK_DEPTH, MAX_BOOKMARKS, MAX_FOREIGN_DB_BYTES, MAX_HISTORY_ROWS,
    MAX_HISTORY_ROWS_PER_PROFILE, MAX_KEY_URL_BYTES, MAX_TITLE_BYTES, MAX_URL_BYTES,
};
use super::profiles::{DiscoveredProfile, SkipCounts, check_path_allowed, read_bounded_state_file};
use super::sources::{BrowserFamily, BrowserSource};

/// Microseconds between the Windows epoch (1601-01-01) and the Unix epoch (1970-01-01).
pub const CHROMIUM_EPOCH_OFFSET_US: i64 = 11_644_473_600_000_000;

/// Seconds between the Unix epoch (1970-01-01) and the Cocoa/Apple epoch (2001-01-01).
pub const SAFARI_EPOCH_OFFSET_SECS: i64 = 978_307_200;

const FIREFOX_ROOT_GUID: &str = "root________";
const FIREFOX_TAGS_GUID: &str = "tags________";
const FIREFOX_MENU_GUID: &str = "menu________";
const FIREFOX_TOOLBAR_GUID: &str = "toolbar_____";
const FIREFOX_UNFILED_GUID: &str = "unfiled_____";
const FIREFOX_MOBILE_GUID: &str = "mobile______";

/// One validated raw history entry read from a browser profile.
#[derive(Debug, Clone)]
pub(crate) struct RawHistoryEntry {
    pub source_id: &'static str,
    pub source_name: &'static str,
    pub profile_folder: String,
    pub profile_display: Option<String>,
    pub row_id: String,
    pub url: String,
    pub host_and_path: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visit_ms: i64,
}

/// One validated raw bookmark entry read from a browser profile or supplied by the app.
#[derive(Debug, Clone)]
pub(crate) struct RawBookmarkEntry {
    pub source_id: &'static str,
    pub source_name: &'static str,
    pub profile_folder: String,
    pub profile_display: Option<String>,
    pub bookmark_id: String,
    pub url: String,
    pub host: String,
    pub title: String,
    pub folders: Vec<String>,
    /// True when the bookmark lives in a browser's bookmarks bar/toolbar (ordered first on empty query).
    pub in_bar: bool,
}

/// Timing accumulators for one load pass.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct ReadTimings {
    pub copy_ms: u64,
    pub read_ms: u64,
}

/// Returns true if `s` contains any ASCII control character (`< 0x20` or `0x7F`).
#[must_use]
pub fn has_control_char(s: &str) -> bool {
    s.bytes().any(|b| b < 0x20 || b == 0x7F)
}

/// Truncates `s` to at most `max_bytes` UTF-8 bytes on a valid character boundary.
#[must_use]
pub fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Validates an HTTP(S) URL and extracts `(host, host_and_path)`.
pub fn validate_http_url(url: &str, skips: &mut SkipCounts) -> Option<(String, String)> {
    if url.len() > MAX_URL_BYTES {
        skips.url_too_long += 1;
        return None;
    }
    if has_control_char(url) {
        skips.shape += 1;
        return None;
    }
    let rest = if url
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        &url[8..]
    } else if url
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
    {
        &url[7..]
    } else {
        skips.scheme += 1;
        return None;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..host_end];
    let host_part = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host_part.starts_with('[') {
        host_part
            .find(']')
            .map_or(host_part, |end| &host_part[..=end])
    } else {
        host_part.split(':').next().unwrap_or(host_part)
    };
    if host.is_empty() {
        skips.shape += 1;
        return None;
    }
    let trimmed_rest = rest.trim_end_matches('/');
    let host_and_path = if trimmed_rest.is_empty() {
        host.to_owned()
    } else {
        trimmed_rest.to_owned()
    };
    Some((host.to_owned(), host_and_path))
}

/// Validates and normalizes a page or bookmark title, falling back to `host` when empty.
pub fn validate_title(raw_title: &str, host: &str, skips: &mut SkipCounts) -> Option<String> {
    if has_control_char(raw_title) {
        skips.shape += 1;
        return None;
    }
    let trimmed = raw_title.trim();
    let chosen = if trimmed.is_empty() { host } else { trimmed };
    Some(truncate_utf8(chosen, MAX_TITLE_BYTES).to_owned())
}

/// Builds the capped host+path search key (at most `MAX_KEY_URL_BYTES` UTF-8 bytes).
#[must_use]
pub fn capped_url_key(host_and_path: &str) -> String {
    truncate_utf8(host_and_path, MAX_KEY_URL_BYTES).to_owned()
}

fn record_db_error(err: &ForeignDbError, skips: &mut SkipCounts) {
    match err {
        ForeignDbError::MissingOrUnreadable => skips.missing += 1,
        ForeignDbError::TooLarge => skips.too_large += 1,
        ForeignDbError::CopyFailed => skips.copy_failed += 1,
        ForeignDbError::UnknownSchema | ForeignDbError::InvalidValue => skips.shape += 1,
        ForeignDbError::Sqlite(sqlite_err) => {
            if matches!(
                sqlite_err.sqlite_error_code(),
                Some(
                    flash_store::rusqlite::ErrorCode::DatabaseBusy
                        | flash_store::rusqlite::ErrorCode::DatabaseLocked
                )
            ) {
                skips.busy += 1;
            } else {
                skips.sqlite += 1;
            }
        }
    }
}

fn read_text_column(val: ValueRef<'_>, skips: &mut SkipCounts) -> Option<String> {
    match val {
        ValueRef::Null => Some(String::new()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            if let Ok(s) = std::str::from_utf8(bytes) {
                Some(s.to_owned())
            } else {
                skips.not_utf8 += 1;
                None
            }
        }
        _ => {
            skips.shape += 1;
            None
        }
    }
}

struct SqlHistoryRow {
    row_id: String,
    url: String,
    title: String,
    visit_count: i64,
    last_visit_ms: i64,
}

/// Reads history rows from one discovered profile of `source`.
#[expect(
    clippy::too_many_arguments,
    reason = "history reader takes source, profile, paths, clock cutoff, and output accumulators"
)]
pub(crate) fn read_profile_history(
    source: &BrowserSource,
    profile: &DiscoveredProfile,
    show_profile_name: bool,
    cutoff_unix_ms: i64,
    home: &Path,
    cache_root: &Path,
    blocked: &Blocked,
    timings: &mut ReadTimings,
    skips: &mut SkipCounts,
) -> Vec<RawHistoryEntry> {
    let db_path = match source.family {
        BrowserFamily::Chromium => profile.dir.join("History"),
        BrowserFamily::Firefox => profile.dir.join("places.sqlite"),
        BrowserFamily::Safari => profile.dir.join("History.db"),
    };
    if !check_path_allowed(&db_path, home, blocked, skips) {
        return Vec::new();
    }
    let limit = i64::try_from(MAX_HISTORY_ROWS_PER_PROFILE).unwrap_or(i64::MAX);
    let read_res = read_private_copy(&db_path, cache_root, MAX_FOREIGN_DB_BYTES, |conn| {
        query_history_rows(conn, source.family, cutoff_unix_ms, limit)
    });
    let copy_read = match read_res {
        Ok(res) => res,
        Err(err) => {
            record_db_error(&err, skips);
            return Vec::new();
        }
    };
    timings.copy_ms = timings.copy_ms.saturating_add(copy_read.copy_ms);
    timings.read_ms = timings.read_ms.saturating_add(copy_read.read_ms);

    let (sql_rows, inner_skips) = copy_read.value;
    skips.not_utf8 += inner_skips.not_utf8;
    skips.shape += inner_skips.shape;

    let profile_display = show_profile_name.then(|| profile.display_name.clone());
    let mut out = Vec::with_capacity(sql_rows.len());
    for row in sql_rows {
        let Some((host, host_and_path)) = validate_http_url(&row.url, skips) else {
            continue;
        };
        let Some(title) = validate_title(&row.title, &host, skips) else {
            continue;
        };
        out.push(RawHistoryEntry {
            source_id: source.id,
            source_name: source.name,
            profile_folder: profile.folder_key.clone(),
            profile_display: profile_display.clone(),
            row_id: row.row_id,
            url: row.url,
            host_and_path,
            title,
            visit_count: row.visit_count.max(0),
            last_visit_ms: row.last_visit_ms,
        });
    }
    out
}

fn query_history_rows(
    conn: &flash_store::rusqlite::Connection,
    family: BrowserFamily,
    cutoff_unix_ms: i64,
    limit: i64,
) -> Result<(Vec<SqlHistoryRow>, SkipCounts), ForeignDbError> {
    match family {
        BrowserFamily::Chromium => query_chromium_history(conn, cutoff_unix_ms, limit),
        BrowserFamily::Firefox => query_firefox_history(conn, cutoff_unix_ms, limit),
        BrowserFamily::Safari => query_safari_history(conn, cutoff_unix_ms, limit),
    }
}

fn query_chromium_history(
    conn: &flash_store::rusqlite::Connection,
    cutoff_unix_ms: i64,
    limit: i64,
) -> Result<(Vec<SqlHistoryRow>, SkipCounts), ForeignDbError> {
    let mut skips = SkipCounts::default();
    let mut out = Vec::new();
    let cutoff_us = cutoff_unix_ms
        .saturating_mul(1_000)
        .saturating_add(CHROMIUM_EPOCH_OFFSET_US);
    let mut stmt = conn
        .prepare(
            "SELECT id, url, title, visit_count, last_visit_time \
             FROM urls WHERE hidden = 0 AND last_visit_time >= ?1 \
             ORDER BY last_visit_time DESC LIMIT ?2",
        )
        .map_err(map_prepare_error)?;
    let mut rows = stmt.query([cutoff_us, limit])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let Some(url) = read_text_column(row.get_ref(1)?, &mut skips) else {
            continue;
        };
        let Some(title) = read_text_column(row.get_ref(2)?, &mut skips) else {
            continue;
        };
        let visit_count: i64 = row.get(3).unwrap_or(0);
        let raw_us: i64 = row.get(4)?;
        let last_visit_ms = raw_us.saturating_sub(CHROMIUM_EPOCH_OFFSET_US) / 1_000;
        out.push(SqlHistoryRow {
            row_id: id.to_string(),
            url,
            title,
            visit_count,
            last_visit_ms,
        });
    }
    Ok((out, skips))
}

fn query_firefox_history(
    conn: &flash_store::rusqlite::Connection,
    cutoff_unix_ms: i64,
    limit: i64,
) -> Result<(Vec<SqlHistoryRow>, SkipCounts), ForeignDbError> {
    let mut skips = SkipCounts::default();
    let mut out = Vec::new();
    let cutoff_us = cutoff_unix_ms.saturating_mul(1_000);
    let mut stmt = conn
        .prepare(
            "SELECT id, url, title, visit_count, last_visit_date \
             FROM moz_places WHERE hidden = 0 AND last_visit_date >= ?1 \
             ORDER BY last_visit_date DESC LIMIT ?2",
        )
        .map_err(map_prepare_error)?;
    let mut rows = stmt.query([cutoff_us, limit])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let Some(url) = read_text_column(row.get_ref(1)?, &mut skips) else {
            continue;
        };
        let Some(title) = read_text_column(row.get_ref(2)?, &mut skips) else {
            continue;
        };
        let visit_count: i64 = row.get(3).unwrap_or(0);
        let raw_us: i64 = row.get(4)?;
        out.push(SqlHistoryRow {
            row_id: id.to_string(),
            url,
            title,
            visit_count,
            last_visit_ms: raw_us / 1_000,
        });
    }
    Ok((out, skips))
}

fn query_safari_history(
    conn: &flash_store::rusqlite::Connection,
    cutoff_unix_ms: i64,
    limit: i64,
) -> Result<(Vec<SqlHistoryRow>, SkipCounts), ForeignDbError> {
    let mut skips = SkipCounts::default();
    let mut out = Vec::new();
    #[expect(
        clippy::cast_precision_loss,
        reason = "Safari visit_time is f64 seconds since 2001-01-01"
    )]
    let cutoff_secs = (cutoff_unix_ms as f64 / 1_000.0) - (SAFARI_EPOCH_OFFSET_SECS as f64);
    let mut stmt = conn
        .prepare(
            "SELECT i.id, i.url, v.title, i.visit_count, MAX(v.visit_time) \
             FROM history_items i JOIN history_visits v ON v.history_item = i.id \
             GROUP BY i.id HAVING MAX(v.visit_time) >= ?1 \
             ORDER BY 5 DESC LIMIT ?2",
        )
        .map_err(map_prepare_error)?;
    let mut rows = stmt.query(flash_store::rusqlite::params![cutoff_secs, limit])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let Some(url) = read_text_column(row.get_ref(1)?, &mut skips) else {
            continue;
        };
        let Some(title) = read_text_column(row.get_ref(2)?, &mut skips) else {
            continue;
        };
        let visit_count: i64 = row.get(3).unwrap_or(0);
        let visit_secs: f64 = row.get(4)?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            reason = "converting Safari epoch seconds to Unix milliseconds"
        )]
        let last_visit_ms = ((visit_secs + SAFARI_EPOCH_OFFSET_SECS as f64) * 1_000.0) as i64;
        out.push(SqlHistoryRow {
            row_id: id.to_string(),
            url,
            title,
            visit_count,
            last_visit_ms,
        });
    }
    Ok((out, skips))
}

#[derive(Deserialize)]
struct ChromiumBookmarksFile {
    roots: Option<ChromiumBookmarkRoots>,
}

#[derive(Deserialize)]
struct ChromiumBookmarkRoots {
    bookmark_bar: Option<ChromiumBookmarkNode>,
    other: Option<ChromiumBookmarkNode>,
    synced: Option<ChromiumBookmarkNode>,
}

#[derive(Deserialize)]
struct ChromiumBookmarkNode {
    #[serde(rename = "type")]
    node_type: Option<String>,
    name: Option<String>,
    url: Option<String>,
    guid: Option<String>,
    id: Option<String>,
    children: Option<Vec<ChromiumBookmarkNode>>,
}

/// Reads bookmarks from one discovered profile of `source`.
#[expect(
    clippy::too_many_arguments,
    reason = "bookmark reader takes source, profile, paths, and output accumulators"
)]
pub(crate) fn read_profile_bookmarks(
    source: &BrowserSource,
    profile: &DiscoveredProfile,
    show_profile_name: bool,
    home: &Path,
    cache_root: &Path,
    blocked: &Blocked,
    timings: &mut ReadTimings,
    skips: &mut SkipCounts,
) -> Vec<RawBookmarkEntry> {
    let profile_display = show_profile_name.then(|| profile.display_name.clone());
    match source.family {
        BrowserFamily::Chromium => read_chromium_bookmarks(
            source,
            profile,
            profile_display.as_deref(),
            home,
            blocked,
            skips,
        ),
        BrowserFamily::Firefox => read_firefox_bookmarks(
            source,
            profile,
            profile_display.as_deref(),
            home,
            cache_root,
            blocked,
            timings,
            skips,
        ),
        // Safari bookmarks are supplied by the macOS app via `flash_bookmarks_supply`.
        BrowserFamily::Safari => Vec::new(),
    }
}

fn read_chromium_bookmarks(
    source: &BrowserSource,
    profile: &DiscoveredProfile,
    profile_display: Option<&str>,
    home: &Path,
    blocked: &Blocked,
    skips: &mut SkipCounts,
) -> Vec<RawBookmarkEntry> {
    let path = profile.dir.join("Bookmarks");
    let Some(text) = read_bounded_state_file(&path, home, blocked, skips) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<ChromiumBookmarksFile>(&text) else {
        skips.shape += 1;
        return Vec::new();
    };
    let Some(roots) = parsed.roots else {
        skips.shape += 1;
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for (root_opt, is_bar) in [
        (roots.bookmark_bar, true),
        (roots.other, false),
        (roots.synced, false),
    ] {
        if let Some(root) = root_opt {
            walk_chromium_node(
                &root,
                source,
                &profile.folder_key,
                profile_display,
                is_bar,
                0,
                &mut stack,
                &mut out,
                skips,
            );
        }
    }
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive bookmark walk carries source context, depth, folder stack, and outputs"
)]
fn walk_chromium_node(
    node: &ChromiumBookmarkNode,
    source: &BrowserSource,
    profile_folder: &str,
    profile_display: Option<&str>,
    in_bar: bool,
    depth: usize,
    folders: &mut Vec<String>,
    out: &mut Vec<RawBookmarkEntry>,
    skips: &mut SkipCounts,
) {
    if depth > MAX_BOOKMARK_DEPTH {
        skips.cap += 1;
        return;
    }
    match node.node_type.as_deref() {
        Some("folder") => {
            let pushed = node
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !has_control_char(s));
            if let Some(name) = pushed {
                folders.push(name.to_owned());
            }
            if let Some(children) = &node.children {
                for child in children {
                    walk_chromium_node(
                        child,
                        source,
                        profile_folder,
                        profile_display,
                        in_bar,
                        depth + 1,
                        folders,
                        out,
                        skips,
                    );
                }
            }
            if pushed.is_some() {
                let _ = folders.pop();
            }
        }
        Some("url") => {
            let Some(url) = node.url.as_deref() else {
                skips.shape += 1;
                return;
            };
            let Some((host, _)) = validate_http_url(url, skips) else {
                return;
            };
            let Some(title) = validate_title(node.name.as_deref().unwrap_or(""), &host, skips)
            else {
                return;
            };
            let bookmark_id = valid_id_attr(node.guid.as_deref())
                .or_else(|| valid_id_attr(node.id.as_deref()))
                .map_or_else(|| out.len().to_string(), str::to_owned);
            out.push(RawBookmarkEntry {
                source_id: source.id,
                source_name: source.name,
                profile_folder: profile_folder.to_owned(),
                profile_display: profile_display.map(str::to_owned),
                bookmark_id,
                url: url.to_owned(),
                host,
                title,
                folders: folders.clone(),
                in_bar,
            });
        }
        _ => {
            skips.shape += 1;
        }
    }
}

pub(super) struct FirefoxFolder {
    pub(super) parent: i64,
    pub(super) title: String,
    pub(super) guid: String,
}

struct FirefoxBookmarkRow {
    guid: String,
    title: String,
    url: String,
    parent: i64,
}

#[expect(
    clippy::too_many_arguments,
    reason = "Firefox bookmark reader takes source, profile, paths, and output accumulators"
)]
fn read_firefox_bookmarks(
    source: &BrowserSource,
    profile: &DiscoveredProfile,
    profile_display: Option<&str>,
    home: &Path,
    cache_root: &Path,
    blocked: &Blocked,
    timings: &mut ReadTimings,
    skips: &mut SkipCounts,
) -> Vec<RawBookmarkEntry> {
    let db_path = profile.dir.join("places.sqlite");
    if !check_path_allowed(&db_path, home, blocked, skips) {
        return Vec::new();
    }
    let read_res = read_private_copy(&db_path, cache_root, MAX_FOREIGN_DB_BYTES, |conn| {
        query_firefox_bookmarks(conn)
    });
    let copy_read = match read_res {
        Ok(res) => res,
        Err(err) => {
            record_db_error(&err, skips);
            return Vec::new();
        }
    };
    timings.copy_ms = timings.copy_ms.saturating_add(copy_read.copy_ms);
    timings.read_ms = timings.read_ms.saturating_add(copy_read.read_ms);

    let FirefoxBookmarksQuery {
        folders,
        rows,
        skips: inner_skips,
    } = copy_read.value;
    skips.not_utf8 += inner_skips.not_utf8;
    skips.shape += inner_skips.shape;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let Some((path, in_bar)) = resolve_firefox_folder_path(row.parent, &folders) else {
            continue;
        };
        let Some((host, _)) = validate_http_url(&row.url, skips) else {
            continue;
        };
        let Some(title) = validate_title(&row.title, &host, skips) else {
            continue;
        };
        let bookmark_id = if !row.guid.is_empty() && !has_control_char(&row.guid) {
            row.guid
        } else {
            out.len().to_string()
        };
        out.push(RawBookmarkEntry {
            source_id: source.id,
            source_name: source.name,
            profile_folder: profile.folder_key.clone(),
            profile_display: profile_display.map(str::to_owned),
            bookmark_id,
            url: row.url,
            host,
            title,
            folders: path,
            in_bar,
        });
    }
    out
}

fn valid_id_attr(s: Option<&str>) -> Option<&str> {
    s.filter(|v| !v.is_empty() && !has_control_char(v))
}

struct FirefoxBookmarksQuery {
    folders: HashMap<i64, FirefoxFolder>,
    rows: Vec<FirefoxBookmarkRow>,
    skips: SkipCounts,
}

fn query_firefox_bookmarks(
    conn: &flash_store::rusqlite::Connection,
) -> Result<FirefoxBookmarksQuery, ForeignDbError> {
    let mut skips = SkipCounts::default();
    let mut folders = HashMap::new();
    let mut f_stmt = conn
        .prepare("SELECT id, parent, title, guid FROM moz_bookmarks WHERE type = 2")
        .map_err(map_prepare_error)?;
    let mut f_rows = f_stmt.query([])?;
    while let Some(row) = f_rows.next()? {
        let id: i64 = row.get(0)?;
        let parent: i64 = row.get(1).unwrap_or(0);
        let title = read_text_column(row.get_ref(2)?, &mut skips).unwrap_or_default();
        let guid = read_text_column(row.get_ref(3)?, &mut skips).unwrap_or_default();
        folders.insert(
            id,
            FirefoxFolder {
                parent,
                title,
                guid,
            },
        );
    }

    let mut out = Vec::new();
    let mut b_stmt = conn
        .prepare(
            "SELECT b.guid, b.title, p.url, b.parent \
             FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk \
             WHERE b.type = 1",
        )
        .map_err(map_prepare_error)?;
    let mut b_rows = b_stmt.query([])?;
    while let Some(row) = b_rows.next()? {
        let Some(guid) = read_text_column(row.get_ref(0)?, &mut skips) else {
            continue;
        };
        let Some(title) = read_text_column(row.get_ref(1)?, &mut skips) else {
            continue;
        };
        let Some(url) = read_text_column(row.get_ref(2)?, &mut skips) else {
            continue;
        };
        let parent: i64 = row.get(3).unwrap_or(0);
        out.push(FirefoxBookmarkRow {
            guid,
            title,
            url,
            parent,
        });
    }
    Ok(FirefoxBookmarksQuery {
        folders,
        rows: out,
        skips,
    })
}

/// Resolves a Firefox bookmark's parent chain into `(folder_segments, in_toolbar)`.
/// Returns `None` if the bookmark sits under the tags root (`tags________`) or hits a cycle.
pub(super) fn resolve_firefox_folder_path(
    start_parent: i64,
    folders: &HashMap<i64, FirefoxFolder>,
) -> Option<(Vec<String>, bool)> {
    let mut segments = Vec::new();
    let mut cur = start_parent;
    let mut seen = HashSet::new();

    for _ in 0..=MAX_BOOKMARK_DEPTH {
        if !seen.insert(cur) {
            return None;
        }
        let Some(folder) = folders.get(&cur) else {
            segments.reverse();
            return Some((segments, false));
        };
        match folder.guid.as_str() {
            FIREFOX_TAGS_GUID => return None,
            FIREFOX_ROOT_GUID => {
                segments.reverse();
                return Some((segments, false));
            }
            FIREFOX_MENU_GUID => {
                segments.push("Bookmarks Menu".to_owned());
                segments.reverse();
                return Some((segments, false));
            }
            FIREFOX_TOOLBAR_GUID => {
                segments.push("Bookmarks Toolbar".to_owned());
                segments.reverse();
                return Some((segments, true));
            }
            FIREFOX_UNFILED_GUID => {
                segments.push("Other Bookmarks".to_owned());
                segments.reverse();
                return Some((segments, false));
            }
            FIREFOX_MOBILE_GUID => {
                segments.push("Mobile Bookmarks".to_owned());
                segments.reverse();
                return Some((segments, false));
            }
            _ => {
                let name = folder.title.trim();
                if !name.is_empty() && !has_control_char(name) {
                    segments.push(name.to_owned());
                }
                if folder.parent <= 0 {
                    segments.reverse();
                    return Some((segments, false));
                }
                cur = folder.parent;
            }
        }
    }
    None
}

/// Merges history entries across browsers: exact URL dedup (newest visit wins), sorted newest
/// first then by visit count, capped at `MAX_HISTORY_ROWS`.
pub(crate) fn merge_history(
    entries: Vec<RawHistoryEntry>,
    skips: &mut SkipCounts,
) -> Vec<RawHistoryEntry> {
    let mut by_url: HashMap<String, RawHistoryEntry> = HashMap::with_capacity(entries.len());
    for entry in entries {
        match by_url.get_mut(&entry.url) {
            Some(existing) => {
                if entry.last_visit_ms > existing.last_visit_ms
                    || (entry.last_visit_ms == existing.last_visit_ms
                        && entry.visit_count > existing.visit_count)
                {
                    *existing = entry;
                }
            }
            None => {
                by_url.insert(entry.url.clone(), entry);
            }
        }
    }
    let mut merged: Vec<RawHistoryEntry> = by_url.into_values().collect();
    merged.sort_by(|a, b| {
        b.last_visit_ms
            .cmp(&a.last_visit_ms)
            .then_with(|| b.visit_count.cmp(&a.visit_count))
            .then_with(|| a.url.cmp(&b.url))
    });
    if merged.len() > MAX_HISTORY_ROWS {
        skips.cap += merged.len() - MAX_HISTORY_ROWS;
        merged.truncate(MAX_HISTORY_ROWS);
    }
    merged
}

/// Merges bookmark entries across browsers: exact URL dedup (first in source/table order wins),
/// capped at `MAX_BOOKMARKS`.
pub(crate) fn merge_bookmarks(
    entries: Vec<RawBookmarkEntry>,
    skips: &mut SkipCounts,
) -> Vec<RawBookmarkEntry> {
    let mut seen: HashSet<String> = HashSet::with_capacity(entries.len());
    let mut merged = Vec::with_capacity(entries.len().min(MAX_BOOKMARKS));
    for entry in entries {
        if !seen.insert(entry.url.clone()) {
            continue;
        }
        if merged.len() >= MAX_BOOKMARKS {
            skips.cap += 1;
            continue;
        }
        merged.push(entry);
    }
    merged
}
