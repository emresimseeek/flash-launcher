use super::super::test_support::*;
use super::super::{IndexState, index_dir};
use crate::abi::RecordKind;
use crate::error::ErrorKind;

#[test]
fn blocked_folder_is_listed_but_never_read() {
    let (data, t) = tree("blocked-walk");
    let secret = t.join("Secret");
    for name in ["a-quokka.txt", "b-quokka.txt", "c-quokka.txt"] {
        touch(&secret.join(name));
    }
    let f = start(&data, &[&t], None);
    // A walk that reaches the folder fails to read it and counts that; a blocked one never does.
    refuse(&f, "Secret");
    block(&f, &[s(&secret)]);
    f.scan();
    assert_eq!(row(&f, "secret", "Secret").kind, RecordKind::Dir as u16);
    assert_eq!(f.titles("quokka"), Vec::<String>::new());
    assert_eq!(
        f.status().skipped,
        0,
        "the walk never read the blocked folder"
    );
    // The same tree without the block: the walk reaches the folder.
    block(&f, &[]);
    f.scan();
    assert_eq!(f.status().skipped, 1);
}

#[test]
fn blocked_root_has_no_children() {
    let (data, t) = tree("blocked-root");
    let f = start(&data, &[&t], None);
    refuse(&f, "tree");
    block(&f, &[s(&t)]);
    f.scan();
    let st = f.status();
    assert_eq!(
        (st.state, st.entries, st.skipped),
        (IndexState::Ready, 0, 0),
        "{st:?}"
    );
    assert_eq!(f.titles("budget"), Vec::<String>::new());
}

#[test]
fn events_below_a_blocked_path_touch_no_disk() {
    let (data, t) = tree("blocked-events");
    let f = start(&data, &[&t], None);
    f.scan();
    let docs = t.join("Documents");
    block(&f, &[s(&docs)]);
    let reads = disk_reads(&f);
    let skipped = f.status().skipped;
    let inside = s(&docs.join("new-quokka.txt"));
    let folder = s(&docs.join("archive"));
    let other = s(&docs.join("other-quokka.txt"));
    f.changes(
        &[
            created(&inside, false),
            removed(&other),
            renamed(&inside, &other, false),
            rescan_dir(&folder),
        ],
        3,
    );
    assert_eq!(
        disk_reads(&f),
        reads,
        "nothing below a blocked path was read"
    );
    assert_eq!(f.status().skipped, skipped + 4);
    assert_eq!(f.status().cursor, 3, "the batch still moves the cursor");
    // The same Created outside the blocked folder reads the disk.
    let outside = t.join("outside-quokka.txt");
    touch(&outside);
    f.changes(&[created(&s(&outside), false)], 4);
    assert_eq!(disk_reads(&f), reads + 1);
    assert_eq!(f.titles("quokka"), ["outside-quokka.txt"]);
}

#[test]
fn blocking_kills_indexed_entries_below() {
    let (data, t) = tree("blocked-kill");
    let f = start(&data, &[&t], None);
    f.scan();
    assert!(f.titles("bdgt").contains(&"budget-2026.xlsx".to_owned()));
    let _ = saw_stale(&f);
    let entries = f.status().entries;
    let docs = t.join("Documents");
    block(&f, &[s(&docs)]);
    assert!(saw_stale(&f), "the shown rows are out of date");
    assert_eq!(f.titles("bridget"), Vec::<String>::new());
    assert_eq!(
        row(&f, "documents", "Documents").kind,
        RecordKind::Dir as u16
    );
    // Documents keeps its row; budget-2026, bridget-letter, Çağrı, archive and its draft go.
    assert_eq!(f.status().entries, entries - 5);
    assert_eq!(
        f.titles("budget-notes"),
        ["budget-notes.md"],
        "outside stays"
    );
}

#[test]
fn set_blocked_before_load_applies_after_it() {
    let (data, t) = tree("blocked-before-load");
    {
        let f = start(&data, &[&t], None);
        f.scan();
    }
    let dir = index_dir(&data);
    super::super::load_hold::hold(&dir);
    let f = start(&data, &[&t], None);
    f.core
        .files_set_blocked(&[&s(&t.join("Documents"))])
        .unwrap();
    super::super::load_hold::release(&dir);
    f.core.flush(FLUSH).unwrap();
    assert_eq!(f.status().state, IndexState::Ready);
    assert_eq!(f.titles("bridget"), Vec::<String>::new());
    assert_eq!(f.titles("documents"), ["Documents"]);
}

#[test]
fn blocked_list_survives_restart_through_the_journal_and_the_next_call() {
    let (data, t) = tree("blocked-restart");
    let docs = s(&t.join("Documents"));
    {
        let f = start(&data, &[&t], None);
        f.scan();
        block(&f, std::slice::from_ref(&docs));
    }
    // The list is not persisted, the removal is: the journal replays it.
    let f = restart(&data, &t);
    assert_eq!(f.titles("bridget"), Vec::<String>::new());
    assert!(!stale(&f), "the base and the empty list agree");
    // The app sets the list again after every start; the base was built without it.
    block(&f, &[docs]);
    assert!(stale(&f));
    assert_eq!(f.titles("bridget"), Vec::<String>::new());
}

#[test]
fn root_inside_a_blocked_path_is_blocked() {
    let (data, t) = tree("blocked-inside");
    let docs = t.join("Documents");
    let f = start(&data, &[&docs], None);
    refuse(&f, "Documents");
    // Another spelling of the parent: case is folded, as APFS and NTFS compare names.
    // ASCII only: the scratch path holds the user name, and other folding is not the test.
    let parent = s(&t).to_ascii_uppercase();
    block(&f, &[parent]);
    f.scan();
    let st = f.status();
    assert_eq!((st.entries, st.skipped), (0, 0), "{st:?}");
    let reads = disk_reads(&f);
    let inside = docs.join("late-quokka.txt");
    touch(&inside);
    f.changes(&[created(&s(&inside), false)], 2);
    assert_eq!(disk_reads(&f), reads);
    assert_eq!(f.titles("quokka"), Vec::<String>::new());
}

#[test]
fn changing_the_blocked_list_sets_and_clears_stale() {
    let (data, t) = tree("blocked-stale");
    let f = start(&data, &[&t], None);
    f.scan();
    assert!(!stale(&f));
    let _ = f.progress_up_to_barrier();
    block(&f, &[s(&t.join("Documents"))]);
    assert!(stale(&f));
    assert!(
        f.progress_up_to_barrier()
            .iter()
            .any(|p| p.flags & super::super::INDEX_FLAG_STALE != 0),
        "the change was posted"
    );
    block(&f, &[]);
    assert!(!stale(&f));
    // The same list again changes nothing and posts nothing.
    let _ = f.progress_up_to_barrier();
    block(&f, &[]);
    assert_eq!(f.progress_up_to_barrier().len(), 0);
}

#[test]
fn renames_across_a_blocked_border() {
    let (data, t) = tree("blocked-rename");
    let f = start(&data, &[&t], None);
    f.scan();
    let docs = t.join("Documents");
    block(&f, &[s(&docs)]);
    // In: the old entry goes, nothing is read inside.
    let readme = t.join("README.md");
    let moved_in = docs.join("README.md");
    std::fs::rename(&readme, &moved_in).unwrap();
    f.changes(&[renamed(&s(&readme), &s(&moved_in), false)], 0);
    assert_eq!(f.titles("readme"), Vec::<String>::new());
    // Out: the new one comes as if created.
    let inside = docs.join("budget-2026.xlsx");
    let out = t.join("budget-out.xlsx");
    std::fs::rename(&inside, &out).unwrap();
    f.changes(&[renamed(&s(&inside), &s(&out), false)], 0);
    assert_eq!(f.titles("budget-out")[0], "budget-out.xlsx");
}

#[test]
fn blocked_paths_join_the_fingerprint() {
    let (data, t) = tree("blocked-fingerprint");
    let f = start(&data, &[&t], None);
    let files = shared_of(&f);
    let settings = files.settings.load_full();
    let none = flash_index::Blocked::default();
    assert_eq!(
        super::super::fingerprint(&settings, &none),
        settings.fingerprint,
        "an empty list keeps every older index's fingerprint"
    );
    let one = flash_index::Blocked::new([s(&t.join("Documents"))]);
    assert_ne!(
        super::super::fingerprint(&settings, &one),
        settings.fingerprint
    );
    block(&f, &[s(&t.join("Documents"))]);
    f.scan();
    assert!(!stale(&f), "the scan recorded the list it followed");
    block(&f, &[]);
    assert!(stale(&f));
}

#[test]
fn set_blocked_refuses_bad_paths_and_changes_nothing() {
    let (data, t) = tree("blocked-refuse");
    let f = start(&data, &[&t], None);
    let good = s(&t.join("Documents"));
    let sep = std::path::MAIN_SEPARATOR_STR;
    let dotted = format!("{}{sep}a{sep}..{sep}b", s(&t));
    let current = format!("{}{sep}.{sep}b", s(&t));
    let doubled = format!("{}{sep}{sep}b", s(&t));
    let too_many: Vec<String> = (0..65).map(|i| s(&t.join(format!("d{i}")))).collect();
    let too_many: Vec<&str> = too_many.iter().map(String::as_str).collect();
    // The app sends roots already folded to one spelling, so any other spelling is a bug
    // the call reports rather than a path it guesses at.
    for bad in [
        vec!["relative/path"],
        vec![""],
        vec![good.as_str(), dotted.as_str()],
        vec![good.as_str(), current.as_str()],
        vec![good.as_str(), doubled.as_str()],
        too_many,
    ] {
        let err = f.core.files_set_blocked(&bad).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    }
    assert!(shared_of(&f).blocked.load().is_empty());
}

#[test]
fn blocking_folds_case_and_separators_on_every_os() {
    // NTFS and APFS ignore case by default, so a blocked path spelled in other case still empties
    // the folder; on a case-sensitive volume this only blocks more.
    let (data, t) = tree("blocked-folded");
    let f = start(&data, &[&t], None);
    f.scan();
    // ASCII only: the scratch path holds the user name, and other folding is not the test.
    let other = s(&t).to_ascii_uppercase() + std::path::MAIN_SEPARATOR_STR + "documents";
    block(&f, &[other]);
    assert_eq!(f.titles("bridget"), Vec::<String>::new());
    assert_eq!(
        f.titles("documents"),
        ["Documents"],
        "the folder stays a row"
    );
    assert_eq!(
        f.titles("budget-notes")[0],
        "budget-notes.md",
        "outside stays"
    );
}
