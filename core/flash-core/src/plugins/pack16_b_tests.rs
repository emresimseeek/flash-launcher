//! End-to-end Core and unit tests for Pack-16B (Batch 2a):
//! #02 Multi-File Basket / File Buffer and #03 Batch Rename with atomic two-phase rename and Undo.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugins::file_selection::FileSelectionRecord;
use crate::plugins::files::batch_rename::{
    execute_two_phase_rename, parse_rename_rule, plan_batch_rename,
};
use crate::plugins::files::buffer_state::{
    BufferAddOutcome, BufferToggleOutcome, FileBufferState, is_protected_system_path,
};
use crate::plugins::files::zip_writer::{crc32_ieee, create_zip_archive};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::events::channel_sink;
use crate::test_support::start::{T0, config, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn pack16b_core(name: &str, roots: &[&Path], home: &Path) -> (Core, Receiver<Event>) {
    let dir = temp_dir_in("flash-core-pack16b", name);
    fs::create_dir_all(&dir).unwrap();
    let root_list: Vec<String> = roots
        .iter()
        .map(|r| format!("{:?}", r.to_str().unwrap()))
        .collect();
    fs::write(
        dir.join("config.toml"),
        format!("[files]\nroots = [{}]\n", root_list.join(", ")),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        home_dir: Some(home.to_path_buf()),
        file_selection: true,
        small_wins: true,
        pack16_a: true,
        pack16_b: true,
        ..CoreConfig::default()
    })
    .unwrap();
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
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Event::Results(raw) = ev {
            let block = read_block(&raw);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
    panic!("timed out waiting for block of {scope:?} query {text:?}");
}

fn scan_index(core: &Core) {
    core.index_scan().unwrap();
    core.flush(Duration::from_secs(30)).unwrap();
}

#[test]
fn scopes_refused_and_commands_hidden_when_pack16_b_flag_is_off() {
    let dir = temp_dir_in("flash-core-pack16b", "flag-off");
    let (sink, _rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();

    for scope in [Scope::FileBuffer, Scope::BatchRename] {
        let err = core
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
        assert_eq!(err.kind(), ErrorKind::InvalidArgument, "{scope:?}");
    }
    let cmds = core.command_list().unwrap();
    let text = String::from_utf8_lossy(&cmds);
    assert!(!text.contains("commands:files.buffer"));
    assert!(!text.contains("commands:files.batch_rename"));
}

#[test]
fn buffer_state_dedup_missing_and_protected_guards() {
    let root = temp_dir_in("flash-core-pack16b", "state-guards");
    fs::create_dir_all(&root).unwrap();
    let a = root.join("alpha.txt");
    let b = root.join("beta.txt");
    fs::write(&a, b"a").unwrap();
    fs::write(&b, b"b").unwrap();

    let state = FileBufferState::default();
    assert_eq!(state.add_path(&a), BufferAddOutcome::Added);
    assert_eq!(state.add_path(&a), BufferAddOutcome::Duplicate);
    assert_eq!(
        state.add_path(&root.join("does-not-exist.txt")),
        BufferAddOutcome::Missing
    );
    assert!(is_protected_system_path(Path::new("/")));
    assert!(is_protected_system_path(Path::new("/System")));
    assert!(is_protected_system_path(Path::new("/System/Library")));
    assert!(is_protected_system_path(Path::new("/usr")));
    assert!(is_protected_system_path(Path::new("/Users")));
    if cfg!(target_os = "linux") {
        for system in ["/home", "/boot", "/lib64/libc.so.6", "/run/user"] {
            assert!(is_protected_system_path(Path::new(system)), "{system}");
        }
        for user in ["/home/ada/notes.txt", "/run/media/ada/disk/a.txt"] {
            assert!(!is_protected_system_path(Path::new(user)), "{user}");
        }
    }
    assert_eq!(state.add_path(Path::new("/")), BufferAddOutcome::Protected);
    assert_eq!(state.len(), 1);

    assert_eq!(state.toggle_path(&b), BufferToggleOutcome::Added(2));
    assert!(state.contains(&b));
    assert_eq!(state.toggle_path(&a), BufferToggleOutcome::Removed(1));
    assert!(!state.contains(&a));
    assert_eq!(state.clear(), 1);
    assert!(state.is_empty());
}

#[test]
fn pure_rust_zip_writer_produces_valid_stored_archive_and_unique_names() {
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);

    let root = temp_dir_in("flash-core-pack16b", "zip-writer");
    let sub = root.join("nested");
    fs::create_dir_all(&sub).unwrap();
    let f1 = root.join("hello.txt");
    let f2 = sub.join("world.txt");
    fs::write(&f1, b"hello flash").unwrap();
    fs::write(&f2, b"nested payload").unwrap();

    let summary1 = create_zip_archive(&[f1.clone(), sub.clone()], None).unwrap();
    assert_eq!(summary1.path.file_name().unwrap(), "Archive.zip");
    assert_eq!(summary1.entries, 3);
    let bytes = fs::read(&summary1.path).unwrap();
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    assert!(bytes.windows(4).any(|w| w == b"PK\x01\x02"));
    assert!(bytes.windows(4).any(|w| w == b"PK\x05\x06"));
    assert!(bytes.windows(11).any(|w| w == b"hello flash"));
    assert!(bytes.windows(14).any(|w| w == b"nested payload"));

    let summary2 = create_zip_archive(&[f1], None).unwrap();
    assert_eq!(summary2.path.file_name().unwrap(), "Archive 2.zip");
    assert!(summary1.path.exists());
    assert!(summary2.path.exists());
}

fn buffer_via_selection(core: &Core, rx: &Receiver<Event>, paths: &[&Path]) -> Action {
    let records: Vec<FileSelectionRecord> = paths
        .iter()
        .map(|p| FileSelectionRecord {
            path: p.to_str().unwrap().to_owned(),
            flags: 0,
        })
        .collect();
    core.set_file_selection(records).unwrap();
    let (sq, sb, sel_rows) = search_rows(core, rx, Scope::FileSelection, "");
    let summary_idx = u32::try_from(
        sel_rows
            .iter()
            .position(|r| r.title.contains("Selected Items"))
            .unwrap(),
    )
    .unwrap();
    let sel_actions = core.row_actions(sq, sb, summary_idx).unwrap();
    assert!(
        sel_actions
            .iter()
            .any(|a| a.title == "Add All to File Buffer")
    );
    core.activate(sq, sb, summary_idx, Pick::Action4).unwrap()
}

fn verify_buffer_copy_move_and_clear(
    core: &Core,
    rx: &Receiver<Event>,
    f1: &Path,
    f2: &Path,
    copy_dir: &Path,
    move_dir: &Path,
) {
    // Copy All to Folder (`copy <dir>`).
    let (cq, cb, copy_rows) = search_rows(
        core,
        rx,
        Scope::FileBuffer,
        &format!("copy {}", copy_dir.display()),
    );
    assert_ne!(copy_rows.len(), 0);
    assert_eq!(
        core.activate(cq, cb, 0, Pick::Primary).unwrap(),
        Action::ShowMessage("Copied 2 items to copied".into())
    );
    assert!(copy_dir.join("report_one.txt").exists());
    assert!(copy_dir.join("report_two.txt").exists());
    let Action::ShowMessage(conflict_msg) = core.activate(cq, cb, 0, Pick::Primary).unwrap() else {
        panic!("expected ShowMessage conflict");
    };
    assert!(conflict_msg.contains("Copy blocked"), "{conflict_msg}");

    // Move All to Folder (`move <dir>`) updates buffer paths in place.
    let (mq, mb, move_rows) = search_rows(
        core,
        rx,
        Scope::FileBuffer,
        &format!("move {}", move_dir.display()),
    );
    assert_ne!(move_rows.len(), 0);
    assert_eq!(
        core.activate(mq, mb, 0, Pick::Primary).unwrap(),
        Action::ShowMessage("Moved 2 items to moved".into())
    );
    assert!(!f1.exists() && !f2.exists());
    assert!(move_dir.join("report_one.txt").exists());
    assert!(move_dir.join("report_two.txt").exists());

    // Clear buffer empties it.
    let (bq2, bb2, buf_rows2) = search_rows(core, rx, Scope::FileBuffer, "");
    let clear_idx = u32::try_from(
        buf_rows2
            .iter()
            .position(|r| r.title.starts_with("Clear File Buffer"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        core.activate(bq2, bb2, clear_idx, Pick::Primary).unwrap(),
        Action::ShowMessage("Cleared File Buffer (2 items)".into())
    );
    let (_, _, empty_rows) = search_rows(core, rx, Scope::FileBuffer, "");
    assert!(empty_rows.iter().any(|r| r.title == "File Buffer is empty"));
}

#[test]
fn file_buffer_end_to_end_add_copy_paths_archive_copy_and_move() {
    let root = temp_dir_in("flash-core-pack16b", "e2e-buffer");
    fs::create_dir_all(&root).unwrap();
    let root = fs::canonicalize(&root).unwrap();
    let src_dir = root.join("work");
    let copy_dir = root.join("copied");
    let move_dir = root.join("moved");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&copy_dir).unwrap();
    fs::create_dir_all(&move_dir).unwrap();

    let f1 = src_dir.join("report_one.txt");
    let f2 = src_dir.join("report_two.txt");
    fs::write(&f1, b"one").unwrap();
    fs::write(&f2, b"two").unwrap();

    let (core, rx) = pack16b_core("e2e-buffer-core", &[&root], &root);
    scan_index(&core);

    // 1. Add f1 from Scope::Files via Pick::Action4.
    let (fq, fb, file_rows) = search_rows(&core, &rx, Scope::Files, "report_one");
    assert_ne!(file_rows.len(), 0);
    let actions = core.row_actions(fq, fb, 0).unwrap();
    assert!(actions.iter().any(|a| a.title == "Add to File Buffer"));
    assert_eq!(
        core.activate(fq, fb, 0, Pick::Action4).unwrap(),
        Action::ShowMessage("Added to File Buffer (1 item)".into())
    );
    assert!(
        core.row_actions(fq, fb, 0)
            .unwrap()
            .iter()
            .any(|a| a.title == "Remove from File Buffer")
    );

    // 2. Add f2 from Scope::FileSelection summary row (deduplicating f1).
    assert_eq!(
        buffer_via_selection(&core, &rx, &[&f1, &f2]),
        Action::ShowMessage("Added 1 to File Buffer (2 total)".into())
    );

    // 3. Scope::FileBuffer lists bulk actions + both items.
    let (bq, bb, buf_rows) = search_rows(&core, &rx, Scope::FileBuffer, "");
    assert!(buf_rows.iter().any(|r| r.title == "Copy 2 Paths"));
    assert!(buf_rows.iter().any(|r| r.title == "report_one.txt"));
    assert!(buf_rows.iter().any(|r| r.title == "report_two.txt"));

    // 4. Copy Paths returns joined paths.
    let copy_idx = u32::try_from(
        buf_rows
            .iter()
            .position(|r| r.title == "Copy 2 Paths")
            .unwrap(),
    )
    .unwrap();
    let Action::CopyText(paths_text) = core.activate(bq, bb, copy_idx, Pick::Primary).unwrap()
    else {
        panic!("expected CopyText");
    };
    assert!(paths_text.contains("report_one.txt") && paths_text.contains("report_two.txt"));

    // 5. Create Archive (.zip) writes Archive.zip and reveals it.
    let zip_idx = u32::try_from(
        buf_rows
            .iter()
            .position(|r| r.title == "Create Archive (.zip)")
            .unwrap(),
    )
    .unwrap();
    let Action::RevealFile(zip_path) = core.activate(bq, bb, zip_idx, Pick::Primary).unwrap()
    else {
        panic!("expected RevealFile for zip");
    };
    assert!(Path::new(&zip_path).exists());

    // 6-8. Copy, Move, and Clear.
    verify_buffer_copy_move_and_clear(&core, &rx, &f1, &f2, &copy_dir, &move_dir);
}

#[test]
fn batch_rename_template_find_replace_regex_conflict_and_undo() {
    let root = temp_dir_in("flash-core-pack16b", "e2e-rename");
    fs::create_dir_all(&root).unwrap();
    let f1 = root.join("photo_a.jpg");
    let f2 = root.join("photo_b.jpg");
    let f3 = root.join("readme");
    let existing = root.join("taken.jpg");
    fs::write(&f1, b"1").unwrap();
    fs::write(&f2, b"2").unwrap();
    fs::write(&f3, b"3").unwrap();
    fs::write(&existing, b"keep").unwrap();

    let (core, rx) = pack16b_core("e2e-rename-core", &[&root], &root);
    scan_index(&core);
    buffer_via_selection(&core, &rx, &[&f1, &f2, &f3]);

    // 1. Conflict check: duplicate target blocks apply completely.
    let (dq, db, dup_rows) = search_rows(&core, &rx, Scope::BatchRename, "same.jpg");
    assert_eq!(dup_rows[0].accessory, "Blocked");
    let dup_act = core.activate(dq, db, 0, Pick::Primary).unwrap();
    let Action::ShowMessage(dup_msg) = dup_act else {
        panic!("expected blocked message");
    };
    assert!(dup_msg.contains("Rename blocked"), "{dup_msg}");
    assert!(f1.exists() && f2.exists() && f3.exists());

    // 2. Conflict check: external file collision blocks apply completely.
    let (eq, eb, ext_rows) = search_rows(&core, &rx, Scope::BatchRename, "s/photo_a/taken/");
    assert_eq!(ext_rows[0].accessory, "Blocked");
    let ext_act = core.activate(eq, eb, 0, Pick::Primary).unwrap();
    let Action::ShowMessage(ext_msg) = ext_act else {
        panic!("expected blocked message");
    };
    assert!(ext_msg.contains("already exists"), "{ext_msg}");
    assert!(f1.exists());

    // 3. Template mode: `{name}_{n:03}.{ext}` strips dangling dot on extensionless `readme`.
    let (tq, tb, tpl_rows) = search_rows(&core, &rx, Scope::BatchRename, "{name}_{n:03}.{ext}");
    assert_eq!(tpl_rows[0].title, "Apply Batch Rename (3 files)");
    assert!(
        tpl_rows
            .iter()
            .any(|r| r.title == "photo_a.jpg \u{2192} photo_a_001.jpg")
    );
    assert!(
        tpl_rows
            .iter()
            .any(|r| r.title == "photo_b.jpg \u{2192} photo_b_002.jpg")
    );
    assert!(
        tpl_rows
            .iter()
            .any(|r| r.title == "readme \u{2192} readme_003")
    );
    let applied = core.activate(tq, tb, 0, Pick::Primary).unwrap();
    assert_eq!(applied, Action::ShowMessage("Renamed 3 files".into()));
    assert!(root.join("photo_a_001.jpg").exists());
    assert!(root.join("photo_b_002.jpg").exists());
    assert!(root.join("readme_003").exists());
    assert!(!f1.exists() && !f2.exists() && !f3.exists());

    // 4. Regex Replace mode (`r/pattern/repl/` with capture groups).
    let (rq, rb, rx_rows) = search_rows(
        &core,
        &rx,
        Scope::BatchRename,
        "r/^([a-z]+)_([a-z])_(\\d+)\\.jpg$/shot-$3-$2.jpeg/",
    );
    assert_eq!(rx_rows[0].title, "Apply Batch Rename (2 files)");
    assert!(
        rx_rows
            .iter()
            .any(|r| r.title == "photo_a_001.jpg \u{2192} shot-001-a.jpeg")
    );
    let rx_applied = core.activate(rq, rb, 0, Pick::Primary).unwrap();
    assert_eq!(rx_applied, Action::ShowMessage("Renamed 2 files".into()));
    assert!(root.join("shot-001-a.jpeg").exists());
    assert!(root.join("shot-002-b.jpeg").exists());

    // 5. Undo Last Batch Rename restores the pre-regex names.
    let (uq, ub, undo_rows) = search_rows(&core, &rx, Scope::BatchRename, "undo");
    assert_eq!(undo_rows[0].title, "Undo Last Batch Rename (2 files)");
    let undone = core.activate(uq, ub, 0, Pick::Primary).unwrap();
    assert_eq!(
        undone,
        Action::ShowMessage("Undid last batch rename (2 files)".into())
    );
    assert!(root.join("photo_a_001.jpg").exists());
    assert!(root.join("photo_b_002.jpg").exists());
    assert!(!root.join("shot-001-a.jpeg").exists());
}

#[test]
fn two_phase_rename_handles_swap_cycle_and_case_only_rename() {
    let root = temp_dir_in("flash-core-pack16b", "swap-and-case");
    fs::create_dir_all(&root).unwrap();
    let a = root.join("a.txt");
    let b = root.join("b.txt");
    fs::write(&a, b"from-a").unwrap();
    fs::write(&b, b"from-b").unwrap();

    execute_two_phase_rename(&[(a.clone(), b.clone()), (b.clone(), a.clone())]).unwrap();
    assert_eq!(fs::read(&a).unwrap(), b"from-b");
    assert_eq!(fs::read(&b).unwrap(), b"from-a");

    let rule = parse_rename_rule("{upper}.{ext}").unwrap();
    let plan = plan_batch_rename(std::slice::from_ref(&a), &rule);
    assert!(plan.first_conflict.is_none(), "{plan:?}");
    assert_eq!(plan.change_count, 1);
    let dst = plan.items[0].dst.clone();
    execute_two_phase_rename(&[(a.clone(), dst)]).unwrap();
    let names: Vec<String> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().any(|n| n == "A.txt"), "{names:?}");
}
