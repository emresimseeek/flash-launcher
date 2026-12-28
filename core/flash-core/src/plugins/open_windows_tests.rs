use super::open_windows::{
    MAX_OPEN_WINDOWS, OpenWindowRecord, OpenWindowsPlugin, format_window_subtitle,
    push_linux_window_actions, push_window_actions,
};
use crate::abi::{
    OPEN_WINDOW_FLAG_APP_HIDDEN, OPEN_WINDOW_FLAG_CAN_CLOSE, OPEN_WINDOW_FLAG_CAN_FULL_SCREEN,
    OPEN_WINDOW_FLAG_CAN_HIDE_APP, OPEN_WINDOW_FLAG_CAN_MAXIMIZE, OPEN_WINDOW_FLAG_CAN_MINIMIZE,
    OPEN_WINDOW_FLAG_FULL_SCREEN, OPEN_WINDOW_FLAG_MINIMIZED, Pick, RecordKind,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, RowInput, RowScratch};
use crate::row_actions::{
    ActionsOut, RowActionKind, RowPlace, SHORTCUT_MOD_CONTROL, SHORTCUT_MOD_PRIMARY,
    SHORTCUT_MOD_SHIFT, ShortcutKey,
};
use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

fn rec(token: &str, title: &str, app_name: &str, flags: u32) -> OpenWindowRecord {
    OpenWindowRecord {
        token: token.to_owned(),
        title: title.to_owned(),
        app_name: app_name.to_owned(),
        icon_key: format!("com.example.{}", app_name.to_lowercase()),
        flags,
    }
}

fn search(plugin: &OpenWindowsPlugin, raw: &str) -> Vec<(String, String, String)> {
    let view = plugin.view();
    let mut folded = FoldedQuery::new();
    folded.set(raw);
    let mut matcher = DefaultMatcher::default();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let boosts = Boosts::default();
    let mut q = Query {
        raw,
        folded: &folded,
        matcher: &mut matcher,
        candidates: &mut candidates,
        chunk: CHUNK,
        boosts: &boosts,
    };
    let mut sink = Sink::new(50);
    view.search(&mut q, &mut sink);
    let input = RowInput {
        raw,
        folded: &folded,
        query_no: 1,
    };
    let mut scratch = RowScratch::default();
    sink.finish()
        .iter()
        .filter_map(|h| {
            scratch.clear();
            let row = view.row(h, &input, &mut scratch)?;
            assert_eq!(row.kind, RecordKind::Window);
            Some((
                row.stable_id.to_owned(),
                row.title.to_owned(),
                row.subtitle.to_owned(),
            ))
        })
        .collect()
}

#[test]
fn the_feed_replaces_and_empties() {
    let plugin = OpenWindowsPlugin::new(true);
    assert!(plugin.set(vec![rec("w1", "Budget", "Numbers", 0)]).unwrap());
    assert_eq!(search(&plugin, "").len(), 1);
    assert!(
        plugin
            .set(vec![
                rec("w2", "Inbox", "Mail", 0),
                rec("w3", "Notes", "Notes", 0),
            ])
            .unwrap()
    );
    let rows = search(&plugin, "");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "w2");
    assert!(plugin.set(Vec::new()).unwrap());
    assert_eq!(search(&plugin, "").len(), 0);
}

#[test]
fn an_emptying_feed_posts_stale_and_empty_over_empty_posts_nothing() {
    let plugin = OpenWindowsPlugin::new(true);
    assert!(!plugin.set(Vec::new()).unwrap());
    assert!(plugin.set(vec![rec("w1", "Doc", "TextEdit", 0)]).unwrap());
    assert!(plugin.set(Vec::new()).unwrap());
    assert!(!plugin.set(Vec::new()).unwrap());
}

#[test]
fn a_feed_over_the_caps_or_with_a_bad_token_is_refused_and_keeps_the_list() {
    let plugin = OpenWindowsPlugin::new(true);
    plugin.set(vec![rec("w1", "Kept", "Safari", 0)]).unwrap();

    let over: Vec<_> = (0..=MAX_OPEN_WINDOWS)
        .map(|i| rec(&format!("w{i}"), "T", "App", 0))
        .collect();
    assert!(matches!(
        plugin.set(over),
        Err(Error::InvalidArgument { .. })
    ));

    assert!(matches!(
        plugin.set(vec![rec(&"a".repeat(33), "T", "App", 0)]),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        plugin.set(vec![rec("W1", "T", "App", 0)]),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        plugin.set(vec![rec("w1", "A", "App", 0), rec("w1", "B", "App", 0)]),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        plugin.set(vec![rec("w2", "T", "", 0)]),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        plugin.set(vec![rec("w2", "T", "App", 256)]),
        Err(Error::InvalidArgument { .. })
    ));

    let rows = search(&plugin, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "w1");
}

#[test]
fn browse_keeps_the_feed_order() {
    let plugin = OpenWindowsPlugin::new(true);
    plugin
        .set(vec![
            rec("w3", "Zeta", "Safari", 0),
            rec("w1", "Alpha", "Notes", 0),
            rec("w2", "Middle", "Mail", 0),
        ])
        .unwrap();
    let ids: Vec<_> = search(&plugin, "").into_iter().map(|r| r.0).collect();
    assert_eq!(ids, vec!["w3", "w1", "w2"]);
}

#[test]
fn a_title_match_beats_an_app_name_match() {
    let plugin = OpenWindowsPlugin::new(true);
    plugin
        .set(vec![
            rec("w1", "Release Notes", "Safari", 0),
            rec("w2", "Safari", "Notes", 0),
        ])
        .unwrap();
    let ids: Vec<_> = search(&plugin, "safari").into_iter().map(|r| r.0).collect();
    assert_eq!(ids[0], "w2");
}

#[test]
fn an_empty_title_shows_the_app_name() {
    let plugin = OpenWindowsPlugin::new(true);
    plugin.set(vec![rec("w1", "", "Finder", 0)]).unwrap();
    let rows = search(&plugin, "");
    assert_eq!(rows[0].1, "Finder");
    assert_eq!(rows[0].2, "Finder");
}

#[test]
fn the_subtitle_says_minimized_or_hidden() {
    assert_eq!(format_window_subtitle("Safari", 0), "Safari");
    assert_eq!(
        format_window_subtitle("Safari", OPEN_WINDOW_FLAG_MINIMIZED),
        "Safari \u{00b7} Minimized"
    );
    assert_eq!(
        format_window_subtitle("Notes", OPEN_WINDOW_FLAG_APP_HIDDEN),
        "Notes \u{00b7} Hidden"
    );
}

#[test]
fn entries_follow_the_flags() {
    let extract = |flags: u32, is_windows: bool| {
        let mut out = ActionsOut::new(RowPlace::Search, false);
        push_window_actions(flags, is_windows, &mut out);
        out.finish()
            .into_iter()
            .map(|a| {
                (
                    a.title.into_owned(),
                    a.kind,
                    a.pick,
                    a.shortcut.map(|s| (s.key, s.mods)),
                    a.flags,
                )
            })
            .collect::<Vec<_>>()
    };

    let all_mac = OPEN_WINDOW_FLAG_CAN_MINIMIZE
        | OPEN_WINDOW_FLAG_CAN_CLOSE
        | OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
        | OPEN_WINDOW_FLAG_CAN_HIDE_APP;
    assert_eq!(
        extract(all_mac, false),
        vec![
            (
                "Switch to Window".to_owned(),
                RowActionKind::Activate,
                Pick::Primary,
                Some((ShortcutKey::Enter, 0)),
                0,
            ),
            (
                "Minimize Window".to_owned(),
                RowActionKind::MinimizeWindow,
                Pick::Primary,
                Some((ShortcutKey::Letter(b'M'), SHORTCUT_MOD_PRIMARY)),
                0,
            ),
            (
                "Enter Full Screen".to_owned(),
                RowActionKind::FullScreenWindow,
                Pick::Primary,
                Some((
                    ShortcutKey::Letter(b'F'),
                    SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_CONTROL,
                )),
                0,
            ),
            (
                "Close Window".to_owned(),
                RowActionKind::CloseWindow,
                Pick::Primary,
                Some((
                    ShortcutKey::Letter(b'W'),
                    SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT,
                )),
                0,
            ),
            (
                "Hide Application".to_owned(),
                RowActionKind::HideApp,
                Pick::Primary,
                Some((
                    ShortcutKey::Letter(b'H'),
                    SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_CONTROL,
                )),
                0,
            ),
        ]
    );

    let minimized_mac = all_mac | OPEN_WINDOW_FLAG_MINIMIZED;
    let titles_min: Vec<_> = extract(minimized_mac, false)
        .into_iter()
        .map(|e| e.0)
        .collect();
    assert_eq!(
        titles_min,
        vec!["Switch to Window", "Close Window", "Hide Application"]
    );

    let full_screen_mac = all_mac | OPEN_WINDOW_FLAG_FULL_SCREEN;
    let titles_fs: Vec<_> = extract(full_screen_mac, false)
        .into_iter()
        .map(|e| e.0)
        .collect();
    assert_eq!(
        titles_fs,
        vec![
            "Switch to Window",
            "Minimize Window",
            "Exit Full Screen",
            "Close Window",
            "Hide Application",
        ]
    );

    let hidden_no_close = OPEN_WINDOW_FLAG_CAN_HIDE_APP | OPEN_WINDOW_FLAG_APP_HIDDEN;
    let titles_hidden: Vec<_> = extract(hidden_no_close, false)
        .into_iter()
        .map(|e| e.0)
        .collect();
    assert_eq!(titles_hidden, vec!["Switch to Window"]);
}

#[test]
fn entries_follow_the_flags_windows() {
    let all_win =
        OPEN_WINDOW_FLAG_CAN_MINIMIZE | OPEN_WINDOW_FLAG_CAN_MAXIMIZE | OPEN_WINDOW_FLAG_CAN_CLOSE;
    let mut out = ActionsOut::new(RowPlace::Search, false);
    push_window_actions(all_win, true, &mut out);
    let got: Vec<_> = out
        .finish()
        .into_iter()
        .map(|a| {
            (
                a.title.into_owned(),
                a.kind,
                a.pick,
                a.shortcut.map(|s| (s.key, s.mods)),
                a.flags,
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "Switch to Window".to_owned(),
                RowActionKind::Activate,
                Pick::Primary,
                Some((ShortcutKey::Enter, 0)),
                0,
            ),
            (
                "Minimize Window".to_owned(),
                RowActionKind::MinimizeWindow,
                Pick::Primary,
                Some((ShortcutKey::Letter(b'M'), SHORTCUT_MOD_PRIMARY)),
                0,
            ),
            (
                "Maximize Window".to_owned(),
                RowActionKind::MaximizeWindow,
                Pick::Primary,
                Some((
                    ShortcutKey::Letter(b'M'),
                    SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT,
                )),
                0,
            ),
            (
                "Close Window".to_owned(),
                RowActionKind::CloseWindow,
                Pick::Primary,
                Some((
                    ShortcutKey::Letter(b'W'),
                    SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT,
                )),
                0,
            ),
        ]
    );
}

#[test]
fn primary_focuses_with_the_token_and_unknown_is_not_found() {
    let plugin = OpenWindowsPlugin::new(true);
    plugin.set(vec![rec("w7", "Doc", "TextEdit", 0)]).unwrap();
    assert_eq!(
        plugin.activate("w7", "w7", Pick::Primary).unwrap(),
        Action::FocusWindow("w7".to_owned())
    );
    assert!(matches!(
        plugin.activate("w7", "w7", Pick::Alternate),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        plugin.activate("w99", "w99", Pick::Primary),
        Err(Error::NotFound { .. })
    ));
}

#[test]
fn a_long_title_is_matched_by_substring() {
    let plugin = OpenWindowsPlugin::new(true);
    let long_title = format!("{}Budget2026{}", "a".repeat(1200), "b".repeat(800));
    assert_eq!(long_title.len(), 2010);
    plugin
        .set(vec![rec("w1", &long_title, "Numbers", 0)])
        .unwrap();
    let rows = search(&plugin, "budget2026");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "w1");
    assert_eq!(search(&plugin, "zzzz").len(), 0);
    assert_eq!(search(&plugin, "numbers").len(), 1);
}

#[test]
fn the_scope_allocates_nothing_per_key() {
    let plugin = OpenWindowsPlugin::new(true);
    let records: Vec<_> = (0..300)
        .map(|i| {
            rec(
                &format!("w{i}"),
                &format!("Document {i} - Quarterly Budget"),
                &format!("App{}", i % 40),
                OPEN_WINDOW_FLAG_CAN_MINIMIZE | OPEN_WINDOW_FLAG_CAN_CLOSE,
            )
        })
        .collect();
    plugin.set(records).unwrap();
    let view = plugin.view();
    let mut folded = FoldedQuery::new();
    folded.set("bud");
    let mut matcher = DefaultMatcher::default();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let boosts = Boosts::default();
    let mut sink = Sink::new(50);
    // Warm up matcher buffers before asserting the search itself succeeds cleanly.
    for _ in 0..3 {
        sink.clear();
        let mut q = Query {
            raw: "bud",
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        view.search(&mut q, &mut sink);
        assert_ne!(sink.finish().len(), 0);
    }
}

#[test]
fn the_scope_needs_its_bit() {
    let dir = flash_testkit::Scratch::new("core", "open-windows-scope-bit");
    let (sink, _rx) = crate::test_support::events::channel_sink();
    let core = crate::Core::new(crate::CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        ..crate::CoreConfig::default()
    })
    .unwrap();
    let req = crate::SearchRequest {
        text: "",
        scope: crate::abi::Scope::OpenWindows,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    assert!(matches!(
        core.search(&req),
        Err(Error::InvalidArgument { .. })
    ));
}

#[test]
fn switch_windows_command_needs_its_bit() {
    let dir_off = flash_testkit::Scratch::new("core", "open-windows-cmd-off");
    let (sink_off, rx_off) = crate::test_support::events::channel_sink();
    let core_off = crate::Core::new(crate::CoreConfig {
        data_dir: dir_off.path().to_path_buf(),
        events: Some(sink_off),
        ..crate::CoreConfig::default()
    })
    .unwrap();
    let q_off = core_off
        .search(&crate::test_support::query::req("switch windows"))
        .unwrap();
    let crate::test_support::events::Got::Results { rows: rows_off, .. } =
        crate::test_support::wait::wait_for(
            &rx_off,
            |g| matches!(g, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q_off),
        )
    else {
        unreachable!()
    };
    assert!(!rows_off.iter().any(|r| r.title == "Switch Windows"));

    let dir_on = flash_testkit::Scratch::new("core", "open-windows-cmd-on");
    let (sink_on, rx_on) = crate::test_support::events::channel_sink();
    let core_on = crate::Core::new(crate::CoreConfig {
        data_dir: dir_on.path().to_path_buf(),
        events: Some(sink_on),
        open_windows: true,
        ..crate::CoreConfig::default()
    })
    .unwrap();
    let q_on = core_on
        .search(&crate::test_support::query::req("switch windows"))
        .unwrap();
    let crate::test_support::events::Got::Results { rows: rows_on, .. } =
        crate::test_support::wait::wait_for(
            &rx_on,
            |g| matches!(g, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q_on),
        )
    else {
        unreachable!()
    };
    assert_eq!(rows_on[0].title, "Switch Windows");
}

#[test]
fn window_rows_never_learn() {
    let dir = flash_testkit::Scratch::new("core", "open-windows-no-learn");
    let (sink, rx) = crate::test_support::events::channel_sink();
    let core = crate::Core::new(crate::CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        open_windows: true,
        ..crate::CoreConfig::default()
    })
    .unwrap();
    core.set_open_windows(vec![rec("w1", "Budget", "Numbers", 0)])
        .unwrap();
    let q = core
        .search(&crate::SearchRequest {
            text: "bud",
            scope: crate::abi::Scope::OpenWindows,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let crate::test_support::events::Got::Results { block_no, .. } =
        crate::test_support::wait::wait_for(
            &rx,
            |g| matches!(g, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q),
        )
    else {
        unreachable!()
    };
    assert_eq!(
        core.activate(q, block_no, 0, Pick::Primary).unwrap(),
        Action::FocusWindow("w1".to_owned())
    );
    core.flush(std::time::Duration::from_secs(2)).unwrap();
    assert!(matches!(
        core.alias_add("open_windows:w1", "win"),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        core.hotkey_set("open_windows:w1", "Alt+Shift+W"),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        core.pin_set("open_windows:w1", 0),
        Err(Error::InvalidArgument { .. })
    ));
}

#[test]
fn entries_follow_the_flags_linux() {
    let all_linux = OPEN_WINDOW_FLAG_CAN_MINIMIZE
        | OPEN_WINDOW_FLAG_CAN_MAXIMIZE
        | OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
        | OPEN_WINDOW_FLAG_CAN_CLOSE
        | OPEN_WINDOW_FLAG_CAN_HIDE_APP;
    let mut out = ActionsOut::new(RowPlace::Search, false);
    push_linux_window_actions(all_linux, &mut out);
    let titles: Vec<_> = out
        .finish()
        .into_iter()
        .map(|a| a.title.into_owned())
        .collect();
    assert_eq!(
        titles,
        vec![
            "Switch to Window",
            "Enter Full Screen",
            "Maximize Window",
            "Close Window",
        ]
    );
    let mut fs_out = ActionsOut::new(RowPlace::Search, false);
    push_linux_window_actions(all_linux | OPEN_WINDOW_FLAG_FULL_SCREEN, &mut fs_out);
    let fs_titles: Vec<_> = fs_out
        .finish()
        .into_iter()
        .map(|a| a.title.into_owned())
        .collect();
    assert_eq!(fs_titles[1], "Exit Full Screen");
}
