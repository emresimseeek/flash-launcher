use std::fs;
use std::path::PathBuf;

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("flash-shell-journal-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join(FILE_NAME)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_format_is_byte_for_byte_what_flash_exe_writes() {
    // FileTaskbarSentinel.Write: taskbar_hidden, pid, then prior_state only when known.
    assert_eq!(
        format(&Journal::new(1234, Some(3))),
        b"{\"taskbar_hidden\":true,\"pid\":1234,\"prior_state\":3}"
    );
    assert_eq!(
        format(&Journal::new(1234, None)),
        b"{\"taskbar_hidden\":true,\"pid\":1234}"
    );
    assert_eq!(format(&Journal::default()), b"{\"taskbar_hidden\":true}");
}

#[test]
fn flash_exe_files_parse() {
    assert_eq!(
        parse(b"{\"taskbar_hidden\":true,\"pid\":77,\"prior_state\":2}"),
        Journal::new(77, Some(2))
    );
    // An older Flash build wrote only the prior state.
    assert_eq!(
        parse(b"{\"prior_state\":0}"),
        Journal {
            pid: None,
            prior_state: Some(0)
        }
    );
    assert_eq!(parse(b"{\"prior_state\":null}"), Journal::default());
}

#[test]
fn a_broken_file_is_a_journal_with_nothing_known() {
    for bytes in [
        &b""[..],
        b"{",
        b"[]",
        b"42",
        b"{\"pid\":-1,\"prior_state\":\"x\"}",
        b"{\"pid\":99999999999,\"prior_state\":4294967296}",
        b"\xff\xfe",
    ] {
        assert_eq!(parse(bytes), Journal::default(), "{bytes:?}");
    }
}

#[test]
fn the_restore_state_keeps_only_the_settable_bits() {
    assert_eq!(Journal::new(1, Some(0xFF)).restore_state(), Some(0x3));
    assert_eq!(Journal::new(1, Some(0x1)).restore_state(), Some(0x1));
    assert_eq!(Journal::new(1, Some(0)).restore_state(), Some(0));
    assert_eq!(Journal::new(1, None).restore_state(), None);
}

#[test]
fn ownership_table() {
    let alive = |pid: u32| pid == 20;
    assert_eq!(owner(&Journal::new(10, None), 10, alive), Owner::Mine);
    assert_eq!(owner(&Journal::new(20, None), 10, alive), Owner::Live);
    assert_eq!(owner(&Journal::new(30, None), 10, alive), Owner::Stale);
    assert_eq!(owner(&Journal::default(), 10, alive), Owner::Unknown);
    assert!(Journal::new(10, None).is_owned_by(10));
    assert!(!Journal::default().is_owned_by(10));
}

#[test]
fn a_dead_run_s_state_wins_over_the_live_one() {
    let dead = Journal::new(5, Some(0));
    assert_eq!(prior_for_hide(Some(&dead), Some(1)), Some(0));
    assert_eq!(prior_for_hide(Some(&Journal::default()), Some(1)), Some(1));
    assert_eq!(prior_for_hide(None, Some(2)), Some(2));
    assert_eq!(prior_for_hide(None, None), None);
}

#[test]
fn write_read_clear_round_trip() {
    let scratch = Scratch::new("round-trip");
    let path = scratch.file();
    assert_eq!(read(&path), None);
    write(&path, &Journal::new(42, Some(1))).unwrap();
    assert_eq!(read(&path), Some(Journal::new(42, Some(1))));
    // Overwrites in place, and leaves no temporary file behind.
    write(&path, &Journal::new(43, None)).unwrap();
    assert_eq!(read(&path), Some(Journal::new(43, None)));
    let names: Vec<_> = fs::read_dir(&scratch.0)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from(FILE_NAME)]);
    clear(&path).unwrap();
    assert_eq!(read(&path), None);
    // Clearing twice is fine.
    clear(&path).unwrap();
}

#[test]
fn write_creates_the_data_folder() {
    let scratch = Scratch::new("folder");
    let path = scratch.0.join("deeper").join(FILE_NAME);
    write(&path, &Journal::new(1, None)).unwrap();
    assert_eq!(read(&path), Some(Journal::new(1, None)));
}

#[test]
fn an_unwritable_journal_is_an_error_and_leaves_nothing() {
    let scratch = Scratch::new("unwritable");
    // The journal's path is a folder: the rename cannot replace it.
    let path = scratch.file();
    fs::create_dir_all(path.join("inside")).unwrap();
    assert!(write(&path, &Journal::new(1, None)).is_err());
    assert!(!temp_path(&path).exists());
}

#[test]
fn an_unreadable_journal_still_asks_for_the_taskbar() {
    let scratch = Scratch::new("unreadable");
    // A folder in the journal's place cannot be read as a file.
    let path = scratch.file();
    fs::create_dir_all(&path).unwrap();
    assert_eq!(read(&path), Some(Journal::default()));
}
