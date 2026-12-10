use std::fs;
use std::path::Path;
use std::sync::Arc;

use super::{
    FolderRule, FolderRulesState, RuleAction, STORE_FILE_NAME, UNDO_FILE_NAME, UndoOp,
    load_undo_journal,
};
use crate::clock::CoreClock;
use crate::plugins::json_store::MAX_SET_ASIDE_COPIES;
use crate::search::Shared;
use crate::test_support::start::{T0, temp_dir_in};

fn open_state(data_dir: &Path) -> FolderRulesState {
    FolderRulesState::new(data_dir, Arc::new(CoreClock::fixed(T0)), Shared::new())
}

fn move_rule(source_dir: &Path, dest_dir: &Path) -> FolderRule {
    FolderRule {
        id: String::new(),
        name: "Archive PDFs".to_owned(),
        source_dir: source_dir.to_path_buf(),
        extensions: vec!["pdf".to_owned()],
        name_contains: None,
        min_bytes: None,
        max_bytes: None,
        min_age_secs: None,
        action: RuleAction::MoveTo {
            dest_dir: dest_dir.to_path_buf(),
        },
        enabled: true,
    }
}

#[test]
fn run_that_fails_midway_journals_exactly_the_completed_moves() {
    let work = temp_dir_in("flash-core-folder-rules", "fails-midway");
    let data_dir = work.join("data");
    let inbox = work.join("inbox");
    let pdfs = work.join("pdfs");
    fs::create_dir_all(&inbox).unwrap();
    for name in ["a.pdf", "b.pdf", "c.pdf"] {
        fs::write(inbox.join(name), name.as_bytes()).unwrap();
    }
    let state = open_state(&data_dir);
    state.add_rule(move_rule(&inbox, &pdfs)).unwrap();
    let planned = state.preview_all();
    assert_eq!(planned.len(), 3);
    // The second planned source disappears after planning, so its move fails.
    fs::remove_file(inbox.join("b.pdf")).unwrap();

    state.apply_planned(&planned).unwrap_err();

    let completed = vec![UndoOp {
        src: inbox.join("a.pdf"),
        dst: pdfs.join("a.pdf"),
        is_copy: false,
        copy_stamp: None,
    }];
    assert_eq!(load_undo_journal(&data_dir.join(UNDO_FILE_NAME)), completed);
    assert!(inbox.join("c.pdf").exists());
    // A restart (or a crash) keeps the undo, and undo puts the moved file back.
    let reopened = open_state(&data_dir);
    assert_eq!(reopened.undo_count(), 1);
    assert_eq!(reopened.undo_last().unwrap(), 1);
    assert_eq!(fs::read(inbox.join("a.pdf")).unwrap(), b"a.pdf");
    assert!(!pdfs.join("a.pdf").exists());
    assert_eq!(
        load_undo_journal(&data_dir.join(UNDO_FILE_NAME)),
        Vec::<UndoOp>::new()
    );
}

#[test]
fn run_whose_only_move_fails_keeps_the_previous_undo() {
    let work = temp_dir_in("flash-core-folder-rules", "only-move-fails");
    let data_dir = work.join("data");
    let inbox = work.join("inbox");
    let pdfs = work.join("pdfs");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("a.pdf"), b"a").unwrap();
    let state = open_state(&data_dir);
    state.add_rule(move_rule(&inbox, &pdfs)).unwrap();
    state.execute_all().unwrap();
    fs::write(inbox.join("b.pdf"), b"b").unwrap();
    let planned = state.preview_all();
    fs::remove_file(inbox.join("b.pdf")).unwrap();

    state.apply_planned(&planned).unwrap_err();

    let previous = vec![UndoOp {
        src: inbox.join("a.pdf"),
        dst: pdfs.join("a.pdf"),
        is_copy: false,
        copy_stamp: None,
    }];
    assert_eq!(load_undo_journal(&data_dir.join(UNDO_FILE_NAME)), previous);
    assert_eq!(state.undo_count(), 1);
}

#[test]
fn unparsable_rules_file_is_set_aside_and_never_overwritten() {
    let data_dir = temp_dir_in("flash-core-folder-rules", "unparsable-store");
    let store = data_dir.join(STORE_FILE_NAME);
    fs::write(&store, b"{ not json").unwrap();

    let state = open_state(&data_dir);
    assert_eq!(state.list_rules(), Vec::<FolderRule>::new());
    let inbox = data_dir.join("inbox");
    state
        .add_rule(move_rule(&inbox, &data_dir.join("pdfs")))
        .unwrap();

    let aside = data_dir.join(format!("{STORE_FILE_NAME}.corrupt"));
    assert_eq!(fs::read(&aside).unwrap(), b"{ not json");
    assert_eq!(open_state(&data_dir).list_rules().len(), 1);
}

#[test]
fn second_unparsable_rules_file_gets_its_own_set_aside_name() {
    let data_dir = temp_dir_in("flash-core-folder-rules", "unparsable-twice");
    let store = data_dir.join(STORE_FILE_NAME);
    fs::write(&store, b"first").unwrap();
    drop(open_state(&data_dir));
    fs::write(&store, b"second").unwrap();

    drop(open_state(&data_dir));

    let first = data_dir.join(format!("{STORE_FILE_NAME}.corrupt"));
    let second = data_dir.join(format!("{STORE_FILE_NAME}.2.corrupt"));
    assert_eq!(fs::read(first).unwrap(), b"first");
    assert_eq!(fs::read(second).unwrap(), b"second");
}

#[test]
fn unreadable_rules_path_is_set_aside() {
    let data_dir = temp_dir_in("flash-core-folder-rules", "unreadable-store");
    // A folder where the file should be fails the read with an error other than not-found.
    let store = data_dir.join(STORE_FILE_NAME);
    fs::create_dir_all(store.join("inside")).unwrap();

    let state = open_state(&data_dir);

    assert_eq!(state.list_rules(), Vec::<FolderRule>::new());
    let aside = data_dir.join(format!("{STORE_FILE_NAME}.corrupt"));
    assert!(aside.join("inside").is_dir());
    assert!(!store.exists());
}

#[test]
fn rules_file_that_cannot_be_set_aside_refuses_every_save() {
    let data_dir = temp_dir_in("flash-core-folder-rules", "set-aside-full");
    let store = data_dir.join(STORE_FILE_NAME);
    fs::write(&store, b"damaged").unwrap();
    for n in 1..=MAX_SET_ASIDE_COPIES {
        let name = if n == 1 {
            format!("{STORE_FILE_NAME}.corrupt")
        } else {
            format!("{STORE_FILE_NAME}.{n}.corrupt")
        };
        fs::write(data_dir.join(name), b"older").unwrap();
    }

    let state = open_state(&data_dir);
    let inbox = data_dir.join("inbox");
    state
        .add_rule(move_rule(&inbox, &data_dir.join("pdfs")))
        .unwrap_err();

    assert_eq!(fs::read(&store).unwrap(), b"damaged");
}

#[test]
fn missing_rules_file_starts_empty_without_a_set_aside_copy() {
    let data_dir = temp_dir_in("flash-core-folder-rules", "missing-store");

    let state = open_state(&data_dir);

    assert_eq!(state.list_rules(), Vec::<FolderRule>::new());
    let names: Vec<String> = fs::read_dir(&data_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, Vec::<String>::new());
}

fn copy_rule(source_dir: &Path, dest_dir: &Path) -> FolderRule {
    FolderRule {
        action: RuleAction::CopyTo {
            dest_dir: dest_dir.to_path_buf(),
        },
        ..move_rule(source_dir, dest_dir)
    }
}

/// Runs a copy rule over one `report.pdf`; returns the state, the source and the copy.
fn copied_report(case: &str) -> (FolderRulesState, std::path::PathBuf, std::path::PathBuf) {
    let work = temp_dir_in("flash-core-folder-rules", case);
    let inbox = work.join("inbox");
    let backup = work.join("backup");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("report.pdf"), b"original").unwrap();
    let state = open_state(&work.join("data"));
    state.add_rule(copy_rule(&inbox, &backup)).unwrap();
    assert_eq!(state.execute_all().unwrap().applied, 1);
    (state, inbox.join("report.pdf"), backup.join("report.pdf"))
}

#[test]
fn undo_deletes_an_untouched_copy_and_keeps_its_source() {
    let (state, src, copy) = copied_report("copy-untouched");

    assert_eq!(state.undo_last().unwrap(), 1);

    assert!(!copy.exists());
    assert_eq!(fs::read(&src).unwrap(), b"original");
}

#[test]
fn undo_keeps_a_file_rewritten_at_the_copy_path() {
    let (state, _src, copy) = copied_report("copy-rewritten");
    fs::write(&copy, b"the user's newer report").unwrap();

    assert_eq!(state.undo_last().unwrap(), 0);

    assert_eq!(fs::read(&copy).unwrap(), b"the user's newer report");
    assert_eq!(state.undo_count(), 0);
}

#[test]
fn undo_keeps_a_same_length_file_with_another_modified_time() {
    let (state, _src, copy) = copied_report("copy-retimed");
    fs::write(&copy, b"replaced").unwrap();
    let file = fs::OpenOptions::new().write(true).open(&copy).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_hours(24))
        .unwrap();
    drop(file);

    assert_eq!(state.undo_last().unwrap(), 0);

    assert_eq!(fs::read(&copy).unwrap(), b"replaced");
}

#[test]
fn copy_entry_from_a_journal_without_a_stamp_is_never_deleted() {
    let work = temp_dir_in("flash-core-folder-rules", "copy-unstamped");
    let data_dir = work.join("data");
    let src = work.join("inbox").join("report.pdf");
    let copy = work.join("backup").join("report.pdf");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(&copy, b"kept").unwrap();
    let journal = serde_json::json!({
        "version": 1,
        "ops": [{ "src": src, "dst": copy, "is_copy": true }],
    });
    fs::write(data_dir.join(UNDO_FILE_NAME), journal.to_string()).unwrap();
    let state = open_state(&data_dir);
    assert_eq!(state.undo_count(), 1);

    assert_eq!(state.undo_last().unwrap(), 0);

    assert_eq!(fs::read(&copy).unwrap(), b"kept");
}

#[test]
fn damaged_rules_file_beside_twenty_old_copies_is_still_set_aside() {
    let data_dir = temp_dir_in("flash-core-folder-rules", "set-aside-twenty");
    let store = data_dir.join(STORE_FILE_NAME);
    fs::write(&store, b"damaged").unwrap();
    for n in 1..=20 {
        let name = if n == 1 {
            format!("{STORE_FILE_NAME}.corrupt")
        } else {
            format!("{STORE_FILE_NAME}.{n}.corrupt")
        };
        fs::write(data_dir.join(name), b"older").unwrap();
    }

    let state = open_state(&data_dir);
    state
        .add_rule(move_rule(&data_dir.join("inbox"), &data_dir.join("pdfs")))
        .unwrap();

    let aside = data_dir.join(format!("{STORE_FILE_NAME}.21.corrupt"));
    assert_eq!(fs::read(aside).unwrap(), b"damaged");
    assert_eq!(open_state(&data_dir).list_rules().len(), 1);
}
