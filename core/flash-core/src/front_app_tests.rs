//! Integration tests for front-app gating, app-aware commands, file selection scope, and privacy.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::Core;
use crate::error::ErrorKind;
use crate::home::HomeRequest;
use crate::plugins::file_selection::FileSelectionRecord;
use crate::plugins::front_tab::FrontTabRecord;
use crate::plugins::now_playing::NowPlayingRecord;
use crate::search::SearchRequest;
use crate::test_log;
use crate::test_support::block::read_block;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::{T0, config as core_config, temp_dir_in};
use crate::test_support::wait::wait_for;

fn file_manager_id() -> &'static str {
    if cfg!(windows) {
        "explorer.exe"
    } else {
        "com.apple.finder"
    }
}

fn expected_route() -> &'static str {
    if cfg!(windows) { "explorer" } else { "finder" }
}

fn other_app_id() -> &'static str {
    if cfg!(windows) {
        "notepad.exe"
    } else {
        "com.apple.TextEdit"
    }
}

fn os_path(parts: &[&str]) -> String {
    if cfg!(windows) {
        format!("C:\\{}", parts.join("\\"))
    } else {
        format!("/{}", parts.join("/"))
    }
}

struct Harness {
    core: Core,
    rx: Receiver<Got>,
    dir: PathBuf,
}

fn start(tag: &str, file_selection: bool) -> Harness {
    start_with(tag, file_selection, false, false)
}

fn start_with(tag: &str, file_selection: bool, front_tab: bool, now_playing: bool) -> Harness {
    let dir = temp_dir_in("flash-core-front-app", tag);
    std::fs::create_dir_all(&dir).unwrap();
    let (sink, rx) = channel_sink();
    let mut cfg = core_config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)));
    cfg.file_selection = file_selection;
    cfg.front_tab = front_tab;
    cfg.now_playing = now_playing;
    cfg.file_actions = true;
    let core = Core::new(cfg).unwrap();
    Harness { core, rx, dir }
}

fn search_titles(
    core: &Core,
    rx: &Receiver<Got>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<String>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let got = wait_for(
        rx,
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == q),
    );
    match got {
        Got::Results {
            query_no,
            block_no,
            titles,
            ..
        } => (query_no, block_no, titles),
        other => panic!("expected Results, got {other:?}"),
    }
}

#[test]
fn an_app_aware_command_is_listed_only_over_its_app() {
    let f = start("front-app-listed", true);
    let expected_title = if cfg!(target_os = "windows") {
        "Explorer Selection"
    } else if cfg!(target_os = "linux") {
        "File Manager Selection"
    } else {
        "Finder Selection"
    };

    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "selection");
    assert!(!titles.iter().any(|t| t == expected_title));

    f.core.set_front_app(file_manager_id()).unwrap();
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "selection");
    assert!(titles.iter().any(|t| t == expected_title));

    f.core.set_front_app(other_app_id()).unwrap();
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "selection");
    assert!(!titles.iter().any(|t| t == expected_title));

    f.core.set_front_app(file_manager_id()).unwrap();
    f.core.set_front_app("").unwrap();
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "selection");
    assert!(!titles.iter().any(|t| t == expected_title));
}

#[test]
fn an_alias_surfaces_an_app_aware_command_only_over_its_app() {
    let f = start("front-app-alias", true);
    f.core
        .alias_add("commands:files.selection", "zxqsel")
        .unwrap();

    f.core.set_front_app(other_app_id()).unwrap();
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "zxqsel");
    assert_eq!(titles, Vec::<String>::new());

    f.core.set_front_app(file_manager_id()).unwrap();
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "zxqsel");
    assert_eq!(titles.len(), 1);
}

#[test]
fn an_app_aware_command_keeps_its_hotkey_over_any_app_and_names_route() {
    let f = start("front-app-hotkey", true);
    let list_bytes = f.core.command_list().unwrap();
    assert!(
        list_bytes
            .windows(b"commands:files.selection".len())
            .any(|w| w == b"commands:files.selection")
    );

    f.core.hotkey_set("commands:files.selection", "F7").unwrap();

    f.core.set_front_app(other_app_id()).unwrap();
    assert_eq!(
        f.core.hotkey_fired("F7").unwrap(),
        Action::OpenAppObjects("selection\n".to_owned())
    );

    f.core.set_front_app(file_manager_id()).unwrap();
    assert_eq!(
        f.core.hotkey_fired("F7").unwrap(),
        Action::OpenAppObjects(format!("selection\n{}", expected_route()))
    );
}

#[test]
fn app_aware_commands_are_never_suggested_but_pins_show_anywhere() {
    let f = start("front-app-home", true);
    for _ in 0..5 {
        f.core.test_use("commands:files.selection");
    }
    let (block, _) = f
        .core
        .home(&HomeRequest {
            suggestion_limit: 8,
            whats_new: false,
            fill_rows: 0,
            ..HomeRequest::default()
        })
        .unwrap();
    let parsed = read_block(&block);
    assert!(
        parsed
            .rows
            .iter()
            .all(|r| r.title != "Finder Selection" && r.title != "Explorer Selection")
    );

    f.core
        .pin_set("commands:files.selection", u32::MAX)
        .unwrap();
    f.core.set_front_app(other_app_id()).unwrap();
    let (block, _) = f
        .core
        .home(&HomeRequest {
            suggestion_limit: 8,
            whats_new: false,
            fill_rows: 0,
            ..HomeRequest::default()
        })
        .unwrap();
    let parsed = read_block(&block);
    let pinned_row = parsed
        .rows
        .iter()
        .position(|r| {
            matches!(
                r.title.as_str(),
                "Finder Selection" | "Explorer Selection" | "File Manager Selection"
            )
        })
        .expect("pinned app-aware command should show in Home");
    let action = f
        .core
        .activate(
            parsed.query_no,
            parsed.block_no,
            u32::try_from(pinned_row).unwrap(),
            Pick::Primary,
        )
        .unwrap();
    assert_eq!(action, Action::OpenAppObjects("selection\n".to_owned()));
}

#[test]
fn the_bit_hides_the_command_and_scope() {
    let f = start("front-app-bit-off", false);
    f.core.set_front_app(file_manager_id()).unwrap();
    let list_bytes = f.core.command_list().unwrap();
    assert!(
        !list_bytes
            .windows(b"commands:files.selection".len())
            .any(|w| w == b"commands:files.selection")
    );
    let err = f
        .core
        .search(&SearchRequest {
            text: "",
            scope: Scope::FileSelection,
            limit: 10,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

fn dir_contains_bytes(root: &Path, needle: &[u8]) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if dir_contains_bytes(&path, needle) {
                return true;
            }
        } else if let Ok(bytes) = std::fs::read(&path)
            && bytes.windows(needle.len()).any(|w| w == needle)
        {
            return true;
        }
    }
    false
}

#[test]
fn the_front_app_id_reaches_no_log_or_disk() {
    let capture = test_log::capture();
    let f = start_with("front-app-privacy", true, true, true);
    let id_marker = "com.marker.front-app-id-7f3a";
    let path_marker = os_path(&["private-marker-folder-9b2c", "secret-doc-4e1d.txt"]);
    let tab_title_marker = "Secret Tab Title 8c4e";
    let tab_url_marker = "https://private-tab-marker-6d2a.example/secret";
    let track_title_marker = "Private Track Title 3a9f";
    let track_artist_marker = "Secret Artist 5b1c";
    let track_album_marker = "Hidden Album 7d2e";

    f.core.set_front_app(id_marker).unwrap();
    f.core
        .set_file_selection(vec![FileSelectionRecord {
            path: path_marker,
            flags: 0,
        }])
        .unwrap();
    let (qn, bn, titles) = search_titles(&f.core, &f.rx, Scope::FileSelection, "");
    assert_eq!(titles.len(), 2);
    let _ = f.core.activate(qn, bn, 0, Pick::Primary).unwrap();
    f.core.set_file_selection(Vec::new()).unwrap();

    f.core
        .set_front_tab(Some(FrontTabRecord {
            title: tab_title_marker.to_owned(),
            url: tab_url_marker.to_owned(),
            icon_key: "com.apple.Safari".to_owned(),
            flags: crate::abi::TAB_FLAG_CAN_READING_LIST,
        }))
        .unwrap();
    let (tqn, tbn, tab_titles) = search_titles(&f.core, &f.rx, Scope::FrontTab, "");
    assert_eq!(tab_titles, vec![tab_title_marker]);
    let _ = f.core.activate(tqn, tbn, 0, Pick::Primary).unwrap();
    let _ = f.core.activate(tqn, tbn, 0, Pick::Alternate).unwrap();
    f.core.set_front_tab(None).unwrap();

    f.core
        .set_now_playing(vec![NowPlayingRecord {
            token: "music".to_owned(),
            title: track_title_marker.to_owned(),
            artist: track_artist_marker.to_owned(),
            album: track_album_marker.to_owned(),
            app_name: "Music".to_owned(),
            icon_key: "com.apple.Music".to_owned(),
            flags: crate::abi::TRACK_FLAG_PLAYING | crate::abi::TRACK_FLAG_CAN_FAVORITE,
        }])
        .unwrap();
    let (nqn, nbn, track_titles) = search_titles(&f.core, &f.rx, Scope::NowPlaying, "");
    assert_eq!(track_titles, vec![track_title_marker]);
    assert_eq!(
        f.core.activate(nqn, nbn, 0, Pick::Primary).unwrap(),
        Action::TogglePlayback("music".to_owned())
    );
    f.core.set_now_playing(Vec::new()).unwrap();

    f.core.set_front_app("").unwrap();
    f.core.flush(Duration::from_secs(5)).unwrap();

    let markers = [
        ("front app id", id_marker),
        ("selection path", "private-marker-folder-9b2c"),
        ("selection filename", "secret-doc-4e1d.txt"),
        ("tab title", tab_title_marker),
        ("tab url", tab_url_marker),
        ("track title", track_title_marker),
        ("track artist", track_artist_marker),
        ("track album", track_album_marker),
    ];
    for line in capture.all_lines() {
        for (label, needle) in markers {
            assert!(!line.contains(needle), "{label} leaked to log: {line}");
        }
    }
    for (label, needle) in markers {
        assert!(
            !dir_contains_bytes(&f.dir, needle.as_bytes()),
            "{label} leaked to disk"
        );
    }
}

#[test]
fn front_tab_scope_and_command_follow_opt_in_bit() {
    let f = start_with("front-tab-off", false, false, false);
    let err = f
        .core
        .search(&SearchRequest {
            text: "",
            scope: Scope::FrontTab,
            limit: 10,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    // Feed works even without the opt-in bit.
    f.core
        .set_front_tab(Some(FrontTabRecord {
            title: "Example".to_owned(),
            url: "https://example.com".to_owned(),
            icon_key: String::new(),
            flags: 0,
        }))
        .unwrap();
    f.core.set_front_tab(None).unwrap();
}

#[test]
fn now_playing_scope_and_command_follow_opt_in_bit() {
    let f = start_with("now-playing-off", false, false, false);
    let err = f
        .core
        .search(&SearchRequest {
            text: "",
            scope: Scope::NowPlaying,
            limit: 10,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    // Feed works even without the opt-in bit.
    f.core
        .set_now_playing(vec![NowPlayingRecord {
            token: "music".to_owned(),
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            app_name: "Music".to_owned(),
            icon_key: "com.apple.Music".to_owned(),
            flags: crate::abi::TRACK_FLAG_PLAYING,
        }])
        .unwrap();
    f.core.set_now_playing(Vec::new()).unwrap();

    // With the bit on, Now Playing is listed regardless of front app.
    let dir = temp_dir_in("front-app", "now-playing-on");
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let mut cfg = core_config(&dir, Some(sink), &clock);
    cfg.now_playing = true;
    let core = Core::new(cfg).unwrap();
    let (qn, bn, titles) = search_titles(&core, &rx, Scope::Root, "now playing");
    assert_eq!(titles.first().map(String::as_str), Some("Now Playing"));
    assert_eq!(
        core.activate(qn, bn, 0, Pick::Primary).unwrap(),
        Action::ShowList("now_playing".to_owned())
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn current_tab_command_lists_over_safari_and_chrome_only() {
    let f = start_with("front-tab-browsers", false, true, false);

    // Over no app: not listed.
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "current tab");
    assert!(!titles.contains(&"Current Tab".to_owned()));

    // Over Safari: listed and activates with "tab\nsafari".
    f.core.set_front_app("com.apple.Safari").unwrap();
    let (qn, bn, titles) = search_titles(&f.core, &f.rx, Scope::Root, "current tab");
    assert_eq!(titles.first().map(String::as_str), Some("Current Tab"));
    assert_eq!(
        f.core.activate(qn, bn, 0, Pick::Primary).unwrap(),
        Action::OpenAppObjects("tab\nsafari".to_owned())
    );

    // Over Chrome: listed and activates with "tab\nchromium".
    f.core.set_front_app("com.google.Chrome").unwrap();
    let (qn, bn, titles) = search_titles(&f.core, &f.rx, Scope::Root, "copy url");
    assert_eq!(titles.first().map(String::as_str), Some("Current Tab"));
    assert_eq!(
        f.core.activate(qn, bn, 0, Pick::Primary).unwrap(),
        Action::OpenAppObjects("tab\nchromium".to_owned())
    );

    // Over Finder: not listed.
    f.core.set_front_app("com.apple.finder").unwrap();
    let (_, _, titles) = search_titles(&f.core, &f.rx, Scope::Root, "current tab");
    assert!(!titles.contains(&"Current Tab".to_owned()));

    // Hotkey over Finder yields empty route "tab\n".
    f.core
        .hotkey_set("commands:browser.current_tab", "F8")
        .unwrap();
    assert_eq!(
        f.core.hotkey_fired("F8").unwrap(),
        Action::OpenAppObjects("tab\n".to_owned())
    );
}
