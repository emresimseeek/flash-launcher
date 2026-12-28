//! The action lists of every row kind, written out literally, and how a row's list is resolved
//! from a delivered block. The per-OS tables are asserted as constants, never through the one the
//! build selects, so every test here passes on macOS and Windows alike.

use crate::plugins::commands::{Command, MAC_COMMANDS, MAC_COUNT, WINDOWS_COMMANDS, WINDOWS_COUNT};
use crate::plugins::{apps, clipboard, files};
use crate::row_actions::{
    ActionSpec, ActionsOut, FRONT_APP_PLACEHOLDER, MAX_ROW_ACTIONS, ROW_ACTION_FLAG_DESTRUCTIVE,
    ROW_ACTION_FLAG_NAMES_FRONT_APP, ROW_ACTION_FLAG_WHILE_RUNNING, RowAction, RowActionKind,
    RowPlace, SHORTCUT_MOD_ALT, SHORTCUT_MOD_CONTROL, SHORTCUT_MOD_PRIMARY, SHORTCUT_MOD_SHIFT,
    ShortcutKey, ShortcutOs,
};
use crate::test_support::block::u32_at;
use crate::test_support::query::search;
use crate::test_support::records::kind;
use crate::test_support::row_actions::{
    A, CMD_BACKSPACE, CMD_RET, CMD_SHIFT_C, CMD_Y, DOWN, E, P, PLACES, RET, REVEALS, Shape, UP,
    app_row, command, command_records, command_row, enter, every_list, every_raw_list,
    for_each_place, list_text_at as text_at, moves, of_app, of_command, of_files, of_table,
    of_this_os, pin, plain, shortcut_records, start, verbs,
};
use crate::test_support::wait::{FLUSH_WAIT, barrier};
use crate::{abi::Pick, error::ErrorKind, home::HomeRequest};

use RowActionKind as K;

#[test]
fn golden_table_matches_apps() {
    for_each_place(|place, pinned, at| {
        for (os, reveal, words) in REVEALS {
            assert_eq!(
                of_app(reveal, true, place, pinned),
                app_row(Some(words), place, pinned),
                "apps {os} with a file {at}"
            );
            assert_eq!(
                of_app(reveal, false, place, pinned),
                app_row(None, place, pinned),
                "apps {os} without a file {at}"
            );
        }
    });
}

#[test]
fn golden_table_matches_commands() {
    for_each_place(|place, pinned, at| {
        for (table, is_mac) in [
            (MAC_COMMANDS.as_slice(), true),
            (WINDOWS_COMMANDS.as_slice(), false),
        ] {
            for (id, verb) in verbs(is_mac) {
                let want = if id == "flash.whats_new" && place == RowPlace::Flash {
                    let mut w = vec![
                        (
                            K::Activate,
                            P,
                            "Show Release Notes",
                            "Show Release Notes",
                            RET,
                            0,
                        ),
                        (K::DismissWhatsNew, P, "Dismiss", "", None, 0),
                    ];
                    w.extend(moves(place));
                    w
                } else {
                    // Emptying the bin is the one command that removes data for good.
                    let flags = if id == "system.empty_trash" { 2 } else { 0 };
                    command_row(verb, flags, place, pinned)
                };
                assert_eq!(
                    of_command(command(table, id), place, pinned),
                    want,
                    "{id} {at}"
                );
            }
        }
    });
}

#[test]
fn golden_table_matches_quicklinks() {
    for_each_place(|place, pinned, at| {
        let mut quicklink = vec![enter("Open Link"), pin(pinned)];
        quicklink.push((K::EditQuicklink, P, "Edit\u{2026}", "", None, 0));
        quicklink.extend(moves(place));
        assert_eq!(
            of_table(crate::plugins::quicklinks::ACTIONS, place, pinned),
            quicklink,
            "quicklinks {at}"
        );
    });
}

#[test]
fn golden_table_matches_calculator() {
    for_each_place(|place, pinned, at| {
        let mut calc = vec![
            enter("Copy Answer"),
            (K::Activate, A, "Paste", "Paste", CMD_RET, 0),
        ];
        calc.extend(moves(place));
        assert_eq!(
            of_table(crate::plugins::calculator::ACTIONS, place, pinned),
            calc,
            "calculator {at}"
        );
    });
}

#[test]
fn golden_table_matches_snippets() {
    for_each_place(|place, pinned, at| {
        let mut snippet = vec![enter("Paste Snippet")];
        snippet.extend(moves(place));
        assert_eq!(
            of_table(crate::plugins::snippets::ACTIONS, place, pinned),
            snippet,
            "snippets {at}"
        );
    });
}

#[test]
fn golden_table_matches_clips() {
    for_each_place(|place, pinned, at| {
        let mut clip = vec![
            (K::Activate, P, "Paste", "Paste", RET, 1),
            (K::Activate, A, "Copy", "Copy", CMD_RET, 0),
            (K::DeleteClip, P, "Delete", "", CMD_BACKSPACE, 2),
        ];
        clip.extend(moves(place));
        assert_eq!(
            of_table(crate::plugins::clipboard::ACTIONS, place, pinned),
            clip,
            "clipboard {at}"
        );
    });
}

#[test]
fn golden_table_matches_files() {
    for_each_place(|place, pinned, at| {
        for (table, reveal, preview) in [
            (&files::MAC_ACTIONS, "Show in Finder", "Quick Look"),
            (&files::WINDOWS_ACTIONS, "Show in File Explorer", "Preview"),
        ] {
            for (is_dir, open) in [(false, "Open File"), (true, "Open Folder")] {
                let mut file = vec![
                    (K::Activate, P, open, open, RET, 0),
                    (K::Activate, A, reveal, reveal, CMD_RET, 0),
                    (K::QuickLook, P, preview, "", CMD_Y, 0),
                    (K::CopyPath, P, "Copy Path", "", CMD_SHIFT_C, 0),
                ];
                file.extend(moves(place));
                assert_eq!(
                    of_files(table, is_dir, place, pinned),
                    file,
                    "files dir={is_dir} {at}"
                );
            }
        }
    });
}

#[test]
fn a_plugin_that_says_nothing_offers_open() {
    assert_eq!(
        of_table(
            &crate::row_actions::DEFAULT_ACTIONS,
            RowPlace::Search,
            false
        ),
        [(K::Activate, P, "Open", "Open", RET, 0)]
    );
}

#[test]
fn whats_new_is_special_only_in_the_flash_section() {
    for table in [MAC_COMMANDS.as_slice(), WINDOWS_COMMANDS.as_slice()] {
        let whats_new = command(table, "flash.whats_new");
        let kinds = |place| -> Vec<K> {
            of_command(whats_new, place, false)
                .into_iter()
                .map(|e| e.0)
                .collect()
        };
        assert_eq!(kinds(RowPlace::Flash), [K::Activate, K::DismissWhatsNew]);
        for place in [RowPlace::Search, RowPlace::Pinned, RowPlace::Suggested] {
            assert!(!kinds(place).contains(&K::DismissWhatsNew), "{place:?}");
            assert_eq!(of_command(whats_new, place, false)[0].2, whats_new.verb);
        }
        // The cold-start settings row also sits in the Flash section and stays a command.
        let settings = of_command(command(table, "flash.settings"), RowPlace::Flash, false);
        assert_eq!(settings[0].2, command(table, "flash.settings").verb);
        assert_eq!(settings[1].0, K::Pin);
    }
}

#[test]
fn move_entries_only_in_the_pinned_section() {
    for (name, list) in every_list() {
        let moves = list
            .iter()
            .filter(|e| matches!(e.0, K::MoveUp | K::MoveDown))
            .count();
        let pinned = name.contains("Pinned ");
        assert_eq!(moves, if pinned { 2 } else { 0 }, "{name}");
        if pinned {
            assert_eq!(&list[list.len() - 2..], [UP, DOWN], "{name}: moves go last");
        }
    }
}

#[test]
fn hide_only_for_suggested_apps_and_commands() {
    for (name, list) in every_list() {
        let hides = list.iter().filter(|e| e.0 == K::HideSuggestion).count();
        let command = MAC_COMMANDS
            .iter()
            .chain(WINDOWS_COMMANDS.iter())
            .any(|c| name.starts_with(c.stable_id));
        let may = name.contains("Suggested ") && (name.starts_with("apps ") || command);
        assert_eq!(hides, usize::from(may), "{name}: {list:?}");
    }
}

#[test]
fn every_command_has_a_footer_verb() {
    for (table, expected, is_mac) in [
        (MAC_COMMANDS.as_slice(), MAC_COUNT, true),
        (WINDOWS_COMMANDS.as_slice(), WINDOWS_COUNT, false),
    ] {
        assert_eq!(table.len(), expected);
        for (c, (id, verb)) in table.iter().zip(verbs(is_mac)) {
            assert_eq!(c.stable_id, id);
            assert_eq!(c.verb, verb, "{id}");
            for place in PLACES {
                let list = of_command(c, place, false);
                assert_eq!(list[0].0, K::Activate, "{id} {place:?}");
                assert!(!list[0].3.is_empty(), "{id} {place:?} has no footer words");
            }
        }
    }
}

#[test]
fn windows_action_table_matches_mac_shape() {
    let shape = |list: Vec<E>| -> Vec<Shape> {
        list.into_iter()
            .map(|e| (e.0, e.1, e.4, e.5, e.3.is_empty()))
            .collect()
    };
    for place in PLACES {
        for pinned in [false, true] {
            for has_file in [true, false] {
                assert_eq!(
                    shape(of_app(&apps::MAC_REVEAL, has_file, place, pinned)),
                    shape(of_app(&apps::WINDOWS_REVEAL, has_file, place, pinned))
                );
            }
            for is_dir in [false, true] {
                assert_eq!(
                    shape(of_files(&files::MAC_ACTIONS, is_dir, place, pinned)),
                    shape(of_files(&files::WINDOWS_ACTIONS, is_dir, place, pinned))
                );
            }
            for (mac, win) in MAC_COMMANDS.iter().zip(&WINDOWS_COMMANDS) {
                assert_eq!(
                    shape(of_command(mac, place, pinned)),
                    shape(of_command(win, place, pinned)),
                    "{}",
                    mac.stable_id
                );
            }
        }
    }
}

#[test]
fn shortcuts_never_take_edit_keys() {
    // Cut, copy, paste, select all, undo, close, hide, quit and the launcher's own list key: the
    // field and the system answer these, so an action must never claim them without Shift.
    let edit_letters = b"XCVAZWHQK";
    for (name, list) in every_list() {
        assert!(list.len() <= MAX_ROW_ACTIONS, "{name}");
        for e in &list {
            let Some((key, mods)) = e.4 else { continue };
            let primary = mods & SHORTCUT_MOD_PRIMARY != 0;
            let shift = mods & SHORTCUT_MOD_SHIFT != 0;
            let alt = mods & SHORTCUT_MOD_ALT != 0;
            let letter = u8::try_from(key).ok().filter(u8::is_ascii_uppercase);
            if let Some(letter) = letter {
                assert!(
                    !primary || shift || alt || !edit_letters.contains(&letter),
                    "{name}: {e:?}"
                );
                assert!(
                    !(name.contains("windows") && primary && alt),
                    "{name}: Ctrl+Alt letter is AltGr on Windows, {e:?}"
                );
                assert!(!(primary && shift && letter == b'Z'), "{name}: redo, {e:?}");
            } else {
                assert!((1..=4).contains(&key), "{name}: unknown key {e:?}");
            }
            assert_eq!(
                mods & !(SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT | SHORTCUT_MOD_ALT),
                0,
                "{name}"
            );
        }
    }
}

// --- through a core ------------------------------------------------------------------------------

const SAFARI: &str = "apps:com.apple.Safari";
const SLACK: &str = "apps:com.tinyspeck.slackmacgap";
const NOTES: &str = "apps:com.apple.Notes";

const APP_SEARCH: [K; 6] = [
    K::Activate,
    K::Activate,
    K::Pin,
    K::AddAlias,
    K::SetHotkey,
    K::CopyName,
];

#[test]
fn a_core_answers_from_the_plugin_of_the_row() {
    let f = start("by-plugin");
    let (n, titles) = search(&f.core, &f.rx, "safari");
    let row = u32::try_from(titles.iter().position(|t| t == "Safari").unwrap()).unwrap();
    assert_eq!(f.kinds(n.query_no, n.block_no, row), APP_SEARCH);
    let (n, titles) = search(&f.core, &f.rx, "2+3");
    let row = (0..titles.len())
        .map(|r| u32::try_from(r).unwrap())
        .find(|&r| {
            f.core
                .row_item_key(n.query_no, n.block_no, r)
                .unwrap()
                .starts_with("calculator:")
        })
        .unwrap();
    assert_eq!(
        plain(&f.core.row_actions(n.query_no, n.block_no, row).unwrap()),
        [
            enter("Copy Answer"),
            (K::Activate, A, "Paste", "Paste", CMD_RET, 0),
        ]
    );
}

#[test]
fn home_rows_get_the_list_of_their_section() {
    let f = start("home-sections");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.pin_set("commands:system.lock", u32::MAX).unwrap();
    for _ in 0..3 {
        f.core.test_use(SLACK);
    }
    let (block, sections) = f
        .core
        .home(&HomeRequest {
            suggestion_limit: 0,
            whats_new: true,
            fill_rows: 0,
            ..HomeRequest::default()
        })
        .unwrap();
    let query_no = u64::from_le_bytes(block[8..16].try_into().unwrap());
    let block_no = u64::from_le_bytes(block[24..32].try_into().unwrap());
    assert_eq!((sections.flash_rows, sections.pinned), (1, 2));
    assert!(sections.suggested >= 1);
    assert_eq!(
        f.kinds(query_no, block_no, 0),
        [K::Activate, K::DismissWhatsNew]
    );
    let safari = f.row_of(query_no, block_no, SAFARI);
    assert_eq!(
        f.kinds(query_no, block_no, safari),
        [
            K::Activate,
            K::Activate,
            K::Unpin,
            K::AddAlias,
            K::SetHotkey,
            K::CopyName,
            K::MoveUp,
            K::MoveDown
        ]
    );
    let lock = f.row_of(query_no, block_no, "commands:system.lock");
    assert_eq!(
        f.kinds(query_no, block_no, lock),
        [
            K::Activate,
            K::Unpin,
            K::AddAlias,
            K::SetHotkey,
            K::MoveUp,
            K::MoveDown
        ]
    );
    let slack = f.row_of(query_no, block_no, SLACK);
    assert_eq!(
        f.kinds(query_no, block_no, slack),
        [
            K::Activate,
            K::Activate,
            K::Pin,
            K::HideSuggestion,
            K::AddAlias,
            K::SetHotkey,
            K::CopyName
        ]
    );
}

// A home block's parts must never leak into the search block that replaces it: the spare buffer
// a delivery swaps in may be the old home block.
#[test]
fn a_search_after_home_has_no_section_entries() {
    let f = start("search-after-home");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let _ = f.core.home(&HomeRequest::default()).unwrap();
    for _ in 0..3 {
        let (n, titles) = search(&f.core, &f.rx, "safari");
        let row = u32::try_from(titles.iter().position(|t| t == "Safari").unwrap()).unwrap();
        let kinds = f.kinds(n.query_no, n.block_no, row);
        assert!(!kinds.contains(&K::MoveUp), "{kinds:?}");
        assert!(!kinds.contains(&K::HideSuggestion), "{kinds:?}");
        assert!(kinds.contains(&K::Unpin), "{kinds:?}");
        let _ = f.core.home(&HomeRequest::default()).unwrap();
    }
}

#[test]
fn pin_state_is_read_at_call_time() {
    let f = start("pin-now");
    let (n, titles) = search(&f.core, &f.rx, "safari");
    let row = u32::try_from(titles.iter().position(|t| t == "Safari").unwrap()).unwrap();
    assert!(f.kinds(n.query_no, n.block_no, row).contains(&K::Pin));
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let kinds = f.kinds(n.query_no, n.block_no, row);
    assert!(kinds.contains(&K::Unpin) && !kinds.contains(&K::Pin));
    f.core.pin_remove(SAFARI).unwrap();
    assert!(f.kinds(n.query_no, n.block_no, row).contains(&K::Pin));
}

#[test]
fn row_actions_resolve_like_row_item_key() {
    let f = start("resolve");
    let (old, _) = search(&f.core, &f.rx, "safari");
    let (n, titles) = search(&f.core, &f.rx, "slack");
    assert_eq!(
        kind(f.core.row_actions(old.query_no, old.block_no, 0)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        kind(f.core.row_actions(n.query_no, n.block_no + 1, 0)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        kind(f.core.row_actions(n.query_no, 0, 0)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(kind(f.core.row_actions(0, 0, 0)), Err(ErrorKind::NotFound));
    let past = u32::try_from(titles.len()).unwrap();
    assert_eq!(
        kind(f.core.row_actions(n.query_no, n.block_no, past)),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        kind(f.core.row_item_key(n.query_no, n.block_no, past)),
        Err(ErrorKind::InvalidArgument)
    );
    f.core.shutdown();
    assert_eq!(
        kind(f.core.row_actions(n.query_no, n.block_no, 0)),
        Err(ErrorKind::Cancelled)
    );
    assert_eq!(kind(f.core.command_list()), Err(ErrorKind::Cancelled));
}

#[test]
fn row_actions_record_nothing() {
    let f = start("records-nothing");
    f.core.test_use(NOTES);
    let _ = barrier(&f.core, &f.rx);
    let (n, titles) = search(&f.core, &f.rx, "notes");
    let config = std::fs::read(f.dir.join("config.toml")).ok();
    let generation = f.core.ranking_snapshot().generation();
    for row in 0..titles.len() {
        f.core
            .row_actions(n.query_no, n.block_no, u32::try_from(row).unwrap())
            .unwrap();
    }
    let _ = f.core.command_list().unwrap();
    f.core.flush(FLUSH_WAIT).unwrap();
    assert_eq!(f.core.ranking_snapshot().generation(), generation);
    assert_eq!(std::fs::read(f.dir.join("config.toml")).ok(), config);
    // The block is still the one activation resolves; check before the final barrier replaces it.
    assert_eq!(
        f.core.row_item_key(n.query_no, n.block_no, 0).unwrap(),
        NOTES
    );
    assert!(barrier(&f.core, &f.rx).is_empty(), "no event");
}

// --- the command list ----------------------------------------------------------------------------

/// `MAC_COMMANDS` entries without a Linux counterpart, and those this test's setup switches off:
/// browser tabs, capture, and projects and vaults that need an installed editor or Obsidian.
const UNLISTED_ON_LINUX: &[&str] = &[
    "browsers.tabs",
    "projects.search",
    "obsidian.search",
    "contacts.search",
    "reminders.search",
    "reminders.add",
    "app_notes.search",
    "app_notes.create",
    "system.unhide_all_apps",
    "system.show_desktop",
    "system.toggle_hidden_files",
    "capture.area",
    "capture.copy",
    "capture.window",
    "capture.screen",
    "capture.text",
    "navigation.shortcut_cheatsheet",
    "files.app_leftovers",
    "tool.key_visualizer",
    "tool.menubar_organizer",
    "tool.snap_zones",
    "tool.focus_dim",
];

#[test]
fn command_list_is_the_table_in_order() {
    let f = start("command-list");
    let records = command_records(&f.core.command_list().unwrap());
    // Without the opt-in command group flags, only the 15 base commands are listed.
    assert_eq!(records.len(), 15);
    let all_ids: Vec<&str> = verbs(true).into_iter().map(|(id, _)| id).collect();
    let expected_ids: Vec<&str> = verbs(!cfg!(target_os = "windows"))
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    #[cfg(not(target_os = "windows"))]
    assert_eq!(expected_ids.len(), MAC_COUNT);
    #[cfg(target_os = "windows")]
    assert_eq!(expected_ids.len(), WINDOWS_COUNT);
    for (record, id) in records.iter().zip(&all_ids) {
        assert_eq!(record[0], format!("commands:{id}"));
        assert_eq!(record[2], *id, "the icon key is the stable id");
        assert_eq!(
            record[3],
            if *id == "flash.whats_new" {
                "Release notes"
            } else {
                ""
            },
            "{id}"
        );
    }
    let dir = crate::test_support::start::temp_dir_in("row-actions", "command-list-all");
    let clock = std::sync::Arc::new(crate::clock::CoreClock::fixed(
        crate::test_support::start::T0,
    ));
    let cfg = crate::test_support::row_actions::all_commands_config(&dir, &clock);
    let all_core = crate::core::Core::new(cfg).unwrap();
    all_core.setting_set("core.developer_mode", "true").unwrap();
    all_core.setting_set("plugins.store", "{ \"alice/demo\" = \"1.0.0+1 blake3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }").unwrap();
    crate::test_support::row_actions::enable_all_optional_commands(&all_core);
    all_core
        .apps_sync(&[
            crate::test_support::records::app("com.microsoft.VSCode", "Visual Studio Code"),
            crate::test_support::records::app("md.obsidian", "Obsidian"),
        ])
        .unwrap();
    let all_records = command_records(&all_core.command_list().unwrap());
    let expected_all: Vec<&str> = if cfg!(target_os = "windows") {
        expected_ids
            .iter()
            .copied()
            .filter(|id| !matches!(*id, "browsers.tabs" | "projects.search" | "obsidian.search"))
            .collect()
    } else if cfg!(target_os = "macos") {
        expected_ids.clone()
    } else {
        expected_ids
            .iter()
            .copied()
            .filter(|id| !UNLISTED_ON_LINUX.contains(id))
            .collect()
    };
    assert_eq!(all_records.len(), expected_all.len());
    for (record, id) in all_records.iter().zip(&expected_all) {
        assert_eq!(record[0], format!("commands:{id}"));
    }
    let whats_new = records.iter().find(|r| r[2] == "flash.whats_new").unwrap();
    assert_eq!(
        whats_new[1], "What's New in Flash",
        "no version in the list"
    );
    for table in [MAC_COMMANDS.as_slice(), WINDOWS_COMMANDS.as_slice()] {
        for c in table {
            if c.stable_id == "flash.whats_new" {
                assert_eq!(c.list_title, "What's New in Flash");
            } else {
                assert_eq!(c.list_title, c.title, "{}", c.stable_id);
            }
        }
    }
    let lock = |t: &[Command]| command(t, "system.lock").list_title;
    assert_eq!(
        (lock(&MAC_COMMANDS), lock(&WINDOWS_COMMANDS)),
        ("Lock Screen", "Lock")
    );
    let block = crate::lists::row_actions_block(&[]).unwrap();
    assert_eq!(
        (u32_at(&block, 4), u32_at(&block, 8), u32_at(&block, 12)),
        (0, 52, 8)
    );
}

#[test]
fn every_listed_command_is_found_first_by_its_title() {
    let f = start("found-by-title");
    for [key, title, ..] in command_records(&f.core.command_list().unwrap()) {
        let (n, titles) = search(&f.core, &f.rx, &title);
        assert!(!titles.is_empty(), "{title}");
        assert_eq!(
            f.core.row_item_key(n.query_no, n.block_no, 0).unwrap(),
            key,
            "{title}: {titles:?}"
        );
    }
}

#[test]
fn row_action_records_carry_every_field() {
    let actions = [
        RowAction::activate(
            Pick::Alternate,
            crate::row_actions::PRIMARY_ENTER,
            "Copy",
            "Copy",
        ),
        crate::row_actions::MOVE_DOWN,
        RowAction::activate(Pick::Primary, crate::row_actions::ENTER, "Paste", "Paste")
            .names_front_app("Paste to {app}", "Paste to {app}")
            .with_flags(ROW_ACTION_FLAG_NAMES_FRONT_APP | ROW_ACTION_FLAG_DESTRUCTIVE),
    ];
    let b = crate::lists::row_actions_block(&actions).unwrap();
    let size = crate::lists::ROW_ACTION_RECORD_LEN;
    assert_eq!(size, 52);
    let fields = |i: usize| -> [u32; 5] {
        let r = crate::lists::LIST_HEADER_LEN + size * i;
        [0, 4, 8, 12, 16].map(|at| u32_at(&b, r + at))
    };
    assert_eq!(fields(0), [1, 1, 1, 1, 0]);
    assert_eq!(fields(1), [6, 0, 4, 5, 0]);
    assert_eq!(fields(2), [1, 0, 1, 0, 3]);
    let texts = |i: usize| -> [String; 4] {
        let r = crate::lists::LIST_HEADER_LEN + size * i;
        [20, 28, 36, 44].map(|at| text_at(&b, r + at))
    };
    assert_eq!(texts(0), ["Copy", "Copy", "", ""].map(String::from));
    assert_eq!(texts(1), ["Move Down", "", "", ""].map(String::from));
    // A reader of the older 36-byte records sees the words without a name, as before.
    assert_eq!(
        texts(2),
        ["Paste", "Paste", "Paste to {app}", "Paste to {app}"].map(String::from)
    );
}

#[test]
fn only_delete_clip_and_empty_trash_are_destructive() {
    for (name, list) in every_raw_list() {
        for a in &list {
            let want = a.kind == K::DeleteClip
                || (name.starts_with("system.empty_trash ") && a.kind == K::Activate);
            assert_eq!(
                a.flags & ROW_ACTION_FLAG_DESTRUCTIVE != 0,
                want,
                "{name}: {a:?}"
            );
            assert_eq!(
                a.flags & !(ROW_ACTION_FLAG_NAMES_FRONT_APP | ROW_ACTION_FLAG_DESTRUCTIVE),
                0,
                "{name}: unknown flag {a:?}"
            );
        }
    }
}

#[test]
fn every_front_app_entry_has_one_placeholder() {
    let mut naming = 0;
    for (name, list) in every_raw_list() {
        for a in &list {
            if a.flags & ROW_ACTION_FLAG_NAMES_FRONT_APP == 0 {
                assert_eq!(
                    (a.title_with_app, a.footer_with_app),
                    ("", ""),
                    "{name}: a template without the flag {a:?}"
                );
                continue;
            }
            naming += 1;
            assert_eq!(
                a.title_with_app.matches(FRONT_APP_PLACEHOLDER).count(),
                1,
                "{name}: {a:?}"
            );
            // A footer template exists exactly when the footer names the entry.
            let footer_marks = a.footer_with_app.matches(FRONT_APP_PLACEHOLDER).count();
            assert_eq!(
                footer_marks,
                usize::from(!a.footer.is_empty()),
                "{name}: {a:?}"
            );
            // Without a name the app shows the plain words, so they must not carry the mark.
            assert!(!a.title.contains(FRONT_APP_PLACEHOLDER), "{name}: {a:?}");
            assert!(!a.footer.contains(FRONT_APP_PLACEHOLDER), "{name}: {a:?}");
        }
    }
    assert!(naming > 0, "the clip paste names the front app");
    let paste = &crate::plugins::clipboard::ACTIONS[0];
    let ActionSpec::Fixed(paste) = paste else {
        panic!("the clip paste is a fixed entry")
    };
    assert_eq!(
        (
            paste.title.as_ref(),
            paste.footer.as_ref(),
            paste.title_with_app,
            paste.footer_with_app
        ),
        ("Paste", "Paste", "Paste to {app}", "Paste to {app}")
    );
}

#[test]
fn mac_and_windows_reveal_entries_match_in_shape() {
    let entry = |table: &[ActionSpec]| -> RowAction {
        let [ActionSpec::Fixed(a)] = table else {
            panic!("a reveal table is one fixed entry")
        };
        a.clone()
    };
    let (mac, win) = (entry(&apps::MAC_REVEAL), entry(&apps::WINDOWS_REVEAL));
    assert_eq!(
        (mac.kind, mac.pick, mac.shortcut, mac.flags),
        (win.kind, win.pick, win.shortcut, win.flags)
    );
    assert_eq!((mac.kind, mac.pick), (K::Activate, A));
    assert_eq!(
        (
            mac.title.as_ref(),
            mac.footer.as_ref(),
            win.title.as_ref(),
            win.footer.as_ref()
        ),
        (
            "Show in Finder",
            "Show in Finder",
            "Show in File Explorer",
            "Show in File Explorer"
        )
    );
}

// --- the shortcut set ---------------------------------------------------------------------------

#[test]
fn shortcut_set_matches_every_listed_entry() {
    let f = start("shortcut-set");
    let block = f.core.row_action_shortcuts().unwrap();
    let records = shortcut_records(&block);
    let from_core: std::collections::BTreeSet<(u32, u32)> =
        records.iter().map(|(k, m, _)| (*k, *m)).collect();
    assert_eq!(
        from_core.len(),
        records.len(),
        "each shortcut once: {records:?}"
    );
    let mut listed = std::collections::BTreeSet::new();
    for (name, list) in every_raw_list() {
        if !of_this_os(&name) {
            continue;
        }
        for a in &list {
            if let Some(s) = a.shortcut
                && s.mods != 0
            {
                listed.insert((s.key.code(), s.mods));
            }
        }
    }
    assert_eq!(from_core, listed);
    let combos: Vec<&str> = records.iter().map(|r| r.2.as_str()).collect();
    let mut sorted = combos.clone();
    sorted.sort_unstable();
    assert_eq!(combos, sorted, "sorted by combo");
    assert!(
        !records.iter().any(|(_, m, _)| *m == 0),
        "no bare key: {records:?}"
    );
    // It works before any search, and a second call gives the same bytes.
    assert_eq!(f.core.row_action_shortcuts().unwrap(), block);
}

#[test]
fn combos_are_canonical() {
    let f = start("shortcut-combos");
    for (_, _, combo) in shortcut_records(&f.core.row_action_shortcuts().unwrap()) {
        assert_eq!(
            crate::hotkey::canonical(&combo).as_deref(),
            Ok(combo.as_str())
        );
    }
    for os in [ShortcutOs::Mac, ShortcutOs::Windows] {
        for (_, list) in every_raw_list() {
            for s in list
                .iter()
                .filter_map(|a| a.shortcut)
                .filter(|s| s.mods != 0)
            {
                let combo = s.combo(os);
                assert_eq!(
                    crate::hotkey::canonical(combo.as_str()).as_deref(),
                    Ok(combo.as_str()),
                    "{os:?} {s:?}"
                );
            }
        }
    }
}

#[test]
fn only_enter_is_bare() {
    for (name, list) in every_raw_list() {
        for s in list.iter().filter_map(|a| a.shortcut) {
            if s.mods == 0 {
                assert_eq!(s.key, crate::row_actions::ShortcutKey::Enter, "{name}");
            }
        }
    }
}

#[test]
fn both_os_sets_from_their_tables() {
    let set = |os: ShortcutOs, of_os: &str| -> Vec<String> {
        let mut combos: Vec<String> = every_raw_list()
            .into_iter()
            .filter(|(name, _)| !format!(" {name} ").contains(of_os))
            .flat_map(|(_, list)| list)
            .filter_map(|a| a.shortcut)
            .filter(|s| s.mods != 0)
            .map(|s| s.combo(os).as_str().to_owned())
            .collect();
        combos.sort_unstable();
        combos.dedup();
        combos
    };
    assert_eq!(
        set(ShortcutOs::Mac, " windows "),
        [
            "alt+cmd+ArrowDown",
            "alt+cmd+ArrowUp",
            "alt+cmd+KeyC",
            "alt+cmd+KeyO",
            "cmd+Backspace",
            "cmd+Enter",
            "cmd+KeyY",
            "shift+cmd+KeyC",
            "shift+cmd+KeyH",
            "shift+cmd+KeyP",
        ]
    );
    assert_eq!(
        set(ShortcutOs::Windows, " mac "),
        [
            "ctrl+Backspace",
            "ctrl+Enter",
            "ctrl+KeyY",
            "ctrl+alt+ArrowDown",
            "ctrl+alt+ArrowUp",
            "ctrl+shift+KeyC",
            "ctrl+shift+KeyH",
            "ctrl+shift+KeyP",
        ]
    );
}

#[test]
fn shortcut_list_refuses_after_free_starts() {
    let f = start("shortcut-closing");
    f.core.shutdown();
    assert_eq!(
        kind(f.core.row_action_shortcuts()),
        Err(ErrorKind::Cancelled)
    );
}

#[test]
fn the_primary_entry_reads_like_the_footer() {
    // The first item of the actions list names Enter in the footer's words, so the list and the
    // footer never disagree on what Enter does.
    for (name, list) in every_list() {
        let primary = list
            .iter()
            .find(|e| e.0 == K::Activate && e.1 == P)
            .unwrap_or_else(|| panic!("{name}: no Enter entry"));
        assert_eq!(primary.2, primary.3, "{name}");
        assert_eq!(list[0].0, K::Activate, "{name}: Enter comes first");
    }
}

fn extended_lists() -> Vec<(String, ShortcutOs, Vec<RowAction>)> {
    let mut lists = Vec::new();
    for_each_place(|place, pinned, at| {
        for (os, tables) in [
            (ShortcutOs::Mac, &apps::MAC_TABLES),
            (ShortcutOs::Windows, &apps::WINDOWS_TABLES),
        ] {
            for has_file in [false, true] {
                let mut out = ActionsOut::new(place, pinned);
                apps::app_actions(tables, has_file, true, &mut out);
                lists.push((
                    format!("apps {os:?} file={has_file} {at}"),
                    os,
                    out.finish(),
                ));
            }
        }
        for (os, table) in [
            (ShortcutOs::Mac, &files::MAC_EXTENDED_ACTIONS[..]),
            (ShortcutOs::Windows, &files::WINDOWS_EXTENDED_ACTIONS[..]),
        ] {
            for (is_dir, is_package) in [(false, false), (true, false), (true, true)] {
                let mut out = ActionsOut::new(place, pinned);
                files::file_actions(table, is_dir, is_package, &mut out);
                lists.push((
                    format!("files {os:?} dir={is_dir} pkg={is_package} {at}"),
                    os,
                    out.finish(),
                ));
            }
        }
        for (os, plain_paste) in [
            (ShortcutOs::Mac, clipboard::MAC_PASTE_PLAIN),
            (ShortcutOs::Windows, clipboard::WINDOWS_PASTE_PLAIN),
        ] {
            for is_text in [false, true] {
                for is_pinned in [false, true] {
                    let mut out = ActionsOut::new(place, pinned);
                    clipboard::clip_actions(
                        plain_paste.clone(),
                        is_text,
                        is_pinned,
                        true,
                        &mut out,
                    );
                    lists.push((
                        format!("clips {os:?} text={is_text} pin={is_pinned} {at}"),
                        os,
                        out.finish(),
                    ));
                }
            }
        }
    });
    lists
}

#[test]
fn extended_tables_respect_shortcut_and_os_invariants() {
    for (name, os, list) in extended_lists() {
        assert!(
            list.len() <= MAX_ROW_ACTIONS,
            "{name}: {} exceeds cap {MAX_ROW_ACTIONS}",
            list.len()
        );
        let mut seen = Vec::new();
        for action in &list {
            if action.flags & ROW_ACTION_FLAG_WHILE_RUNNING != 0 {
                assert!(
                    matches!(
                        action.kind,
                        K::QuitApp | K::ForceQuitApp | K::HideApp | K::RestartApp
                    ),
                    "{name}: unexpected while_running on {:?}",
                    action.kind
                );
            }
            match os {
                ShortcutOs::Mac => assert_ne!(action.kind, K::RunAsAdmin, "{name}"),
                ShortcutOs::Windows => assert!(
                    !matches!(action.kind, K::CopyAppId | K::ShowPackageContents),
                    "{name}: mac-only kind {:?}",
                    action.kind
                ),
            }
            if let Some(s) = action.shortcut {
                assert!(!seen.contains(&s), "{name}: duplicate shortcut {s:?}");
                seen.push(s);
                if s.mods != 0 {
                    assert!(
                        s.mods & (SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_CONTROL) != 0,
                        "{name}: modified shortcut lacks primary/control: {s:?}"
                    );
                }
                if s.mods & SHORTCUT_MOD_CONTROL != 0 {
                    assert_eq!(os, ShortcutOs::Mac, "{name}: control on Windows");
                    assert!(
                        (action.kind as u32) >= 15,
                        "{name}: control on legacy kind {:?}",
                        action.kind
                    );
                }
                if os == ShortcutOs::Windows && matches!(s.key, ShortcutKey::Letter(_)) {
                    assert_eq!(
                        s.mods & SHORTCUT_MOD_ALT,
                        0,
                        "{name}: Windows letter shortcut holds Alt (AltGr): {s:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn combo_spells_control_on_macos() {
    let combo = crate::row_actions::Shortcut::control(
        ShortcutKey::Letter(b'Q'),
        SHORTCUT_MOD_SHIFT | SHORTCUT_MOD_ALT,
    )
    .combo(ShortcutOs::Mac);
    assert_eq!(combo.as_str(), "ctrl+alt+shift+KeyQ");
    assert_eq!(
        crate::hotkey::canonical(combo.as_str()).as_deref(),
        Ok(combo.as_str())
    );
}

#[test]
fn show_info_follows_the_bit() {
    use crate::plugins::apps::{MAC_TABLES, WINDOWS_TABLES, app_actions_with_show_info};
    use crate::plugins::files::{
        MAC_EXTENDED_ACTIONS, MAC_SHOW_INFO, WINDOWS_EXTENDED_ACTIONS, WINDOWS_SHOW_INFO,
        file_actions_with_options,
    };

    // File rows: Show Info appears right after Quick Look when enabled, absent when disabled.
    for (table, show_info, expected_title) in [
        (&MAC_EXTENDED_ACTIONS[..], MAC_SHOW_INFO, "Show Info"),
        (
            &WINDOWS_EXTENDED_ACTIONS[..],
            WINDOWS_SHOW_INFO,
            "Properties",
        ),
    ] {
        let mut without = ActionsOut::new(RowPlace::Search, false);
        file_actions_with_options(table, false, false, None, true, &mut without);
        assert!(without.finish().iter().all(|a| a.kind != K::ShowInfo));

        let mut with = ActionsOut::new(RowPlace::Search, false);
        file_actions_with_options(table, false, false, Some(&show_info), true, &mut with);
        let list = with.finish();
        let ql = list.iter().position(|a| a.kind == K::QuickLook).unwrap();
        assert_eq!(list[ql + 1].kind, K::ShowInfo);
        assert_eq!(list[ql + 1].title.as_ref(), expected_title);
    }

    // Mac app rows with a reveal path list Show Info after Show Package Contents; Windows app rows get none.
    let mut mac_with = ActionsOut::new(RowPlace::Pinned, true);
    app_actions_with_show_info(&MAC_TABLES, true, true, true, &mut mac_with);
    let mac_list = mac_with.finish();
    let pkg = mac_list
        .iter()
        .position(|a| a.kind == K::ShowPackageContents)
        .unwrap();
    assert_eq!(mac_list[pkg + 1].kind, K::ShowInfo);
    assert_eq!(mac_list[pkg + 1].title.as_ref(), "Show Info");
    assert!(
        mac_list.len() <= crate::row_actions::MAX_ROW_ACTIONS,
        "longest app list ({}) must fit MAX_ROW_ACTIONS",
        mac_list.len()
    );

    let mut mac_no_file = ActionsOut::new(RowPlace::Search, false);
    app_actions_with_show_info(&MAC_TABLES, false, true, true, &mut mac_no_file);
    assert!(mac_no_file.finish().iter().all(|a| a.kind != K::ShowInfo));

    let mut win_with = ActionsOut::new(RowPlace::Search, false);
    app_actions_with_show_info(&WINDOWS_TABLES, true, true, true, &mut win_with);
    assert!(win_with.finish().iter().all(|a| a.kind != K::ShowInfo));
}

#[cfg(target_os = "linux")]
fn has_forbidden_os_word(haystack: &str) -> bool {
    const FORBIDDEN: &[&str] = &[
        "finder",
        "quick look",
        "mac",
        "macos",
        "keychain",
        "system settings",
        "homebrew",
        "safari",
        "apple",
        "spotlight",
        "terminal.app",
        "dock",
        "mission control",
        "stage manager",
        "windows",
        "explorer",
        "recycle bin",
    ];
    let lower = haystack.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    FORBIDDEN.iter().any(|needle| {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(needle) {
            let start = from + pos;
            let end = start + needle.len();
            if (start == 0 || !is_word(bytes[start - 1]))
                && (end == bytes.len() || !is_word(bytes[end]))
            {
                return true;
            }
            from = start + 1;
        }
        false
    })
}

#[cfg(target_os = "linux")]
fn is_allowed_linux_text(source: &str, text: &str) -> bool {
    match source {
        // "Duplicate File Finder" is a generic file-search tool, not macOS Finder.
        "cmd:files.duplicate_finder" => text == "Duplicate File Finder",
        // "Cursor Spotlight" highlights the mouse pointer, not macOS Spotlight.
        "cmd:tool.cursor_spotlight" => text == "Cursor Spotlight",
        // "Switch Windows" / "Search Windows" refer to desktop app windows, not the Windows OS.
        "cmd:navigation.switch_windows" => matches!(text, "Switch Windows" | "Search Windows"),
        // "Toggle Flash Dock" is Flash's own launcher dock overlay.
        "cmd:tool.flash_dock" => text == "Toggle Flash Dock",
        // Persisted enum values (`windows`, `apple_speech`, `apple_on_device`) and plural-noun
        // references to desktop/browser/Flash windows.
        "setting:ui.accent"
        | "setting:dictation.engine"
        | "setting:windows.gap"
        | "setting:browser.allow_incognito_context"
        | "setting:theme_studio.live_preview" => true,
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn linux_store_texts() -> Vec<(String, &'static str)> {
    use crate::store::native::{NativeFeatures, listed_native_entries};

    let mut texts = Vec::new();
    let all_features = NativeFeatures {
        integrations: true,
        packages: true,
        onepassword: true,
        bitwarden: true,
        browsers: true,
        text_in_images: true,
        contacts: true,
        calendar: true,
        reminders: true,
        app_notes: true,
    };
    for entry in listed_native_entries("linux", all_features) {
        let src = format!("store:{}", entry.id);
        texts.push((src.clone(), entry.title));
        texts.push((src.clone(), entry.description));
        for s in entry
            .paragraphs
            .iter()
            .chain(entry.reads)
            .chain(entry.needs)
        {
            texts.push((src.clone(), s));
        }
    }
    texts
}

#[cfg(target_os = "linux")]
#[test]
fn linux_visible_texts_omit_foreign_os_terms() {
    use crate::plugins::commands::commands as os_commands;
    use crate::plugins::files::{FILE_ACTIONS, FILE_EXTENDED_ACTIONS, FILE_SHOW_INFO};

    let mut violations = Vec::new();
    let mut check = |source: &str, text: &str| {
        if has_forbidden_os_word(text) && !is_allowed_linux_text(source, text) {
            violations.push(format!("{source}: {text:?}"));
        }
    };

    for cmd in os_commands() {
        let src = format!("cmd:{}", cmd.stable_id);
        check(&src, cmd.title);
        check(&src, cmd.list_title);
        check(&src, cmd.verb);
    }

    for table in [FILE_ACTIONS, FILE_EXTENDED_ACTIONS] {
        for is_dir in [false, true] {
            let mut out = ActionsOut::new(RowPlace::Search, false);
            crate::plugins::files::file_actions_for_os(
                table,
                is_dir,
                false,
                Some(&FILE_SHOW_INFO),
                true,
                &mut out,
            );
            for a in out.finish() {
                check("row:files", a.title.as_ref());
                check("row:files", a.footer.as_ref());
            }
        }
    }

    let mut app_out = ActionsOut::new(RowPlace::Search, false);
    apps::app_actions_with_show_info(apps::os_tables(), true, true, true, &mut app_out);
    for a in app_out.finish() {
        #[cfg(target_os = "linux")]
        assert!(
            !matches!(
                a.kind,
                K::ShowPackageContents | K::HideApp | K::UninstallApp
            ),
            "Linux must not list {:?} on app rows",
            a.kind
        );
        check("row:apps", a.title.as_ref());
        check("row:apps", a.footer.as_ref());
    }
    for (src, table) in [
        (
            "row:screenshots",
            &crate::plugins::screenshots::MAC_ACTIONS[..],
        ),
        ("row:projects", &crate::plugins::projects::MAC_ACTIONS[..]),
        (
            "row:obsidian.note",
            &crate::plugins::obsidian::MAC_NOTE_ACTIONS[..],
        ),
        (
            "row:obsidian.vault",
            &crate::plugins::obsidian::MAC_VAULT_ACTIONS[..],
        ),
    ] {
        let mut out = ActionsOut::new(RowPlace::Search, false);
        out.extend_for_os(table);
        for a in out.finish() {
            check(src, a.title.as_ref());
            check(src, a.footer.as_ref());
        }
    }

    let dir = crate::test_support::start::temp_dir_in("row-actions", "linux-wording");
    let clock = std::sync::Arc::new(crate::clock::CoreClock::fixed(
        crate::test_support::start::T0,
    ));
    let cfg = crate::test_support::row_actions::all_commands_config(&dir, &clock);
    let core = crate::core::Core::new(cfg).unwrap();
    for (path, desc) in core.setting_descriptors() {
        check(&format!("setting:{path}"), desc.doc);
    }

    for (src, text) in linux_store_texts() {
        check(&src, text);
    }

    assert!(
        violations.is_empty(),
        "Linux-visible texts contain foreign OS terms:\n{}",
        violations.join("\n")
    );
}
