//! Folders inside a plugin's files area count against its entry cap like files do.

use std::fs;
use std::sync::Arc;

use flash_plugin_capabilities::budget::{CapClock, WriteBudget};
use flash_plugin_capabilities::files::FilesStore;
use flash_plugin_protocol::capability::FileEntryKind;
use flash_plugin_protocol::message::error_code;
use flash_testkit::Scratch;

const BYTE_CAP: u64 = 1024;

/// Time never moves, so the per-minute write budget never refills during a test.
struct StillClock;

impl CapClock for StillClock {
    fn now_ms(&self) -> u64 {
        0
    }
}

fn budget() -> WriteBudget {
    WriteBudget::new(Arc::new(StillClock))
}

#[test]
fn write_that_needs_more_folders_than_the_cap_leaves_nothing_behind() {
    let scratch = Scratch::new("cap", "files-dir-cap");
    let root = scratch.path().join("data");
    let mut files = FilesStore::with_caps(root.clone(), BYTE_CAP, 3);
    let mut budget = budget();

    let err = files
        .write("a/b/c/f.txt", b"x", false, &mut budget)
        .unwrap_err();
    assert_eq!(err.code, error_code::QUOTA);
    assert!(!root.join("a").exists());

    files.write("a/b/f.txt", b"x", false, &mut budget).unwrap();
    assert_eq!(
        files
            .write("a/b/g.txt", b"y", false, &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );
}

#[test]
fn write_and_delete_loop_over_new_folders_leaves_no_empty_folders() {
    let scratch = Scratch::new("cap", "files-dir-loop");
    let root = scratch.path().join("data");
    let mut files = FilesStore::with_caps(root.clone(), BYTE_CAP, 3);
    let mut budget = budget();

    for round in 0..20 {
        let rel = format!("d{round}/inner/f.txt");
        files.write(&rel, b"x", false, &mut budget).unwrap();
        files.delete(&rel).unwrap();
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    files.write("x/y/z.txt", b"x", false, &mut budget).unwrap();
}

#[test]
fn folders_already_on_disk_are_counted_when_the_store_opens() {
    let scratch = Scratch::new("cap", "files-dir-recount");
    let root = scratch.path().join("data");
    for name in ["e1", "e2", "e3/e4"] {
        fs::create_dir_all(root.join(name)).unwrap();
    }
    fs::write(root.join("keep.txt"), b"old").unwrap();
    let mut files = FilesStore::with_caps(root.clone(), BYTE_CAP, 3);
    let mut budget = budget();

    assert_eq!(
        files
            .write("new.txt", b"x", false, &mut budget)
            .unwrap_err()
            .code,
        error_code::QUOTA
    );
    assert_eq!(
        files.write("keep.txt", b"new", false, &mut budget).unwrap(),
        3
    );
    assert_eq!(fs::read(root.join("keep.txt")).unwrap(), b"new");
}

#[test]
fn delete_keeps_a_folder_that_still_holds_files() {
    let scratch = Scratch::new("cap", "files-dir-keep");
    let root = scratch.path().join("data");
    let mut files = FilesStore::with_caps(root.clone(), BYTE_CAP, 3);
    let mut budget = budget();

    files.write("a/one.txt", b"1", false, &mut budget).unwrap();
    files.write("a/two.txt", b"2", false, &mut budget).unwrap();
    files.delete("a/one.txt").unwrap();
    let names: Vec<(String, FileEntryKind)> = files
        .list(Some("a"))
        .unwrap()
        .into_iter()
        .map(|entry| (entry.name, entry.kind))
        .collect();
    assert_eq!(names, vec![("two.txt".to_owned(), FileEntryKind::File)]);
    files.write("b.txt", b"3", false, &mut budget).unwrap();
}
