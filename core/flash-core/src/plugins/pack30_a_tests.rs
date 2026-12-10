//! Unit and end-to-end tests for Pack-30 Batch 1 (`PACK30_A`):
//! Duplicate File & Photo Finder (`Scope::DuplicateFinder`) and One-Click Desktop Tidy
//! (`Scope::DesktopTidy`).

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
use crate::plugins::desktop_tidy::engine::{
    TidyCategory, UNDO_FILENAME, apply_desktop_tidy, compact_summary_line, load_undo_record,
    plan_desktop_tidy, undo_last_tidy,
};
use crate::plugins::duplicate_finder::scanner::{
    ScanLimits, delete_verified_duplicate, format_duplicate_report, scan_duplicates,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack30_a_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack30_a: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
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
            if parsed.query_no == q {
                return (q, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for block of query {q}");
}

#[test]
fn duplicate_scanner_three_stage_blake3_zero_false_positives_and_skips() {
    let base = temp_dir_in("pack30a", "dup-scan");
    let root = base.join("scan");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::create_dir_all(root.join("node_modules")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();

    // Large (> 20 KiB) true duplicates across folders.
    let mut big_a = vec![0xAAu8; 24 * 1024];
    big_a[12 * 1024] = 0x11;
    let p1 = root.join("photo_a.jpg");
    let p2 = root.join("sub").join("photo_copy.jpg");
    fs::write(&p1, &big_a).unwrap();
    fs::write(&p2, &big_a).unwrap();

    // Same size AND same first 8 KiB + last 8 KiB, different middle byte -> Stage 3 must reject!
    let mut big_diff_mid = big_a.clone();
    big_diff_mid[12 * 1024] = 0x22;
    fs::write(root.join("photo_diff_mid.jpg"), &big_diff_mid).unwrap();

    // Zero-byte files, dotfiles, node_modules, and .git copies must be skipped.
    fs::write(root.join("empty1.txt"), b"").unwrap();
    fs::write(root.join("empty2.txt"), b"").unwrap();
    fs::write(root.join(".hidden_dup.jpg"), &big_a).unwrap();
    fs::write(root.join("node_modules").join("dup.jpg"), &big_a).unwrap();
    fs::write(root.join(".git").join("dup.jpg"), &big_a).unwrap();

    // Symlink pointing to p1 must be skipped on Unix.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&p1, root.join("photo_symlink.jpg")).unwrap();
    }

    let report = scan_duplicates(std::slice::from_ref(&root), ScanLimits::DEFAULT, &|| false)
        .expect("a scan nobody cancels finishes");
    assert_eq!(report.files_scanned, 3);
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.total_duplicates, 1);
    assert_eq!(report.total_reclaimable_bytes, 24 * 1024);
    assert!(!report.truncated);

    let group = &report.groups[0];
    assert_eq!(group.files.len(), 2);
    assert!(group.files[0].is_original);
    assert!(!group.files[1].is_original);

    let text = format_duplicate_report(&report);
    assert!(text.contains("1 groups, 1 duplicates"));
    assert!(text.contains("[Original ]"));
    assert!(text.contains("[Duplicate]"));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn duplicate_delete_protects_original_and_last_surviving_copy() {
    let base = temp_dir_in("pack30a", "dup-delete");
    let root = base.join("files");
    fs::create_dir_all(&root).unwrap();

    let payload = b"identical duplicate content for safety guard test";
    let f1 = root.join("a_original.bin");
    let f2 = root.join("b_copy.bin");
    fs::write(&f1, payload).unwrap();
    fs::write(&f2, payload).unwrap();

    let report = scan_duplicates(std::slice::from_ref(&root), ScanLimits::DEFAULT, &|| false)
        .expect("a scan nobody cancels finishes");
    assert_eq!(report.groups.len(), 1);
    let group = &report.groups[0];
    let orig = &group.files[0].path;
    let dup = &group.files[1].path;

    // Never deletes the original entry.
    let err_orig = delete_verified_duplicate(group, orig).unwrap_err();
    assert!(matches!(err_orig, Error::InvalidArgument { .. }));
    assert!(orig.exists());

    // Simulate the original disappearing out of band -> deleting dup must refuse (last remaining copy!).
    fs::remove_file(orig).unwrap();
    let err_last = delete_verified_duplicate(group, dup).unwrap_err();
    assert!(matches!(err_last, Error::InvalidArgument { .. }));
    assert!(dup.exists());

    // Restore original -> deleting dup now succeeds and returns freed bytes.
    fs::write(orig, payload).unwrap();
    let freed = delete_verified_duplicate(group, dup).expect("delete verified duplicate");
    assert_eq!(freed, payload.len() as u64);
    assert!(orig.exists());
    assert!(!dup.exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn desktop_tidy_dry_run_apply_conflicts_protection_and_undo() {
    let base = temp_dir_in("pack30a", "tidy");
    let desktop = base.join("Desktop");
    let data_dir = base.join("data");
    fs::create_dir_all(&desktop).unwrap();
    fs::create_dir_all(&data_dir).unwrap();

    // Loose categorizable files.
    fs::write(desktop.join("shot.png"), b"png-bytes").unwrap();
    fs::write(desktop.join("report.pdf"), b"pdf-bytes").unwrap();
    fs::write(desktop.join("archive.zip"), b"zip-bytes").unwrap();
    fs::write(desktop.join("app.ts"), b"const x = 1;").unwrap();

    // Pre-existing conflict in Desktop/Images/shot.png -> must rename moved file to shot (2).png!
    fs::create_dir_all(desktop.join("Images")).unwrap();
    fs::write(desktop.join("Images").join("shot.png"), b"existing-image").unwrap();

    // Protected entries that must NEVER be moved.
    fs::create_dir_all(desktop.join("MyProject")).unwrap();
    fs::create_dir_all(desktop.join("Calculator.app")).unwrap();
    fs::write(desktop.join(".DS_Store"), b"hidden").unwrap();
    fs::write(desktop.join("Shortcut.lnk"), b"lnk").unwrap();
    fs::write(desktop.join("desktop.ini"), b"ini").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(desktop.join("MyProject"), desktop.join("link_to_proj"))
            .unwrap();
    }

    // Dry-run plans all 4 moves and moves 0 files on disk.
    let plan = plan_desktop_tidy(&desktop).expect("plan");
    assert_eq!(plan.moves.len(), 4);
    assert!(plan.skipped_protected >= 5);
    assert!(desktop.join("shot.png").exists());
    assert!(desktop.join("report.pdf").exists());
    assert_eq!(TidyCategory::classify_extension("ts"), TidyCategory::Code);
    let summary = compact_summary_line(&plan);
    assert!(summary.contains("1 Images -> Desktop/Images"));
    assert!(summary.contains("1 Documents -> Desktop/Documents"));

    // Apply moves all 4 files, preserves existing Images/shot.png, writes shot (2).png + undo JSON.
    let applied = apply_desktop_tidy(&desktop, &data_dir).expect("apply");
    assert_eq!(applied.moved, 4);
    assert!(data_dir.join(UNDO_FILENAME).exists());
    assert!(!desktop.join("shot.png").exists());
    assert_eq!(
        fs::read(desktop.join("Images").join("shot.png")).unwrap(),
        b"existing-image"
    );
    assert_eq!(
        fs::read(desktop.join("Images").join("shot (2).png")).unwrap(),
        b"png-bytes"
    );
    assert!(desktop.join("Documents").join("report.pdf").exists());
    assert!(desktop.join("Archives").join("archive.zip").exists());
    assert!(desktop.join("Code").join("app.ts").exists());

    // Protected items stayed untouched on Desktop.
    assert!(desktop.join("MyProject").is_dir());
    assert!(desktop.join("Calculator.app").is_dir());
    assert!(desktop.join(".DS_Store").exists());
    assert!(desktop.join("Shortcut.lnk").exists());
    assert!(desktop.join("desktop.ini").exists());

    assert_eq!(load_undo_record(&data_dir).unwrap().moves.len(), 4);

    // Undo Last Tidy restores every file verbatim to Desktop and removes undo JSON + emptied dirs.
    let undone = undo_last_tidy(&data_dir).expect("undo");
    assert_eq!(undone.restored, 4);
    assert_eq!(undone.skipped_missing, 0);
    assert!(!data_dir.join(UNDO_FILENAME).exists());
    assert_eq!(fs::read(desktop.join("shot.png")).unwrap(), b"png-bytes");
    assert_eq!(fs::read(desktop.join("report.pdf")).unwrap(), b"pdf-bytes");
    assert_eq!(fs::read(desktop.join("archive.zip")).unwrap(), b"zip-bytes");
    assert_eq!(fs::read(desktop.join("app.ts")).unwrap(), b"const x = 1;");
    // Pre-existing Images/shot.png stays intact, while newly-created empty folders are cleaned up.
    assert!(desktop.join("Images").join("shot.png").exists());
    assert!(!desktop.join("Documents").exists());
    assert!(!desktop.join("Archives").exists());
    assert!(!desktop.join("Code").exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn pack30_a_core_end_to_end_and_feature_gating() {
    let base = temp_dir_in("pack30a", "e2e");
    let data_dir = base.join("data");
    let dup_dir = base.join("dups");
    let desktop_dir = base.join("desktop");
    fs::create_dir_all(&dup_dir).unwrap();
    fs::create_dir_all(&desktop_dir).unwrap();

    fs::write(dup_dir.join("a.txt"), b"duplicate payload 12345").unwrap();
    fs::write(dup_dir.join("b.txt"), b"duplicate payload 12345").unwrap();
    fs::write(desktop_dir.join("notes.md"), b"# hello").unwrap();

    let (core, rx) = open_pack30_a_core(&data_dir, true);
    core.duplicate_finder_state()
        .expect("dup state")
        .set_roots_override(vec![dup_dir.clone()]);
    core.desktop_tidy_state()
        .expect("tidy state")
        .set_desktop_override(desktop_dir.clone());

    // Duplicate Finder: report row + original + duplicate, delete duplicate via Primary.
    let (q_dup, b_dup, dup_rows) = search_rows(&core, &rx, Scope::DuplicateFinder, "");
    assert_eq!(dup_rows.len(), 3);
    assert!(dup_rows[0].title.starts_with("Copy Duplicate Report"));
    let report_act = core
        .activate(q_dup, b_dup, 0, Pick::Primary)
        .expect("copy report");
    assert!(matches!(report_act, Action::CopyText(ref s) if s.contains("1 duplicates")));

    let dup_idx = dup_rows
        .iter()
        .position(|r| r.title.starts_with("[Duplicate]"))
        .expect("duplicate row");
    let del_act = core
        .activate(q_dup, b_dup, u32::try_from(dup_idx).unwrap(), Pick::Primary)
        .expect("delete duplicate");
    assert!(matches!(del_act, Action::ShowMessage(ref s) if s.contains("Deleted duplicate")));

    // Desktop Tidy: Apply then Undo via Core activate.
    let (q_tidy, b_tidy, tidy_rows) = search_rows(&core, &rx, Scope::DesktopTidy, "");
    assert!(
        tidy_rows[0]
            .title
            .starts_with("Apply Desktop Tidy (1 files")
    );
    let apply_act = core
        .activate(q_tidy, b_tidy, 0, Pick::Primary)
        .expect("apply tidy");
    assert!(matches!(apply_act, Action::ShowMessage(ref s) if s.contains("Tidied 1 files")));
    assert!(desktop_dir.join("Documents").join("notes.md").exists());

    let (q_undo, b_undo, undo_rows) = search_rows(&core, &rx, Scope::DesktopTidy, "Undo");
    let undo_idx = undo_rows
        .iter()
        .position(|r| r.title.starts_with("Undo Last Tidy"))
        .expect("undo row");
    let undo_act = core
        .activate(
            q_undo,
            b_undo,
            u32::try_from(undo_idx).unwrap(),
            Pick::Primary,
        )
        .expect("undo tidy");
    assert!(matches!(undo_act, Action::ShowMessage(ref s) if s.contains("Restored 1 files")));
    assert!(desktop_dir.join("notes.md").exists());

    // Feature flag off rejects both scopes.
    let off_dir = base.join("off");
    let (off_core, _off_rx) = open_pack30_a_core(&off_dir, false);
    for scope in [Scope::DuplicateFinder, Scope::DesktopTidy] {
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
            .unwrap_err();
        assert!(matches!(err, Error::InvalidArgument { .. }));
    }
    let _ = fs::remove_dir_all(&base);
}
