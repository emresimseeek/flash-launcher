//! Tests for tertiary row-action marking, panel-key non-collision, `[launcher]` settings,
//! and RAM-only root query history.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use crate::abi::{Pick, Scope};
use crate::core::{Core, CoreConfig, Event};
use crate::error::ErrorKind;
use crate::history::{MAX_QUERY_HISTORY, MAX_RECALLED_QUERY_BYTES};
use crate::home::HomeRequest;
use crate::plugins::{apps, calculator, clipboard, files, quicklinks, snippets};
use crate::row_actions::{
    ActionsOut, ROW_ACTION_FLAG_DESTRUCTIVE, ROW_ACTION_FLAG_TERTIARY,
    ROW_ACTION_FLAG_WHILE_RUNNING, RowAction, RowActionFinish, RowActionKind, RowPlace,
    SHORTCUT_MOD_ALT, Shortcut, ShortcutKey, ShortcutOs,
};
use crate::search::SearchRequest;
use crate::test_support::block::read_block;
use flash_testkit::Scratch;

fn finish_tertiary(out: ActionsOut, tertiary: bool) -> Vec<RowAction> {
    out.finish_with(RowActionFinish {
        row_controls: true,
        disable_able: true,
        learns: true,
        tertiary_key: tertiary,
        ..RowActionFinish::default()
    })
}

fn all_built_in_lists(tertiary: bool) -> Vec<(String, ShortcutOs, Vec<RowAction>)> {
    let mut lists = Vec::new();
    let places = [
        RowPlace::Search,
        RowPlace::Pinned,
        RowPlace::Suggested,
        RowPlace::Commands,
    ];
    for place in places {
        for pinned in [false, true] {
            for os in [ShortcutOs::Mac, ShortcutOs::Windows] {
                let app_table = match os {
                    ShortcutOs::Mac => &apps::MAC_TABLES,
                    ShortcutOs::Windows => &apps::WINDOWS_TABLES,
                };
                for has_reveal in [false, true] {
                    let mut out = ActionsOut::new(place, pinned);
                    apps::app_actions(app_table, has_reveal, true, &mut out);
                    lists.push((
                        format!("apps {os:?} reveal={has_reveal} {place:?} pin={pinned}"),
                        os,
                        finish_tertiary(out, tertiary),
                    ));
                }

                let file_table = match os {
                    ShortcutOs::Mac => files::MAC_EXTENDED_ACTIONS,
                    ShortcutOs::Windows => files::WINDOWS_EXTENDED_ACTIONS,
                };
                for is_dir in [false, true] {
                    let mut out = ActionsOut::new(place, pinned);
                    files::file_actions(&file_table, is_dir, false, &mut out);
                    lists.push((
                        format!("files {os:?} dir={is_dir} {place:?} pin={pinned}"),
                        os,
                        finish_tertiary(out, tertiary),
                    ));
                }

                let plain = match os {
                    ShortcutOs::Mac => clipboard::MAC_PASTE_PLAIN,
                    ShortcutOs::Windows => clipboard::WINDOWS_PASTE_PLAIN,
                };
                for is_text in [false, true] {
                    let mut out = ActionsOut::new(place, pinned);
                    clipboard::clip_actions(plain.clone(), is_text, pinned, true, &mut out);
                    lists.push((
                        format!("clips {os:?} text={is_text} {place:?} pin={pinned}"),
                        os,
                        finish_tertiary(out, tertiary),
                    ));
                }

                for (name, table) in [
                    ("quicklinks", quicklinks::ACTIONS),
                    ("snippets", snippets::ACTIONS),
                    ("calculator", calculator::ACTIONS),
                ] {
                    let mut out = ActionsOut::new(place, pinned);
                    out.extend(table);
                    lists.push((
                        format!("{name} {os:?} {place:?} pin={pinned}"),
                        os,
                        finish_tertiary(out, tertiary),
                    ));
                }
            }
        }
    }
    lists
}

#[test]
fn at_most_one_tertiary_entry_per_list() {
    for (name, _os, list) in all_built_in_lists(true) {
        let count = list
            .iter()
            .filter(|a| a.flags & ROW_ACTION_FLAG_TERTIARY != 0)
            .count();
        assert!(count <= 1, "{name}: {count} tertiary entries");
    }
}

#[test]
fn tertiary_is_never_destructive_or_running_only() {
    for (name, _os, list) in all_built_in_lists(true) {
        for action in list
            .iter()
            .filter(|a| a.flags & ROW_ACTION_FLAG_TERTIARY != 0)
        {
            assert_eq!(
                action.flags & ROW_ACTION_FLAG_DESTRUCTIVE,
                0,
                "{name}: destructive tertiary {action:?}"
            );
            assert_eq!(
                action.flags & ROW_ACTION_FLAG_WHILE_RUNNING,
                0,
                "{name}: running-only tertiary {action:?}"
            );
        }
    }
}

#[test]
fn no_tertiary_without_the_flag() {
    for (name, _os, list) in all_built_in_lists(false) {
        assert!(
            list.iter().all(|a| a.flags & ROW_ACTION_FLAG_TERTIARY == 0),
            "{name}: unexpected tertiary bit when flag is off"
        );
    }
}

#[test]
fn the_tertiary_entries_are_these() {
    for (name, _os, list) in all_built_in_lists(true) {
        let tertiary: Vec<&RowAction> = list
            .iter()
            .filter(|a| a.flags & ROW_ACTION_FLAG_TERTIARY != 0)
            .collect();
        if name.starts_with("files ") {
            assert_eq!(tertiary.len(), 1, "{name}");
            assert_eq!(tertiary[0].kind, RowActionKind::OpenWith, "{name}");
        } else if name.starts_with("clips ") && name.contains("text=true") {
            assert_eq!(tertiary.len(), 1, "{name}");
            assert_eq!(tertiary[0].kind, RowActionKind::Activate, "{name}");
            assert_eq!(tertiary[0].pick, Pick::PlainText, "{name}");
        } else {
            assert!(tertiary.is_empty(), "{name}: unexpected {tertiary:?}");
        }
    }
}

#[test]
fn plugin_third_action_tertiary_respects_destructive() {
    use flash_plugin_protocol::row::{Action, CheckedRow};

    let make_row = |third_destructive: bool| CheckedRow {
        id: "r1".into(),
        title: "Row".into(),
        subtitle: None,
        accessory: None,
        image: None,
        start: None,
        end: None,
        all_day: false,
        section: None,
        icon: None,
        badges: Vec::new(),
        detail: None,
        metric: None,
        color: None,
        glyph: None,
        visual: None,
        cell: None,
        indent: 0,
        disclosure: flash_plugin_protocol::visuals::RowDisclosure::None,
        actions: vec![
            Action::CopyText {
                title: "Copy".into(),
                destructive: false,
                meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
                text: "a".into(),
            },
            Action::PasteText {
                title: "Paste".into(),
                destructive: false,
                meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
                text: "b".into(),
            },
            Action::Run {
                title: "Third".into(),
                destructive: third_destructive,
                meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
                id: "third".into(),
                data: None,
            },
        ],
    };

    let safe = make_row(false);
    let mut out = ActionsOut::new(RowPlace::Search, false);
    crate::plugins::external::scope::push_row_actions(&safe, &mut out);
    let with_flag = finish_tertiary(out, true);
    assert_eq!(with_flag.len(), 5);
    assert_eq!(with_flag[2].pick, Pick::Action3);
    assert_ne!(with_flag[2].flags & ROW_ACTION_FLAG_TERTIARY, 0);
    assert_eq!(
        with_flag
            .iter()
            .filter(|a| a.flags & ROW_ACTION_FLAG_TERTIARY != 0)
            .count(),
        1
    );

    let mut out_off = ActionsOut::new(RowPlace::Search, false);
    crate::plugins::external::scope::push_row_actions(&safe, &mut out_off);
    let without_flag = finish_tertiary(out_off, false);
    assert!(
        without_flag
            .iter()
            .all(|a| a.flags & ROW_ACTION_FLAG_TERTIARY == 0)
    );

    let destructive = make_row(true);
    let mut out_dest = ActionsOut::new(RowPlace::Search, false);
    crate::plugins::external::scope::push_row_actions(&destructive, &mut out_dest);
    let list_dest = finish_tertiary(out_dest, true);
    assert_ne!(list_dest[2].flags & ROW_ACTION_FLAG_DESTRUCTIVE, 0);
    assert_eq!(list_dest[2].flags & ROW_ACTION_FLAG_TERTIARY, 0);
}

#[test]
fn no_row_entry_takes_a_panel_key() {
    let forbidden: [Shortcut; 10] = [
        Shortcut::primary(ShortcutKey::ArrowUp, 0),
        Shortcut::primary(ShortcutKey::ArrowDown, 0),
        Shortcut {
            key: ShortcutKey::ArrowUp,
            mods: SHORTCUT_MOD_ALT,
        },
        Shortcut {
            key: ShortcutKey::ArrowDown,
            mods: SHORTCUT_MOD_ALT,
        },
        Shortcut {
            key: ShortcutKey::Enter,
            mods: SHORTCUT_MOD_ALT,
        },
        Shortcut::control(ShortcutKey::Enter, 0),
        Shortcut::control(ShortcutKey::Letter(b'N'), 0),
        Shortcut::control(ShortcutKey::Letter(b'P'), 0),
        Shortcut::control(ShortcutKey::Letter(b'J'), 0),
        Shortcut::control(ShortcutKey::Letter(b'K'), 0),
    ];
    for (name, os, list) in all_built_in_lists(true) {
        if os != ShortcutOs::Mac {
            continue;
        }
        for action in &list {
            if let Some(s) = action.shortcut {
                assert!(
                    !forbidden.contains(&s),
                    "{name}: row entry collides with panel key {s:?}"
                );
            }
        }
    }
}

#[test]
fn launcher_settings_are_checked() {
    let dir = Scratch::new("keys", "launcher-settings-checked");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_owned(),
        ..CoreConfig::default()
    })
    .unwrap();
    assert_eq!(
        core.setting_get("launcher.navigation_keys").unwrap(),
        "\"standard\""
    );
    core.setting_set("launcher.navigation_keys", "\"vim\"")
        .unwrap();
    assert_eq!(
        core.setting_get("launcher.navigation_keys").unwrap(),
        "\"vim\""
    );
    let err = core
        .setting_set("launcher.navigation_keys", "\"emacs\"")
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert_eq!(
        core.setting_get("launcher.navigation_keys").unwrap(),
        "\"vim\""
    );
    let parse_err = crate::settings::parse(
        "[launcher]\nnavigation_keys = \"emacs\"\n",
        &[&crate::settings::LAUNCHER_SCHEMA],
    )
    .unwrap_err();
    assert_eq!(parse_err.kind(), ErrorKind::ConfigInvalid);
}

#[test]
fn launcher_window_settings_are_checked() {
    let dir = Scratch::new("keys", "launcher-window-settings-checked");
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_owned(),
        ..CoreConfig::default()
    })
    .unwrap();

    // show_on: default "mouse", accepts "active_window" and "primary", refuses unknown values.
    assert_eq!(core.setting_get("launcher.show_on").unwrap(), "\"mouse\"");
    for allowed in ["\"active_window\"", "\"primary\"", "\"mouse\""] {
        core.setting_set("launcher.show_on", allowed).unwrap();
        assert_eq!(core.setting_get("launcher.show_on").unwrap(), allowed);
    }
    let bad_show_on = core
        .setting_set("launcher.show_on", "\"second\"")
        .unwrap_err();
    assert_eq!(bad_show_on.kind(), ErrorKind::InvalidArgument);
    assert_eq!(core.setting_get("launcher.show_on").unwrap(), "\"mouse\"");
    let bad_show_on_parse = crate::settings::parse(
        "[launcher]\nshow_on = \"second\"\n",
        &[&crate::settings::LAUNCHER_SCHEMA],
    )
    .unwrap_err();
    assert_eq!(bad_show_on_parse.kind(), ErrorKind::ConfigInvalid);

    // pop_to_root_seconds: default 0, accepts 0..=180, refuses -1 and 181.
    assert_eq!(
        core.setting_get("launcher.pop_to_root_seconds").unwrap(),
        "0"
    );
    for allowed in ["30", "180", "0"] {
        core.setting_set("launcher.pop_to_root_seconds", allowed)
            .unwrap();
        assert_eq!(
            core.setting_get("launcher.pop_to_root_seconds").unwrap(),
            allowed
        );
    }
    for bad in ["-1", "181"] {
        let err = core
            .setting_set("launcher.pop_to_root_seconds", bad)
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidArgument);
        let parse_bad = crate::settings::parse(
            &format!("[launcher]\npop_to_root_seconds = {bad}\n"),
            &[&crate::settings::LAUNCHER_SCHEMA],
        )
        .unwrap_err();
        assert_eq!(parse_bad.kind(), ErrorKind::ConfigInvalid);
    }

    // input_source_macos: default "", accepts spaces and non-ASCII up to 256 bytes, refuses >256 or control chars.
    assert_eq!(
        core.setting_get("launcher.input_source_macos").unwrap(),
        "\"\""
    );
    for allowed in [
        "\"com.apple.keylayout.ABC\"",
        "\"Turkish Q\"",
        "\"Türkçe F\"",
        &format!("\"{}\"", "a".repeat(256)),
        "\"\"",
    ] {
        core.setting_set("launcher.input_source_macos", allowed)
            .unwrap();
        assert_eq!(
            core.setting_get("launcher.input_source_macos").unwrap(),
            allowed
        );
    }
    let too_long = format!("\"{}\"", "a".repeat(257));
    assert_eq!(
        core.setting_set("launcher.input_source_macos", &too_long)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.setting_set("launcher.input_source_macos", "\"abc\\ndef\"")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    let ctrl_parse = crate::settings::parse(
        "[launcher]\ninput_source_macos = \"abc\\u0007def\"\n",
        &[&crate::settings::LAUNCHER_SCHEMA],
    )
    .unwrap_err();
    assert_eq!(ctrl_parse.kind(), ErrorKind::ConfigInvalid);
}

fn core_with_apps(name: &str) -> (Scratch, Core, mpsc::Receiver<crate::AlignedBytes>) {
    let dir = Scratch::new("keys", name);
    let (tx, rx) = mpsc::channel();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_owned(),
        events: Some(Arc::new(move |ev| {
            if let Event::Results(block) = ev {
                let _ = tx.send(block);
            }
        })),
        ..CoreConfig::default()
    })
    .unwrap();
    let apps: Vec<crate::AppRecord> = (1..=25)
        .map(|i| crate::AppRecord {
            stable_id: format!("com.example.App{i}"),
            name: format!("App{i:02}Tool"),
            alt_names: vec![],
            launch: format!("/Applications/App{i}.app"),
            icon_key: format!("app-{i}"),
            modified_ms: 0,
            reveal_path: String::new(),
        })
        .collect();
    core.apps_sync(&apps).unwrap();
    (dir, core, rx)
}

fn search_and_activate(
    core: &Core,
    rx: &mpsc::Receiver<crate::AlignedBytes>,
    text: &str,
    scope: Scope,
) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            plugin: "",
            clip_kinds: 0,
            limit: 10,
            offset: 0,
            tag: "",
        })
        .unwrap();
    let block = loop {
        let b = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let parsed = read_block(&b);
        if parsed.query_no == q {
            break parsed;
        }
    };
    let _ = core.activate(q, block.block_no, 0, Pick::Primary);
}

#[test]
fn history_keeps_twenty_unique_root_queries_newest_first() {
    let (_dir, core, rx) = core_with_apps("history-twenty");
    for i in 1..=22 {
        search_and_activate(&core, &rx, &format!("  App{i:02}  "), Scope::Root);
    }
    let list = core.query_history().unwrap();
    assert_eq!(list.len(), MAX_QUERY_HISTORY);
    assert_eq!(list[0], "App22");
    assert_eq!(list[19], "App03");

    search_and_activate(&core, &rx, "App05", Scope::Root);
    let list = core.query_history().unwrap();
    assert_eq!(list.len(), MAX_QUERY_HISTORY);
    assert_eq!(list[0], "App05");
    assert_eq!(list.iter().filter(|s| s.as_str() == "App05").count(), 1);
}

#[test]
fn history_skips_home_and_scope_picks() {
    let (_dir, core, rx) = core_with_apps("history-skips");
    let (home_block, _) = core.home(&HomeRequest::default()).unwrap();
    let parsed = read_block(&home_block);
    let _ = core.activate(parsed.query_no, parsed.block_no, 0, Pick::Primary);
    assert_eq!(core.query_history().unwrap(), Vec::<String>::new());

    core.clipboard_changed(&crate::ClipItem {
        kind: crate::ClipKind::Text,
        text: "hello clip",
        source_app: "",
        png: &[],
        html: &[],
        rtf: &[],
        paths: &[],
    })
    .unwrap();
    search_and_activate(&core, &rx, "hello", Scope::Clipboard);
    assert_eq!(core.query_history().unwrap(), Vec::<String>::new());
}

#[test]
fn history_skips_long_queries() {
    let (_dir, core, rx) = core_with_apps("history-long");
    let long = format!("App01{}", " ".repeat(MAX_RECALLED_QUERY_BYTES) + "x");
    search_and_activate(&core, &rx, &long, Scope::Root);
    assert_eq!(core.query_history().unwrap(), Vec::<String>::new());
}

#[test]
fn history_follows_learning_and_clear_empties_it() {
    let (_dir, core, rx) = core_with_apps("history-learning");
    search_and_activate(&core, &rx, "App01", Scope::Root);
    assert_eq!(core.query_history().unwrap(), vec!["App01"]);

    core.setting_set("core.learning", "false").unwrap();
    search_and_activate(&core, &rx, "App02", Scope::Root);
    assert_eq!(core.query_history().unwrap(), vec!["App01"]);

    core.clear_learned().unwrap();
    assert_eq!(core.query_history().unwrap(), Vec::<String>::new());
}
