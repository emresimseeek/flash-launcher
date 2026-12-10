use std::fs;
use std::path::{Path, PathBuf};

use super::{
    JOURNAL_CHUNK, UNDO_FILENAME, UNDO_WRITES, UndoPair, UndoRecord, apply_tidy_plan,
    load_undo_record, plan_desktop_tidy, undo_last_tidy, write_undo_atomic,
};
use crate::test_support::start::temp_dir_in;

fn desktop_and_data(name: &str) -> (PathBuf, PathBuf) {
    let base = temp_dir_in("flash-core-desktop-tidy", name);
    let desktop = base.join("Desktop");
    let data_dir = base.join("data");
    fs::create_dir_all(&desktop).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    (desktop, data_dir)
}

fn pair(from: &Path, to: &Path) -> UndoPair {
    UndoPair {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    }
}

#[test]
fn batch_that_fails_midway_leaves_an_undo_record_of_exactly_the_completed_moves() {
    let (desktop, data_dir) = desktop_and_data("fails-midway");
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(desktop.join(name), name.as_bytes()).unwrap();
    }
    let plan = plan_desktop_tidy(&desktop).unwrap();
    assert_eq!(plan.moves.len(), 3);
    // The second planned source disappears after planning, so its move fails.
    fs::remove_file(desktop.join("b.txt")).unwrap();

    apply_tidy_plan(&plan, &data_dir).unwrap_err();

    let documents = desktop.join("Documents");
    let record = load_undo_record(&data_dir).unwrap();
    assert_eq!(
        record.moves,
        vec![pair(&desktop.join("a.txt"), &documents.join("a.txt"))]
    );
    assert!(desktop.join("c.txt").exists());

    let undone = undo_last_tidy(&data_dir).unwrap();
    assert_eq!(undone.restored, 1);
    assert_eq!(fs::read(desktop.join("a.txt")).unwrap(), b"a.txt");
    assert!(!documents.exists());
    assert!(!data_dir.join(UNDO_FILENAME).exists());
}

#[test]
fn batch_whose_first_move_fails_keeps_the_previous_undo_record() {
    let (desktop, data_dir) = desktop_and_data("first-move-fails");
    let previous = UndoRecord {
        created_unix_secs: 1,
        desktop_dir: desktop.clone(),
        moves: vec![pair(
            &desktop.join("old.txt"),
            &desktop.join("Documents").join("old.txt"),
        )],
    };
    write_undo_atomic(&data_dir.join(UNDO_FILENAME), &previous).unwrap();
    fs::write(desktop.join("gone.txt"), b"gone").unwrap();
    let plan = plan_desktop_tidy(&desktop).unwrap();
    fs::remove_file(desktop.join("gone.txt")).unwrap();

    apply_tidy_plan(&plan, &data_dir).unwrap_err();

    assert_eq!(load_undo_record(&data_dir), Some(previous));
}

#[test]
fn undo_that_stops_midway_keeps_the_entries_not_yet_restored() {
    let (desktop, data_dir) = desktop_and_data("undo-stops");
    let documents = desktop.join("Documents");
    fs::create_dir_all(&documents).unwrap();
    fs::write(documents.join("a.txt"), b"a").unwrap();
    fs::write(documents.join("b.txt"), b"b").unwrap();
    // A file where the restore folder should be makes the restore of `b.txt` fail.
    let blocked_dir = desktop.join("blocked");
    fs::write(&blocked_dir, b"not a folder").unwrap();
    let blocked = pair(&blocked_dir.join("b.txt"), &documents.join("b.txt"));
    let record = UndoRecord {
        created_unix_secs: 1,
        desktop_dir: desktop.clone(),
        moves: vec![
            blocked.clone(),
            pair(&desktop.join("a.txt"), &documents.join("a.txt")),
        ],
    };
    write_undo_atomic(&data_dir.join(UNDO_FILENAME), &record).unwrap();

    undo_last_tidy(&data_dir).unwrap_err();

    assert_eq!(fs::read(desktop.join("a.txt")).unwrap(), b"a");
    assert_eq!(load_undo_record(&data_dir).unwrap().moves, vec![blocked]);
}

#[test]
fn large_batch_writes_its_undo_record_once_per_chunk_each_way() {
    let (desktop, data_dir) = desktop_and_data("chunked-writes");
    let file_count = JOURNAL_CHUNK * 3 + 8;
    for n in 0..file_count {
        fs::write(desktop.join(format!("note-{n:03}.txt")), b"x").unwrap();
    }
    let plan = plan_desktop_tidy(&desktop).unwrap();
    UNDO_WRITES.with(|writes| writes.set(0));

    let applied = apply_tidy_plan(&plan, &data_dir).unwrap();

    assert_eq!(applied.moved, file_count);
    assert_eq!(UNDO_WRITES.with(std::cell::Cell::get), 4);
    assert_eq!(load_undo_record(&data_dir).unwrap().moves.len(), file_count);
    UNDO_WRITES.with(|writes| writes.set(0));

    let undone = undo_last_tidy(&data_dir).unwrap();

    assert_eq!(undone.restored, file_count);
    assert_eq!(UNDO_WRITES.with(std::cell::Cell::get), 3);
    assert!(desktop.join("note-000.txt").exists());
    assert!(!data_dir.join(UNDO_FILENAME).exists());
}
