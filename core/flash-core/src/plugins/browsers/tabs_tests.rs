use std::sync::Arc;
use std::sync::mpsc::Receiver;

use flash_testkit::Scratch;

use super::tabs::{
    MAC_TAB_ACTIONS_NO_RELOAD, MAC_TAB_ACTIONS_WITH_RELOAD, WIN_TAB_ACTIONS_NO_RELOAD,
    WIN_TAB_ACTIONS_WITH_RELOAD, push_tab_row_actions,
};
use super::{BrowserStateInput, BrowserTabInput};
use crate::abi::{
    BROWSER_FLAG_CAN_RELOAD, BROWSER_TAB_FLAG_ACTIVE, BROWSER_TAB_FLAG_FRONT_WINDOW,
    BrowserTabsState, MAX_BROWSER_STATES, MAX_TAB_APP_BYTES, MAX_TAB_REF_BYTES, MAX_TABS, Pick,
    RecordKind, Scope,
};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::plugins::apps::AppRecord;
use crate::plugins::front_tab::markdown_link;
use crate::row_actions::{
    ActionsOut, ROW_ACTION_FLAG_DESTRUCTIVE, RowPlace, SHORTCUT_MOD_ALT, SHORTCUT_MOD_PRIMARY,
    SHORTCUT_MOD_SHIFT, ShortcutKey,
};
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::search;
use crate::test_support::row_actions::plain;
use crate::test_support::start::T0;
use crate::test_support::wait::{notice_barrier, wait_for};

fn tab(app: &str, window: &str, id: &str, title: &str, url: &str, flags: u32) -> BrowserTabInput {
    BrowserTabInput {
        app: app.to_owned(),
        window: window.to_owned(),
        tab: id.to_owned(),
        title: title.to_owned(),
        url: url.to_owned(),
        flags,
    }
}

fn state(app: &str, s: BrowserTabsState, flags: u32) -> BrowserStateInput {
    BrowserStateInput {
        app: app.to_owned(),
        state: s,
        flags,
    }
}

fn start_tabs_core(dir: &std::path::Path, browser_tabs: bool) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(clock),
        browsers: true,
        browser_tabs,
        front_tab: true,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn tabs_req(query: &str) -> SearchRequest<'_> {
    SearchRequest {
        text: query,
        scope: Scope::BrowserTabs,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn open_tabs_scope(
    core: &Core,
    rx: &Receiver<Got>,
    query: &str,
) -> (u64, u64, Vec<crate::test_support::block::Row>) {
    let q = core.search(&tabs_req(query)).unwrap();
    let got = wait_for(
        rx,
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == q),
    );
    let Got::Results { block_no, rows, .. } = got else {
        unreachable!();
    };
    (q, block_no, rows)
}

#[test]
fn tabs_order_front_window_first() {
    let dir = Scratch::new("browser-tabs", "front-window-first");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![
            tab(
                "com.apple.Safari",
                "10",
                "1",
                "Safari Back",
                "https://back.safari.test/",
                0,
            ),
            tab(
                "com.apple.Safari",
                "20",
                "1",
                "Safari Front 1",
                "https://front1.safari.test/",
                BROWSER_TAB_FLAG_FRONT_WINDOW,
            ),
            tab(
                "com.apple.Safari",
                "20",
                "2",
                "Safari Front 2",
                "https://front2.safari.test/",
                BROWSER_TAB_FLAG_FRONT_WINDOW | BROWSER_TAB_FLAG_ACTIVE,
            ),
            tab(
                "com.google.Chrome",
                "c2",
                "t1",
                "Chrome Back",
                "https://back.chrome.test/",
                0,
            ),
            tab(
                "com.google.Chrome",
                "c1",
                "t2",
                "Chrome Front",
                "https://front.chrome.test/",
                BROWSER_TAB_FLAG_FRONT_WINDOW | BROWSER_TAB_FLAG_ACTIVE,
            ),
        ],
        vec![
            state("com.apple.Safari", BrowserTabsState::Listed, 0),
            state(
                "com.google.Chrome",
                BrowserTabsState::Listed,
                BROWSER_FLAG_CAN_RELOAD,
            ),
        ],
    )
    .unwrap();

    let (_, _, rows) = open_tabs_scope(&core, &rx, "");
    let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Safari Front 1",
            "Safari Front 2",
            "Safari Back",
            "Chrome Front",
            "Chrome Back",
        ]
    );
}

#[test]
fn tab_rows_use_the_tab_kind_and_the_browser_icon_key() {
    let dir = Scratch::new("browser-tabs", "kind-and-icon");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![tab(
            "com.apple.Safari",
            "1",
            "2",
            "",
            "https://empty-title.example.com/path",
            BROWSER_TAB_FLAG_FRONT_WINDOW,
        )],
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0)],
    )
    .unwrap();

    let (q, b, rows) = open_tabs_scope(&core, &rx, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, RecordKind::Tab as u16);
    assert_eq!(rows[0].icon_key, "com.apple.Safari");
    assert_eq!(rows[0].title, "https://empty-title.example.com/path");
    assert_eq!(
        core.row_item_key(q, b, 0).unwrap(),
        "browsertabs:com.apple.Safari/1/2"
    );
}

#[test]
fn tab_rows_name_the_browser_from_the_apps_view() {
    let dir = Scratch::new("browser-tabs", "apps-name");
    let (core, rx) = start_tabs_core(dir.path(), true);
    core.apps_sync(&[AppRecord {
        stable_id: "com.google.Chrome".into(),
        name: "Google Chrome".into(),
        alt_names: vec![],
        launch: "/Applications/Google Chrome.app".into(),
        icon_key: String::new(),
        modified_ms: 0,
        reveal_path: String::new(),
    }])
    .unwrap();
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![
            tab(
                "com.google.Chrome",
                "w1",
                "t1",
                "Docs",
                "https://docs.rs/flash/latest",
                BROWSER_TAB_FLAG_FRONT_WINDOW,
            ),
            tab(
                "com.apple.Safari",
                "w2",
                "1",
                "Apple",
                "https://apple.com/",
                0,
            ),
        ],
        vec![
            state("com.google.Chrome", BrowserTabsState::Listed, 0),
            state("com.apple.Safari", BrowserTabsState::Listed, 0),
        ],
    )
    .unwrap();

    let (_, _, rows) = open_tabs_scope(&core, &rx, "");
    assert_eq!(rows[0].subtitle, "Google Chrome \u{00B7} docs.rs");
    assert_eq!(rows[1].subtitle, "Safari \u{00B7} apple.com");
}

#[test]
fn copy_url_pick_answers_the_fed_url_and_markdown_matches_helper() {
    let dir = Scratch::new("browser-tabs", "copy-picks");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    let url = "https://example.com/a (b)";
    let title = "A [B]";
    core.set_browser_tabs(
        vec![tab("com.apple.Safari", "42", "3", title, url, 0)],
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0)],
    )
    .unwrap();

    let (q, b, _) = open_tabs_scope(&core, &rx, "");
    assert_eq!(
        core.activate(q, b, 0, Pick::Action3).unwrap(),
        Action::CopyText(url.to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action4).unwrap(),
        Action::CopyText(markdown_link(title, url))
    );
}

#[test]
fn picks_past_5_and_alternate_are_refused() {
    let dir = Scratch::new("browser-tabs", "pick-bounds");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![tab(
            "com.google.Chrome",
            "w1",
            "t1",
            "Page",
            "https://example.com/",
            0,
        )],
        vec![state(
            "com.google.Chrome",
            BrowserTabsState::Listed,
            BROWSER_FLAG_CAN_RELOAD,
        )],
    )
    .unwrap();

    let (q, b, _) = open_tabs_scope(&core, &rx, "");
    assert_eq!(
        core.activate(q, b, 0, Pick::Alternate).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    for past in [
        Pick::Action7,
        Pick::Action8,
        Pick::PlainText,
        Pick::Username,
    ] {
        assert_eq!(
            core.activate(q, b, 0, past).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "{past:?}"
        );
    }
}

#[test]
fn the_empty_feed_clears() {
    let dir = Scratch::new("browser-tabs", "empty-clears");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![tab(
            "com.apple.Safari",
            "1",
            "1",
            "Tab",
            "https://example.com/",
            0,
        )],
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0)],
    )
    .unwrap();
    let (_, _, filled) = open_tabs_scope(&core, &rx, "");
    assert_eq!(filled.len(), 1);
    assert_eq!(filled[0].title, "Tab");

    core.set_browser_tabs(Vec::new(), Vec::new()).unwrap();
    let (_, _, cleared) = open_tabs_scope(&core, &rx, "");
    assert_eq!(cleared, Vec::new());
}

#[test]
fn tail_rows_follow_the_states() {
    let dir = Scratch::new("browser-tabs", "tail-states");
    let (core, rx) = start_tabs_core(dir.path(), true);
    core.apps_sync(&[
        AppRecord {
            stable_id: "com.apple.Safari".into(),
            name: "Safari".into(),
            alt_names: vec![],
            launch: "/Applications/Safari.app".into(),
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        },
        AppRecord {
            stable_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
            alt_names: vec![],
            launch: "/Applications/Google Chrome.app".into(),
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        },
    ])
    .unwrap();
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        Vec::new(),
        vec![
            state("com.apple.Safari", BrowserTabsState::Reading, 0),
            state("com.google.Chrome", BrowserTabsState::Reading, 0),
        ],
    )
    .unwrap();
    let (_, _, reading_rows) = open_tabs_scope(&core, &rx, "");
    let reading_titles: Vec<_> = reading_rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(reading_titles, ["Reading tabs\u{2026}"]);

    core.set_browser_tabs(
        Vec::new(),
        vec![
            state("com.apple.Safari", BrowserTabsState::NotAsked, 0),
            state("com.google.Chrome", BrowserTabsState::Denied, 0),
            state("org.example.One", BrowserTabsState::NoAnswer, 0),
            state("org.example.Two", BrowserTabsState::Failed, 0),
        ],
    )
    .unwrap();
    let (q, block_no, rows) = open_tabs_scope(&core, &rx, "");
    let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
    let no_answer = if cfg!(target_os = "linux") {
        "The browser did not answer for One"
    } else {
        "macOS did not answer for One"
    };
    assert_eq!(
        titles,
        [
            "Allow Flash to list Safari's tabs",
            "Flash may not list Google Chrome's tabs",
            no_answer,
            "Two did not answer",
        ]
    );
    assert_eq!(rows[0].icon_key, "browsers.allow");
    assert_eq!(rows[1].icon_key, "browsers.denied");

    assert_eq!(
        core.activate(q, block_no, 0, Pick::Primary).unwrap(),
        Action::BrowserTab("allow\ncom.apple.Safari".into())
    );
    for row in 1..=3 {
        assert_eq!(
            core.activate(q, block_no, row, Pick::Primary).unwrap(),
            Action::FlashCommand("app_actions".into())
        );
        assert_eq!(
            core.activate(q, block_no, row, Pick::Alternate)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );
    }
}

#[test]
fn reload_only_with_can_reload_and_close_is_destructive() {
    let dir = Scratch::new("browser-tabs", "reload-and-close");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![
            tab("com.apple.Safari", "1", "2", "Safari", "https://s.test/", 0),
            tab(
                "com.google.Chrome",
                "w1",
                "t9",
                "Chrome",
                "https://c.test/",
                0,
            ),
        ],
        vec![
            state("com.apple.Safari", BrowserTabsState::Listed, 0),
            state(
                "com.google.Chrome",
                BrowserTabsState::Listed,
                BROWSER_FLAG_CAN_RELOAD,
            ),
        ],
    )
    .unwrap();

    let (q, b, _) = open_tabs_scope(&core, &rx, "");
    let safari_actions = core.row_actions(q, b, 0).unwrap();
    let chrome_actions = core.row_actions(q, b, 1).unwrap();

    if !cfg!(target_os = "windows") {
        assert_eq!(plain(&safari_actions), plain(&MAC_TAB_ACTIONS_NO_RELOAD));
        assert_eq!(plain(&chrome_actions), plain(&MAC_TAB_ACTIONS_WITH_RELOAD));
    }

    let close_entry = safari_actions.last().unwrap();
    assert_eq!(close_entry.title, "Close Tab");
    assert_eq!(close_entry.pick, Pick::Action6);
    assert_ne!(close_entry.flags & ROW_ACTION_FLAG_DESTRUCTIVE, 0);
    assert_eq!(
        close_entry.shortcut.map(|s| (s.key, s.mods)),
        Some((ShortcutKey::Backspace, SHORTCUT_MOD_PRIMARY))
    );

    assert_eq!(
        core.activate(q, b, 0, Pick::Action5).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Action5).unwrap(),
        Action::BrowserTab("reload\ncom.google.Chrome\nw1\nt9\nhttps://c.test/".into())
    );

    // Verify Windows table uses unkeyed Copy URL instead of Ctrl+Alt+C.
    let mut win_out = ActionsOut::new(RowPlace::Search, false);
    push_tab_row_actions(true, true, &mut win_out);
    let win_list = win_out.finish();
    assert_eq!(plain(&win_list), plain(&WIN_TAB_ACTIONS_WITH_RELOAD));
    assert_eq!(win_list[2].shortcut, None);
    let mut win_no_reload = ActionsOut::new(RowPlace::Search, false);
    push_tab_row_actions(false, true, &mut win_no_reload);
    assert_eq!(
        plain(&win_no_reload.finish()),
        plain(&WIN_TAB_ACTIONS_NO_RELOAD)
    );

    // Verify macOS Copy URL shortcut uses Primary+Alt+C.
    if !cfg!(target_os = "windows") {
        assert_eq!(
            safari_actions[2].shortcut.map(|s| (s.key, s.mods)),
            Some((
                ShortcutKey::Letter(b'C'),
                SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_ALT
            ))
        );
    }
    assert_eq!(
        safari_actions[1].shortcut.map(|s| (s.key, s.mods)),
        Some((
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT
        ))
    );
}

#[test]
fn browser_tab_args_are_exact() {
    let dir = Scratch::new("browser-tabs", "exact-args");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    core.set_browser_tabs(
        vec![tab(
            "com.google.Chrome",
            "100",
            "200",
            "Flash",
            "https://flash.test/docs",
            0,
        )],
        vec![state(
            "com.google.Chrome",
            BrowserTabsState::Listed,
            BROWSER_FLAG_CAN_RELOAD,
        )],
    )
    .unwrap();

    let (q, b, _) = open_tabs_scope(&core, &rx, "");
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::BrowserTab("switch\ncom.google.Chrome\n100\n200\nhttps://flash.test/docs".into())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action5).unwrap(),
        Action::BrowserTab("reload\ncom.google.Chrome\n100\n200\nhttps://flash.test/docs".into())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action6).unwrap(),
        Action::BrowserTab("close\ncom.google.Chrome\n100\n200\nhttps://flash.test/docs".into())
    );
}

#[test]
fn a_feed_outside_the_scope_is_dropped() {
    let dir = Scratch::new("browser-tabs", "outside-scope");
    let (core, rx) = start_tabs_core(dir.path(), true);

    // Before entering BrowserTabs: non-empty feed is accepted and dropped, posting no ResultsStale.
    core.set_browser_tabs(
        vec![tab(
            "com.apple.Safari",
            "1",
            "1",
            "Stale Tab",
            "https://stale.test/",
            0,
        )],
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0)],
    )
    .unwrap();
    let events = notice_barrier(&core, &rx);
    assert!(!events.iter().any(|g| matches!(g, Got::Stale)));

    // Searching Root releases BrowserTabs as well.
    let _ = open_tabs_scope(&core, &rx, "");
    let _ = search(&core, &rx, "settings");
    core.set_browser_tabs(
        vec![tab(
            "com.apple.Safari",
            "1",
            "1",
            "Late Tab",
            "https://late.test/",
            0,
        )],
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0)],
    )
    .unwrap();
    let (_, _, titles) = open_tabs_scope(&core, &rx, "");
    assert_eq!(titles, Vec::new());
}

#[test]
fn the_tabs_plugin_is_absent_without_its_bit() {
    let dir = Scratch::new("browser-tabs", "no-bit");
    let (core, _rx) = start_tabs_core(dir.path(), false);
    core.setting_set("browsers.enabled", "true").unwrap();

    let cmds = crate::test_support::row_actions::command_records(&core.command_list().unwrap());
    assert!(!cmds.iter().any(|c| c[0] == "commands:browsers.tabs"));

    let err = core.search(&tabs_req("")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert_eq!(
        core.scope_shown(Scope::BrowserTabs).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    // Even when the bit is off, validation runs and valid feeds drop safely.
    core.set_browser_tabs(
        vec![tab(
            "com.apple.Safari",
            "1",
            "1",
            "Tab",
            "https://example.com/",
            0,
        )],
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0)],
    )
    .unwrap();
    let over = "a".repeat(MAX_TAB_APP_BYTES + 1);
    assert_eq!(
        core.set_browser_tabs(
            vec![tab(&over, "1", "1", "T", "https://a.test/", 0)],
            vec![]
        )
        .unwrap_err()
        .kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn caps_and_command_search_ranking_hold() {
    let dir = Scratch::new("browser-tabs", "caps-and-search");
    let (core, rx) = start_tabs_core(dir.path(), true);
    core.setting_set("browsers.enabled", "true").unwrap();
    core.set_front_app(if cfg!(target_os = "windows") {
        "chrome.exe"
    } else {
        "com.apple.Safari"
    })
    .unwrap();

    let (_, tabs_titles) = search(&core, &rx, "tabs");
    assert_eq!(tabs_titles.first().map(String::as_str), Some("Search Tabs"));

    let (_, cur_titles) = search(&core, &rx, "current tab");
    assert_eq!(cur_titles.first().map(String::as_str), Some("Current Tab"));

    let too_many_tabs =
        vec![tab("com.apple.Safari", "1", "1", "T", "https://a.test/", 0); MAX_TABS + 1];
    assert_eq!(
        core.set_browser_tabs(too_many_tabs, Vec::new())
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    let too_many_states =
        vec![state("com.apple.Safari", BrowserTabsState::Listed, 0); MAX_BROWSER_STATES + 1];
    assert_eq!(
        core.set_browser_tabs(Vec::new(), too_many_states)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    let long_ref = "r".repeat(MAX_TAB_REF_BYTES + 1);
    assert_eq!(
        core.set_browser_tabs(
            vec![tab(
                "com.apple.Safari",
                &long_ref,
                "1",
                "T",
                "https://a.test/",
                0
            )],
            Vec::new()
        )
        .unwrap_err()
        .kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn empty_feed_when_already_empty_posts_no_stale_and_leave_clears_tail() {
    let dir = Scratch::new("browser-tabs", "empty-noop-and-leave");
    let (core, rx) = start_tabs_core(dir.path(), true);
    let _ = open_tabs_scope(&core, &rx, "");

    // Empty feed when nothing was held yet must not post ResultsStale.
    core.set_browser_tabs(Vec::new(), Vec::new()).unwrap();
    let events = notice_barrier(&core, &rx);
    assert!(!events.iter().any(|g| matches!(g, Got::Stale)));

    // Populating state then leaving scope clears both view and tail rows.
    core.set_browser_tabs(
        vec![tab("com.apple.Safari", "1", "1", "T", "https://a.test/", 0)],
        vec![state("com.google.Chrome", BrowserTabsState::NotAsked, 0)],
    )
    .unwrap();
    let (_, _, rows) = open_tabs_scope(&core, &rx, "");
    assert_eq!(rows.len(), 2);

    core.scope_left(Scope::BrowserTabs).unwrap();
    let (_, _, after_leave) = open_tabs_scope(&core, &rx, "");
    assert_eq!(after_leave, Vec::new());
}
