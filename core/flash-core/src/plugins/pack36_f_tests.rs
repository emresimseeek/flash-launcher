//! Integration and unit tests for Pack-36 Batch 6 (`PACK36_F`):
//! Folder Diff & BLAKE3 Content Compare (`Scope::DirCompare`) and Composable Offline `.gitignore`
//! Generator & Matcher (`Scope::GitignoreGen`).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::dir_compare::engine::{
    CompareLimits, DiffKind, compare_directories, format_diff_report, parse_pair_query,
};
use crate::plugins::gitignore_gen::profiles::{
    PROFILES, compose_profiles, find_profile, match_path, parse_query,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack36_f_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().expect("lock").send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack36_f: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    text: &str,
    scope: Scope,
) -> (u64, u64, Vec<Row>) {
    let qno = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search");
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        let remain = deadline.saturating_duration_since(Instant::now());
        if let Ok(Event::Results(block)) = rx.recv_timeout(remain) {
            let parsed = read_block(&block);
            if parsed.query_no == qno {
                return (qno, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for results for query_no={qno}");
}

#[test]
fn dir_compare_classifies_blake3_same_size_modified_identical_and_skips_ignored_dirs() {
    let dir = temp_dir_in("pack36-f", "dircmp-engine");
    let left = dir.join("left");
    let right = dir.join("right");
    fs::create_dir_all(left.join("sub")).unwrap();
    fs::create_dir_all(right.join("sub")).unwrap();
    fs::create_dir_all(left.join(".git")).unwrap();
    fs::create_dir_all(left.join("node_modules")).unwrap();
    fs::create_dir_all(right.join("target")).unwrap();

    fs::write(left.join("same.txt"), b"hello world").unwrap();
    fs::write(right.join("same.txt"), b"hello world").unwrap();

    // Same-size modified file (caught via BLAKE3 content verification).
    fs::write(left.join("sub/mod.txt"), b"AAAA").unwrap();
    fs::write(right.join("sub/mod.txt"), b"BBBB").unwrap();

    fs::write(left.join("left_only.txt"), b"12345").unwrap();
    fs::write(right.join("right_only.txt"), b"1234567890").unwrap();

    // Ignored directories must be skipped.
    fs::write(left.join(".git/HEAD"), b"ref: refs/heads/main").unwrap();
    fs::write(left.join("node_modules/pkg.js"), b"module.exports = {}").unwrap();
    fs::write(right.join("target/app.exe"), b"bin").unwrap();

    let report = compare_directories(&left, &right, CompareLimits::DEFAULT, &|| false)
        .expect("compare succeeds")
        .expect("a comparison nobody cancels finishes");
    assert_eq!(report.identical_count, 1);
    assert_eq!(report.modified_count, 1);
    assert_eq!(report.only_left_count, 1);
    assert_eq!(report.only_right_count, 1);
    assert_eq!(report.entries.len(), 4);
    assert_eq!(report.total_byte_delta(), 5);
    assert!(!report.truncated);

    let modified = report
        .entries
        .iter()
        .find(|e| e.rel_path == "sub/mod.txt")
        .unwrap();
    assert_eq!(modified.kind, DiffKind::Modified);

    let text = format_diff_report(&report);
    assert!(text.contains("# Flash Folder Diff Report"));
    assert!(text.contains("[Modified] sub/mod.txt"));
    assert!(text.contains("[Only in Left] left_only.txt"));
    assert!(text.contains("[Only in Right] right_only.txt"));
    assert!(text.contains("[Identical] same.txt"));

    let parsed = parse_pair_query(" \"C:\\a\" | 'C:\\b' ").unwrap();
    assert_eq!(parsed.0.to_string_lossy(), "C:\\a");
    assert_eq!(parsed.1.to_string_lossy(), "C:\\b");
}

#[test]
fn dir_compare_core_scope_roundtrip_and_actions() {
    let dir = temp_dir_in("pack36-f", "dircmp-core");
    let left = dir.join("L");
    let right = dir.join("R");
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&right).unwrap();
    fs::write(left.join("a.rs"), b"fn a() {}").unwrap();
    fs::write(right.join("a.rs"), b"fn b() {}").unwrap();
    fs::write(left.join("only_l.md"), b"left").unwrap();

    let (core, rx) = open_pack36_f_core(&dir.join("data"), true);
    core.dir_compare_state()
        .expect("state present")
        .set_default_pair(left, right);

    let (q, bno, rows) = search_rows(&core, &rx, "", Scope::DirCompare);
    assert!(rows.len() >= 3);

    let report_act = core.activate(q, bno, 0, Pick::Primary).expect("activate");
    match report_act {
        Action::CopyText(text) => {
            assert!(text.contains("Flash Folder Diff Report"));
            assert!(text.contains("a.rs"));
        }
        other => panic!("expected CopyText, got {other:?}"),
    }

    let reveal_left = core
        .activate(q, bno, 1, Pick::Alternate)
        .expect("reveal left");
    assert!(matches!(reveal_left, Action::RevealFile(p) if p.ends_with("a.rs")));

    let reveal_right = core
        .activate(q, bno, 1, Pick::Action3)
        .expect("reveal right");
    assert!(matches!(reveal_right, Action::RevealFile(p) if p.ends_with("a.rs")));

    let rel_act = core.activate(q, bno, 1, Pick::Action4).expect("copy rel");
    assert_eq!(rel_act, Action::CopyText("a.rs".to_owned()));
}

#[test]
fn gitignore_gen_has_15_profiles_deduplicates_and_matches_globs_negation_and_dirs() {
    assert_eq!(PROFILES.len(), 15);
    for slug in [
        "rust",
        "node",
        "python",
        "swift",
        "dotnet",
        "go",
        "java",
        "cpp",
        "docker",
        "macos",
        "windows",
        "linux",
        "vscode",
        "jetbrains",
        "terraform",
    ] {
        assert!(find_profile(slug).is_some(), "missing profile {slug}");
    }

    let (selected, check) = parse_query("node python docker");
    assert_eq!(selected.len(), 3);
    assert!(check.is_none());
    let composed = compose_profiles(&selected);
    assert!(composed.duplicates_removed >= 2);
    assert!(composed.content.contains("# === Node.js ==="));
    assert!(composed.content.contains("# === Python ==="));
    assert!(composed.content.contains("# === Docker ==="));

    let (stack, _) = parse_query("rust macos vscode");
    let gi = compose_profiles(&stack);
    assert!(match_path(&gi.content, "target/debug/app").ignored);
    assert!(match_path(&gi.content, "src/nested/foo.rs.bk").ignored);
    assert!(match_path(&gi.content, ".DS_Store").ignored);
    assert!(!match_path(&gi.content, "src/main.rs").ignored);
    assert!(match_path(&gi.content, ".vscode/local.json").ignored);
    assert!(!match_path(&gi.content, ".vscode/settings.json").ignored);
}

#[test]
fn gitignore_gen_core_scope_compose_check_and_gating() {
    let dir = temp_dir_in("pack36-f", "gi-core");
    let (core, rx) = open_pack36_f_core(&dir.join("data"), true);

    let (q, bno, rows) = search_rows(&core, &rx, "rust macos vscode", Scope::GitignoreGen);
    assert!(rows.len() >= 4);

    let copy_gi = core.activate(q, bno, 0, Pick::Primary).expect("copy gi");
    match copy_gi {
        Action::CopyText(text) => {
            assert!(text.contains("target/"));
            assert!(text.contains(".DS_Store"));
            assert!(text.contains("!.vscode/settings.json"));
        }
        other => panic!("expected CopyText, got {other:?}"),
    }

    let copy_summary = core
        .activate(q, bno, 0, Pick::Alternate)
        .expect("copy summary");
    assert!(matches!(copy_summary, Action::CopyText(s) if s.contains("rust, macos, vscode")));

    let (q_check, b_check, check_rows) = search_rows(
        &core,
        &rx,
        "rust macos check target/debug/app",
        Scope::GitignoreGen,
    );
    assert_eq!(check_rows.len(), 2);
    let check_summary = core
        .activate(q_check, b_check, 0, Pick::Alternate)
        .expect("check summary");
    assert!(matches!(check_summary, Action::CopyText(s) if s.contains("IGNORED")));

    // Gated off when pack36_f is false.
    let (off_core, _off_rx) = open_pack36_f_core(&dir.join("off"), false);
    for scope in [Scope::DirCompare, Scope::GitignoreGen] {
        let err = off_core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .expect_err("gated off");
        assert!(matches!(err, Error::InvalidArgument { .. }));
    }
}
