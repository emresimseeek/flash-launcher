//! Unit and integration tests for browser history and bookmarks plugins.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use flash_index::Blocked;
use flash_store::rusqlite::Connection;

use crate::abi::{BookmarkSource, Pick, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::Error;
#[cfg(target_os = "macos")]
use crate::plugins::apps::AppRecord;
use crate::plugins::browsers::SuppliedBookmark;
use crate::plugins::browsers::ini::parse_firefox_profiles_ini;
use crate::plugins::browsers::limits::{MAX_BOOKMARKS, MAX_HISTORY_ROWS, MAX_KEY_URL_BYTES};
use crate::plugins::browsers::profiles::{
    SkipCounts, check_path_allowed, discover_profiles, is_inside_container,
};
#[cfg(target_os = "macos")]
use crate::plugins::browsers::readers::SAFARI_EPOCH_OFFSET_SECS;
use crate::plugins::browsers::readers::{
    CHROMIUM_EPOCH_OFFSET_US, RawBookmarkEntry, RawHistoryEntry, capped_url_key, merge_bookmarks,
    merge_history, validate_http_url, validate_title,
};
use crate::plugins::browsers::sources::{
    ACTIVE_SOURCES, MAC_SOURCES, WINDOWS_SOURCES, resolve_data_dir,
};
use crate::plugins::front_tab::markdown_link;
use crate::row_actions::RowActionKind;
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};

// Fixed test clock: 2026-12-01T12:00:00Z in Unix ms.
pub(super) const NOW_MS: i64 = 1_796_126_400_000;

pub(super) fn create_chromium_history(db_path: &Path, rows: &[(i64, &str, &str, i64, i64, i64)]) {
    let conn = Connection::open(db_path).unwrap();
    conn.execute(
        "CREATE TABLE urls (\
            id INTEGER PRIMARY KEY, \
            url TEXT NOT NULL, \
            title TEXT, \
            visit_count INTEGER DEFAULT 0, \
            typed_count INTEGER DEFAULT 0, \
            last_visit_time INTEGER NOT NULL, \
            hidden INTEGER DEFAULT 0\
        )",
        [],
    )
    .unwrap();
    for (id, url, title, visits, unix_ms, hidden) in rows {
        let chrome_us = unix_ms * 1_000 + CHROMIUM_EPOCH_OFFSET_US;
        conn.execute(
            "INSERT INTO urls (id, url, title, visit_count, last_visit_time, hidden) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            flash_store::rusqlite::params![id, url, title, visits, chrome_us, hidden],
        )
        .unwrap();
    }
}

pub(super) fn create_firefox_places(
    db_path: &Path,
    places: &[(i64, &str, &str, i64, i64, i64)],
    folders: &[(i64, i64, &str, &str)],
    bookmarks: &[(i64, i64, i64, &str, &str)],
) {
    let conn = Connection::open(db_path).unwrap();
    conn.execute(
        "CREATE TABLE moz_places (\
            id INTEGER PRIMARY KEY, \
            url TEXT NOT NULL, \
            title TEXT, \
            visit_count INTEGER DEFAULT 0, \
            hidden INTEGER DEFAULT 0, \
            frecency INTEGER DEFAULT 0, \
            last_visit_date INTEGER\
        )",
        [],
    )
    .unwrap();
    conn.execute(
        "CREATE TABLE moz_bookmarks (\
            id INTEGER PRIMARY KEY, \
            type INTEGER, \
            fk INTEGER, \
            parent INTEGER, \
            title TEXT, \
            guid TEXT\
        )",
        [],
    )
    .unwrap();
    for (id, url, title, visits, unix_ms, hidden) in places {
        let ff_us = unix_ms * 1_000;
        conn.execute(
            "INSERT INTO moz_places (id, url, title, visit_count, hidden, last_visit_date) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            flash_store::rusqlite::params![id, url, title, visits, hidden, ff_us],
        )
        .unwrap();
    }
    for (id, parent, title, guid) in folders {
        conn.execute(
            "INSERT INTO moz_bookmarks (id, type, fk, parent, title, guid) \
             VALUES (?1, 2, NULL, ?2, ?3, ?4)",
            flash_store::rusqlite::params![id, parent, title, guid],
        )
        .unwrap();
    }
    for (id, fk, parent, title, guid) in bookmarks {
        conn.execute(
            "INSERT INTO moz_bookmarks (id, type, fk, parent, title, guid) \
             VALUES (?1, 1, ?2, ?3, ?4, ?5)",
            flash_store::rusqlite::params![id, fk, parent, title, guid],
        )
        .unwrap();
    }
}

#[cfg(target_os = "macos")]
pub(super) fn create_safari_history(
    db_path: &Path,
    items: &[(i64, &str, i64)],
    visits: &[(i64, &str, i64)],
) {
    let conn = Connection::open(db_path).unwrap();
    conn.execute(
        "CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT NOT NULL, visit_count INTEGER)",
        [],
    )
    .unwrap();
    conn.execute(
        "CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, title TEXT, visit_time REAL)",
        [],
    )
    .unwrap();
    for (id, url, count) in items {
        conn.execute(
            "INSERT INTO history_items (id, url, visit_count) VALUES (?1, ?2, ?3)",
            flash_store::rusqlite::params![id, url, count],
        )
        .unwrap();
    }
    for (idx, (item_id, title, unix_ms)) in visits.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "test fixture timestamp")]
        let secs = (*unix_ms as f64 / 1_000.0) - SAFARI_EPOCH_OFFSET_SECS as f64;
        let row_id = i64::try_from(idx + 1).unwrap();
        conn.execute(
            "INSERT INTO history_visits (id, history_item, title, visit_time) VALUES (?1, ?2, ?3, ?4)",
            flash_store::rusqlite::params![row_id, item_id, title, secs],
        )
        .unwrap();
    }
}

pub(super) fn start_browsers_core(
    data_dir: &Path,
    home_dir: &Path,
    browsers_flag: bool,
) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let cfg = CoreConfig {
        data_dir: data_dir.to_path_buf(),
        home_dir: Some(home_dir.to_path_buf()),
        clock: Some(Arc::new(CoreClock::fixed(NOW_MS))),
        events: Some(sink),
        browsers: browsers_flag,
        ..CoreConfig::default()
    };
    let core = Core::new(cfg).unwrap();
    (core, rx)
}

pub(super) fn scope_req(scope: Scope, text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

pub(super) fn wait_for_non_loading(
    core: &Core,
    rx: &Receiver<Got>,
    scope: Scope,
    query: &str,
) -> (u64, u64, Vec<crate::test_support::block::Row>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let q = core.search(&scope_req(scope, query)).unwrap();
        let mut last_rows = Vec::new();
        let mut last_block = 0;
        let inner_deadline = Instant::now() + Duration::from_secs(2);
        let mut got_result = false;
        while Instant::now() < inner_deadline {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(Got::Results {
                    query_no,
                    block_no,
                    rows,
                    ..
                }) if query_no == q => {
                    last_rows = rows;
                    last_block = block_no;
                    got_result = true;
                    break;
                }
                Ok(_) | Err(_) => {}
            }
        }
        let still_loading =
            !got_result || last_rows.iter().any(|r| r.icon_key == "browsers.loading");
        if !still_loading || Instant::now() >= deadline {
            return (q, last_block, last_rows);
        }
        let _ = rx.recv_timeout(Duration::from_millis(50));
    }
}

#[test]
fn source_ids_are_unique_per_os() {
    for table in [MAC_SOURCES, WINDOWS_SOURCES] {
        let mut ids = HashSet::new();
        for src in table {
            assert!(ids.insert(src.id), "duplicate source id {}", src.id);
            assert_ne!(src.name, "");
            assert_ne!(src.rel_segments, [] as [&str; 0]);
        }
    }
}

#[test]
fn windows_app_ids_ship_empty() {
    for src in WINDOWS_SOURCES {
        assert!(
            src.app_id.is_empty(),
            "Windows source {} must ship with empty app_id until verified",
            src.id
        );
    }
}

#[test]
fn no_source_path_is_inside_a_container() {
    let fake_home = Path::new("/Users/tester");
    for src in MAC_SOURCES {
        let path = resolve_data_dir(src, fake_home, true);
        assert!(
            !is_inside_container(&path),
            "source {} resolved inside container: {}",
            src.id,
            path.display()
        );
    }
}

#[test]
fn ini_reader_parses_relative_absolute_and_ignores_comments() {
    let text = "\
; top comment
# hash comment
[General]
StartWithLastProfile=1

[Profile0]
Name=default-release
IsRelative=1
Path=Profiles/abc.default

[Profile1]
Name=Work
IsRelative=0
Path=/opt/ff-work
UnknownKey=ignored
";
    let profiles = parse_firefox_profiles_ini(text);
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0].name.as_deref(), Some("default-release"));
    assert!(profiles[0].is_relative);
    assert_eq!(profiles[0].path, "Profiles/abc.default");
    assert_eq!(profiles[1].name.as_deref(), Some("Work"));
    assert!(!profiles[1].is_relative);
    assert_eq!(profiles[1].path, "/opt/ff-work");
}

#[test]
fn chromium_local_state_and_fallback_discovery() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_profiles");
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let data = resolve_data_dir(chrome, dir.path(), true);
    fs::create_dir_all(data.join("Default")).unwrap();
    fs::create_dir_all(data.join("Profile 1")).unwrap();
    fs::write(
        data.join("Local State"),
        r#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"name":"Work"}}}}"#,
    )
    .unwrap();

    let mut skips = SkipCounts::default();
    let profiles = discover_profiles(chrome, &data, dir.path(), &Blocked::default(), &mut skips);
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0].display_name, "Personal");
    assert_eq!(profiles[1].display_name, "Work");

    // Without Local State, fallback finds immediate subfolders holding History or Bookmarks.
    fs::remove_file(data.join("Local State")).unwrap();
    fs::write(data.join("Default").join("History"), b"").unwrap();
    let fallback = discover_profiles(chrome, &data, dir.path(), &Blocked::default(), &mut skips);
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].folder_key, "Default");
}

#[test]
fn url_and_title_validation_rules() {
    let mut skips = SkipCounts::default();
    assert!(validate_http_url("javascript:alert(1)", &mut skips).is_none());
    assert!(validate_http_url("file:///etc/passwd", &mut skips).is_none());
    assert!(validate_http_url("chrome://settings", &mut skips).is_none());
    assert_eq!(skips.scheme, 3);

    let too_long = format!("https://example.com/{}", "a".repeat(9000));
    assert!(validate_http_url(&too_long, &mut skips).is_none());
    assert_eq!(skips.url_too_long, 1);

    assert!(validate_http_url("https://example.com/\x07bad", &mut skips).is_none());
    assert_eq!(skips.shape, 1);

    let (host, hp) =
        validate_http_url("https://github.com/emresimseeek/flash", &mut skips).unwrap();
    assert_eq!(host, "github.com");
    assert_eq!(hp, "github.com/emresimseeek/flash");

    assert_eq!(
        validate_title("", "github.com", &mut skips).as_deref(),
        Some("github.com")
    );
    assert!(validate_title("bad\x00title", "github.com", &mut skips).is_none());

    let long_hp = "a".repeat(1000);
    assert_eq!(capped_url_key(&long_hp).len(), MAX_KEY_URL_BYTES);
}

#[test]
fn merge_rules_dedup_history_newest_wins_and_bookmarks_first_wins() {
    let mut skips = SkipCounts::default();
    let h1 = RawHistoryEntry {
        source_id: "chrome",
        source_name: "Chrome",
        profile_folder: "Default".into(),
        profile_display: None,
        row_id: "1".into(),
        url: "https://example.com/a".into(),
        host_and_path: "example.com/a".into(),
        title: "Old".into(),
        visit_count: 5,
        last_visit_ms: NOW_MS - 10_000,
    };
    let h2 = RawHistoryEntry {
        source_id: "firefox",
        source_name: "Firefox",
        profile_folder: "p1".into(),
        profile_display: None,
        row_id: "2".into(),
        url: "https://example.com/a".into(),
        host_and_path: "example.com/a".into(),
        title: "New".into(),
        visit_count: 1,
        last_visit_ms: NOW_MS - 1_000,
    };
    let merged_h = merge_history(vec![h1, h2], &mut skips);
    assert_eq!(merged_h.len(), 1);
    assert_eq!(merged_h[0].source_id, "firefox");
    assert_eq!(merged_h[0].title, "New");
    assert!(merged_h.len() <= MAX_HISTORY_ROWS);

    let b1 = RawBookmarkEntry {
        source_id: "chrome",
        source_name: "Chrome",
        profile_folder: "Default".into(),
        profile_display: None,
        bookmark_id: "g1".into(),
        url: "https://example.com/b".into(),
        host: "example.com".into(),
        title: "First".into(),
        folders: vec!["Bookmarks bar".into()],
        in_bar: true,
    };
    let b2 = RawBookmarkEntry {
        source_id: "firefox",
        source_name: "Firefox",
        profile_folder: "p1".into(),
        profile_display: None,
        bookmark_id: "g2".into(),
        url: "https://example.com/b".into(),
        host: "example.com".into(),
        title: "Second".into(),
        folders: vec!["Bookmarks Menu".into()],
        in_bar: false,
    };
    let merged_b = merge_bookmarks(vec![b1, b2], &mut skips);
    assert_eq!(merged_b.len(), 1);
    assert_eq!(merged_b[0].source_id, "chrome");
    assert_eq!(merged_b[0].title, "First");
    assert!(merged_b.len() <= MAX_BOOKMARKS);
}

#[test]
fn container_and_blocked_paths_are_rejected_without_stat() {
    let mut skips = SkipCounts::default();
    let home = Path::new("/Users/tester");
    let container = Path::new("/Users/tester/Library/Containers/com.apple.Safari/Data");
    assert!(!check_path_allowed(
        container,
        home,
        &Blocked::default(),
        &mut skips
    ));
    assert_eq!(skips.container, 1);

    let blocked = Blocked::new(["/Users/tester/Library/Safari".to_owned()]);
    assert!(!check_path_allowed(
        Path::new("/Users/tester/Library/Safari/History.db"),
        home,
        &blocked,
        &mut skips
    ));
    assert_eq!(skips.blocked, 1);
}

#[test]
fn commands_absent_without_bit_or_setting_and_present_without_browsers() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_gate");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();

    // Without bit: commands absent even if setting is on.
    let (core_off, _) = start_browsers_core(&dir.path().join("d1"), &home, false);
    core_off.setting_set("browsers.enabled", "true").unwrap();
    let cmds = crate::test_support::row_actions::command_records(&core_off.command_list().unwrap());
    assert!(!cmds.iter().any(|c| c[0] == "commands:browsers.history"));
    assert!(!cmds.iter().any(|c| c[0] == "commands:browsers.bookmarks"));
    drop(core_off);

    // With bit, setting off: commands stay discoverable (activating routes to Settings -> Integrations).
    let (core, rx) = start_browsers_core(&dir.path().join("d2"), &home, true);
    let cmds_off = crate::test_support::row_actions::command_records(&core.command_list().unwrap());
    assert!(cmds_off.iter().any(|c| c[0] == "commands:browsers.history"));
    let (q_off, b_off, rows_off) =
        wait_for_non_loading(&core, &rx, Scope::Root, "Search Browser History");
    let idx_off = rows_off
        .iter()
        .position(|r| r.title == "Search Browser History")
        .expect("discoverable browser history command");
    assert_eq!(
        core.activate(q_off, b_off, u32::try_from(idx_off).unwrap(), Pick::Primary)
            .unwrap(),
        Action::FlashCommand("settings:integrations".to_owned())
    );

    // With bit and setting on (no browsers installed): commands activate into the scope.
    core.setting_set("browsers.enabled", "true").unwrap();
    let cmds_on = crate::test_support::row_actions::command_records(&core.command_list().unwrap());
    assert!(cmds_on.iter().any(|c| c[0] == "commands:browsers.history"));
    assert!(
        cmds_on
            .iter()
            .any(|c| c[0] == "commands:browsers.bookmarks")
    );
}

pub(super) fn seed_chrome_and_firefox_fixtures(home: &Path) {
    let chrome = ACTIVE_SOURCES.iter().find(|s| s.id == "chrome").unwrap();
    let chrome_dir = resolve_data_dir(chrome, home, true);
    let chrome_def = chrome_dir.join("Default");
    fs::create_dir_all(&chrome_def).unwrap();
    create_chromium_history(
        &chrome_def.join("History"),
        &[
            (
                1,
                "https://github.com/emresimseeek/flash",
                "Flash Repo",
                10,
                NOW_MS - 7_200_000,
                0,
            ),
            (
                2,
                "https://old.example.com/",
                "Old Page",
                1,
                NOW_MS - 100 * 86_400_000,
                0,
            ),
            (
                3,
                "https://hidden.example.com/",
                "Hidden",
                1,
                NOW_MS - 1_000,
                1,
            ),
        ],
    );
    fs::write(
        chrome_def.join("Bookmarks"),
        r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        {
                            "type": "folder",
                            "name": "Dev",
                            "children": [
                                {"type": "url", "name": "Rust Docs", "url": "https://doc.rust-lang.org/", "guid": "bm-1"},
                                {"type": "unknown_kind", "name": "Skip Me"}
                            ]
                        }
                    ]
                }
            }
        }"#,
    )
    .unwrap();

    let firefox = ACTIVE_SOURCES.iter().find(|s| s.id == "firefox").unwrap();
    let ff_dir = resolve_data_dir(firefox, home, true);
    let ff_prof = ff_dir.join("Profiles").join("abc.default");
    fs::create_dir_all(&ff_prof).unwrap();
    fs::write(
        ff_dir.join("profiles.ini"),
        "[Profile0]\nName=default\nIsRelative=1\nPath=Profiles/abc.default\n",
    )
    .unwrap();
    create_firefox_places(
        &ff_prof.join("places.sqlite"),
        &[
            (
                10,
                "https://mozilla.org/",
                "Mozilla",
                3,
                NOW_MS - 3_600_000,
                0,
            ),
            (11, "https://tagged.example.com/", "Tagged", 0, 0, 0),
        ],
        &[
            (1, 0, "", "root________"),
            (2, 1, "menu", "menu________"),
            (3, 1, "tags", "tags________"),
            (4, 3, "rust", "tag-rust"),
        ],
        &[
            (100, 10, 2, "Mozilla Home", "ff-bm-1"),
            (101, 11, 4, "Tagged Entry", "ff-tag-1"),
        ],
    );
}

#[test]
fn end_to_end_chromium_and_firefox_history() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_e2e_history");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    seed_chrome_and_firefox_fixtures(&home);

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    #[cfg(target_os = "macos")]
    core.apps_sync(&[AppRecord {
        stable_id: "com.google.Chrome".into(),
        name: "Google Chrome".into(),
        alt_names: Vec::new(),
        launch: "/Applications/Google Chrome.app".into(),
        reveal_path: String::new(),
        icon_key: "com.google.Chrome".into(),
        modified_ms: 0,
    }])
    .unwrap();

    let (q, b, rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "");
    assert_eq!(rows.len(), 2, "expected Mozilla (newest) and Flash Repo");
    assert_eq!(rows[0].kind, RecordKind::WebPage as u16);
    assert_eq!(rows[0].title, "Mozilla");
    assert_eq!(rows[0].accessory, "1 h ago");
    assert_eq!(rows[1].title, "Flash Repo");
    assert_eq!(
        rows[1].subtitle,
        "Chrome \u{00B7} github.com/emresimseeek/flash"
    );
    assert_eq!(rows[1].accessory, "2 h ago");
    assert_eq!(rows[1].icon_key, "https://github.com/emresimseeek/flash");

    let act_primary = core.activate(q, b, 1, Pick::Primary).unwrap();
    #[cfg(target_os = "macos")]
    assert_eq!(
        act_primary,
        Action::OpenWith(
            "/Applications/Google Chrome.app\nhttps://github.com/emresimseeek/flash".into()
        )
    );
    #[cfg(not(target_os = "macos"))]
    assert_eq!(
        act_primary,
        Action::OpenUrl("https://github.com/emresimseeek/flash".into())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Alternate).unwrap(),
        Action::OpenUrl("https://github.com/emresimseeek/flash".into())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Action3).unwrap(),
        Action::CopyText(markdown_link(
            "Flash Repo",
            "https://github.com/emresimseeek/flash"
        ))
    );
    assert!(matches!(
        core.activate(q, b, 1, Pick::Action4),
        Err(Error::InvalidArgument { what: "pick" })
    ));

    let row_acts = core.row_actions(q, b, 1).unwrap();
    assert!(row_acts.iter().any(|a| a.kind == RowActionKind::CopyUrl));
    assert!(
        row_acts
            .iter()
            .any(|a| a.kind == RowActionKind::SaveAsQuicklink)
    );
    core.scope_left(Scope::BrowserHistory).unwrap();
}

#[test]
fn end_to_end_chromium_firefox_and_safari_bookmarks() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_e2e_bookmarks");
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    seed_chrome_and_firefox_fixtures(&home);

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    let (_, _, bm_rows) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "");
    assert_eq!(
        bm_rows.len(),
        2,
        "expected Rust Docs + Mozilla Home (tags skipped)"
    );
    assert_eq!(bm_rows[0].kind, RecordKind::Bookmark as u16);
    assert_eq!(bm_rows[0].title, "Rust Docs");
    assert_eq!(
        bm_rows[0].subtitle,
        "Chrome \u{00B7} Bookmarks bar \u{203A} Dev"
    );
    assert_eq!(bm_rows[0].accessory, "doc.rust-lang.org");
    assert_eq!(bm_rows[1].title, "Mozilla Home");
    assert_eq!(bm_rows[1].subtitle, "Firefox \u{00B7} Bookmarks Menu");

    core.bookmarks_supply(
        BookmarkSource::Safari,
        &[SuppliedBookmark {
            id: "saf-1".into(),
            title: "Apple Dev".into(),
            url: "https://developer.apple.com/".into(),
            folder: "Reading List".into(),
        }],
    )
    .unwrap();
    let (_, _, bm_after) = wait_for_non_loading(&core, &rx, Scope::Bookmarks, "apple");
    assert_eq!(bm_after.len(), 1);
    assert_eq!(bm_after[0].title, "Apple Dev");
    assert_eq!(bm_after[0].subtitle, "Safari \u{00B7} Reading List");
    core.scope_left(Scope::Bookmarks).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn safari_history_and_blocked_access_row() {
    let dir = flash_testkit::Scratch::new("flash-core", "browsers_safari");
    let home = dir.path().join("home");
    let safari_dir = home.join("Library").join("Safari");
    fs::create_dir_all(&safari_dir).unwrap();
    create_safari_history(
        &safari_dir.join("History.db"),
        &[(1, "https://webkit.org/", 4)],
        &[
            (1, "Old Title", NOW_MS - 10_000),
            (1, "WebKit Home", NOW_MS - 1_000),
        ],
    );

    let (core, rx) = start_browsers_core(&dir.path().join("data"), &home, true);
    core.setting_set("browsers.enabled", "true").unwrap();

    // Unblocked: reads Safari history and takes newest visit title.
    let (_, _, rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "WebKit Home");
    assert_eq!(rows[0].subtitle, "Safari \u{00B7} webkit.org");

    // Blocked: shows Safari access tail row whose Primary opens files_access.
    core.scope_left(Scope::BrowserHistory).unwrap();
    let blocked_path = safari_dir.to_string_lossy().into_owned();
    core.files_set_blocked(&[blocked_path.as_str()]).unwrap();
    let (q, b, blocked_rows) = wait_for_non_loading(&core, &rx, Scope::BrowserHistory, "");
    assert_eq!(blocked_rows.len(), 1);
    assert_eq!(blocked_rows[0].icon_key, "browsers.access");
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::FlashCommand("files_access".into())
    );
}
