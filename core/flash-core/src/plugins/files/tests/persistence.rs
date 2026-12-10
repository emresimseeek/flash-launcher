use flash_index::{Builder, base_path, journal_path, temp_path};

use super::super::test_support::*;
use super::super::{IndexState, index_dir};
use crate::abi::{Pick, Scope};

#[test]
fn replaying_a_batch_twice_gives_the_same_view_and_cursors_persist() {
    let (data, t) = tree("persist");
    {
        let f = start(&data, &[&t], None);
        f.scan();
        let new = path(&t, &["Documents", "lemon.txt"]);
        touch(&new);
        let (new_s, readme_s) = (s(&new), s(&t.join("README.md")));
        let batch = [created(&new_s, false), removed(&readme_s)];
        f.changes(&batch, 70);
        let once = (f.titles("lemon"), f.titles("readme"), f.status().entries);
        f.changes(&batch, 71);
        assert_eq!(
            (f.titles("lemon"), f.titles("readme"), f.status().entries),
            once
        );
        // A batch with no effects still moves the persisted cursor.
        f.changes(&[removed(&s(&t.join("never.txt")))], 77);
        assert_eq!(f.status().cursor, 77);
    }
    let f = start(&data, &[&t], None);
    f.core.flush(FLUSH).unwrap();
    let st = f.status();
    assert_eq!(st.state, IndexState::Ready);
    assert_eq!(st.cursor, 77);
    assert_eq!(f.titles("lemon"), ["lemon.txt"]);
    assert_eq!(f.titles("readme"), NONE);
}

#[test]
fn a_torn_journal_tail_drops_only_the_torn_batch() {
    let (data, t) = tree("torn");
    {
        let f = start(&data, &[&t], None);
        f.scan();
        let a = t.join("apple.txt");
        let b = t.join("banana.txt");
        touch(&a);
        touch(&b);
        f.changes(&[created(&s(&a), false)], 1);
        f.changes(&[created(&s(&b), false)], 2);
    }
    let journal = journal_path(&index_dir(&data));
    let len = std::fs::metadata(&journal).unwrap().len();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&journal)
        .unwrap()
        .set_len(len - 3)
        .unwrap();
    let f = start(&data, &[&t], None);
    f.core.flush(FLUSH).unwrap();
    assert_eq!(f.titles("apple"), ["apple.txt"]);
    assert_eq!(f.titles("banana"), NONE);
    assert_eq!(f.status().cursor, 1);
}

#[test]
fn compaction_keeps_paths_and_ranking_keys() {
    let (data, tree_root) = tree("compact");
    let t = &tree_root;
    let f = start(&data, &[t], None);
    f.scan();
    f.core
        .test_files()
        .unwrap()
        .shared()
        .compact_at
        .store(3, std::sync::atomic::Ordering::Release);
    let gen_before = base_generation(&f);
    let (query_no, block_no, rows) = f.search_in("bdgt", Scope::Files, 1);
    assert_eq!(rows[0].title, "budget-2026.xlsx");
    f.core
        .activate(query_no, block_no, 0, Pick::Primary)
        .unwrap();
    for name in ["c1.txt", "c2.txt", "c3.txt"] {
        let p = t.join(name);
        touch(&p);
        f.changes(&[created(&s(&p), false)], 0);
    }
    let view = f.core.test_files().unwrap().shared().view.load_full();
    assert_eq!(view.index.base().unwrap().generation(), gen_before + 1);
    assert!(view.index.overlay().is_empty());
    assert_eq!(f.titles("c2"), ["c2.txt"]);
    let journal = std::fs::metadata(journal_path(&index_dir(&data)))
        .unwrap()
        .len();
    assert_eq!(journal, 32, "a fresh journal holds only its header");
    let budget = s(&path(t, &["Documents", "budget-2026.xlsx"]));
    assert!(view.index.resolve(&budget).is_some());
    assert!(
        f.core
            .ranking_snapshot()
            .frecency_of("files")
            .unwrap()
            .contains_key(budget.as_str())
    );
}

#[test]
fn a_queued_scan_aborts_compaction() {
    let (data, t) = tree("compact-abort");
    let f = start(&data, &[&t], Some(1));
    f.scan();
    let files = f.core.test_files().unwrap();
    let before = base_generation(&f);
    files
        .shared()
        .compact_at
        .store(1, std::sync::atomic::Ordering::Release);
    // Holding the walk keeps the batch busy until the scan request is in, so the compaction the
    // batch ends with sees it.
    let hold = WalkHold::install(files.shared());
    let projects = t.join("projects");
    touch(&projects.join("kiwi.txt"));
    f.core
        .files_changed(&[rescan_dir(&s(&projects))], 0)
        .unwrap();
    hold.wait_entered();
    WalkHold::clear(files.shared());
    f.core.index_scan().unwrap();
    hold.open();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(
        base_generation(&f),
        before + 1,
        "only the scan wrote a base"
    );
    assert!(!temp_path(&index_dir(&data)).exists());
    assert_eq!(f.titles("kiwi"), ["kiwi.txt"]);
}

#[test]
fn a_damaged_or_older_index_is_deleted_and_reported() {
    let log = crate::test_log::capture();
    let mut trees = Vec::new();
    for (label, at, value) in [("flipped", 20_usize, 0x5a_u8), ("version-0", 8, 0)] {
        let (data, t) = tree(&format!("damaged-{label}"));
        {
            let f = start(&data, &[&t], None);
            f.scan();
        }
        let dir = index_dir(&data);
        let mut bytes = std::fs::read(base_path(&dir)).unwrap();
        bytes[at] = value;
        std::fs::write(base_path(&dir), &bytes).unwrap();
        std::fs::write(temp_path(&dir), b"leftover").unwrap();
        let f = start(&data, &[&t], None);
        let first = f.progress_up_to_barrier();
        let st = first.last().copied().unwrap_or_else(|| f.status());
        assert_eq!(st.state, IndexState::Empty, "{label}");
        assert_eq!(
            st.flags & super::super::INDEX_FLAG_DISCARDED,
            super::super::INDEX_FLAG_DISCARDED
        );
        assert!(
            !base_path(&dir).exists() && !journal_path(&dir).exists() && !temp_path(&dir).exists()
        );
        // No automatic scan follows.
        assert_eq!(f.status().state, IndexState::Empty);
        trees.push(t);
    }
    // One warn line per discarded index, naming its kind and never a path.
    let lines = log.all_lines();
    let warns: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains("the file index was unreadable"))
        .collect();
    assert!(warns.len() >= 2, "{warns:?}");
    for line in &warns {
        assert!(line.starts_with("WARN"), "{line}");
        assert!(line.contains("kind="), "{line}");
        assert!(!line.contains('/'), "{line}");
    }
    for line in &lines {
        for t in &trees {
            assert!(!line.contains(&s(t)), "{line}");
        }
    }
}

#[test]
fn a_batch_cut_by_shutdown_holds_back_the_cursors_after_it() {
    let (data, t) = tree("cut-batch");
    {
        let f = start(&data, &[&t], None);
        f.scan();
        let before = t.join("x-before.txt");
        touch(&before);
        f.changes(&[created(&s(&before), false)], 99);
        let newdir = t.join("newdir");
        touch(&path(&newdir, &["sub", "childfig.txt"]));
        let after = t.join("x-after.txt");
        touch(&after);
        // Holding the walk of `newdir` keeps the batch busy until shutdown cuts it.
        let hold = WalkHold::install(f.core.test_files().unwrap().shared());
        f.core
            .files_changed(&[created(&s(&newdir), true)], 100)
            .unwrap();
        hold.wait_entered();
        f.core
            .files_changed(&[created(&s(&after), false)], 101)
            .unwrap();
        hold.shutdown_while_held(&f.core);
    }
    let f = restart(&data, &t);
    assert_eq!(
        f.status().cursor,
        99,
        "the app replays from before the dropped batch"
    );
    assert_eq!(f.titles("childfig"), NONE);
}

#[test]
fn a_rescan_all_cut_by_shutdown_leaves_the_index_stale() {
    let (data, t) = tree("owed-scan");
    {
        let f = start(&data, &[&t], None);
        f.scan();
        assert_eq!(f.status().flags & super::super::INDEX_FLAG_STALE, 0);
        // Holding the walk keeps the scan RescanAll queues from finishing before shutdown.
        let hold = WalkHold::install(f.core.test_files().unwrap().shared());
        f.core.files_changed(&[rescan_all()], 50).unwrap();
        hold.wait_entered();
        hold.shutdown_while_held(&f.core);
    }
    {
        let f = restart(&data, &t);
        let st = f.status();
        assert_eq!(st.state, IndexState::Ready);
        assert_ne!(
            st.flags & super::super::INDEX_FLAG_STALE,
            0,
            "the owed scan is asked for again: {st:?}"
        );
        f.scan();
        assert_eq!(f.status().flags & super::super::INDEX_FLAG_STALE, 0);
    }
    let f = restart(&data, &t);
    assert_eq!(f.status().flags & super::super::INDEX_FLAG_STALE, 0);
}

#[test]
fn compaction_keeps_the_truncated_flag() {
    let (data, t) = tree("truncated");
    let dir = index_dir(&data);
    std::fs::create_dir_all(&dir).unwrap();
    // A base that stopped at the cap: the 16 M cap itself is out of a test's reach.
    let mut b = Builder::new(&[s(&t)]);
    b.add(0, "README.md", 0).unwrap();
    b.mark_truncated();
    b.finish(0, 0, 1).write_atomic(&dir).unwrap();
    {
        let f = restart(&data, &t);
        assert_ne!(f.status().flags & super::super::INDEX_FLAG_TRUNCATED, 0);
        let files = f.core.test_files().unwrap();
        files
            .shared()
            .compact_at
            .store(1, std::sync::atomic::Ordering::Release);
        let p = path(&t, &["Documents", "budget-2026.xlsx"]);
        f.changes(&[created(&s(&p), false)], 0);
        let base = files.shared().view.load_full();
        assert_eq!(base.index.base().unwrap().generation(), 2, "compacted");
        assert_ne!(f.status().flags & super::super::INDEX_FLAG_TRUNCATED, 0);
    }
    let f = restart(&data, &t);
    assert_ne!(f.status().flags & super::super::INDEX_FLAG_TRUNCATED, 0);
}

#[test]
fn a_failed_journal_write_holds_back_the_persisted_cursor() {
    let (data, t) = tree("journal-fail");
    {
        let f = start(&data, &[&t], None);
        f.scan();
        let lemon = t.join("lemon.txt");
        touch(&lemon);
        f.changes(&[created(&s(&lemon), false)], 5);
        let files = f.core.test_files().unwrap();
        let fail = &files.shared().fail_journal;
        let newdir = t.join("newdir");
        std::fs::create_dir_all(&newdir).unwrap();
        fail.store(true, std::sync::atomic::Ordering::Release);
        f.changes(&[created(&s(&newdir), true)], 10);
        fail.store(false, std::sync::atomic::Ordering::Release);
        // This batch's Add names the folder the failed batch added, by id.
        let kiwi = newdir.join("kiwi.txt");
        touch(&kiwi);
        f.changes(&[created(&s(&kiwi), false)], 11);
        assert_eq!(f.titles("kiwi"), ["kiwi.txt"], "the live view is whole");
    }
    let f = restart(&data, &t);
    // Checked before any search: a replay with shifted ids can make a parent of itself.
    assert_eq!(
        f.status().cursor,
        5,
        "the app replays from the last journaled batch"
    );
    assert_eq!(f.titles("lemon"), ["lemon.txt"]);
    assert_eq!(f.titles("kiwi"), NONE);
}
