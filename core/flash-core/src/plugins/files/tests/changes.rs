use std::path::Path;
use std::sync::Arc;

use super::super::test_support::*;
use super::super::{FileChange, IndexState};
use crate::abi::{Pick, RecordKind, Scope};

#[test]
fn created_removed_and_renamed_files_and_folders() {
    let (data, t) = tree("changes");
    let f = start(&data, &[&t], None);
    f.scan();
    // Created file.
    let new = path(&t, &["Documents", "Müzik.mp3"]);
    touch(&new);
    f.changes(&[created(&s(&new), false)], 0);
    assert_eq!(f.titles("muzik")[0], "Müzik.mp3");
    // Created twice is idempotent.
    let before = f.status().entries;
    f.changes(&[created(&s(&new), false)], 0);
    assert_eq!(f.status().entries, before);
    // Removed.
    std::fs::remove_file(&new).unwrap();
    f.changes(&[removed(&s(&new))], 0);
    assert_eq!(f.titles("muzik"), NONE);
    // Removed of an unknown path is a no-op.
    f.changes(&[removed(&s(&t.join("nope.txt")))], 0);
    assert_eq!(f.status().entries, before - 1);
    // Renamed file: found by the new name, not the old fold.
    let old = path(&t, &["Documents", "Çağrı.txt"]);
    let notes = path(&t, &["Documents", "Notes.txt"]);
    std::fs::rename(&old, &notes).unwrap();
    f.changes(&[renamed(&s(&old), &s(&notes), false)], 0);
    assert_eq!(f.titles("cagri"), NONE);
    assert_eq!(f.titles("notes.txt")[0], "Notes.txt");
    // Renamed folder: a child shows the new parent.
    let docs = t.join("Documents");
    let papers = t.join("Papers");
    std::fs::rename(&docs, &papers).unwrap();
    f.changes(&[renamed(&s(&docs), &s(&papers), true)], 0);
    let rows = f.files("bdgt");
    assert_eq!(rows[0].title, "budget-2026.xlsx");
    assert_eq!(rows[0].subtitle, s(&papers));
    // Renamed onto an existing file kills the target.
    let a = papers.join("bridget-letter.md");
    let b = papers.join("Notes.txt");
    std::fs::rename(&a, &b).unwrap();
    f.changes(&[renamed(&s(&a), &s(&b), false)], 0);
    assert_eq!(f.titles("notes.txt"), ["Notes.txt"]);
    assert_eq!(f.titles("bridget"), NONE);
}

#[test]
fn a_created_folder_appears_whole_and_a_recreated_one_never_resurrects() {
    let (data, t) = tree("created-dir");
    let f = start(&data, &[&t], None);
    f.scan();
    // A folder moved in from outside arrives as one Created.
    let outside = root("created-dir-outside").join("Imported");
    touch(&path(&outside, &["deep", "zebra-plan.txt"]));
    let inside = t.join("Imported");
    std::fs::rename(&outside, &inside).unwrap();
    f.changes(&[created(&s(&inside), true)], 0);
    assert_eq!(f.titles("zebra")[0], "zebra-plan.txt");
    // Removed folder, then recreated with only one of its old children.
    let flash = path(&t, &["projects", "flash"]);
    touch(&flash.join("other-notes.md"));
    f.changes(&[created(&s(&flash.join("other-notes.md")), false)], 0);
    std::fs::remove_dir_all(&flash).unwrap();
    f.changes(&[removed(&s(&flash))], 0);
    assert_eq!(f.titles("budget-notes"), NONE);
    assert_eq!(f.titles("other-notes"), NONE);
    touch(&flash.join("other-notes.md"));
    f.changes(&[created(&s(&flash), true)], 0);
    assert_eq!(f.titles("other-notes"), ["other-notes.md"]);
    assert_eq!(f.titles("budget-notes"), NONE, "no resurrection");
}

#[test]
fn a_file_event_that_revives_its_dead_folder_never_resurrects_old_children() {
    let (data, t) = tree("revive-parent");
    let f = start(&data, &[&t], None);
    f.scan();
    let flash = path(&t, &["projects", "flash"]);
    std::fs::remove_dir_all(&flash).unwrap();
    f.changes(&[removed(&s(&flash))], 0);
    assert_eq!(f.titles("budget-notes"), NONE);
    // FSEvents may coalesce or lose the folder's own event: only the file's arrives.
    touch(&flash.join("other-notes.md"));
    touch(&flash.join("sibling-plum.md"));
    f.changes(&[created(&s(&flash.join("other-notes.md")), false)], 0);
    assert_eq!(f.titles("other-notes"), ["other-notes.md"]);
    assert_eq!(f.titles("budget-notes"), NONE, "no resurrection");
    assert_eq!(
        f.titles("sibling-plum"),
        ["sibling-plum.md"],
        "the revived folder is walked"
    );
    // A rename into a dead folder goes through the same path.
    let projects = t.join("projects");
    std::fs::remove_dir_all(&flash).unwrap();
    f.changes(&[removed(&s(&flash))], 0);
    std::fs::create_dir_all(&flash).unwrap();
    let readme = t.join("README.md");
    let moved = flash.join("README.md");
    std::fs::rename(&readme, &moved).unwrap();
    f.changes(&[renamed(&s(&readme), &s(&moved), false)], 0);
    let rows = f.files("readme");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].subtitle, s(&flash));
    assert_eq!(f.titles("other-notes"), NONE);
    assert!(projects.is_dir());
}

#[test]
fn a_type_change_in_place_follows_the_disk() {
    let (data, t) = tree("type-change");
    let f = start(&data, &[&t], None);
    f.scan();
    // A removed folder that comes back as a file keeps none of its old children.
    let flash = path(&t, &["projects", "flash"]);
    std::fs::remove_dir_all(&flash).unwrap();
    f.changes(&[removed(&s(&flash))], 0);
    touch(&flash);
    f.changes(&[created(&s(&flash), false)], 0);
    assert_eq!(f.titles("budget-notes"), NONE);
    assert_eq!(f.titles("flash"), ["flash"]);
    // The same without the Removed event: a live folder turns into a file.
    let documents = t.join("Documents");
    std::fs::remove_dir_all(&documents).unwrap();
    touch(&documents);
    f.changes(&[created(&s(&documents), false)], 0);
    assert_eq!(f.titles("bridget"), NONE);
    assert_eq!(f.titles("budget-2026"), NONE);
    // A live file that is now a folder is walked.
    let readme = t.join("README.md");
    std::fs::remove_file(&readme).unwrap();
    touch(&readme.join("xylophone-plan.txt"));
    f.changes(&[created(&s(&readme), true)], 0);
    assert_eq!(f.titles("xylophone"), ["xylophone-plan.txt"]);
    assert_eq!(f.files("xylophone")[0].subtitle, s(&readme));
}

#[test]
fn a_rescan_dir_of_a_root_applies_its_top_level_changes() {
    let (data, t) = tree("root-rescan");
    let f = start(&data, &[&t], None);
    f.scan();
    let skipped = f.status().skipped;
    touch(&t.join("pomegranate.txt"));
    std::fs::remove_file(t.join("README.md")).unwrap();
    f.changes(&[rescan_dir(&s(&t))], 0);
    assert_eq!(f.titles("pomegranate"), ["pomegranate.txt"]);
    assert_eq!(f.titles("readme"), NONE);
    assert_eq!(f.titles("bdgt")[0], "budget-2026.xlsx");
    assert_eq!(f.status().skipped, skipped);
}

#[test]
fn rescan_dir_applies_subtree_changes() {
    let (data, t) = tree("rescan-dir");
    let f = start(&data, &[&t], None);
    f.scan();
    let projects = t.join("projects");
    touch(&projects.join("kiwi.txt"));
    std::fs::remove_file(path(&projects, &["flash", "budget-notes.md"])).unwrap();
    f.changes(&[rescan_dir(&s(&projects))], 0);
    assert_eq!(f.titles("kiwi"), ["kiwi.txt"]);
    assert_eq!(f.titles("budget-notes"), NONE);
}

#[test]
fn rescan_all_triggers_a_full_scan() {
    let (data, t) = tree("rescan-all");
    let f = start(&data, &[&t], None);
    f.scan();
    touch(&t.join("mango.txt"));
    f.changes(&[rescan_all()], 0);
    // The scan RescanAll queued runs after the batch; a second flush waits for it.
    f.core.flush(FLUSH).unwrap();
    assert_eq!(f.titles("mango"), ["mango.txt"]);
}

#[test]
fn excluded_and_outside_paths_are_ignored_and_counted() {
    let (data, t) = tree("excluded");
    let f = start(&data, &[&t], None);
    f.scan();
    let skipped = f.status().skipped;
    let outside = root("excluded-outside").join("x.txt");
    touch(&outside);
    let nm = path(&t, &["projects", "app", "node_modules", "pear.txt"]);
    touch(&nm);
    let hidden = path(&t, &[".hidden", "pear.txt"]);
    touch(&hidden);
    let deck = t.join("Deck.key");
    touch(&deck.join("pear-inside.txt"));
    f.changes(&[created(&s(&deck), true)], 0);
    f.changes(
        &[
            created(&s(&outside), false),
            created(&s(&nm), false),
            created(&s(&hidden), false),
            created(&s(&deck.join("pear-inside.txt")), false),
        ],
        0,
    );
    assert_eq!(f.titles("pear"), NONE);
    assert_eq!(f.status().skipped, skipped + 4);
    // The package itself is one leaf row of kind file.
    let rows = f.files("deck");
    assert_eq!(rows[0].title, "Deck.key");
    assert_eq!(rows[0].kind, RecordKind::File as u16);
}

#[test]
fn empty_index_drops_batches_and_their_cursor() {
    let (data, t) = tree("empty-drop");
    let f = start(&data, &[&t], None);
    f.changes(&[created(&s(&t.join("README.md")), false)], 55);
    let st = f.status();
    assert_eq!(st.state, IndexState::Empty);
    assert_eq!(st.cursor, 0);
    assert_eq!(st.skipped, 1);
}

#[test]
fn a_rename_moves_the_rank_of_a_file_and_its_folder() {
    let (data, t) = tree("g60");
    let f = start(&data, &[&t], None);
    f.scan();
    let (q, b, rows) = f.search_in("bdgt", Scope::Files, 1);
    assert_eq!(rows[0].title, "budget-2026.xlsx");
    f.core.activate(q, b, 0, Pick::Primary).unwrap();
    let docs = t.join("Documents");
    let papers = t.join("Papers");
    std::fs::rename(&docs, &papers).unwrap();
    f.changes(&[renamed(&s(&docs), &s(&papers), true)], 0);
    let new_key = s(&papers.join("budget-2026.xlsx"));
    let old_key = s(&docs.join("budget-2026.xlsx"));
    let snap = f.core.ranking_snapshot();
    let files = snap.frecency_of("files").unwrap();
    assert!(files.contains_key(new_key.as_str()));
    assert!(!files.contains_key(old_key.as_str()));
    assert!(
        !snap
            .picks_for("bdgt")
            .iter()
            .any(|(k, _)| k.ends_with(old_key.as_str()))
    );
    assert!(
        snap.picks_for("bdgt")
            .iter()
            .any(|(k, _)| k.ends_with(new_key.as_str()))
    );
    assert_eq!(f.files("bdgt")[0].title, "budget-2026.xlsx");
    drop(f);
    // The old key is gone from the database too.
    let conn = flash_store::open_reader(&crate::core::db_dir(&data)).unwrap();
    let rows = conn.load_ranking().unwrap();
    assert!(
        rows.frecency
            .iter()
            .any(|(k, _)| *k == format!("files:{new_key}"))
    );
    assert!(
        !rows
            .frecency
            .iter()
            .any(|(k, _)| k.contains(old_key.as_str()))
    );
    assert!(
        !rows
            .picks
            .iter()
            .any(|(_, k, _)| k.contains(old_key.as_str()))
    );
}

#[test]
fn learning_off_still_moves_ranks() {
    let (data, t) = tree("files-learning");
    let f = start(&data, &[&t], None);
    f.scan();
    let (q, b, _) = f.search_in("bdgt", Scope::Files, 1);
    f.core.activate(q, b, 0, Pick::Primary).unwrap();
    f.core.setting_set("core.learning", "false").unwrap();
    let old = path(&t, &["Documents", "budget-2026.xlsx"]);
    let new = path(&t, &["Documents", "budget-final.xlsx"]);
    std::fs::rename(&old, &new).unwrap();
    f.changes(&[renamed(&s(&old), &s(&new), false)], 0);
    let snap = f.core.ranking_snapshot();
    assert!(
        snap.frecency_of("files")
            .unwrap()
            .contains_key(s(&new).as_str())
    );
}

#[test]
fn a_rescan_dir_of_a_package_a_link_or_a_file_never_walks_into_it() {
    let (data, t) = tree("rescan-leaf");
    touch(&path(&t, &["Deck.key", "quokkainside.txt"]));
    touch(&t.join("plainfile.txt"));
    let outside = root("rescan-leaf-outside");
    touch(&outside.join("wombatoutside.txt"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, t.join("link")).unwrap();
    // A directory symlink needs a privilege on Windows; a junction is the link a user can make.
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(t.join("link"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    let f = start(&data, &[&t], None);
    f.scan();
    let entries = f.status().entries;
    for name in ["Deck.key", "link", "plainfile.txt"] {
        f.changes(&[rescan_dir(&s(&t.join(name)))], 0);
    }
    assert_eq!(f.titles("quokkainside"), NONE, "a package stays a leaf");
    assert_eq!(f.titles("wombatoutside"), NONE, "a link is never followed");
    assert_eq!(f.status().entries, entries);
    assert_eq!(row(&f, "deck", "Deck.key").kind, RecordKind::File as u16);
    assert_eq!(
        row(&f, "plainfile", "plainfile.txt").kind,
        RecordKind::File as u16
    );
}

#[test]
fn a_rescan_dir_of_a_path_that_is_not_on_disk_adds_nothing() {
    // The OS names a folder in a rescan event after it is gone as often as before; a missing path
    // must never become a folder row, nor its missing parents.
    let (data, t) = tree("rescan-missing");
    let f = start(&data, &[&t], None);
    f.scan();
    let entries = f.status().entries;
    let paths = [
        t.join("ghostfolder"),
        path(&t, &["ghostparent", "ghostchild", "ghostleaf"]),
        t.join("Ghostdeck.app"),
        path(&t, &["projects", "ghostinner"]),
    ];
    let texts: Vec<String> = paths.iter().map(|p| s(p)).collect();
    let batch: Vec<FileChange<'_>> = texts.iter().map(|p| rescan_dir(p)).collect();
    for _ in 0..2 {
        f.changes(&batch, 0);
        assert_eq!(f.titles("ghost"), NONE);
        assert_eq!(f.status().entries, entries);
    }
    assert_eq!(f.titles("budget-notes"), ["budget-notes.md"]);
}

#[test]
fn a_rescan_dir_below_a_file_neither_turns_the_file_into_a_folder_nor_adds_rows() {
    // A folder replaced by a file of the same name still gets late rescan events for the folders
    // it held; the path below the file fails as not-a-directory on Unix, not as not-found.
    let (data, t) = tree("rescan-under-file");
    let f = start(&data, &[&t], None);
    f.scan();
    let projects = t.join("projects");
    std::fs::remove_dir_all(&projects).unwrap();
    touch(&projects);
    f.changes(&[created(&s(&projects), false)], 0);
    assert_eq!(
        row(&f, "projects", "projects").kind,
        RecordKind::File as u16
    );
    let entries = f.status().entries;
    let late = [
        s(&projects.join("flash")),
        s(&path(&projects, &["ghostsub", "ghostleaf"])),
        s(&path(&t, &["README.md", "ghostsub"])),
    ];
    let batch: Vec<FileChange<'_>> = late.iter().map(|p| rescan_dir(p)).collect();
    for _ in 0..2 {
        f.changes(&batch, 0);
        assert_eq!(f.titles("ghost"), NONE);
        assert_eq!(f.titles("budget-notes"), NONE);
        assert_eq!(f.status().entries, entries);
        assert_eq!(
            row(&f, "projects", "projects").kind,
            RecordKind::File as u16
        );
        assert_eq!(row(&f, "readme", "README.md").kind, RecordKind::File as u16);
    }
}

#[test]
fn a_rescan_dir_of_a_folder_deleted_on_disk_removes_it_and_its_contents() {
    let (data, t) = tree("rescan-deleted");
    let f = start(&data, &[&t], None);
    f.scan();
    let entries = f.status().entries;
    assert_eq!(f.titles("projects"), ["projects"]);
    std::fs::remove_dir_all(t.join("projects")).unwrap();
    let projects = s(&t.join("projects"));
    for _ in 0..2 {
        f.changes(&[rescan_dir(&projects)], 0);
        assert_eq!(f.titles("projects"), NONE);
        assert_eq!(f.titles("budget-notes"), NONE);
        assert_eq!(f.status().entries, entries - 4);
    }
    assert_eq!(f.titles("bdgt")[0], "budget-2026.xlsx");
}

#[test]
fn a_rename_between_folder_and_package_follows_the_disk() {
    let (data, t) = tree("rename-kind");
    touch(&path(&t, &["tmpdir", "innerfig.txt"]));
    touch(&path(&t, &["Old.pages", "innerplum.txt"]));
    let f = start(&data, &[&t], None);
    f.scan();
    assert_eq!(f.titles("innerfig"), ["innerfig.txt"]);
    assert_eq!(f.titles("innerplum"), NONE);
    // The safe-save of a package document: a temp folder renamed into place.
    std::fs::rename(t.join("tmpdir"), t.join("Doc.pages")).unwrap();
    f.changes(
        &[renamed(
            &s(&t.join("tmpdir")),
            &s(&t.join("Doc.pages")),
            true,
        )],
        0,
    );
    assert_eq!(f.titles("innerfig"), NONE);
    assert_eq!(
        row(&f, "doc.pages", "Doc.pages").kind,
        RecordKind::File as u16
    );
    std::fs::rename(t.join("Old.pages"), t.join("plainfolder")).unwrap();
    f.changes(
        &[renamed(
            &s(&t.join("Old.pages")),
            &s(&t.join("plainfolder")),
            true,
        )],
        0,
    );
    assert_eq!(f.titles("innerplum"), ["innerplum.txt"]);
    assert_eq!(
        row(&f, "plainfolder", "plainfolder").kind,
        RecordKind::Dir as u16
    );
}

#[test]
fn removed_paths_outside_the_roots_or_excluded_are_counted() {
    let (data, t) = tree("removed-skip");
    let f = start(&data, &[&t], None);
    f.scan();
    let skipped = f.status().skipped;
    let outside = root("removed-skip-outside").join("x.txt");
    let nm = path(&t, &["projects", "app", "node_modules", "budget-2026.xlsx"]);
    let hidden = path(&t, &[".hidden", "budget-2026.xlsx"]);
    f.changes(
        &[
            removed(&s(&outside)),
            removed(&s(&nm)),
            removed(&s(&hidden)),
        ],
        0,
    );
    assert_eq!(f.status().skipped, skipped + 3);
    // Under a root and not excluded, only never indexed: nothing to count.
    f.changes(&[removed(&s(&t.join("never.txt")))], 0);
    assert_eq!(f.status().skipped, skipped + 3);
}

#[test]
fn renaming_a_folder_with_a_folded_name_is_a_move_not_a_walk() {
    // The kind check once compared raw flags, and a base record's FOLDED storage bit made
    // every rename of a folder like "Müzik" look like a kind change and walk the whole subtree.
    let (data, t) = tree("rename-folded");
    touch(&path(&t, &["Müzik", "keepsake.txt"]));
    let f = start(&data, &[&t], None);
    f.scan();
    assert_eq!(f.titles("keepsake"), ["keepsake.txt"]);
    // Gone from disk with no event: only a walk of the renamed folder would notice.
    std::fs::remove_file(path(&t, &["Müzik", "keepsake.txt"])).unwrap();
    std::fs::rename(t.join("Müzik"), t.join("Müzik2")).unwrap();
    f.changes(
        &[renamed(&s(&t.join("Müzik")), &s(&t.join("Müzik2")), true)],
        0,
    );
    assert_eq!(f.titles("keepsake"), ["keepsake.txt"]);
}

// --- name rules before the disk -------------------------------------------------------------------

#[test]
fn created_under_skipped_folders_or_outside_reads_no_disk() {
    let (data, t) = tree("cr-created");
    let f = start(&data, &[&t], None);
    f.scan();
    let reads = disk_reads(&f);
    let skipped = f.status().skipped;
    let entries = f.status().entries;
    let in_skip = path(&t, &["projects", "app", "node_modules", "x-quokka.txt"]);
    let in_hidden = path(&t, &[".hidden", "y-quokka.txt"]);
    let outside = t.parent().unwrap().join("outside-quokka.txt");
    let mut paths = vec![s(&in_skip), s(&in_hidden), s(&outside)];
    // A package is a leaf only where the OS shows one, so its rule is the Mac's alone.
    if cfg!(target_os = "macos") {
        paths.push(s(&t.join("Deck.key").join("inner-quokka.txt")));
    }
    for p in &paths {
        touch(Path::new(p));
    }
    let changes: Vec<FileChange<'_>> = paths.iter().map(|p| created(p, false)).collect();
    f.changes(&changes, 2);
    assert_eq!(disk_reads(&f), reads, "no stat for a path the rules refuse");
    assert_eq!(f.status().skipped, skipped + paths.len() as u64);
    assert_eq!(f.status().entries, entries);
    assert_eq!(f.titles("quokka"), Vec::<String>::new());
}

#[test]
fn a_rename_into_a_skipped_folder_reads_no_disk() {
    let (data, t) = tree("cr-rename-in");
    let f = start(&data, &[&t], None);
    f.scan();
    assert_eq!(f.titles("README"), ["README.md"]);
    let reads = disk_reads(&f);
    let old = s(&t.join("README.md"));
    let new = s(&path(&t, &["projects", "app", "node_modules", "README.md"]));
    f.changes(&[renamed(&old, &new, false)], 2);
    assert_eq!(disk_reads(&f), reads);
    assert_eq!(f.titles("README"), Vec::<String>::new(), "the old row goes");
}

#[test]
fn a_rename_between_two_skipped_paths_reads_no_disk() {
    let (data, t) = tree("cr-rename-both");
    let f = start(&data, &[&t], None);
    f.scan();
    let reads = disk_reads(&f);
    let skipped = f.status().skipped;
    let old = s(&path(
        &t,
        &["projects", "app", "node_modules", "a-quokka.txt"],
    ));
    let new = s(&path(&t, &[".hidden", "b-quokka.txt"]));
    f.changes(&[renamed(&old, &new, false)], 2);
    assert_eq!(disk_reads(&f), reads);
    assert_eq!(f.status().skipped, skipped + 1);
}

#[test]
fn a_rename_of_a_file_out_of_a_skipped_folder_reads_the_disk_once() {
    let (data, t) = tree("cr-rename-out");
    let f = start(&data, &[&t], None);
    f.scan();
    let new = path(&t, &["Documents", "moved-quokka.txt"]);
    touch(&new);
    let old = s(&path(
        &t,
        &["projects", "app", "node_modules", "moved-quokka.txt"],
    ));
    let reads = disk_reads(&f);
    f.changes(&[renamed(&old, &s(&new), false)], 2);
    assert_eq!(disk_reads(&f), reads + 1, "one stat of the new path");
    assert_eq!(f.titles("quokka"), ["moved-quokka.txt"]);
}

#[test]
fn a_rescan_dir_below_a_skipped_folder_reads_no_disk() {
    let (data, t) = tree("cr-rescan");
    let f = start(&data, &[&t], None);
    f.scan();
    let reads = disk_reads(&f);
    let skipped = f.status().skipped;
    let inside = path(&t, &["projects", "app", "node_modules", "pkg"]);
    std::fs::create_dir_all(&inside).unwrap();
    let hidden = t.join(".hidden").join("inner");
    std::fs::create_dir_all(&hidden).unwrap();
    f.changes(&[rescan_dir(&s(&inside)), rescan_dir(&s(&hidden))], 2);
    assert_eq!(disk_reads(&f), reads);
    assert_eq!(f.status().skipped, skipped + 2);
}

#[test]
fn the_leaf_rule_still_follows_the_disk() {
    let (data, t) = tree("cr-leaf");
    let f = start(&data, &[&t], None);
    f.scan();
    // A file may carry a skip name; only a folder of that name is never entered.
    let file = path(&t, &["Documents", "node_modules"]);
    touch(&file);
    let folder = path(&t, &["projects", "flash", "node_modules"]);
    std::fs::create_dir_all(&folder).unwrap();
    let entries = f.status().entries;
    f.changes(&[created(&s(&file), true), created(&s(&folder), false)], 2);
    let rows = f.files("node_modules");
    assert_eq!(
        rows.iter().map(|r| r.subtitle.clone()).collect::<Vec<_>>(),
        [s(&t.join("Documents"))],
        "{rows:?}"
    );
    assert_eq!(f.status().entries, entries + 1);
}

#[test]
fn renamed_file_updates_mtime_for_downloads_and_recent_files() {
    use std::fs::OpenOptions;
    use std::time::{Duration, UNIX_EPOCH};

    use crate::clock::CoreClock;
    use crate::core::{Core, CoreConfig};
    use crate::test_support::start::T0;

    let data = root("cr-rename-mtime-data");
    let home = root("cr-rename-mtime-home");
    let downloads = home.join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();

    let older_time = UNIX_EPOCH + Duration::from_secs(1_700_000_001);
    let mid_time = older_time + Duration::from_secs(101);
    let newer_time = older_time + Duration::from_secs(203);

    let part_path = downloads.join("report.pdf.crdownload");
    let existing_path = downloads.join("existing.pdf");
    std::fs::write(&part_path, b"partial").unwrap();
    OpenOptions::new()
        .write(true)
        .open(&part_path)
        .unwrap()
        .set_modified(older_time)
        .unwrap();
    std::fs::write(&existing_path, b"existing").unwrap();
    OpenOptions::new()
        .write(true)
        .open(&existing_path)
        .unwrap()
        .set_modified(mid_time)
        .unwrap();

    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("config.toml"), config_text(&[&home])).unwrap();
    let (events, rx) = sink();
    let core = Core::new(CoreConfig {
        data_dir: data,
        events: Some(events),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        home_dir: Some(home),
        small_wins: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let f = Fixture { core, rx };
    f.scan();

    let initial_downloads: Vec<String> = f
        .search_in("", Scope::Downloads, 1)
        .2
        .into_iter()
        .map(|row| row.title)
        .collect();
    assert_eq!(initial_downloads, ["existing.pdf", "report.pdf.crdownload"]);

    // Completing a browser download renames the temp file and advances its modification time.
    let final_path = downloads.join("report.pdf");
    std::fs::rename(&part_path, &final_path).unwrap();
    OpenOptions::new()
        .write(true)
        .open(&final_path)
        .unwrap()
        .set_modified(newer_time)
        .unwrap();
    f.changes(&[renamed(&s(&part_path), &s(&final_path), false)], 1);

    let after_downloads: Vec<String> = f
        .search_in("", Scope::Downloads, 1)
        .2
        .into_iter()
        .map(|row| row.title)
        .collect();
    assert_eq!(after_downloads, ["report.pdf", "existing.pdf"]);

    let after_recent: Vec<String> = f
        .search_in("", Scope::RecentFiles, 1)
        .2
        .into_iter()
        .map(|row| row.title)
        .collect();
    assert_eq!(after_recent, ["report.pdf", "existing.pdf"]);
}
