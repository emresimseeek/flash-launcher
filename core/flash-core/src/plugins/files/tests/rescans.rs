//! Deferred folder-rescan runs: coalesced kill passes, skipped repeat walks, and refused folders.

use std::path::Path;

use flash_index::RootState;

use super::super::FileChange;
use super::super::test_support::{
    Fixture, created, disk_reads, kill_passes, path, probes, removed, renamed, rescan_dir, root, s,
    shared_of, start, states, touch, walks_skipped,
};

#[derive(Debug, PartialEq, Eq)]
struct IndexDump {
    entries: Vec<(String, u16)>,
    roots: Vec<RootState>,
    cursor: u64,
    skipped: u64,
}

fn dump(f: &Fixture, root_path: &Path) -> IndexDump {
    let view = shared_of(f).view.load();
    let idx = &view.index;
    let prefix = s(root_path);
    let mut entries = Vec::new();
    let mut full = String::new();
    for id in idx.roots()..idx.len() {
        if idx.is_alive(id) {
            full.clear();
            let _ = idx.path_into(id, &mut full);
            let rel = full.strip_prefix(&prefix).unwrap_or(&full).to_owned();
            entries.push((rel, idx.flags(id) & flash_index::DIR));
        }
    }
    entries.sort();
    let st = f.status();
    IndexDump {
        entries,
        roots: states(f),
        cursor: st.cursor,
        skipped: st.skipped,
    }
}

fn set_refuse(f: &Fixture, name: Option<&str>) {
    *shared_of(f).refuse_dir.lock().unwrap() = name.map(str::to_owned);
}

fn build_scripted_tree(tree: &Path) {
    for rel in [
        &["a", "keep.txt"][..],
        &["a", "gone.txt"],
        &["a", "b", "deep.txt"],
        &["a", "b", "drop.txt"],
        &["a", "move-src.txt"],
        &["b", "stay.txt"],
        &["c", "old.txt"],
        &["d", "file.txt"],
    ] {
        touch(&path(tree, rel));
    }
}

fn apply_disk_mutations_for_script(tree: &Path) {
    // Disk holds still while the 20 changes apply: mutations happen up front.
    std::fs::remove_file(path(tree, &["a", "gone.txt"])).unwrap();
    std::fs::remove_file(path(tree, &["a", "b", "drop.txt"])).unwrap();
    touch(&path(tree, &["a", "b", "added.txt"]));
    touch(&path(tree, &["c", "fresh.txt"]));
    std::fs::remove_file(path(tree, &["c", "old.txt"])).unwrap();
    std::fs::rename(
        path(tree, &["a", "move-src.txt"]),
        path(tree, &["b", "move-dst.txt"]),
    )
    .unwrap();
    touch(&path(tree, &["d", "extra.txt"]));
    touch(&path(tree, &["e", "solo.txt"]));
}

fn scripted_changes(tree: &Path) -> Vec<OwnedSpec> {
    vec![
        OwnedSpec::RescanDir(s(&path(tree, &["a"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["a"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["a", "b"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["d"]))),
        OwnedSpec::Created(s(&path(tree, &["c", "fresh.txt"])), false),
        OwnedSpec::Removed(s(&path(tree, &["c", "old.txt"]))),
        OwnedSpec::Renamed(
            s(&path(tree, &["a", "move-src.txt"])),
            s(&path(tree, &["b", "move-dst.txt"])),
            false,
        ),
        OwnedSpec::RescanDir(s(&path(tree, &["b"]))),
        OwnedSpec::Created(s(&path(tree, &["e", "solo.txt"])), false),
        OwnedSpec::RescanDir(s(&path(tree, &["c"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["d"]))),
        OwnedSpec::RescanDir(s(tree)),
        OwnedSpec::Created(s(&path(tree, &["d", "extra.txt"])), false),
        OwnedSpec::Removed(s(&path(tree, &["a", "gone.txt"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["a", "b"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["a"]))),
        OwnedSpec::Created(s(&path(tree, &["a", "keep.txt"])), false),
        OwnedSpec::RescanDir(s(&path(tree, &["e"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["b"]))),
        OwnedSpec::RescanDir(s(&path(tree, &["c"]))),
    ]
}

enum OwnedSpec {
    Created(String, bool),
    Removed(String),
    Renamed(String, String, bool),
    RescanDir(String),
}

impl OwnedSpec {
    fn as_change(&self) -> FileChange<'_> {
        match self {
            OwnedSpec::Created(p, d) => created(p, *d),
            OwnedSpec::Removed(p) => removed(p),
            OwnedSpec::Renamed(old, new, d) => renamed(old, new, *d),
            OwnedSpec::RescanDir(p) => rescan_dir(p),
        }
    }
}

#[test]
fn one_batch_and_one_by_one_give_the_same_index() {
    let base = root("rescan-equivalence");
    let tree_batch = base.join("tree-batch");
    let tree_single = base.join("tree-single");
    build_scripted_tree(&tree_batch);
    build_scripted_tree(&tree_single);

    let f_batch = start(&base.join("data-batch"), &[&tree_batch], Some(1));
    f_batch.scan();
    let f_single = start(&base.join("data-single"), &[&tree_single], Some(1));
    f_single.scan();

    apply_disk_mutations_for_script(&tree_batch);
    apply_disk_mutations_for_script(&tree_single);

    let specs_batch = scripted_changes(&tree_batch);
    assert_eq!(specs_batch.len(), 20);
    let batch_refs: Vec<FileChange<'_>> = specs_batch.iter().map(OwnedSpec::as_change).collect();
    f_batch.changes(&batch_refs, 50);

    let specs_single = scripted_changes(&tree_single);
    for (i, spec) in specs_single.iter().enumerate() {
        let cursor = if i + 1 == specs_single.len() { 50 } else { 0 };
        f_single.changes(&[spec.as_change()], cursor);
    }

    assert_eq!(dump(&f_batch, &tree_batch), dump(&f_single, &tree_single));
}

#[test]
fn a_skipped_repeat_counts_read_failures_once() {
    let base = root("rescan-repeat-skipped");
    let tree_batch = base.join("tree-batch");
    let tree_single = base.join("tree-single");
    for tree in [&tree_batch, &tree_single] {
        touch(&path(tree, &["a", "b", "locked", "secret.txt"]));
    }

    let f_batch = start(&base.join("data-batch"), &[&tree_batch], Some(1));
    f_batch.scan();
    let f_single = start(&base.join("data-single"), &[&tree_single], Some(1));
    f_single.scan();

    set_refuse(&f_batch, Some("locked"));
    set_refuse(&f_single, Some("locked"));
    let skip_batch_before = f_batch.status().skipped;
    let skip_single_before = f_single.status().skipped;

    let outer_batch = s(&path(&tree_batch, &["a"]));
    let inner_batch = s(&path(&tree_batch, &["a", "b"]));
    f_batch.changes(&[rescan_dir(&outer_batch), rescan_dir(&inner_batch)], 1);

    let outer_single = s(&path(&tree_single, &["a"]));
    let inner_single = s(&path(&tree_single, &["a", "b"]));
    f_single.changes(&[rescan_dir(&outer_single)], 1);
    f_single.changes(&[rescan_dir(&inner_single)], 2);

    assert_eq!(f_batch.status().skipped - skip_batch_before, 1);
    assert_eq!(f_single.status().skipped - skip_single_before, 2);
}

#[test]
fn many_folder_rescans_cost_one_kill_pass() {
    let base = root("rescan-many-64");
    let tree = base.join("tree");
    let mut dirs = Vec::with_capacity(64);
    for i in 0..64 {
        let name = format!("dir-{i:02}");
        touch(&path(&tree, &[&name, "keep.txt"]));
        touch(&path(&tree, &[&name, "drop.txt"]));
        dirs.push(path(&tree, &[&name]));
    }
    let f = start(&base.join("data"), &[&tree], Some(1));
    f.scan();

    for dir in &dirs {
        std::fs::remove_file(dir.join("drop.txt")).unwrap();
    }
    let passes_before = kill_passes(&f);
    let paths: Vec<String> = dirs.iter().map(|d| s(d)).collect();
    let changes: Vec<FileChange<'_>> = paths.iter().map(|p| rescan_dir(p)).collect();
    f.changes(&changes, 1);

    assert_eq!(kill_passes(&f) - passes_before, 1);
    let view = shared_of(&f).view.load();
    for dir in &dirs {
        assert!(view.index.resolve(&s(&dir.join("drop.txt"))).is_none());
        assert!(view.index.resolve(&s(&dir.join("keep.txt"))).is_some());
    }
}

#[test]
fn a_repeated_rescan_dir_is_walked_once() {
    let base = root("rescan-repeat-once");
    let tree = base.join("tree");
    touch(&path(&tree, &["a", "one.txt"]));
    let f = start(&base.join("data"), &[&tree], Some(1));
    f.scan();

    let a = s(&path(&tree, &["a"]));
    let reads_before = disk_reads(&f);
    let passes_before = kill_passes(&f);
    let skipped_before = walks_skipped(&f);
    f.changes(&[rescan_dir(&a)], 1);
    let single_reads = disk_reads(&f) - reads_before;

    let reads_before = disk_reads(&f);
    let passes_after_one = kill_passes(&f);
    f.changes(&[rescan_dir(&a), rescan_dir(&a)], 2);
    assert_eq!(walks_skipped(&f) - skipped_before, 1);
    assert_eq!(kill_passes(&f) - passes_after_one, 1);
    assert_eq!(kill_passes(&f) - passes_before, 2);
    assert_eq!(disk_reads(&f) - reads_before, single_reads);
}

#[test]
fn a_change_touching_a_pending_folder_runs_the_pass_first() {
    let base = root("rescan-touch-flush");
    let tree_batch = base.join("tree-batch");
    let tree_single = base.join("tree-single");
    for tree in [&tree_batch, &tree_single] {
        touch(&path(tree, &["a", "y.txt"]));
        touch(&path(tree, &["a", "gone.txt"]));
        touch(&path(tree, &["b", "stay.txt"]));
    }

    let f_batch = start(&base.join("data-batch"), &[&tree_batch], Some(1));
    f_batch.scan();
    let f_single = start(&base.join("data-single"), &[&tree_single], Some(1));
    f_single.scan();

    for tree in [&tree_batch, &tree_single] {
        std::fs::remove_file(path(tree, &["a", "gone.txt"])).unwrap();
        std::fs::rename(path(tree, &["a", "y.txt"]), path(tree, &["b", "y.txt"])).unwrap();
    }

    let passes_before = kill_passes(&f_batch);
    let dir_batch = s(&path(&tree_batch, &["a"]));
    let src_batch = s(&path(&tree_batch, &["a", "y.txt"]));
    let dst_batch = s(&path(&tree_batch, &["b", "y.txt"]));
    f_batch.changes(
        &[
            rescan_dir(&dir_batch),
            renamed(&src_batch, &dst_batch, false),
        ],
        10,
    );

    let dir_single = s(&path(&tree_single, &["a"]));
    let src_single = s(&path(&tree_single, &["a", "y.txt"]));
    let dst_single = s(&path(&tree_single, &["b", "y.txt"]));
    f_single.changes(&[rescan_dir(&dir_single)], 0);
    f_single.changes(&[renamed(&src_single, &dst_single, false)], 10);

    assert_eq!(kill_passes(&f_batch) - passes_before, 1);
    assert_eq!(dump(&f_batch, &tree_batch), dump(&f_single, &tree_single));
}

#[test]
fn a_nested_rescan_dir_is_walked_once() {
    let base = root("rescan-nested-once");
    let tree = base.join("tree");
    touch(&path(&tree, &["a", "b", "old.txt"]));
    let f = start(&base.join("data"), &[&tree], Some(1));
    f.scan();

    touch(&path(&tree, &["a", "b", "fresh.txt"]));
    let a = s(&path(&tree, &["a"]));
    let ab = s(&path(&tree, &["a", "b"]));

    let reads_before = disk_reads(&f);
    f.changes(&[rescan_dir(&a)], 1);
    let single_reads = disk_reads(&f) - reads_before;

    let reads_before = disk_reads(&f);
    let skipped_before = walks_skipped(&f);
    f.changes(&[rescan_dir(&a), rescan_dir(&ab)], 2);
    assert_eq!(walks_skipped(&f) - skipped_before, 1);
    assert_eq!(disk_reads(&f) - reads_before, single_reads);
    assert!(
        shared_of(&f)
            .view
            .load()
            .index
            .resolve(&s(&path(&tree, &["a", "b", "fresh.txt"])))
            .is_some()
    );
}

#[test]
fn a_repeat_the_walk_did_not_see_runs_as_today() {
    let base = root("rescan-unseen-repeat");
    let tree_batch = base.join("tree-batch");
    let tree_single = base.join("tree-single");
    for tree in [&tree_batch, &tree_single] {
        touch(&path(tree, &["a", "gone", "item.txt"]));
        touch(&path(tree, &["a", "keep.txt"]));
    }

    let f_batch = start(&base.join("data-batch"), &[&tree_batch], Some(1));
    f_batch.scan();
    let f_single = start(&base.join("data-single"), &[&tree_single], Some(1));
    f_single.scan();

    for tree in [&tree_batch, &tree_single] {
        std::fs::remove_dir_all(path(tree, &["a", "gone"])).unwrap();
    }

    let reads_batch_before = disk_reads(&f_batch);
    let a_b = s(&path(&tree_batch, &["a"]));
    let gone_b = s(&path(&tree_batch, &["a", "gone"]));
    f_batch.changes(&[rescan_dir(&a_b), rescan_dir(&gone_b)], 1);
    let batch_reads = disk_reads(&f_batch) - reads_batch_before;

    let reads_single_before = disk_reads(&f_single);
    let a_s = s(&path(&tree_single, &["a"]));
    let gone_s = s(&path(&tree_single, &["a", "gone"]));
    f_single.changes(&[rescan_dir(&a_s)], 0);
    f_single.changes(&[rescan_dir(&gone_s)], 1);
    let single_reads = disk_reads(&f_single) - reads_single_before;

    assert_eq!(batch_reads, single_reads);
    assert!(
        shared_of(&f_batch)
            .view
            .load()
            .index
            .resolve(&gone_b)
            .is_none()
    );
    assert_eq!(dump(&f_batch, &tree_batch), dump(&f_single, &tree_single));
}

#[test]
fn an_ancestor_rescan_runs_the_pass_first() {
    let base = root("rescan-ancestor-flush");
    let tree_batch = base.join("tree-batch");
    let tree_single = base.join("tree-single");
    for tree in [&tree_batch, &tree_single] {
        touch(&path(tree, &["a", "b", "keep.txt"]));
        touch(&path(tree, &["a", "b", "drop.txt"]));
        touch(&path(tree, &["a", "outer.txt"]));
    }

    let f_batch = start(&base.join("data-batch"), &[&tree_batch], Some(1));
    f_batch.scan();
    let f_single = start(&base.join("data-single"), &[&tree_single], Some(1));
    f_single.scan();

    for tree in [&tree_batch, &tree_single] {
        std::fs::remove_file(path(tree, &["a", "b", "drop.txt"])).unwrap();
        std::fs::remove_file(path(tree, &["a", "outer.txt"])).unwrap();
    }

    let passes_before = kill_passes(&f_batch);
    let child_batch = s(&path(&tree_batch, &["a", "b"]));
    let parent_batch = s(&path(&tree_batch, &["a"]));
    f_batch.changes(&[rescan_dir(&child_batch), rescan_dir(&parent_batch)], 1);

    let child_single = s(&path(&tree_single, &["a", "b"]));
    let parent_single = s(&path(&tree_single, &["a"]));
    f_single.changes(&[rescan_dir(&child_single)], 0);
    f_single.changes(&[rescan_dir(&parent_single)], 1);

    assert_eq!(kill_passes(&f_batch) - passes_before, 2);
    assert_eq!(dump(&f_batch, &tree_batch), dump(&f_single, &tree_single));
}

#[test]
fn a_root_rescan_dir_is_never_skipped() {
    let base = root("rescan-root-twice");
    let tree = base.join("tree");
    touch(&path(&tree, &["a.txt"]));
    let f = start(&base.join("data"), &[&tree], Some(1));
    f.scan();

    let root_s = s(&tree);
    let probes_before = probes(&f);
    f.changes(&[rescan_dir(&root_s), rescan_dir(&root_s)], 1);
    assert_eq!(probes(&f) - probes_before, 2);
}

#[test]
fn a_skipped_rescan_dir_still_counts() {
    let base = root("rescan-skipped-counts");
    let tree = base.join("tree");
    touch(&path(&tree, &["a", "keep.txt"]));
    let f = start(&base.join("data"), &[&tree], Some(1));
    f.scan();

    let skipped_before = f.status().skipped;
    let a = s(&path(&tree, &["a"]));
    let nm = s(&path(&tree, &["a", "node_modules"]));
    f.changes(&[rescan_dir(&a), rescan_dir(&nm)], 1);
    assert_eq!(f.status().skipped - skipped_before, 1);
}

#[test]
fn a_rescan_after_the_pass_walks_again() {
    let base = root("rescan-after-flush");
    let tree = base.join("tree");
    touch(&path(&tree, &["a", "one.txt"]));
    touch(&path(&tree, &["a", "two.txt"]));
    let f = start(&base.join("data"), &[&tree], Some(1));
    f.scan();

    let a = s(&path(&tree, &["a"]));
    let two = s(&path(&tree, &["a", "two.txt"]));
    let passes_before = kill_passes(&f);
    let skipped_before = walks_skipped(&f);
    f.changes(&[rescan_dir(&a), created(&two, false), rescan_dir(&a)], 1);
    assert_eq!(kill_passes(&f) - passes_before, 2);
    assert_eq!(walks_skipped(&f) - skipped_before, 0);
}

#[test]
fn a_refused_folder_rescan_keeps_its_row() {
    let base = root("rescan-refused-folder");
    let tree_rescan = base.join("tree-rescan");
    let tree_fresh = base.join("tree-fresh");
    for tree in [&tree_rescan, &tree_fresh] {
        touch(&path(tree, &["cloud", "child.txt"]));
        touch(&path(tree, &["local.txt"]));
    }

    let f_rescan = start(&base.join("data-rescan"), &[&tree_rescan], Some(1));
    f_rescan.scan();
    set_refuse(&f_rescan, Some("cloud"));
    let skipped_before = f_rescan.status().skipped;
    let cloud_path = s(&path(&tree_rescan, &["cloud"]));
    f_rescan.changes(&[rescan_dir(&cloud_path)], 1);

    assert_eq!(f_rescan.status().skipped - skipped_before, 1);
    let view = shared_of(&f_rescan).view.load();
    assert!(view.index.resolve(&cloud_path).is_some());
    assert!(
        view.index
            .resolve(&s(&path(&tree_rescan, &["cloud", "child.txt"])))
            .is_none()
    );

    let f_fresh = start(&base.join("data-fresh"), &[&tree_fresh], Some(1));
    set_refuse(&f_fresh, Some("cloud"));
    f_fresh.scan();

    assert_eq!(
        dump(&f_rescan, &tree_rescan).entries,
        dump(&f_fresh, &tree_fresh).entries
    );
}
