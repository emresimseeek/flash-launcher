//! Base, overlay and view through the public API.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

#[path = "support/mod.rs"]
#[expect(dead_code, reason = "the disk writer is for the walk tests")]
mod support;

use std::path::PathBuf;
use std::sync::Arc;

use flash_index::{Base, Builder, DIR, IndexError, IndexView, Op, Overlay, base_path};
use flash_search::KeySource;

fn dir(name: &str) -> PathBuf {
    flash_testkit::held("flash-index-tests", name)
}

/// /r with docs/{a.txt, Çağrı.txt, sub/{deep.md}} and apps/{z.app}.
fn small() -> Builder {
    let mut b = Builder::new(&["/r".to_owned()]);
    let docs = b.add(0, "docs", DIR).unwrap();
    b.add(docs, "a.txt", 0).unwrap();
    b.add(docs, "Çağrı.txt", 0).unwrap();
    let sub = b.add(docs, "sub", DIR).unwrap();
    b.add(sub, "deep.md", 0).unwrap();
    let apps = b.add(0, "apps", DIR).unwrap();
    b.add(apps, "z.app", flash_index::PACKAGE).unwrap();
    b
}

/// A path under the root "/r" as the index writes it: the root as given, then the OS separator.
fn under_r(rest: &str) -> String {
    let sep = std::path::MAIN_SEPARATOR_STR;
    format!("/r{sep}{}", rest.replace('/', sep))
}

fn open_built(name: &str, b: Builder) -> (PathBuf, Arc<Base>) {
    let d = dir(name);
    b.finish(7, 42, 3).write_atomic(&d).unwrap();
    let base = Base::open(&base_path(&d)).unwrap();
    (d, Arc::new(base))
}

#[test]
fn open_round_trip() {
    let (_d, base) = open_built("round-trip", small());
    assert_eq!(base.len(), 8);
    assert_eq!(base.roots(), 1);
    assert_eq!(
        (base.generation(), base.cursor(), base.settings_hash()),
        (3, 42, 7)
    );
    let view = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
    let id = view.resolve(&under_r("docs/sub/deep.md")).unwrap();
    let mut path = String::new();
    assert!(view.path_into(id, &mut path));
    assert_eq!(path, under_r("docs/sub/deep.md"));
    assert_eq!(
        view.folded(view.resolve(&under_r("docs/Çağrı.txt")).unwrap()),
        Some("cagri.txt")
    );
    assert_eq!(view.resolve(&under_r("docs/nope")), None);
    assert_eq!(
        view.resolve(&format!("/rx{}docs", std::path::MAIN_SEPARATOR_STR)),
        None,
        "a root matches at a separator only"
    );
    assert_eq!(view.resolve("/r"), Some(0));
    assert_eq!(view.live_count(), 7);
}

#[test]
fn lookup_finds_every_entry_of_a_10k_tree() {
    let tree = support::tree(10_000);
    let (_d, base) = open_built("lookup-10k", support::builder(&tree));
    assert_eq!(base.len(), 10_000);
    let view = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
    for i in 0..tree.entries.len() {
        let path = support::path_of(&tree, i, support::ROOT);
        let id = view.resolve(&path).unwrap_or_else(|| panic!("{path}"));
        assert_eq!(view.name(id), tree.entries[i].name);
    }
    for id in 1..base.len() {
        assert_eq!(base.lookup(base.parent(id), base.name(id)), Some(id));
        assert!(base.parent(id) < id, "parent < id");
    }
}

fn write_raw(d: &std::path::Path, bytes: &[u8]) -> PathBuf {
    let p = base_path(d);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn damaged_files_are_corrupt_or_format() {
    let d = dir("damaged");
    let good = small().finish(1, 2, 3);
    let bytes = good.bytes().to_vec();
    let check = |mutate: &dyn Fn(&mut Vec<u8>), want_format: bool, label: &str| {
        let mut b = bytes.clone();
        mutate(&mut b);
        let err = Base::open(&write_raw(&d, &b))
            .err()
            .unwrap_or_else(|| panic!("{label}: opened"));
        match err {
            IndexError::Format { .. } => assert!(want_format, "{label}: {err:?}"),
            IndexError::Corrupt { .. } => assert!(!want_format, "{label}: {err:?}"),
            other => panic!("{label}: {other:?}"),
        }
    };
    check(&|b| b[20] ^= 0x40, false, "flipped header byte");
    check(&|b| b.truncate(b.len() - 5), false, "truncated");
    check(&|b| b.truncate(50), false, "shorter than a header");
    check(&|b| b[8] = 2, true, "another version");
    check(&|b| b[8] = 0, true, "version 0");
    check(
        &|b| {
            // names_len past the end, with a fresh checksum so only the bounds check catches it.
            let len = u64::from_le_bytes(b[64..72].try_into().unwrap()) + 1000;
            b[64..72].copy_from_slice(&len.to_le_bytes());
            reseal(b);
        },
        false,
        "section out of bounds",
    );
    check(
        &|b| {
            let names_off =
                usize::try_from(u64::from_le_bytes(b[56..64].try_into().unwrap())).unwrap();
            b[names_off + 2] = 0xff;
        },
        false,
        "invalid UTF-8 in the arena",
    );
    assert!(Base::open(&write_raw(&d, &bytes)).is_ok());
}

fn reseal(b: &mut [u8]) {
    let sum = flash_index::hash::hash(&b[..88]);
    b[88..96].copy_from_slice(&sum.to_le_bytes());
}

#[test]
fn a_record_past_the_arena_reads_empty() {
    let d = dir("past-arena");
    let mut bytes = small().finish(1, 2, 3).bytes().to_vec();
    // Record 2's name offset (bytes 0..4 of the record) far past the arena.
    let at = 96 + 12 * 2;
    bytes[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let base = Base::open(&write_raw(&d, &bytes)).unwrap();
    assert_eq!(base.name(2), "");
    assert_eq!(base.folded(2), None);
    assert_eq!(base.name(999), "");
    let view = IndexView::new(Arc::new(base), Arc::new(Overlay::new(8)));
    let mut out = String::new();
    assert!(view.path_into(2, &mut out));
    assert_eq!(
        out,
        format!("/r{}", std::path::MAIN_SEPARATOR),
        "the root and an empty name"
    );
}

#[test]
fn random_mutations_never_panic() {
    let d = dir("fuzz");
    let bytes = small().finish(1, 2, 3).bytes().to_vec();
    let mut rng = support::SplitMix64::new(99);
    for round in 0..1000 {
        let mut b = bytes.clone();
        for _ in 0..=rng.below(4) {
            let at = rng.below(b.len());
            b[at] = u8::try_from(rng.below(256)).unwrap();
        }
        if round % 3 == 0 {
            reseal(&mut b);
        }
        let p = d.join(format!("fuzz-{}.idx", round % 7));
        std::fs::write(&p, &b).unwrap();
        let Ok(base) = Base::open(&p) else {
            continue;
        };
        let base = Arc::new(base);
        let view = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
        let mut out = String::new();
        for id in 0..base.len() + 2 {
            let _ = (
                base.name(id),
                base.folded(id),
                base.parent(id),
                base.flags(id),
            );
            let _ = (
                view.is_alive(id),
                view.depth(id),
                view.path_into(id, &mut out),
            );
            let _ = base.lookup(base.parent(id), base.name(id));
        }
        let _ = view.resolve("/r/docs/sub/deep.md");
        let segments: [&str; 0] = [];
        let keys = view.keys(&segments);
        for i in 0..u32::try_from(keys.len_keys()).unwrap() {
            let _ = (
                keys.key(i),
                keys.word_starts(i),
                keys.title_len(i),
                keys.admits(i),
            );
        }
    }
}

fn view_of(base: &Arc<Base>, overlay: Overlay) -> IndexView {
    IndexView::new(Arc::clone(base), Arc::new(overlay))
}

#[test]
fn overlay_ops_change_what_the_view_resolves() {
    let (_d, base) = open_built("overlay", small());
    let empty = Overlay::new(base.len());
    let docs = view_of(&base, empty.clone())
        .resolve(&under_r("docs"))
        .unwrap();
    let sub = view_of(&base, empty.clone())
        .resolve(&under_r("docs/sub"))
        .unwrap();
    let deep = view_of(&base, empty.clone())
        .resolve(&under_r("docs/sub/deep.md"))
        .unwrap();
    // Add under a base folder, then under the added one.
    let mut o = empty.clone();
    let new_dir = o.apply_op(&Op::Add {
        parent: docs,
        name: "new".to_owned(),
        flags: DIR,
    });
    let new_file = o.apply_op(&Op::Add {
        parent: new_dir,
        name: "Müzik.mp3".to_owned(),
        flags: 0,
    });
    let v = view_of(&base, o.clone());
    assert_eq!(v.resolve(&under_r("docs/new/Müzik.mp3")), Some(new_file));
    assert_eq!(v.folded(new_file), Some("muzik.mp3"));
    // Killing a folder hides every descendant; reviving it shows them again.
    let killed = o.apply(&[Op::Kill { id: sub }]);
    let v = view_of(&base, killed.clone());
    assert!(!v.is_alive(sub) && !v.is_alive(deep));
    assert_eq!(v.resolve(&under_r("docs/sub/deep.md")), None);
    assert_eq!(
        v.locate(&under_r("docs/sub")),
        Some(sub),
        "a dead entry stays at its place"
    );
    let revived = killed.apply(&[Op::Revive {
        id: sub,
        flags: DIR,
    }]);
    assert!(view_of(&base, revived).is_alive(deep));
    // Moving a folder moves every descendant's path.
    let moved = o.apply(&[Op::Move {
        id: sub,
        parent: new_dir,
        name: "renamed".to_owned(),
    }]);
    let v = view_of(&base, moved.clone());
    let mut path = String::new();
    assert!(v.path_into(deep, &mut path));
    assert_eq!(path, under_r("docs/new/renamed/deep.md"));
    assert_eq!(v.resolve(&under_r("docs/new/renamed/deep.md")), Some(deep));
    assert_eq!(
        v.resolve(&under_r("docs/sub/deep.md")),
        None,
        "the old place is empty"
    );
    assert_eq!(v.locate(&under_r("docs/sub")), None);
    // Kill and move an added entry too.
    let gone = moved.apply(&[Op::Kill { id: new_file }]);
    assert_eq!(
        view_of(&base, gone).resolve(&under_r("docs/new/Müzik.mp3")),
        None
    );
    let renamed = moved.apply(&[Op::Move {
        id: new_file,
        parent: docs,
        name: "x.mp3".to_owned(),
    }]);
    let v = view_of(&base, renamed);
    assert_eq!(v.resolve(&under_r("docs/x.mp3")), Some(new_file));
    assert_eq!(v.resolve(&under_r("docs/new/Müzik.mp3")), None);
}

#[test]
fn a_move_into_its_own_child_ends_as_dead() {
    let (_d, base) = open_built("cycle", small());
    let v0 = view_of(&base, Overlay::new(base.len()));
    let docs = v0.resolve("/r/docs").unwrap();
    let sub = v0.resolve("/r/docs/sub").unwrap();
    let cyc = Overlay::new(base.len()).apply(&[Op::Move {
        id: docs,
        parent: sub,
        name: "docs".to_owned(),
    }]);
    let v = view_of(&base, cyc);
    assert!(!v.is_alive(docs) && !v.is_alive(sub));
    assert_eq!(v.depth(sub), None);
    let mut out = String::new();
    assert!(!v.path_into(sub, &mut out));
}

#[test]
fn an_ascii_name_the_fold_changes_keeps_its_own_folded_copy() {
    // `Café.md` sorts first, so a builder that reuses its scratch would hand its fold on.
    let mut b = Builder::new(&["/r".to_owned()]);
    b.add(0, "Café.md", 0).unwrap();
    b.add(0, "double  space.txt", 0).unwrap();
    b.add(0, " padded.txt", 0).unwrap();
    let (_d, base) = open_built("ascii-fold", b);
    let view = view_of(&base, Overlay::new(base.len()));
    let id = |p: &str| view.resolve(p).unwrap();
    assert_eq!(view.folded(id("/r/Café.md")), Some("cafe.md"));
    assert_eq!(
        view.folded(id("/r/double  space.txt")),
        Some("double space.txt")
    );
    assert_eq!(view.folded(id("/r/ padded.txt")), Some("padded.txt"));
    let mut o = Overlay::new(base.len());
    let added = o.apply_op(&Op::Add {
        parent: 0,
        name: "two  gaps.md".to_owned(),
        flags: 0,
    });
    let v = view_of(&base, o);
    assert_eq!(v.folded(added), Some("two gaps.md"));
    let segments: [&str; 0] = [];
    let keys = v.keys(&segments);
    assert_eq!(keys.key(added), "two gaps.md");
    assert_eq!(keys.key(id("/r/double  space.txt")), "double space.txt");
}

/// Two roots: /r as in `small`, and /s with keep/{one.txt, two/{three.md}} and z.txt.
fn two_roots() -> Builder {
    let mut b = Builder::new(&["/r".to_owned(), "/s".to_owned()]);
    let docs = b.add(0, "docs", DIR).unwrap();
    b.add(docs, "a.txt", 0).unwrap();
    let sub = b.add(docs, "sub", DIR).unwrap();
    b.add(sub, "deep.md", 0).unwrap();
    let keep = b.add(1, "keep", DIR).unwrap();
    b.add(keep, "one.txt", 0).unwrap();
    let two = b.add(keep, "two", DIR).unwrap();
    b.add(two, "three.md", 0).unwrap();
    b.add(1, "z.txt", 0).unwrap();
    b
}

// The plain answer: walk up to a root, as `alive` does.
fn below_masked(v: &IndexView, id: u32, mask: u64) -> bool {
    let mut at = id;
    for _ in 0..=flash_index::MAX_DEPTH {
        if v.is_root(at) {
            return at < 64 && mask >> at & 1 == 1;
        }
        at = v.parent(at);
        if at == flash_index::NO_PARENT {
            return false;
        }
    }
    false
}

fn check_hidden(v: &IndexView, mask: u64) {
    let set = v.hidden_ids(mask);
    assert_eq!(set.len(), v.len());
    let mut live = 0;
    for id in 0..v.len() {
        let want = below_masked(v, id, mask);
        assert_eq!(set.contains(id), want, "id {id} mask {mask:b}");
        if want && !v.is_root(id) && v.is_alive(id) {
            live += 1;
        }
    }
    assert_eq!(set.hidden_live(), live, "mask {mask:b}");
    assert!(!set.contains(v.len()), "an id past the set is not hidden");
}

#[test]
fn hidden_ids_cover_every_id_below_a_masked_root() {
    let (_d, base) = open_built("hidden-ids", two_roots());
    let plain = view_of(&base, Overlay::new(base.len()));
    for mask in [0b10, 0b01, 0b11] {
        check_hidden(&plain, mask);
    }
    assert_eq!(
        plain.hidden_ids(0b10).hidden_live(),
        5,
        "keep, one, two, three, z"
    );
    // Adds, a kill, a move across the roots and a move into the hidden root.
    let keep = plain.resolve("/s/keep").unwrap();
    let two = plain.resolve("/s/keep/two").unwrap();
    let sub = plain.resolve("/r/docs/sub").unwrap();
    let a = plain.resolve("/r/docs/a.txt").unwrap();
    let o = Overlay::new(base.len()).apply(&[
        Op::Add {
            parent: keep,
            name: "added".to_owned(),
            flags: DIR,
        },
        Op::Add {
            parent: base.len(),
            name: "deeper.txt".to_owned(),
            flags: 0,
        },
        Op::Move {
            id: two,
            parent: 0,
            name: "two".to_owned(),
        },
        Op::Move {
            id: sub,
            parent: keep,
            name: "sub".to_owned(),
        },
        Op::Kill { id: a },
    ]);
    let v = view_of(&base, o);
    for mask in [0b10, 0b01, 0b11] {
        check_hidden(&v, mask);
    }
    let set = v.hidden_ids(0b10);
    assert!(set.contains(v.resolve("/s/keep/added/deeper.txt").unwrap()));
    assert!(set.contains(v.resolve("/s/keep/sub/deep.md").unwrap()));
    assert!(!set.contains(v.resolve("/r/two/three.md").unwrap()));
}

#[test]
fn a_mask_that_names_no_root_hides_nothing() {
    let (_d, base) = open_built("hidden-none", two_roots());
    let v = view_of(&base, Overlay::new(base.len()));
    for mask in [0, 0b100, 1 << 63] {
        let set = v.hidden_ids(mask);
        assert!((0..v.len()).all(|id| !set.contains(id)), "{mask:b}");
        assert_eq!(set.hidden_live(), 0);
    }
}

#[test]
fn hiding_refuses_exactly_the_set() {
    let (_d, base) = open_built("hiding", two_roots());
    for overlay in [
        Overlay::new(base.len()),
        Overlay::new(base.len()).apply(&[Op::Add {
            parent: 1,
            name: "late.txt".to_owned(),
            flags: 0,
        }]),
    ] {
        let v = view_of(&base, overlay);
        let set = v.hidden_ids(0b10);
        let plain = v.keys(&[]);
        let same = v.keys(&[]).hiding(None);
        let hiding = v.keys(&[]).hiding(Some(&set));
        for id in 0..v.len() {
            assert_eq!(same.admits(id), plain.admits(id), "no set changes nothing");
            assert_eq!(
                hiding.admits(id),
                plain.admits(id) && !set.contains(id),
                "{id}"
            );
        }
        assert!(!hiding.admits(v.resolve("/s/keep/one.txt").unwrap()));
        assert!(hiding.admits(v.resolve("/r/docs/a.txt").unwrap()));
    }
}

/// The two-root base with `/s/z.txt` killed and a package added under `/s`.
fn graft_source(name: &str) -> IndexView {
    let (_d, base) = open_built(name, two_roots());
    let killed = view_of(&base, Overlay::new(base.len()))
        .resolve("/s/z.txt")
        .unwrap();
    view_of(
        &base,
        Overlay::new(base.len()).apply(&[
            Op::Kill { id: killed },
            Op::Add {
                parent: 1,
                name: "pkg.app".to_owned(),
                flags: flash_index::PACKAGE,
            },
        ]),
    )
}

#[test]
fn a_graft_copies_a_root_subtree_with_names_and_flags() {
    let v = graft_source("graft");
    // The new base names the roots in another order: they are matched by path, not id.
    let mut b = Builder::new(&["/s".to_owned(), "/r".to_owned()]);
    b.add(1, "fresh.txt", 0).unwrap();
    v.graft(&mut b, &[(1, 0)], &|| false).unwrap();
    let (_out_dir, grafted) = open_built("graft-out", b);
    let g = view_of(&grafted, Overlay::new(grafted.len()));
    for (path, flags) in [
        ("/s/keep", DIR),
        ("/s/keep/one.txt", 0),
        ("/s/keep/two", DIR),
        ("/s/keep/two/three.md", 0),
        ("/s/pkg.app", flash_index::PACKAGE),
        ("/r/fresh.txt", 0),
    ] {
        let id = g.resolve(path).unwrap_or_else(|| panic!("{path}"));
        assert_eq!(g.flags(id) & (DIR | flash_index::PACKAGE), flags, "{path}");
    }
    assert_eq!(g.resolve("/s/z.txt"), None, "a dead entry is not kept");
    assert_eq!(g.resolve("/r/docs"), None, "only the grafted root");
    assert_eq!(g.live_count(), 6);
}

#[test]
fn a_cancel_stops_a_graft() {
    let v = graft_source("graft-cancel");
    let mut c = Builder::new(&["/s".to_owned()]);
    assert_eq!(v.graft(&mut c, &[(1, 0)], &|| true), None);
}
