//! The portable walk on real folders under the build output.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

#[path = "support/mod.rs"]
#[expect(
    dead_code,
    reason = "only the tree generator and disk writer are used here"
)]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use flash_index::{
    Base, IndexView, Journal, Op, Overlay, PACKAGE, Pace, Priority, TestHook, WalkCounters,
    WalkRules, base_path, journal_path, walk,
};

fn root(name: &str) -> PathBuf {
    flash_testkit::held("flash-index-walk", name)
}

fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"").unwrap();
}

fn rules() -> WalkRules {
    WalkRules {
        skip: vec!["node_modules".to_owned(), "target".to_owned()],
        skips_hidden: true,
        ..WalkRules::default()
    }
}

fn scan(r: &Path, rules: &WalkRules, threads: usize) -> (IndexView, WalkCounters, PathBuf) {
    let counters = WalkCounters::default();
    let cancel = AtomicBool::new(false);
    let roots = vec![r.to_str().unwrap().to_owned()];
    let b = walk(&roots, rules, threads, &cancel, &counters).unwrap();
    let out = flash_testkit::held("flash-index-walk", "idx");
    b.finish(0, 0, 1).write_atomic(&out).unwrap();
    let base = Arc::new(Base::open(&base_path(&out)).unwrap());
    let len = base.len();
    (
        IndexView::new(base, Arc::new(Overlay::new(len))),
        counters,
        out,
    )
}

fn join_rel(r: &Path, rel: &str) -> String {
    let mut path = r.to_path_buf();
    for part in rel.split('/') {
        path.push(part);
    }
    path.to_str().unwrap().to_owned()
}

fn has(v: &IndexView, r: &Path, rel: &str) -> bool {
    v.resolve(&join_rel(r, rel)).is_some()
}

#[test]
fn skip_names_hidden_folders_packages_and_links() {
    let r = root("rules");
    touch(&r.join("Documents/budget-2026.xlsx"));
    touch(&r.join("app/NODE_MODULES/budget-2026.xlsx"));
    touch(&r.join("app/Target/x.rs"));
    touch(&r.join(".hidden/budget-2026.xlsx"));
    touch(&r.join(".profile"));
    touch(&r.join("Presentations/Deck.key/Index.apb"));
    std::fs::create_dir_all(r.join("projects/flash")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(r.join("projects"), r.join("link-to-projects")).unwrap();
    let (v, counters, _) = scan(&r, &rules(), 2);
    assert!(has(&v, &r, "Documents/budget-2026.xlsx"));
    assert!(!has(&v, &r, "app/NODE_MODULES"), "skip names ignore case");
    assert!(!has(&v, &r, "app/Target"));
    assert!(!has(&v, &r, ".hidden"));
    assert!(
        has(&v, &r, ".profile"),
        "hidden files stay; only folders are skipped"
    );
    let deck = v.resolve(&join_rel(&r, "Presentations/Deck.key")).unwrap();
    assert_eq!(v.flags(deck) & PACKAGE, PACKAGE);
    assert!(
        !has(&v, &r, "Presentations/Deck.key/Index.apb"),
        "a package is a leaf"
    );
    #[cfg(unix)]
    {
        let link = v.resolve(&join_rel(&r, "link-to-projects")).unwrap();
        assert_eq!(v.flags(link) & flash_index::SYMLINK, flash_index::SYMLINK);
        assert!(
            !has(&v, &r, "link-to-projects/flash"),
            "links are never followed"
        );
    }
    assert_eq!(counters.skipped.load(Ordering::Relaxed), 0);
    let mut open = rules();
    open.skips_hidden = false;
    let (v, _, _) = scan(&r, &open, 1);
    assert!(has(&v, &r, ".hidden/budget-2026.xlsx"));
}

#[cfg(unix)]
#[test]
fn non_utf8_names_and_unreadable_folders_are_counted() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    let r = root("skipped");
    touch(&r.join("ok.txt"));
    let bad = r.join(std::ffi::OsStr::from_bytes(b"bad\xff.txt"));
    // Some file systems refuse such names; the count then has nothing to see.
    let made_bad = std::fs::write(&bad, b"").is_ok();
    let locked = r.join("locked");
    touch(&locked.join("inside.txt"));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let (v, counters, _) = scan(&r, &rules(), 1);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(has(&v, &r, "ok.txt"));
    assert!(has(&v, &r, "locked"), "the folder itself is listed");
    assert!(!has(&v, &r, "locked/inside.txt"));
    let expected = 1 + u64::from(made_bad);
    assert_eq!(counters.skipped.load(Ordering::Relaxed), expected);
}

#[test]
fn cancel_stops_the_walk() {
    let r = root("cancel");
    touch(&r.join("a/b.txt"));
    let cancel = AtomicBool::new(true);
    let roots = vec![r.to_str().unwrap().to_owned()];
    let got = walk(&roots, &rules(), 2, &cancel, &WalkCounters::default());
    assert!(matches!(got, Err(flash_index::IndexError::Cancelled)));
}

#[test]
fn one_and_four_threads_give_identical_files() {
    let r = root("threads");
    let tree = support::tree(3000);
    support::write_to(&tree, &r);
    let (_, c1, out1) = scan(&r, &rules(), 1);
    let one = std::fs::read(base_path(&out1)).unwrap();
    let (v4, c4, out4) = scan(&r, &rules(), 4);
    let four = std::fs::read(base_path(&out4)).unwrap();
    assert_eq!(one, four);
    assert_eq!(v4.len(), 3000);
    assert_eq!(c1.scanned.load(Ordering::Relaxed), 2999);
    assert_eq!(c4.scanned.load(Ordering::Relaxed), 2999);
}

#[test]
fn a_missing_root_is_counted_and_a_file_root_lists_nothing() {
    let r = root("odd-roots");
    touch(&r.join("tree/kept.txt"));
    touch(&r.join("a-file.txt"));
    let roots = vec![
        r.join("tree").to_str().unwrap().to_owned(),
        r.join("missing").to_str().unwrap().to_owned(),
        r.join("a-file.txt").to_str().unwrap().to_owned(),
    ];
    for threads in [1, 3] {
        let counters = WalkCounters::default();
        let b = walk(
            &roots,
            &rules(),
            threads,
            &AtomicBool::new(false),
            &counters,
        )
        .unwrap();
        // The three roots and kept.txt: a root that is gone or a file is still a root, never
        // an error, so a folder rescan of it can still kill what it used to hold.
        assert_eq!(b.len(), 4, "{threads}");
        assert_eq!(counters.scanned.load(Ordering::Relaxed), 1);
        assert_eq!(
            counters.skipped.load(Ordering::Relaxed),
            1,
            "only the missing root"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_linked_root_is_walked_but_links_below_it_are_leaves() {
    let r = root("linked-root");
    touch(&r.join("real/inner/deep.txt"));
    std::os::unix::fs::symlink(r.join("real"), r.join("via-link")).unwrap();
    std::os::unix::fs::symlink(r.join("real"), r.join("real/node_modules")).unwrap();
    std::os::unix::fs::symlink(r.join("real"), r.join("real/.dot-link")).unwrap();
    let roots = vec![r.join("via-link").to_str().unwrap().to_owned()];
    let counters = WalkCounters::default();
    let b = walk(&roots, &rules(), 2, &AtomicBool::new(false), &counters).unwrap();
    let mut names: Vec<(String, u16)> = (1..u32::try_from(b.len()).unwrap())
        .map(|id| {
            let (_, name, flags) = b.entry(id).unwrap();
            (name.to_owned(), flags)
        })
        .collect();
    names.sort();
    // A link is a leaf whatever its name: skip names and the hidden rule apply to folders.
    assert_eq!(
        names,
        [
            (".dot-link".to_owned(), flash_index::SYMLINK),
            ("deep.txt".to_owned(), 0),
            ("inner".to_owned(), flash_index::DIR),
            ("node_modules".to_owned(), flash_index::SYMLINK),
        ]
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_folder_below_the_root_is_listed_and_counted_once() {
    use std::os::unix::fs::PermissionsExt;
    let r = root("unreadable");
    let locked = r.join("a/locked");
    touch(&locked.join("inside.txt"));
    touch(&r.join("a/open.txt"));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let counters = WalkCounters::default();
    let roots = vec![r.to_str().unwrap().to_owned()];
    let got = walk(&roots, &rules(), 4, &AtomicBool::new(false), &counters);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let b = got.unwrap();
    assert_eq!(b.len(), 4, "root, a, locked, open.txt");
    assert_eq!(counters.scanned.load(Ordering::Relaxed), 3);
    assert_eq!(counters.skipped.load(Ordering::Relaxed), 1);
}

#[test]
fn folders_at_the_depth_limit_are_listed_but_not_read() {
    let r = root("depth");
    let mut deep = r.clone();
    for _ in 0..flash_index::MAX_DEPTH + 4 {
        deep = deep.join("d");
    }
    touch(&deep.join("leaf.txt"));
    let roots = vec![r.to_str().unwrap().to_owned()];
    let counters = WalkCounters::default();
    let b = walk(&roots, &rules(), 2, &AtomicBool::new(false), &counters).unwrap();
    // A path of MAX_DEPTH names below a root still resolves; the folder at the last
    // listed depth is never opened, so nothing deeper exists in the index.
    assert_eq!(b.len(), flash_index::MAX_DEPTH);
    assert_eq!(counters.skipped.load(Ordering::Relaxed), 0);
    for id in 1..u32::try_from(b.len()).unwrap() {
        assert_eq!(b.entry(id).unwrap().1, "d");
    }
}

#[test]
fn a_cancel_during_the_walk_stops_every_worker() {
    let r = root("cancel-mid");
    let folders = 40;
    for i in 0..folders {
        touch(&r.join(format!("d{i}/e/f.txt")));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    // The hook runs on the worker about to read a folder below the root, before that read.
    let at_first_folder = WalkRules {
        test_hook: Some(TestHook(Arc::new(move |_helper| {
            flag.store(true, Ordering::Relaxed);
        }))),
        ..rules()
    };
    let roots = vec![r.to_str().unwrap().to_owned()];
    let counters = WalkCounters::default();
    let got = walk(&roots, &at_first_folder, 4, &cancel, &counters);
    assert!(matches!(got, Err(flash_index::IndexError::Cancelled)));
    // The root is read whole before any folder below it is handed out, so its folders are all
    // recorded. Every later read starts with the cancel check on the thread whose hook has just
    // set the cancel, so no worker records an entry below the root: without the stop, each of
    // the 40 folders would add its `e` and `f.txt` too.
    assert_eq!(counters.scanned.load(Ordering::Relaxed), folders);
}

#[test]
fn the_calling_thread_reads_a_folder_at_the_walk_priority() {
    let r = root("caller-reads");
    touch(&r.join("only.txt"));
    let roots = vec![r.to_str().unwrap().to_owned()];
    let utility = if cfg!(target_os = "macos") {
        flash_index::qos::QOS_CLASS_UTILITY
    } else {
        0
    };
    // One folder and three helpers racing the caller for it: a caller that lost the race used to
    // read nothing and stay at its starting class, so many walks make that loss certain.
    for _ in 0..50 {
        let pace = Arc::new(Pace::new(Priority::Normal));
        let paced = WalkRules {
            pace: Some(Arc::clone(&pace)),
            ..rules()
        };
        pace.record(true);
        walk(
            &roots,
            &paced,
            4,
            &AtomicBool::new(false),
            &WalkCounters::default(),
        )
        .unwrap();
        pace.record(false);
        let seen = pace.seen();
        assert!(seen.iter().any(|s| !s.is_helper), "{seen:?}");
        assert_eq!(flash_index::qos::current_thread_class(), utility);
    }
}

#[test]
fn an_unread_root_is_listed_never_read_and_counts_nothing() {
    let r = root("unread-roots");
    touch(&r.join("present/kept.txt"));
    touch(&r.join("held/inside.txt"));
    let present = r.join("present").to_str().unwrap().to_owned();
    let held = r.join("held").to_str().unwrap().to_owned();
    let gone = r.join("gone").to_str().unwrap().to_owned();
    // A read of `held` would fail and be counted, so a count of 0 shows it was never opened.
    let rules = WalkRules {
        unread_roots: vec![held.clone(), gone.clone()],
        test_refuse: Some("held".to_owned()),
        ..rules()
    };
    for threads in [1, 3] {
        let counters = WalkCounters::default();
        let roots = vec![present.clone(), held.clone(), gone.clone()];
        let b = walk(&roots, &rules, threads, &AtomicBool::new(false), &counters).unwrap();
        assert_eq!(b.len(), 4, "three roots and kept.txt");
        assert_eq!(counters.scanned.load(Ordering::Relaxed), 1);
        assert_eq!(counters.skipped.load(Ordering::Relaxed), 0, "{threads}");
    }
}

#[test]
fn walk_records_mtimes_for_files_and_touch_replays() {
    let r = root("walk-mtime");
    let file_path = r.join("Downloads/report.pdf");
    touch(&file_path);
    let dir_path = r.join("Downloads");

    let (v, _, out) = scan(&r, &rules(), 1);
    let file_id = v.resolve(file_path.to_str().unwrap()).unwrap();
    let dir_id = v.resolve(dir_path.to_str().unwrap()).unwrap();
    assert!(
        v.mtime(file_id) > 0,
        "walk should record non-zero file mtime"
    );
    assert_eq!(v.mtime(dir_id), 0, "plain directory does not stat mtime");

    let bumped: i64 = 1_750_000_000_123_456_789;
    let base = Arc::clone(v.base().unwrap());
    let generation = base.generation();
    let overlay = Overlay::new(v.len()).apply(&[Op::Touch {
        id: file_id,
        mtime_ns: bumped,
    }]);
    assert_eq!(
        IndexView::new(base, Arc::new(overlay)).mtime(file_id),
        bumped
    );

    let j_path = journal_path(&out);
    let mut journal = Journal::create(&j_path, generation).unwrap();
    journal
        .append(
            1,
            &[Op::Touch {
                id: file_id,
                mtime_ns: bumped,
            }],
        )
        .unwrap();
    let replayed = Journal::replay(&j_path, generation, v.len()).unwrap();
    assert_eq!(replayed.overlay.mtime(file_id), Some(bumped));
}

#[test]
fn walk_records_sizes_and_git_repo_markers() {
    let r = root("walk-size-git");
    let big = r.join("projects/app/archive.bin");
    let payload = vec![b'x'; 2048];
    std::fs::create_dir_all(big.parent().unwrap()).unwrap();
    std::fs::write(&big, &payload).unwrap();
    let repo = r.join("projects/my-repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::write(repo.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();

    let mut rule = rules();
    rule.skip.push(".git".to_owned());
    let (v, _, out) = scan(&r, &rule, 1);

    let big_id = v.resolve(big.to_str().unwrap()).unwrap();
    assert_eq!(v.size(big_id), 2048);

    let repo_id = v.resolve(repo.to_str().unwrap()).unwrap();
    assert!(v.is_git_repo(repo_id));
    assert_eq!(v.size(repo_id), 0);
    assert!(
        !has(&v, &r, "projects/my-repo/.git"),
        "skipped .git folder must stay absent from searchable files"
    );

    let j_path = journal_path(&out);
    let mut journal = Journal::create(&j_path, v.base().unwrap().generation()).unwrap();
    journal
        .append(
            1,
            &[Op::SetSize {
                id: big_id,
                size_bytes: 4096,
            }],
        )
        .unwrap();
    let replayed = Journal::replay(&j_path, v.base().unwrap().generation(), v.len()).unwrap();
    assert_eq!(replayed.overlay.size(big_id), Some(4096));
    assert_eq!(
        IndexView::new(Arc::clone(v.base().unwrap()), Arc::new(replayed.overlay)).size(big_id),
        4096
    );
}
