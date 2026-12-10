use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use flash_index::temp_path;

use super::super::test_support::*;
use super::super::{IndexState, index_dir};
use crate::abi::{Pick, RecordKind, Scope};
use crate::action::Action;
use crate::error::ErrorKind;

#[test]
fn a_scan_finds_bdgt_in_the_files_scope() {
    let (data, t) = tree("scan");
    let f = start(&data, &[&t], None);
    let first = f.progress_up_to_barrier();
    assert!(
        first.iter().any(|s| s.state == IndexState::Empty),
        "{first:?}"
    );
    f.scan();
    let st = f.status();
    assert_eq!(st.state, IndexState::Ready);
    // Documents, archive, projects, flash, app and 6 files; node_modules and .hidden are skipped.
    assert_eq!(st.entries, 11, "{st:?}");
    assert_eq!(st.skipped, 0);
    let rows = f.files("bdgt");
    assert_eq!(rows[0].title, "budget-2026.xlsx", "{rows:?}");
    assert_eq!(rows[0].kind, RecordKind::File as u16);
    assert_eq!(rows[0].subtitle, s(&t.join("Documents")));
    assert!(
        rows[0].matches > 0,
        "the title is the key, so it is highlighted"
    );
    let (q, b, _) = f.search_in("bdgt", Scope::Files, 1);
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::OpenFile(s(&path(&t, &["Documents", "budget-2026.xlsx"])))
    );
    // Alternate reveals instead of opening.
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::RevealFile(s(&path(&t, &["Documents", "budget-2026.xlsx"])))
    );
    // Titles are bare names, so only the subtitle can show a skipped folder.
    let budget = f.files("budget");
    assert_eq!(budget.len(), 4, "{budget:?}");
    assert!(
        !budget
            .iter()
            .any(|r| r.subtitle.contains("node_modules") || r.subtitle.contains(".hidden")),
        "{budget:?}"
    );
}

#[test]
fn root_queries_get_files_from_three_chars_in_a_second_block() {
    let (data, t) = tree("root-rule");
    for i in 0..8 {
        touch(&t.join(format!("many/budget-{i}.xlsx")));
    }
    let f = start(&data, &[&t], None);
    f.scan();
    let blocks = f.root_blocks("budget");
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert!(
        blocks[1]
            .iter()
            .any(|r| r.plugin == crate::abi::PluginId::FILES && r.title.starts_with("budget-"))
    );
    let files: Vec<&RowOut> = blocks[1]
        .iter()
        .filter(|r| r.plugin == crate::abi::PluginId::FILES)
        .collect();
    assert_eq!(files.len(), 5, "root cap: {files:?}");
    // The best five in the files scope's own order.
    let scope: Vec<String> = f.titles("budget").into_iter().take(5).collect();
    let root: Vec<String> = files.iter().map(|r| r.title.clone()).collect();
    assert_eq!(root, scope);
    assert!(
        f.titles("budget").len() > 5,
        "the files scope is not capped at 5"
    );
    for short in ["b", "bu", "  bu "] {
        let blocks = f.root_blocks(short);
        assert_eq!(blocks.len(), 1, "{short:?}");
        assert!(
            blocks[0]
                .iter()
                .all(|r| r.plugin != crate::abi::PluginId::FILES)
        );
    }
}

#[test]
fn an_empty_index_keeps_one_root_block() {
    let (data, t) = tree("empty-index");
    let f = start(&data, &[&t], None);
    f.core.flush(FLUSH).unwrap();
    for q in ["bdgt", "budget", "readme"] {
        assert_eq!(f.root_blocks(q).len(), 1, "{q}");
    }
    // The files scope answers in one block too, empty.
    let (_, _, rows) = f.search_in("bdgt", Scope::Files, 1);
    assert_eq!(rows, [] as [RowOut; 0]);
}

#[test]
fn one_and_four_workers_give_identical_blocks() {
    let base = root("deterministic");
    let mut seen = Vec::new();
    for threads in [1, 4] {
        let data = base.join(format!("data-{threads}"));
        synthetic_index(&data, 200_000);
        let f = start(&data, &[Path::new("/Users/me")], Some(threads));
        f.core.flush(FLUSH).unwrap();
        assert_eq!(f.status().state, IndexState::Ready);
        let mut all = Vec::new();
        for q in [
            "bdgt",
            "budget",
            "notes 12",
            "rpt",
            "folder",
            "invoice-9",
            "draft",
            "photo-1",
            "nts",
            "budgte",
        ] {
            all.push(f.files(q));
        }
        let names = f.core.test_files().unwrap().shared().search.seen_threads();
        if threads == 1 {
            assert_eq!(
                names,
                ["flash-search"],
                "one worker stays on the search thread"
            );
        } else {
            assert!(names.len() > 1, "{names:?}");
        }
        seen.push(all);
    }
    assert_eq!(seen[0], seen[1]);
    assert!(seen[0].iter().all(|rows| !rows.is_empty()));
}

#[test]
fn a_new_scan_replaces_a_running_one() {
    let (f, files, hold) = slow_scan("replace");
    let _ = f.progress_up_to_barrier();
    let t = PathBuf::from(&files.settings.load().roots[0]);
    f.core.index_scan().unwrap();
    hold.wait_entered();
    touch(&t.join("late.txt"));
    WalkHold::clear(&files);
    f.core.index_scan().unwrap();
    hold.open();
    f.core.flush(FLUSH).unwrap();
    let events = f.progress_up_to_barrier();
    let readies = events
        .iter()
        .filter(|s| s.state == IndexState::Ready)
        .count();
    assert_eq!(readies, 1, "{events:?}");
    assert_eq!(f.titles("late")[0], "late.txt");
}

#[test]
fn a_replaced_scan_closes_with_one_progress_of_the_state_it_restores() {
    let (f, files, hold) = slow_scan("replace-closes");
    f.core.index_scan().unwrap();
    hold.wait_entered();
    WalkHold::clear(&files);
    f.core.index_scan().unwrap();
    hold.open();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(
        posted(&files),
        [
            IndexState::Empty,
            IndexState::Scanning,
            IndexState::Empty,
            IndexState::Scanning,
            IndexState::Ready
        ]
    );
}

#[test]
fn a_stopped_scan_closes_with_one_progress_of_the_state_it_restores() {
    let (f, files, hold) = slow_scan("stop-closes");
    f.core.index_scan().unwrap();
    hold.wait_entered();
    hold.shutdown_while_held(&f.core);
    drop(f);
    assert_eq!(
        posted(&files),
        [IndexState::Empty, IndexState::Scanning, IndexState::Empty]
    );
}

#[test]
fn a_flush_waits_for_a_running_scan_and_times_out_when_the_scan_runs_long() {
    let (f, files, hold) = slow_scan("flush-scan");
    f.core.index_scan().unwrap();
    hold.wait_entered();
    let err = f.core.flush(Duration::from_millis(100)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Timeout, "{err:?}");
    WalkHold::clear(&files);
    hold.open();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(f.status().state, IndexState::Ready);
}

#[test]
fn drop_during_a_scan_returns_quickly_and_the_temp_file_goes_next_start() {
    let (f, files, hold) = slow_scan("drop-scan");
    let data = f.core.data_dir().to_owned();
    let t = PathBuf::from(&files.settings.load().roots[0]);
    f.core.index_scan().unwrap();
    hold.wait_entered();
    let started = Instant::now();
    hold.shutdown_while_held(&f.core);
    drop(f);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    let dir = index_dir(&data);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(temp_path(&dir), b"left by a crash").unwrap();
    let f = start(&data, &[&t], None);
    f.core.flush(FLUSH).unwrap();
    assert!(!temp_path(&dir).exists());
}

#[test]
fn activation_hotkeys_and_dangling_shortcuts() {
    let (data, t) = tree("activate");
    let f = start(&data, &[&t], None);
    f.scan();
    let budget = path(&t, &["Documents", "budget-2026.xlsx"]);
    let (q, b, _) = f.search_in("bdgt", Scope::Files, 1);
    std::fs::remove_file(&budget).unwrap();
    f.changes(&[removed(&s(&budget))], 0);
    assert_eq!(
        f.core
            .activate(q, b, 0, Pick::Primary)
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    let readme = s(&t.join("README.md"));
    let key = format!("files:{readme}");
    f.core.hotkey_set(&key, "cmd+shift+KeyR").unwrap();
    assert_eq!(
        f.core.hotkey_fired("cmd+shift+KeyR").unwrap(),
        Action::OpenFile(readme)
    );
    f.core.alias_add("files:/nonexistent", "nx").unwrap();
    let dangling = f.core.dangling_shortcuts().unwrap();
    assert_eq!((dangling.aliases, dangling.hotkeys), (1, 0));
}

#[test]
fn slash_narrows_by_folders() {
    let (data, t) = tree("slash");
    let f = start(&data, &[&t], None);
    f.scan();
    let rows = f.files("projects/bdgt");
    assert_eq!(
        rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["budget-notes.md"]
    );
    assert_eq!(rows[0].matches, 0, "no highlight for a '/' query");
    assert_eq!(f.files("PROJECTS/bdgt"), rows);
    assert_eq!(f.files("projects/"), [] as [RowOut; 0]);
    assert!(
        f.files("docu/arch/bdgt")
            .iter()
            .all(|r| r.title == "budget-2025-draft.docx")
    );
}

#[test]
fn the_files_boost_cache_rebuilds_only_after_a_publish_or_a_pick() {
    let (data, t) = tree("boost-cache");
    let f = start(&data, &[&t], None);
    f.scan();
    let (q, b, rows) = f.search_in("bdgt", Scope::Files, 1);
    assert_eq!(rows[0].title, "budget-2026.xlsx");
    f.core.activate(q, b, 0, Pick::Primary).unwrap();
    f.core.flush(FLUSH).unwrap();
    let plugin = f.core.test_files().unwrap();
    let lookups = || {
        plugin
            .shared()
            .search
            .slot_lookups
            .swap(0, std::sync::atomic::Ordering::Relaxed)
    };
    lookups();
    // The pick is a new ranking generation: its one frecency row is resolved once.
    let _ = f.files("bridget");
    assert_eq!(lookups(), 1);
    let _ = f.files("bridget");
    let _ = f.files("archive");
    assert_eq!(
        lookups(),
        0,
        "the same view between publishes, nothing rebuilt"
    );
    // A query with a pick resolves that pick; frecency stays cached.
    let _ = f.files("bdgt");
    assert_eq!(lookups(), 1);
    // A change batch publishes a new view, which rebuilds once.
    let kiwi = t.join("kiwi.txt");
    touch(&kiwi);
    f.changes(&[created(&s(&kiwi), false)], 0);
    let _ = f.files("bridget");
    assert_eq!(lookups(), 1, "a new view rebuilds");
    let _ = f.files("bridget");
    assert_eq!(lookups(), 0);
}

#[test]
fn alternate_reveals_files_folders_and_packages() {
    // Primary opens, Alternate reveals; a package is revealed whole.
    let (data, t) = tree("reveal");
    touch(&path(
        &t,
        &["Applications", "Foo.app", "Contents", "Info.plist"],
    ));
    let f = start(&data, &[&t], None);
    f.scan();
    for (query, path) in [
        ("budget-2026", path(&t, &["Documents", "budget-2026.xlsx"])),
        ("Documents", t.join("Documents")),
        ("Foo.app", path(&t, &["Applications", "Foo.app"])),
    ] {
        let (q, b, rows) = f.search_in(query, Scope::Files, 1);
        let row = rows
            .iter()
            .position(|r| r.title == path.file_name().unwrap().to_str().unwrap())
            .unwrap_or_else(|| panic!("{query}: {rows:?}"));
        let row = u32::try_from(row).unwrap();
        assert_eq!(
            f.core.activate(q, b, row, Pick::Primary).unwrap(),
            Action::OpenFile(s(&path))
        );
        assert_eq!(
            f.core.activate(q, b, row, Pick::Alternate).unwrap(),
            Action::RevealFile(s(&path))
        );
    }
    let budget = path(&t, &["Documents", "budget-2026.xlsx"]);
    let (q, b, _) = f.search_in("budget-2026", Scope::Files, 1);
    std::fs::remove_file(&budget).unwrap();
    f.changes(&[removed(&s(&budget))], 0);
    for pick in [Pick::Primary, Pick::Alternate] {
        assert_eq!(
            f.core.activate(q, b, 0, pick).map_err(|e| e.kind()),
            Err(ErrorKind::NotFound)
        );
    }
}

#[test]
fn lost_events_during_a_scan_queue_one_follow_up() {
    let (f, files, hold) = slow_rescan("lost-follow-up");
    let data = f.core.data_dir().to_owned();
    let before = base_generation(&f);
    f.core.index_scan().unwrap();
    hold.wait_entered();
    let t = PathBuf::from(&files.settings.load().roots[0]);
    overflow(&f, &t);
    overflow(&f, &t);
    assert!(owed_marker(&data).exists());
    WalkHold::clear(&files);
    hold.open();
    f.core.flush(FLUSH).unwrap();
    // The running scan ran to its end, then exactly one more scan.
    assert_eq!(
        posted(&files),
        [
            IndexState::Scanning,
            IndexState::Ready,
            IndexState::Scanning,
            IndexState::Ready
        ]
    );
    assert_eq!(base_generation(&f), before + 2, "both scans wrote a base");
    assert!(
        !owed_marker(&data).exists(),
        "the follow-up paid the owed scan"
    );
}

#[test]
fn an_api_scan_still_replaces_the_running_one() {
    let (f, files, hold) = slow_rescan("lost-api-replaces");
    let before = base_generation(&f);
    f.core.index_scan().unwrap();
    hold.wait_entered();
    let t = PathBuf::from(&files.settings.load().roots[0]);
    overflow(&f, &t);
    WalkHold::clear(&files);
    f.core.index_scan().unwrap();
    hold.open();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(
        posted(&files),
        [
            IndexState::Scanning,
            IndexState::Ready,
            IndexState::Scanning,
            IndexState::Ready
        ]
    );
    assert_eq!(
        base_generation(&f),
        before + 1,
        "the replaced scan wrote nothing"
    );
}

#[test]
fn owed_marker_survives_a_quit_during_the_follow_up() {
    let (f, files, hold) = slow_rescan("lost-quit");
    let data = f.core.data_dir().to_owned();
    let t = PathBuf::from(&files.settings.load().roots[0]);
    f.core.index_scan().unwrap();
    hold.wait_entered();
    overflow(&f, &t);
    let follow_up_hold = WalkHold::install(&files);
    hold.open();
    follow_up_hold.wait_entered();
    crate::test_support::wait::wait_until("follow-up scan to start", || posted(&files).len() >= 3);
    assert_eq!(
        posted(&files)[2],
        IndexState::Scanning,
        "the follow-up runs"
    );
    follow_up_hold.shutdown_while_held(&f.core);
    drop(f);
    assert!(owed_marker(&data).exists());
    let f = restart(&data, &t);
    assert!(stale(&f), "the next start asks for the scan again");
}

// --- the action list of file and folder rows -----------------------------------------------------

#[test]
fn file_and_folder_rows_name_what_enter_opens() {
    let (data, t) = tree("row-actions");
    let f = start(&data, &[&t], None);
    f.scan();
    for (text, title, footer) in [
        ("budget-2026", "budget-2026.xlsx", "Open File"),
        ("archive", "archive", "Open Folder"),
    ] {
        let (q, b, rows) = f.search_in(text, Scope::Files, 1);
        let at = rows.iter().position(|r| r.title == title).unwrap();
        let actions = f
            .core
            .row_actions(q, b, u32::try_from(at).unwrap())
            .unwrap();
        let kinds: Vec<_> = actions.iter().map(|a| a.kind).collect();
        assert_eq!(
            kinds,
            [
                crate::row_actions::RowActionKind::Activate,
                crate::row_actions::RowActionKind::Activate,
                crate::row_actions::RowActionKind::QuickLook,
                crate::row_actions::RowActionKind::CopyPath
            ]
        );
        assert_eq!(actions[0].footer, footer, "{title}");
    }
}
