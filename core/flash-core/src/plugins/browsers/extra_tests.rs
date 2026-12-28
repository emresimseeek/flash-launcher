//! Privacy, ranking, retry, normalization, tail-gating, and lifecycle tests for browsers.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use flash_index::Blocked;
use flash_store::rusqlite::{Connection, ErrorCode, ffi};
use flash_store::{ForeignDbError, read_private_copy};

use crate::abi::{BookmarkSource, Pick, Scope};
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::Error;
use crate::plugin::{Plugin, PluginView};
use crate::plugins::browsers::limits::{MAX_BOOKMARK_DEPTH, MAX_BROWSER_RESULTS};
use crate::plugins::browsers::profiles::{
    DiscoveredProfile, SkipCounts, check_path_allowed, discover_profiles, is_inside_container,
    is_other_volume, normalize_path_lexical,
};
use crate::plugins::browsers::readers::{
    ReadTimings, map_prepare_error, read_profile_bookmarks, read_profile_history,
    resolve_firefox_folder_path,
};
use crate::plugins::browsers::sources::{ACTIVE_SOURCES, resolve_data_dir};
use crate::plugins::browsers::tail::BrowsersTailPlugin;
use crate::plugins::browsers::{
    BookmarksPlugin, BrowserHistoryPlugin, BrowsersTailFlags, SuppliedBookmark,
};
use crate::plugins::commands::CommandsPlugin;
use crate::plugins::front_tab::markdown_link;
use crate::row_actions::RowActionKind;
use crate::search::Shared;
use crate::test_support::events::channel_sink;
use crate::test_support::records::db_reader;

use super::tests::{
    NOW_MS, create_chromium_history, seed_chrome_and_firefox_fixtures, start_browsers_core,
    wait_for_non_loading,
};

fn db_count(data_dir: &Path, table: &str) -> i64 {
    db_reader(data_dir)
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn dir_filenames(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn no_log_line_holds_a_marker() {
    let capture = crate::test_log::capture();
    let before_len = capture.all_lines().len();

    let dir = flash_testkit::Scratch::new("flash-core", "browsers_no_log_markers");
    let home = dir.path().join("home-marker-secret");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let chrome_dir = resolve_data_dir(chrome, &home, true);
    let chrome_def = chrome_dir.join("ProfileMarkerSecret");
    fs::create_dir_all(&chrome_def).unwrap();
    create_chromium_history(
        &chrome_def.join("History"),
        &[(
            1,
            "https://secret-history-marker.example.org/private-path",
            "SecretPageTitleMarker",
            5,
            NOW_MS - 60_000,
            0,
        )],
    );
    fs::write(
        chrome_dir.join("Local State"),
        r#"{"profile":{"info_cache":{"ProfileMarkerSecret":{"name":"SecretProfileMarker"},"ProfileSecondEmpty":{"name":"EmptySecondProfile"}}}}"#,
    )
    .unwrap();
    let chrome_second = chrome_dir.join("ProfileSecondEmpty");
    fs::create_dir_all(&chrome_second).unwrap();
    create_chromium_history(&chrome_second.join("History"), &[]);
    fs::write(
        chrome_second.join("Bookmarks"),
        r#"{"roots":{"bookmark_bar":{"type":"folder","name":"EmptyBar","children":[]}}}"#,
    )
    .unwrap();
    fs::write(
        chrome_def.join("Bookmarks"),
        r#"{"roots":{"bookmark_bar":{"type":"folder","name":"SecretFolderMarker","children":[{"type":"url","name":"SecretBookmarkMarker","url":"https://secret-bookmark-marker.example.org/item","guid":"bm-marker-1"}]}}}"#,
    )
    .unwrap();

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    let (qh, bh, h_rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "");
    assert_eq!(h_rows.len(), 1);
    let _ = core.activate(qh, bh, 0, Pick::Primary).unwrap();
    let _ = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "SecretProfileMarker");
    core.scope_left(Scope::BrowserHistory).unwrap();

    let (qb, bb, b_rows) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "");
    assert_eq!(b_rows.len(), 1);
    core.bookmarks_supply(
        BookmarkSource::Safari,
        &[SuppliedBookmark {
            id: "saf-marker-id".into(),
            title: "SecretSafariBookmarkMarker".into(),
            url: "https://secret-safari-marker.example.org/bm".into(),
            folder: "SecretSafariFolderMarker".into(),
        }],
    )
    .unwrap();
    let _ = core.activate(qb, bb, 0, Pick::Primary).unwrap();
    let _ = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "SecretSafari");
    core.scope_left(Scope::Bookmarks).unwrap();

    let forbidden = [
        "home-marker-secret",
        "ProfileMarkerSecret",
        "SecretProfileMarker",
        "secret-history-marker.example.org",
        "SecretPageTitleMarker",
        "SecretFolderMarker",
        "SecretBookmarkMarker",
        "secret-bookmark-marker.example.org",
        "SecretSafariBookmarkMarker",
        "secret-safari-marker.example.org",
        "SecretSafariFolderMarker",
        "saf-marker-id",
    ];
    let lines = &capture.all_lines()[before_len..];
    for line in lines {
        for needle in forbidden {
            assert!(
                !line.contains(needle),
                "privacy marker `{needle}` leaked in log line: {line}"
            );
        }
    }
}

#[test]
fn nothing_but_bookmark_frecency_is_written() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_privacy_writes");
    let home = dir.path().join("home");
    let data = dir.path().join("data");
    fs::create_dir_all(&home).unwrap();
    seed_chrome_and_firefox_fixtures(&home);

    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let chrome_hist = resolve_data_dir(chrome, &home, true)
        .join("Default")
        .join("History");
    let hist_bytes_before = fs::read(&chrome_hist).unwrap();

    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: data.clone(),
        home_dir: Some(home.clone()),
        clock: Some(Arc::new(CoreClock::fixed(NOW_MS))),
        events: Some(sink),
        browsers: true,
        row_controls: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.setting_set("browsers.enabled", "true").unwrap();

    // Activate a history item: nothing is written to query_picks or frecency.
    let (qh, bh, h_rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "flash");
    assert_eq!(h_rows.len(), 1);
    let _ = core.activate(qh, bh, 0, Pick::Primary).unwrap();
    let h_key = core.row_item_key(qh, bh, 0).unwrap();
    assert!(matches!(
        core.alias_add(&h_key, "fh"),
        Err(Error::InvalidArgument { what: "item_key" })
    ));
    assert!(matches!(
        core.hotkey_set(&h_key, "alt+1"),
        Err(Error::InvalidArgument { what: "item_key" })
    ));

    // Activate a bookmark with non-learning Action3: still 0 frecency rows.
    let (qb, bb, b_rows) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "rust");
    assert_eq!(b_rows.len(), 1);
    let b_key = core.row_item_key(qb, bb, 0).unwrap();
    assert_eq!(db_count(&data, "frecency"), 0);

    // Bookmark Action3 never writes frecency; Primary writes frecency only (never query_picks).
    let _ = core.activate(qb, bb, 0, Pick::Action3).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(db_count(&data, "frecency"), 0);

    let _ = core.activate(qb, bb, 0, Pick::Primary).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(db_count(&data, "frecency"), 1);
    assert_eq!(db_count(&data, "query_picks"), 0);

    // Bookmarks cannot be disabled, aliased, or hotkeyed, and row_actions omits DisableItem.
    let acts = core.row_actions(qb, bb, 0).unwrap();
    assert!(!acts.iter().any(|a| a.kind == RowActionKind::DisableItem));
    assert!(matches!(
        core.item_disable(&b_key),
        Err(Error::InvalidArgument { what: "item_key" })
    ));
    assert!(matches!(
        core.alias_add(&b_key, "rb"),
        Err(Error::InvalidArgument { what: "item_key" })
    ));
    assert!(matches!(
        core.hotkey_set(&b_key, "alt+2"),
        Err(Error::InvalidArgument { what: "item_key" })
    ));

    drop(core);
    assert_eq!(fs::read(&chrome_hist).unwrap(), hist_bytes_before);
}

#[test]
fn wal_and_rollback_journal_copies_read_cleanly() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_wal_journal");
    let home = dir.path().join("home");
    let cache = dir.path().join("cache");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let prof_dir = resolve_data_dir(chrome, &home, true).join("Default");
    fs::create_dir_all(&prof_dir).unwrap();

    // Active WAL database with an open writer keeping `-wal`/`-shm`.
    let wal_db = prof_dir.join("History");
    let conn = Connection::open(&wal_db).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute(
        "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT, \
         visit_count INTEGER DEFAULT 0, typed_count INTEGER DEFAULT 0, \
         last_visit_time INTEGER NOT NULL, hidden INTEGER DEFAULT 0)",
        [],
    )
    .unwrap();
    let chrome_us = (NOW_MS - 30_000) * 1_000 + super::readers::CHROMIUM_EPOCH_OFFSET_US;
    conn.execute(
        "INSERT INTO urls (id, url, title, visit_count, last_visit_time, hidden) \
         VALUES (1, 'https://wal.example.com/', 'WAL Page', 2, ?1, 0)",
        flash_store::rusqlite::params![chrome_us],
    )
    .unwrap();
    let before_names = dir_filenames(&prof_dir);
    let profile = DiscoveredProfile {
        folder_key: "Default".into(),
        display_name: "Default".into(),
        dir: prof_dir.clone(),
    };
    let mut timings = ReadTimings::default();
    let mut skips = SkipCounts::default();
    let rows = read_profile_history(
        chrome,
        &profile,
        false,
        NOW_MS - 86_400_000,
        &home,
        &cache,
        &Blocked::default(),
        &mut timings,
        &mut skips,
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "WAL Page");
    assert_eq!(dir_filenames(&prof_dir), before_names);
    assert!(dir_filenames(&cache).is_empty());
    drop(conn);

    // Stale rollback journal file beside main DB (`DELETE` mode) recovers in private copy only.
    let rb_dir = dir.path().join("rollback");
    fs::create_dir_all(&rb_dir).unwrap();
    let rb_db = rb_dir.join("History");
    create_chromium_history(
        &rb_db,
        &[(
            2,
            "https://rb.example.com/",
            "RB Page",
            1,
            NOW_MS - 1_000,
            0,
        )],
    );
    fs::write(rb_dir.join("History-journal"), b"").unwrap();
    let rb_profile = DiscoveredProfile {
        folder_key: "Default".into(),
        display_name: "Default".into(),
        dir: rb_dir.clone(),
    };
    let rb_rows = read_profile_history(
        chrome,
        &rb_profile,
        false,
        NOW_MS - 86_400_000,
        &home,
        &cache,
        &Blocked::default(),
        &mut timings,
        &mut skips,
    );
    assert_eq!(rb_rows.len(), 1);
    assert!(rb_dir.join("History-journal").exists());
    assert!(dir_filenames(&cache).is_empty());
}

#[test]
fn prepare_errors_preserve_retryable_sqlite_failures_and_retry() {
    let busy = flash_store::rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_BUSY), None);
    assert!(matches!(map_prepare_error(busy), ForeignDbError::Sqlite(_)));
    let corrupt =
        flash_store::rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_CORRUPT), None);
    assert!(matches!(
        map_prepare_error(corrupt),
        ForeignDbError::Sqlite(_)
    ));
    let unknown =
        flash_store::rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_ERROR), None);
    assert!(matches!(
        map_prepare_error(unknown),
        ForeignDbError::UnknownSchema
    ));
    assert!(unknown_code_check(ErrorCode::Unknown));

    // Simulate a torn first copy attempt returning SQLITE_CORRUPT on prepare, then succeeding on retry.
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_retry_corrupt");
    let db = dir.path().join("History");
    let cache = dir.path().join("cache");
    create_chromium_history(
        &db,
        &[(1, "https://retry.example/", "Retry", 1, NOW_MS - 1_000, 0)],
    );
    let attempts = std::cell::Cell::new(0);
    let res = read_private_copy(&db, &cache, 1_048_576, |conn| {
        let n = attempts.get();
        attempts.set(n + 1);
        if n == 0 {
            return Err(map_prepare_error(
                flash_store::rusqlite::Error::SqliteFailure(
                    ffi::Error::new(ffi::SQLITE_CORRUPT),
                    None,
                ),
            ));
        }
        let title: String =
            conn.query_row("SELECT title FROM urls WHERE id = 1", [], |r| r.get(0))?;
        Ok(title)
    })
    .unwrap();
    assert_eq!(attempts.get(), 2);
    assert_eq!(res.value, "Retry");
}

fn unknown_code_check(code: ErrorCode) -> bool {
    code == ErrorCode::Unknown
}

#[test]
fn scope_left_and_switch_free_the_views_and_reject_late_safari() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_scope_leave");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    seed_chrome_and_firefox_fixtures(&home);

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    let (_, _, rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "Mozilla");
    assert_eq!(rows.len(), 1);

    // Entering Bookmarks releases BrowserHistory; leaving Bookmarks releases Bookmarks.
    let (_, _, bm_rows) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "Mozilla Home");
    assert_eq!(bm_rows.len(), 1);
    core.scope_left(Scope::Bookmarks).unwrap();

    // Direct plugin check: leaving clears view & late Safari supply after leave is dropped safely.
    let shared = Shared::new();
    let flag_enabled = Arc::new(AtomicBool::new(true));
    let tail_flags = Arc::new(BrowsersTailFlags::default());
    let bm = BookmarksPlugin::new(
        true,
        Arc::clone(&flag_enabled),
        Arc::clone(&tail_flags),
        Some(home),
        dir.path().join("cache"),
        shared,
        Arc::new(AtomicBool::new(false)),
    );
    bm.ensure_loading();
    bm.leave_scope();
    bm.supply_safari(vec![SuppliedBookmark {
        id: "late-1".into(),
        title: "Late Safari".into(),
        url: "https://late.example.com/".into(),
        folder: String::new(),
    }]);
    assert!(bm.view().slot_of("safari/default/late-1").is_none());
    bm.shutdown();

    let cmds = Arc::new(CommandsPlugin::new());
    let hist = BrowserHistoryPlugin::new(
        true,
        flag_enabled,
        tail_flags,
        cmds,
        None,
        dir.path().join("cache2"),
        Arc::new(CoreClock::fixed(NOW_MS)),
        Shared::new(),
        Arc::new(AtomicBool::new(false)),
    );
    hist.leave_scope();
    hist.shutdown();
}

#[test]
fn empty_bookmarks_orders_learned_frecency_ahead_of_bar() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_frecency_empty");
    let home = dir.path().join("home");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let prof_dir = resolve_data_dir(chrome, &home, true).join("Default");
    fs::create_dir_all(&prof_dir).unwrap();

    let mut bar_children = Vec::new();
    for i in 0..52 {
        bar_children.push(format!(
            r#"{{"type":"url","name":"Bar {i}","url":"https://bar{i}.example.com/","guid":"bar-{i}"}}"#
        ));
    }
    let json = format!(
        r#"{{"roots":{{"bookmark_bar":{{"type":"folder","name":"Bar","children":[{}]}},"other":{{"type":"folder","name":"Other","children":[{{"type":"url","name":"Target Deep Other","url":"https://other-fav.example.com/","guid":"target-other"}}]}}}}}}"#,
        bar_children.join(",")
    );
    fs::write(prof_dir.join("Bookmarks"), json).unwrap();

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    let (q, b, hits) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "Target Deep Other");
    assert_eq!(hits.len(), 1);
    let _ = core.activate(q, b, 0, Pick::Primary).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    let (_, _, empty_rows) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "");
    assert_eq!(empty_rows.len(), MAX_BROWSER_RESULTS);
    assert_eq!(empty_rows[0].title, "Target Deep Other");
}

#[test]
fn non_empty_history_breaks_same_tier_ties_by_recency_then_visits() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_history_recency_ties");
    let home = dir.path().join("home");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let prof_dir = resolve_data_dir(chrome, &home, true).join("Default");
    fs::create_dir_all(&prof_dir).unwrap();
    create_chromium_history(
        &prof_dir.join("History"),
        &[
            (
                1,
                "https://alpha-old.example/",
                "Alpha Old",
                50,
                NOW_MS - 300_000,
                0,
            ),
            (
                2,
                "https://alpha-tie-low.example/",
                "Alpha Equal Time Low Visits",
                2,
                NOW_MS - 100_000,
                0,
            ),
            (
                3,
                "https://alpha-tie-high.example/",
                "Alpha Equal Time High Visits Longer",
                20,
                NOW_MS - 100_000,
                0,
            ),
            (
                4,
                "https://alpha-new.example/",
                "Alpha Very Long Newest Title",
                1,
                NOW_MS - 10_000,
                0,
            ),
        ],
    );

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();
    let _ = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "");
    let (_, _, rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "alpha");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "Alpha Very Long Newest Title",
            "Alpha Equal Time High Visits Longer",
            "Alpha Equal Time Low Visits",
            "Alpha Old",
        ]
    );
}

#[test]
fn tail_plugin_answers_in_bookmarks_and_hides_on_disable() {
    let enabled = Arc::new(AtomicBool::new(true));
    let flags = Arc::new(BrowsersTailFlags::default());
    flags
        .safari_blocked
        .store(true, std::sync::atomic::Ordering::Release);
    let tail = BrowsersTailPlugin::new(true, false, Arc::clone(&enabled), Arc::clone(&flags));

    assert!(tail.answers_in(Scope::BrowserHistory));
    assert!(tail.answers_in(Scope::Bookmarks));

    let view = tail.view_in(Scope::Bookmarks, "", 0, "", 1);
    let query_text = flash_search::FoldedQuery::new();
    let boosts = flash_search::Boosts::EMPTY;
    let mut matcher = flash_search::DefaultMatcher::new();
    let mut cands = Vec::new();
    let mut q = flash_search::Query {
        raw: "",
        folded: &query_text,
        matcher: &mut matcher,
        boosts,
        chunk: 64,
        candidates: &mut cands,
    };
    let mut sink = flash_search::Sink::new(10);
    view.search(&mut q, &mut sink);
    let expected = usize::from(cfg!(target_os = "macos"));
    assert_eq!(sink.finish().len(), expected);

    enabled.store(false, std::sync::atomic::Ordering::Release);
    let disabled_view = tail.view_in(Scope::Bookmarks, "", 0, "", 2);
    let mut sink2 = flash_search::Sink::new(10);
    let mut q2 = flash_search::Query {
        raw: "",
        folded: &query_text,
        matcher: &mut matcher,
        boosts,
        chunk: 64,
        candidates: &mut cands,
    };
    disabled_view.search(&mut q2, &mut sink2);
    assert_eq!(sink2.finish().len(), 0);
}

#[test]
fn profiles_traversal_dot_depth_cap_and_empty_guid_fallbacks() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_traversal_caps");
    let home = dir.path().join("home");
    let firefox = ACTIVE_SOURCES.iter().find(|s| s.id == "firefox").unwrap();
    let ff_dir = resolve_data_dir(firefox, &home, true);
    fs::create_dir_all(&ff_dir).unwrap();

    // Traversal `..` into Containers and into a blocked path must be normalized and rejected.
    fs::write(
        ff_dir.join("profiles.ini"),
        "[Profile0]\nName=Cont\nIsRelative=1\nPath=../../../../../../Users/tester/Library/Containers/com.apple.Safari/Data\n\
         [Profile1]\nName=Blocked\nIsRelative=1\nPath=../../BlockedTarget\n",
    )
    .unwrap();
    let blocked_target = normalize_path_lexical(&ff_dir.join("../../BlockedTarget"));
    let blocked = Blocked::new([blocked_target.to_string_lossy().into_owned()]);
    let mut skips = SkipCounts::default();
    let ff_found = discover_profiles(firefox, &ff_dir, &home, &blocked, &mut skips);
    assert!(ff_found.is_empty());
    assert_eq!(skips.container, 1);
    assert_eq!(skips.blocked, 1);

    // Chromium `Local State` "." must be rejected while keeping valid sibling profiles.
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let ch_dir = resolve_data_dir(chrome, &home, true);
    fs::create_dir_all(&ch_dir).unwrap();
    fs::write(
        ch_dir.join("Local State"),
        r#"{"profile":{"info_cache":{".":{"name":"Dot"},"Default":{"name":"Main"}}}}"#,
    )
    .unwrap();
    let ch_found = discover_profiles(chrome, &ch_dir, &home, &Blocked::default(), &mut skips);
    assert_eq!(ch_found.len(), 1);
    assert_eq!(ch_found[0].folder_key, "Default");

    // Firefox folder depth > MAX_BOOKMARK_DEPTH returns None rather than truncated folders.
    let mut folders = HashMap::new();
    let too_deep = i64::try_from(MAX_BOOKMARK_DEPTH).unwrap() + 2;
    for i in 1..=too_deep {
        folders.insert(
            i,
            super::readers::FirefoxFolder {
                parent: i - 1,
                title: format!("F{i}"),
                guid: format!("g-{i}"),
            },
        );
    }
    assert!(resolve_firefox_folder_path(too_deep, &folders).is_none());

    // Chromium empty guid "" must fall back to non-empty id rather than index.
    let prof_dir = ch_dir.join("Default");
    fs::create_dir_all(&prof_dir).unwrap();
    fs::write(
        prof_dir.join("Bookmarks"),
        r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Fallback ID","url":"https://legacy.example/","guid":"","id":"42"}]}}}"#,
    )
    .unwrap();
    let bm_rows = read_profile_bookmarks(
        chrome,
        &DiscoveredProfile {
            folder_key: "Default".into(),
            display_name: "Default".into(),
            dir: prof_dir,
        },
        false,
        &home,
        &dir.path().join("cache"),
        &Blocked::default(),
        &mut ReadTimings::default(),
        &mut skips,
    );
    assert_eq!(bm_rows[0].bookmark_id, "42");
    assert_eq!(
        markdown_link("Title", "https://example.com/(a)"),
        "[Title](https://example.com/%28a%29)"
    );
}

fn search_plugin_titles(view: &dyn PluginView, query: &str) -> Vec<String> {
    let mut query_text = flash_search::FoldedQuery::new();
    query_text.set(query);
    let boosts = flash_search::Boosts::EMPTY;
    let mut matcher = flash_search::DefaultMatcher::new();
    let mut cands = Vec::new();
    let mut q = flash_search::Query {
        raw: query,
        folded: &query_text,
        matcher: &mut matcher,
        boosts,
        chunk: 64,
        candidates: &mut cands,
    };
    let mut sink = flash_search::Sink::new(50);
    view.search(&mut q, &mut sink);
    let hits = sink.finish();
    let input = crate::plugin::RowInput {
        raw: query,
        folded: &query_text,
        query_no: 1,
    };
    let mut scratch = crate::plugin::RowScratch::default();
    hits.iter()
        .filter_map(|h| {
            view.row(h, &input, &mut scratch)
                .map(|r| r.title.to_owned())
        })
        .collect()
}

fn wait_until_loaded(flag: &AtomicBool, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while flag.load(std::sync::atomic::Ordering::Acquire) && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(
        !flag.load(std::sync::atomic::Ordering::Acquire),
        "timed out waiting for loader completion"
    );
}

#[test]
fn history_retrigger_after_cancel_discards_stale_visit_and_runs_new_work() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_hist_retrigger");
    let home1 = dir.path().join("home1");
    let home2 = dir.path().join("home2");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    for (home, url, title) in [
        (&home1, "https://visit1.example/", "Visit 1 Stale Page"),
        (&home2, "https://visit2.example/", "Visit 2 Fresh Page"),
    ] {
        let prof = resolve_data_dir(chrome, home, true).join("Default");
        fs::create_dir_all(&prof).unwrap();
        create_chromium_history(
            &prof.join("History"),
            &[(1, url, title, 1, NOW_MS - 1_000, 0)],
        );
    }

    let tail_flags = Arc::new(BrowsersTailFlags::default());
    let hist = BrowserHistoryPlugin::new(
        true,
        Arc::new(AtomicBool::new(true)),
        Arc::clone(&tail_flags),
        Arc::new(CommandsPlugin::new()),
        None,
        dir.path().join("cache"),
        Arc::new(CoreClock::fixed(NOW_MS)),
        Shared::new(),
        Arc::new(AtomicBool::new(false)),
    );

    crate::test_support::load_hold::hold(&home1);
    hist.set_home_override(home1.clone());
    hist.ensure_loading();
    assert!(
        crate::test_support::load_hold::wait_until_waiting(&home1, Duration::from_secs(5)),
        "visit 1 must reach commit gate"
    );

    hist.leave_scope();
    hist.set_home_override(home2);
    hist.ensure_loading();
    crate::test_support::load_hold::release(&home1);

    // Wait for Visit 2 to finish (Wait until `view` shows Visit 2 or `history_loading` flips false
    // after Visit 2 commits).
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let titles = search_plugin_titles(hist.view().as_ref(), "");
        if titles == vec!["Visit 2 Fresh Page".to_owned()] {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Visit 2 did not load fresh page; saw {titles:?}"
        );
        std::thread::yield_now();
    }
    assert!(
        !tail_flags
            .history_loading
            .load(std::sync::atomic::Ordering::Acquire)
    );
    hist.shutdown();
}

#[test]
fn bookmarks_retrigger_and_stale_safari_supply_respect_visit_generation() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_bm_retrigger");
    let home1 = dir.path().join("home1");
    let home2 = dir.path().join("home2");
    let cache = dir.path().join("cache");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    for (home, url, title) in [
        (&home1, "https://bm1.example/", "BM Visit 1"),
        (&home2, "https://bm2.example/", "BM Visit 2"),
    ] {
        let prof = resolve_data_dir(chrome, home, true).join("Default");
        fs::create_dir_all(&prof).unwrap();
        let json = format!(
            r#"{{"roots":{{"bookmark_bar":{{"type":"folder","name":"Bar","children":[{{"type":"url","name":"{title}","url":"{url}","guid":"g-1"}}]}}}}}}"#
        );
        fs::write(prof.join("Bookmarks"), json).unwrap();
    }

    let tail_flags = Arc::new(BrowsersTailFlags::default());
    let bm = Arc::new(BookmarksPlugin::new(
        true,
        Arc::new(AtomicBool::new(true)),
        Arc::clone(&tail_flags),
        None,
        cache.clone(),
        Shared::new(),
        Arc::new(AtomicBool::new(false)),
    ));

    // Part A: retrigger while Visit 1 is paused at commit must discard Visit 1 and load Visit 2.
    crate::test_support::load_hold::hold(&home1);
    bm.set_home_override(home1.clone());
    bm.ensure_loading();
    assert!(
        crate::test_support::load_hold::wait_until_waiting(&home1, Duration::from_secs(5)),
        "bookmarks visit 1 must reach commit gate"
    );
    bm.leave_scope();
    bm.set_home_override(home2.clone());
    bm.ensure_loading();
    crate::test_support::load_hold::release(&home1);

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let titles = search_plugin_titles(bm.view().as_ref(), "");
        if titles == vec!["BM Visit 2".to_owned()] {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Visit 2 did not load; saw {titles:?}"
        );
        std::thread::yield_now();
    }
    wait_until_loaded(&tail_flags.bookmarks_loading, Duration::from_secs(2));

    // Part B: supply_safari in Visit 2 paused mid-merge must NOT clobber Visit 3.
    let supply_gate = cache.join("supply");
    fs::create_dir_all(&cache).unwrap();
    crate::test_support::load_hold::hold(&supply_gate);
    let bm_bg = Arc::clone(&bm);
    let handle = std::thread::spawn(move || {
        bm_bg.supply_safari(vec![SuppliedBookmark {
            id: "saf-stale".into(),
            title: "Stale Safari".into(),
            url: "https://stale-safari.example/".into(),
            folder: String::new(),
        }]);
    });
    assert!(
        crate::test_support::load_hold::wait_until_waiting(&supply_gate, Duration::from_secs(5)),
        "supply_safari must reach swap gate"
    );

    bm.leave_scope();
    bm.set_home_override(home1);
    bm.ensure_loading();
    let deadline2 = Instant::now() + Duration::from_secs(5);
    loop {
        let titles = search_plugin_titles(bm.view().as_ref(), "");
        if titles == vec!["BM Visit 1".to_owned()] {
            break;
        }
        assert!(
            Instant::now() < deadline2,
            "Visit 3 did not load; saw {titles:?}"
        );
        std::thread::yield_now();
    }
    wait_until_loaded(&tail_flags.bookmarks_loading, Duration::from_secs(2));

    crate::test_support::load_hold::release(&supply_gate);
    handle.join().unwrap();

    let final_titles = search_plugin_titles(bm.view().as_ref(), "");
    assert_eq!(final_titles, vec!["BM Visit 1".to_owned()]);
    bm.shutdown();
}

#[test]
fn bookmarks_uppercase_scheme_is_stripped_from_search_key() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_bm_scheme_case");
    let home = dir.path().join("home");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let prof = resolve_data_dir(chrome, &home, true).join("Default");
    fs::create_dir_all(&prof).unwrap();
    fs::write(
        prof.join("Bookmarks"),
        r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Docs","url":"HTTPS://Example.COM/Path","guid":"g-upper"},{"type":"url","name":"Plain","url":"Http://Plain.ORG/Page","guid":"g-mixed"}]}}}"#,
    )
    .unwrap();

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    let (_, _, all_rows) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "");
    assert_eq!(all_rows.len(), 2);

    // Stripped uppercase schemes must not match `https` or `http`, while host/path still match.
    let (_, _, upper_https_hits) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "https");
    assert_eq!(upper_https_hits.len(), 0);
    let (_, _, mixed_http_hits) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "http");
    assert_eq!(mixed_http_hits.len(), 0);
    let (_, _, host_hits) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "example.com");
    assert_eq!(host_hits.len(), 1);
    assert_eq!(host_hits[0].title, "Docs");
    let (_, _, plain_hits) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "plain.org");
    assert_eq!(plain_hits.len(), 1);
    assert_eq!(plain_hits[0].title, "Plain");
}

#[test]
fn mixed_case_containers_and_volumes_are_rejected_without_stat() {
    let home = Path::new("/Users/tester");
    assert!(is_inside_container(Path::new(
        "/Users/tester/library/containers/com.apple.Safari/Data"
    )));
    assert!(is_inside_container(Path::new(
        "/Users/tester/LIBRARY/GROUP CONTAINERS/group.com.apple.notes"
    )));

    let mut skips = SkipCounts::default();
    assert!(!check_path_allowed(
        Path::new("/Users/tester/library/containers/com.apple.Safari/Data"),
        home,
        &Blocked::default(),
        &mut skips
    ));
    assert_eq!(skips.container, 1);

    #[cfg(target_os = "macos")]
    {
        assert!(is_other_volume(Path::new("/volumes/ExternalDrive"), home));
        assert!(is_other_volume(
            Path::new("/VoLuMeS/ExternalDrive/Sub"),
            home
        ));
        assert!(!check_path_allowed(
            Path::new("/volumes/ExternalDrive/History"),
            home,
            &Blocked::default(),
            &mut skips
        ));
        assert_eq!(skips.other_volume, 1);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = is_other_volume;
}

#[test]
fn safari_supplied_mid_build_is_merged_before_loaded() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_safari_mid_build");
    let home = dir.path().join("home");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let prof = resolve_data_dir(chrome, &home, true).join("Default");
    fs::create_dir_all(&prof).unwrap();
    fs::write(
        prof.join("Bookmarks"),
        r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Chrome First","url":"https://chrome.example.org/","guid":"c1"}]}}}"#,
    )
    .unwrap();

    let tail_flags = Arc::new(BrowsersTailFlags::default());
    let bm = Arc::new(BookmarksPlugin::new(
        true,
        Arc::new(AtomicBool::new(true)),
        Arc::clone(&tail_flags),
        None,
        dir.path().join("cache"),
        Shared::new(),
        Arc::new(AtomicBool::new(false)),
    ));
    crate::test_support::load_hold::hold(&home);
    bm.set_home_override(home.clone());
    bm.ensure_loading();
    assert!(
        crate::test_support::load_hold::wait_until_waiting(&home, Duration::from_secs(5)),
        "bookmarks load must pause at build gate"
    );

    // Supply Safari while run_bookmarks_load is between taking pending_safari and committing Loaded.
    bm.supply_safari(vec![SuppliedBookmark {
        id: "saf-mid-build".into(),
        title: "Safari Mid Build".into(),
        url: "https://safari.example.org/".into(),
        folder: "Favorites".into(),
    }]);
    crate::test_support::load_hold::release(&home);
    wait_until_loaded(&tail_flags.bookmarks_loading, Duration::from_secs(5));

    let titles = search_plugin_titles(bm.view().as_ref(), "");
    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"Chrome First".to_owned()));
    assert!(titles.contains(&"Safari Mid Build".to_owned()));
    bm.shutdown();
}

#[test]
fn validate_http_url_handles_multibyte_utf8_prefix_without_panic() {
    let mut skips = SkipCounts::default();
    assert_eq!(
        super::readers::validate_http_url("€€€://example.com", &mut skips),
        None
    );
    assert_eq!(
        super::readers::validate_http_url("€€://example.com", &mut skips),
        None
    );
    assert_eq!(skips.scheme, 2);
    assert!(super::readers::validate_http_url("https://€€€.example.org/p", &mut skips).is_some());
}
