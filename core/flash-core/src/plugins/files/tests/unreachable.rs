use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_index::{RootLook, RootState};

use super::super::indexer::{EXPIRE_AFTER_SECS, SECS_PER_DAY};
use super::super::test_support::*;
use super::super::{IndexState, index_dir};
use crate::abi::{Pick, Scope};
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink, HeldLock};
use crate::error::ErrorKind;

#[test]
fn a_scan_keeps_an_unreachable_root_hidden() {
    let (f, v, _data, _a, b) = two_scanned("unreach-scan");
    let deep = path(&b, &["inner", "b-deep.md"]);
    let key = format!("files:{}", s(&deep));
    f.core.alias_add(&key, "bdeepq").unwrap();
    f.core.hotkey_set(&key, "cmd+shift+KeyB").unwrap();
    assert_eq!(
        root_titles(&f, "bdeepq"),
        ["b-deep.md"],
        "the alias works first"
    );
    let dangling = f.core.dangling_shortcuts().unwrap();
    assert!(!unreachable_flag(&f));
    assert_eq!(states(&f), [RootState::Read, RootState::Read]);
    v.set(&b, PULLED);
    f.scan();
    let st = f.status();
    assert_eq!(st.entries, A_ENTRIES, "{st:?}");
    assert!(unreachable_flag(&f));
    assert_eq!(states(&f), [RootState::Read, RootState::Unreachable]);
    assert!(id_of(&f, &deep).is_some(), "the rows are kept in the base");
    assert_eq!(f.titles("quokka"), ["quokka-a.txt"]);
    assert_eq!(f.titles("b-deep"), Vec::<String>::new());
    assert_eq!(
        f.titles("inner/deep"),
        Vec::<String>::new(),
        "nor a '/' query"
    );
    assert!(!root_titles(&f, "quokka").contains(&"quokka-b.txt".to_owned()));
    assert!(!root_titles(&f, "bdeepq").contains(&"b-deep.md".to_owned()));
    assert_eq!(
        f.core.hotkey_fired("cmd+shift+KeyB").map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        f.core.dangling_shortcuts().unwrap(),
        dangling,
        "not dangling"
    );
    assert_eq!(f.titles("a-notes"), ["a-notes.md"], "A is untouched");
}

#[test]
fn a_root_rescan_of_an_unreachable_root_keeps_it() {
    let (f, v, _data, _a, b) = two_scanned("unreach-rescan");
    let generation_before = base_generation(&f);
    let posted = posted_count(&f);
    v.set(&b, PULLED);
    look_at(&f, &b, 9);
    let st = f.status();
    assert_eq!(st.cursor, 9, "the cursor moves");
    assert_eq!(st.entries, A_ENTRIES);
    assert!(
        shared_of(&f).view.load().index.overlay().is_empty(),
        "no ops"
    );
    assert_eq!(base_generation(&f), generation_before, "no scan ran");
    assert_eq!(posted_count(&f), posted + 1, "one progress");
    assert_eq!(states(&f)[1], RootState::Unreachable);
    assert!(id_of(&f, &b.join("quokka-b.txt")).is_some());
}

#[test]
fn a_root_whose_folder_is_gone_is_emptied() {
    // The real probe: a folder deleted from the boot volume is never taken for a pulled stick.
    let (data, a, b) = two("gone-real");
    let file = a.parent().unwrap().join("plain.txt");
    touch(&file);
    let f = start(&data, &[&a, &b, &file], None);
    f.scan();
    assert_eq!(
        states(&f),
        [RootState::Read, RootState::Read, RootState::Missing],
        "a file root lists nothing"
    );
    std::fs::remove_dir_all(&b).unwrap();
    f.scan();
    assert_eq!(states(&f)[1], RootState::Missing);
    assert_eq!(f.status().entries, A_ENTRIES);
    assert_eq!(f.titles("quokka"), ["quokka-a.txt"]);
    assert!(!unreachable_flag(&f));
    // The same through a root's RESCAN_DIR.
    touch(&b.join("quokka-b.txt"));
    look_at(&f, &b, 3);
    assert_eq!(states(&f)[1], RootState::Read);
    assert_eq!(f.status().entries, A_ENTRIES + 1);
    std::fs::remove_dir_all(&b).unwrap();
    look_at(&f, &b, 4);
    assert_eq!(states(&f)[1], RootState::Missing);
    assert_eq!(f.status().entries, A_ENTRIES);
    assert!(!unreachable_flag(&f));
}

#[test]
fn a_returning_root_merges_in_one_walk() {
    let (f, v, _data, _a, b) = two_scanned("unreach-return");
    // quokka-a.txt would come first; a use of quokka-b.txt puts it ahead.
    let (q, blk, rows) = f.search_in("quokka", Scope::Files, 1);
    let at = rows.iter().position(|r| r.title == "quokka-b.txt").unwrap();
    f.core
        .activate(q, blk, u32::try_from(at).unwrap(), Pick::Primary)
        .unwrap();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(f.titles("quokka")[0], "quokka-b.txt");
    let kept = id_of(&f, &b.join("quokka-b.txt")).unwrap();
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    assert_eq!(f.titles("quokka"), ["quokka-a.txt"]);
    // Changed while away.
    touch(&b.join("new-quokka.txt"));
    std::fs::remove_file(path(&b, &["inner", "b-deep.md"])).unwrap();
    std::fs::rename(b.join("rename-me.txt"), b.join("renamed.txt")).unwrap();
    let generation_before = base_generation(&f);
    v.set(&b, THERE);
    look_at(&f, &b, 3);
    assert_eq!(
        id_of(&f, &b.join("quokka-b.txt")),
        Some(kept),
        "an untouched file keeps its id"
    );
    assert_eq!(f.titles("renamed"), ["renamed.txt"]);
    assert_eq!(f.titles("rename-me"), Vec::<String>::new());
    assert_eq!(f.titles("b-deep"), Vec::<String>::new());
    assert_eq!(f.titles("new-quokka"), ["new-quokka.txt"]);
    assert_eq!(base_generation(&f), generation_before, "no scan ran");
    assert_eq!(states(&f)[1], RootState::Read);
    assert!(!unreachable_flag(&f));
    assert_eq!(f.titles("quokka")[0], "quokka-b.txt", "ranked as before");
    assert_eq!(f.status().entries, A_ENTRIES + B_ENTRIES);
}

#[test]
fn changes_under_an_unreachable_root_read_no_disk() {
    let (f, v, _data, a, b) = two_scanned("unreach-changes");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    let reads = disk_reads(&f);
    let skipped = f.status().skipped;
    let entries = f.status().entries;
    let inside = s(&b.join("x-quokka.txt"));
    let old_b = s(&b.join("quokka-b.txt"));
    let in_a = s(&a.join("moved.txt"));
    let a_file = s(&a.join("quokka-a.txt"));
    let inner = s(&b.join("inner"));
    f.changes(
        &[
            created(&inside, false),
            removed(&old_b),
            renamed(&old_b, &in_a, false),
            renamed(&a_file, &inside, false),
            rescan_dir(&inner),
        ],
        3,
    );
    assert_eq!(disk_reads(&f), reads);
    assert_eq!(f.status().skipped, skipped + 5);
    assert_eq!(f.status().entries, entries);
    assert_eq!(f.titles("quokka"), ["quokka-a.txt"]);
    assert!(id_of(&f, &b.join("quokka-b.txt")).is_some());
}

#[test]
fn marks_survive_a_restart_without_a_probe() {
    let (f, v, data, a, b) = two_scanned("unreach-restart");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    drop(f);
    let f = start(&data, &[&a, &b], None);
    let events = f.barrier();
    assert_eq!(probes(&f), 0, "no probe at load");
    let first = events
        .iter()
        .find_map(|e| match e {
            Seen::Progress(st) if st.state == IndexState::Ready => Some(*st),
            _ => None,
        })
        .expect("a progress after load");
    assert!(
        first.flags & super::super::INDEX_FLAG_UNREACHABLE != 0,
        "{first:?}"
    );
    assert_eq!(first.entries, A_ENTRIES);
    assert_eq!(f.titles("quokka"), ["quokka-a.txt"]);
    assert_eq!(states(&f), [RootState::Read, RootState::Unreachable]);
}

#[test]
fn a_damaged_roots_file_is_ignored() {
    let (f, v, data, a, b) = two_scanned("unreach-damaged");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    drop(f);
    std::fs::write(
        flash_index::roots::roots_path(&index_dir(&data)),
        b"FLRT\x07",
    )
    .unwrap();
    let f = start(&data, &[&a, &b], None);
    let events = f.barrier();
    assert!(
        !events.iter().any(|e| matches!(e, Seen::Error)),
        "{events:?}"
    );
    assert_eq!(f.titles("quokka").len(), 2, "B is visible again");
    assert_eq!(states(&f), [RootState::Unread, RootState::Unread]);
    let v = volumes(&f);
    v.set(&b, PULLED);
    look_at(&f, &b, 3);
    let back = roots_file(&data).expect("the file was replaced");
    assert!(
        back.iter()
            .any(|r| r.path == s(&b) && r.state == RootState::Unreachable)
    );
}

#[test]
fn compaction_keeps_the_hidden_rows() {
    let (f, v, _data, a, b) = two_scanned("unreach-compact");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    shared_of(&f)
        .compact_at
        .store(1, std::sync::atomic::Ordering::Release);
    let generation_before = base_generation(&f);
    let late = a.join("late.txt");
    touch(&late);
    f.changes(&[created(&s(&late), false)], 3);
    assert_eq!(base_generation(&f), generation_before + 1, "compacted");
    assert!(
        id_of(&f, &path(&b, &["inner", "b-deep.md"])).is_some(),
        "kept"
    );
    assert_eq!(f.titles("b-deep"), Vec::<String>::new(), "and hidden");
    assert_eq!(f.status().entries, A_ENTRIES + 1);
    v.set(&b, THERE);
    look_at(&f, &b, 4);
    assert_eq!(f.titles("b-deep"), ["b-deep.md"]);
}

#[test]
fn an_empty_mount_folder_reads_unreachable() {
    let (f, v, _data, _a, b) = two_scanned("unreach-mount");
    std::fs::remove_dir_all(&b).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    // A mount folder left behind: there, empty, and no longer a volume's top.
    v.set(
        &b,
        Vol {
            look: RootLook::Folder,
            top: false,
        },
    );
    look_at(&f, &b, 2);
    assert_eq!(states(&f)[1], RootState::Unreachable);
    assert!(id_of(&f, &b.join("quokka-b.txt")).is_some(), "rows kept");
    touch(&b.join("only.txt"));
    look_at(&f, &b, 3);
    assert_eq!(
        states(&f)[1],
        RootState::Read,
        "a folder with entries is read"
    );
    assert_eq!(f.titles("only"), ["only.txt"]);
    assert_eq!(f.status().entries, A_ENTRIES + 1);
}

#[test]
fn an_unreadable_root_off_a_mounted_volume_is_kept() {
    let (f, v, _data, _a, b) = two_scanned("unreach-unreadable-off");
    let skipped = f.status().skipped;
    v.set(
        &b,
        Vol {
            look: RootLook::Unreadable,
            top: false,
        },
    );
    look_at(&f, &b, 2);
    assert_eq!(states(&f)[1], RootState::Unreachable);
    assert!(id_of(&f, &b.join("quokka-b.txt")).is_some());
    assert_eq!(
        f.status().skipped,
        skipped + 1,
        "the failed look counts as a walk's would"
    );
}

#[test]
fn an_unreadable_root_on_a_mounted_volume_is_emptied() {
    let (f, v, _data, _a, b) = two_scanned("unreach-unreadable-on");
    v.set(
        &b,
        Vol {
            look: RootLook::Unreadable,
            top: true,
        },
    );
    // The walk reads the real folder; without it the root empties as a failing root does today.
    std::fs::remove_dir_all(&b).unwrap();
    look_at(&f, &b, 2);
    assert_eq!(states(&f)[1], RootState::Missing);
    assert_eq!(f.status().entries, A_ENTRIES);
    assert!(!unreachable_flag(&f));
}

#[test]
fn blocking_an_unreachable_root_drops_it() {
    let (f, v, _data, _a, b) = two_scanned("unreach-blocked");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    assert!(unreachable_flag(&f));
    block(&f, &[s(&b)]);
    assert_eq!(states(&f), [RootState::Read, RootState::Blocked]);
    assert!(!unreachable_flag(&f));
    let view = shared_of(&f).view.load_full();
    let id = view.index.locate(&s(&b.join("quokka-b.txt"))).unwrap();
    assert!(!view.index.is_alive(id), "the rows are gone");
    let calls = probes(&f);
    look_at(&f, &b, 3);
    f.scan();
    assert_eq!(probes(&f), calls + 1, "only A is probed while B is blocked");
    assert_eq!(states(&f), [RootState::Read, RootState::Blocked]);
}

#[test]
fn a_root_without_a_record_uses_its_lexical_anchor() {
    for (top, kept) in [(false, true), (true, false)] {
        let (data, a, b) = two(if top { "lexical-top" } else { "lexical-off" });
        let f = start(&data, &[&a, &b], None);
        f.scan();
        drop(f);
        // An index from before the roots file existed.
        std::fs::remove_file(flash_index::roots::roots_path(&index_dir(&data))).unwrap();
        let f = start(&data, &[&a, &b], None);
        f.core.flush(FLUSH).unwrap();
        let v = volumes(&f);
        v.set(
            &b,
            Vol {
                look: RootLook::Gone,
                top,
            },
        );
        if !kept {
            // The walk follows the real disk, where a folder gone from a mounted volume is gone.
            std::fs::remove_dir_all(&b).unwrap();
        }
        f.scan();
        let want = if kept {
            RootState::Unreachable
        } else {
            RootState::Missing
        };
        assert_eq!(states(&f)[1], want, "top={top}");
        assert_eq!(
            id_of(&f, &b.join("quokka-b.txt")).is_some(),
            kept,
            "top={top}"
        );
        assert_eq!(f.status().entries, A_ENTRIES);
    }
}

#[test]
fn a_removed_root_loses_its_state() {
    let (f, v, data, a, b) = two_scanned("unreach-removed");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    let quoted = format!("[{:?}]", s(&a));
    f.core.setting_set("files.roots", &quoted).unwrap();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(states(&f), [RootState::Read], "the list follows at once");
    f.scan();
    let back = roots_file(&data).unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].path, s(&a));
    assert!(!unreachable_flag(&f));
}

#[test]
fn a_batch_sees_a_root_state_set_earlier_in_it() {
    let (f, v, _data, _a, b) = two_scanned("unreach-batch");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    // Back, then a new file: the Created is applied.
    v.set(&b, THERE);
    let new = b.join("new-quokka.txt");
    touch(&new);
    f.changes(&[rescan_dir(&s(&b)), created(&s(&new), false)], 3);
    assert_eq!(f.titles("new-quokka"), ["new-quokka.txt"]);
    // Gone, then a Created below: it reads no disk.
    v.set(&b, PULLED);
    let reads = disk_reads(&f);
    let x = s(&b.join("x.txt"));
    f.changes(&[rescan_dir(&s(&b)), created(&x, false)], 4);
    assert_eq!(disk_reads(&f), reads);
    // Back, a new file, gone again in one batch: the mask ends as it began, but the new id lies
    // past the old set, so the set is rebuilt, the id hidden and left out of `entries`.
    let later = b.join("later-quokka.txt");
    touch(&later);
    let builds = hidden_builds(&f);
    v.queue(&b, &[THERE, PULLED]);
    let root_b = s(&b);
    f.changes(
        &[
            rescan_dir(&root_b),
            created(&s(&later), false),
            rescan_dir(&root_b),
        ],
        5,
    );
    assert_eq!(hidden_builds(&f), builds + 1, "the set was rebuilt");
    assert!(id_of(&f, &later).is_some());
    assert_eq!(f.titles("later-quokka"), Vec::<String>::new());
    assert_eq!(f.status().entries, A_ENTRIES);
}

#[test]
fn entries_stays_exact_while_a_root_is_hidden() {
    let (f, v, _data, a, b) = two_scanned("unreach-entries");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    let builds = hidden_builds(&f);
    let one = a.join("one.txt");
    let two = a.join("two.txt");
    touch(&one);
    touch(&two);
    f.changes(&[created(&s(&one), false), created(&s(&two), false)], 3);
    assert_eq!(f.status().entries, A_ENTRIES + 2);
    std::fs::remove_file(&one).unwrap();
    f.changes(&[removed(&s(&one))], 4);
    assert_eq!(f.status().entries, A_ENTRIES + 1);
    assert_eq!(hidden_builds(&f), builds, "batches under A reuse the set");
    // A folder blocked inside the hidden root kills ids there: the set is rebuilt and the
    // hidden count falls, which shows when B returns.
    block(&f, &[s(&b.join("inner"))]);
    assert_eq!(hidden_builds(&f), builds + 1);
    assert_eq!(f.status().entries, A_ENTRIES + 1);
    v.set(&b, THERE);
    look_at(&f, &b, 5);
    assert_eq!(
        f.status().entries,
        A_ENTRIES + 1 + B_ENTRIES - 1,
        "b-deep.md is blocked"
    );
}

#[test]
fn index_roots_expand_home_and_follow_a_settings_change() {
    let base = root("index-roots");
    let data = base.join("data");
    let home = base.join("home");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("config.toml"), "[files]\nroots = [\"~/x\"]\n").unwrap();
    // The callback asks for the list on SETTINGS_CHANGED("files"), as an app does.
    let me: Arc<std::sync::OnceLock<std::sync::Weak<Core>>> = Arc::default();
    let (seen_tx, seen_rx) = mpsc::channel::<Vec<String>>();
    let seen_tx = Mutex::new(seen_tx);
    let hook = Arc::clone(&me);
    let events: EventSink = Arc::new(move |event: Event| {
        if let Event::SettingsChanged(section) = event
            && section == "files"
            && let Some(core) = hook.get().and_then(std::sync::Weak::upgrade)
        {
            let paths = core
                .index_roots()
                .unwrap()
                .into_iter()
                .map(|r| r.path)
                .collect();
            let _ = seen_tx.lock().unwrap().send(paths);
        }
    });
    let core = Arc::new(
        Core::new(CoreConfig {
            data_dir: data.clone(),
            events: Some(events),
            clock: Some(Arc::new(CoreClock::fixed(crate::test_support::start::T0))),
            home_dir: Some(home.clone()),
            ..CoreConfig::default()
        })
        .unwrap(),
    );
    let _ = me.set(Arc::downgrade(&core));
    let want = s(&home.join("x"));
    let listed = core.index_roots().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, want);
    assert_eq!(listed[0].state, RootState::Unread);
    let other = s(&base.join("other"));
    core.setting_set("files.roots", &format!("[{other:?}]"))
        .unwrap();
    assert_eq!(
        seen_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        [other]
    );
    // No home: a `~` root is dropped before it can reach the list.
    let mut table = crate::settings::Table::new();
    table.insert(
        "roots".to_owned(),
        crate::settings::Value::Array(vec![crate::settings::Value::String("~/x".to_owned())]),
    );
    let settings = super::super::FilesSettings::from_table(&table, None);
    assert_eq!(settings.roots, Vec::<String>::new());
    assert_eq!(settings.homeless, 1);
}

#[test]
fn an_unreachable_root_drops_its_rows_after_30_days() {
    let (f, _v, data, _a, b) = pulled_at_t0("expire-drop");
    assert_eq!(stamp_of(&data, &b), T0_SECS);
    let quokka_b = b.join("quokka-b.txt");
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS - 1);
    f.changes(&[], 3);
    let view = shared_of(&f).view.load_full();
    let id = view
        .index
        .resolve(&s(&quokka_b))
        .expect("kept a second before");
    assert!(view.hidden.as_ref().unwrap().contains(id));
    let before = f.status();
    let dangling = f.core.dangling_shortcuts().unwrap();
    let builds = hidden_builds(&f);
    let posted = posted_count(&f);
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS);
    f.changes(&[], 4);
    let events = f.barrier();
    assert_eq!(states(&f), [RootState::Read, RootState::Expired]);
    assert!(unreachable_flag(&f), "the volume is still absent");
    assert_eq!(id_of(&f, &quokka_b), None, "dropped");
    let after = f.status();
    assert_eq!(
        (after.entries, after.skipped),
        (before.entries, before.skipped)
    );
    assert_eq!(hidden_builds(&f), builds + 1, "the set was rebuilt");
    assert_eq!(posted_count(&f), posted + 1, "one progress");
    assert_eq!(f.titles("a-notes"), ["a-notes.md"], "A is untouched");
    let snap = f.core.ranking_snapshot();
    assert!(
        snap.frecency_of("files")
            .unwrap()
            .contains_key(s(&quokka_b).as_str()),
        "frecency is untouched"
    );
    let now = f.core.dangling_shortcuts().unwrap();
    assert_eq!(now.aliases, dangling.aliases + 1, "the alias dangles now");
    assert_eq!(
        dangling_events(&events),
        [now],
        "one notice with the new counts"
    );
    assert_eq!(stamp_of(&data, &b), T0_SECS, "the stamp is kept");
}

#[test]
fn a_second_absent_look_keeps_the_stamp() {
    let (f, _v, data, _a, b) = pulled_at_t0("expire-second");
    set_clock(&f, T0_SECS + 10 * SECS_PER_DAY);
    look_at(&f, &b, 3);
    assert_eq!(stamp_of(&data, &b), T0_SECS);
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS - 1);
    f.changes(&[], 4);
    assert_eq!(states(&f)[1], RootState::Unreachable);
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS);
    f.changes(&[], 5);
    assert_eq!(states(&f)[1], RootState::Expired);
}

#[test]
fn the_30_days_survive_a_restart() {
    let (f, _v, data, a, b) = pulled_at_t0("expire-restart");
    drop(f);
    let f = start(&data, &[&a, &b], None);
    set_clock(&f, T0_SECS + 31 * SECS_PER_DAY);
    f.core.flush(FLUSH).unwrap();
    assert_eq!(probes(&f), 0);
    assert_eq!(states(&f)[1], RootState::Unreachable, "no drop at load");
    assert!(id_of(&f, &b.join("quokka-b.txt")).is_some());
    assert_eq!(f.titles("quokka"), ["quokka-a.txt"], "hidden");
    f.changes(&[], 3);
    assert_eq!(
        states(&f)[1],
        RootState::Expired,
        "the first batch drops it"
    );
    assert_eq!(id_of(&f, &b.join("quokka-b.txt")), None);
}

#[test]
fn a_look_that_finds_the_root_restarts_the_count() {
    for missing in [false, true] {
        let name = if missing {
            "expire-restart-missing"
        } else {
            "expire-restart-present"
        };
        let (f, v, data, _a, b) = pulled_at_t0(name);
        set_clock(&f, T0_SECS + 20 * SECS_PER_DAY);
        if missing {
            // Gone from a mounted volume: emptied, and the stamp is cleared too.
            v.set(
                &b,
                Vol {
                    look: RootLook::Gone,
                    top: true,
                },
            );
            std::fs::rename(&b, b.with_extension("away")).unwrap();
            look_at(&f, &b, 3);
            assert_eq!(states(&f)[1], RootState::Missing);
            std::fs::rename(b.with_extension("away"), &b).unwrap();
        } else {
            v.set(&b, THERE);
            look_at(&f, &b, 3);
            assert_eq!(states(&f)[1], RootState::Read);
        }
        assert_eq!(stamp_of(&data, &b), 0);
        set_clock(&f, T0_SECS + 25 * SECS_PER_DAY);
        v.set(&b, PULLED);
        look_at(&f, &b, 4);
        assert_eq!(stamp_of(&data, &b), T0_SECS + 25 * SECS_PER_DAY);
        set_clock(&f, T0_SECS + 55 * SECS_PER_DAY - 1);
        f.changes(&[], 5);
        assert_eq!(states(&f)[1], RootState::Unreachable, "missing={missing}");
        set_clock(&f, T0_SECS + 55 * SECS_PER_DAY);
        f.changes(&[], 6);
        assert_eq!(states(&f)[1], RootState::Expired, "missing={missing}");
    }
}

#[test]
fn a_clock_set_back_never_drops_early() {
    let (f, _v, data, _a, b) = pulled_at_t0("expire-back");
    set_clock(&f, T0_SECS - SECS_PER_DAY);
    f.changes(&[], 3);
    assert_eq!(states(&f)[1], RootState::Unreachable);
    assert_eq!(
        stamp_of(&data, &b),
        T0_SECS - SECS_PER_DAY,
        "the count restarts"
    );
    set_clock(&f, T0_SECS + 29 * SECS_PER_DAY - 1);
    f.changes(&[], 4);
    assert_eq!(states(&f)[1], RootState::Unreachable);
    set_clock(&f, T0_SECS + 29 * SECS_PER_DAY);
    f.changes(&[], 5);
    assert_eq!(states(&f)[1], RootState::Expired);
}

#[test]
fn a_zero_stamp_on_an_unreachable_record_restarts_the_count() {
    let (f, _v, data, a, b) = pulled_at_t0("expire-zero");
    drop(f);
    set_stamp(&data, &b, 0);
    let f = start(&data, &[&a, &b], None);
    set_clock(&f, T0_SECS + 40 * SECS_PER_DAY);
    f.changes(&[], 3);
    assert_eq!(states(&f)[1], RootState::Unreachable, "nothing dropped");
    assert_eq!(stamp_of(&data, &b), T0_SECS + 40 * SECS_PER_DAY);
}

#[test]
fn a_full_scan_does_not_graft_an_expired_root() {
    let (f, _v, _data, _a, b) = pulled_at_t0("expire-scan");
    let skipped = f.status().skipped;
    let dangling = f.core.dangling_shortcuts().unwrap();
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS);
    let _ = f.barrier();
    f.scan();
    let events = f.barrier();
    assert_eq!(states(&f)[1], RootState::Expired);
    assert_eq!(id_of(&f, &b.join("quokka-b.txt")), None, "not grafted");
    assert_eq!(
        f.status().skipped,
        skipped + 1,
        "B's failed look counts once"
    );
    assert_eq!(
        f.core.dangling_shortcuts().unwrap().aliases,
        dangling.aliases + 1
    );
    assert_eq!(dangling_events(&events).len(), 1, "{events:?}");
}

#[test]
fn a_zero_or_future_stamp_is_grafted_at_a_scan() {
    for since in [0, T0_SECS + 100 * SECS_PER_DAY] {
        let (f, _v, data, a, b) = pulled_at_t0(if since == 0 {
            "expire-graft-zero"
        } else {
            "expire-graft-future"
        });
        drop(f);
        set_stamp(&data, &b, since);
        let f = start(&data, &[&a, &b], None);
        let v = volumes(&f);
        v.set(&b, PULLED);
        set_clock(&f, T0_SECS + 40 * SECS_PER_DAY);
        f.scan();
        assert_eq!(states(&f)[1], RootState::Unreachable, "since={since}");
        assert!(id_of(&f, &b.join("quokka-b.txt")).is_some(), "kept");
        assert_eq!(f.titles("quokka"), ["quokka-a.txt"], "hidden");
        assert_eq!(
            stamp_of(&data, &b),
            T0_SECS + 40 * SECS_PER_DAY,
            "the stamp became now"
        );
    }
}

#[test]
fn an_expired_root_comes_back_in_one_walk() {
    let (f, v, _data, _a, b) = pulled_at_t0("expire-back-walk");
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS);
    f.changes(&[], 3);
    assert_eq!(states(&f)[1], RootState::Expired);
    let dangling = f.core.dangling_shortcuts().unwrap();
    let generation_before = base_generation(&f);
    let _ = f.barrier();
    v.set(&b, THERE);
    look_at(&f, &b, 4);
    let events = f.barrier();
    assert_eq!(states(&f)[1], RootState::Read);
    assert!(!unreachable_flag(&f));
    assert_eq!(base_generation(&f), generation_before, "no full scan");
    assert_eq!(f.titles("b-deep"), ["b-deep.md"]);
    assert_eq!(
        f.titles("quokka")[0],
        "quokka-b.txt",
        "ranked as before the drop"
    );
    assert_eq!(f.status().entries, A_ENTRIES + B_ENTRIES);
    assert_eq!(
        f.core.dangling_shortcuts().unwrap().aliases,
        dangling.aliases - 1
    );
    assert_eq!(dangling_events(&events).len(), 1, "{events:?}");
}

#[test]
fn an_expired_root_stays_expired_while_absent() {
    let (f, _v, data, _a, b) = pulled_at_t0("expire-stays");
    set_clock(&f, T0_SECS + EXPIRE_AFTER_SECS);
    f.changes(&[], 3);
    assert_eq!(states(&f)[1], RootState::Expired);
    set_clock(&f, T0_SECS + 40 * SECS_PER_DAY);
    look_at(&f, &b, 4);
    assert_eq!(states(&f)[1], RootState::Expired);
    f.scan();
    assert_eq!(states(&f)[1], RootState::Expired);
    assert_eq!(stamp_of(&data, &b), T0_SECS, "the stamp is kept");
    assert!(unreachable_flag(&f));
    let reads = disk_reads(&f);
    let x = s(&b.join("x.txt"));
    f.changes(&[created(&x, false), rescan_dir(&s(&b.join("inner")))], 5);
    assert_eq!(disk_reads(&f), reads, "changes below it read no disk");
}

#[test]
fn the_root_list_takes_no_lock() {
    let (data, a, b) = two("roots-lock-free");
    let Fixture { core, rx: _rx } = start(&data, &[&a, &b], None);
    core.flush(FLUSH).unwrap();
    let core = Arc::new(core);
    for which in [
        HeldLock::SettingsFile,
        HeldLock::QuicklinksWrite,
        HeldLock::SnippetsWrite,
        HeldLock::Clipboard,
        HeldLock::Ranking,
        HeldLock::WriterHandle,
        HeldLock::SearchSlot,
        HeldLock::Workers,
    ] {
        let (tx, done) = mpsc::channel();
        core.test_while_locked(which, || {
            let reader = Arc::clone(&core);
            let tx = tx.clone();
            std::thread::spawn(move || {
                for _ in 0..100 {
                    assert_eq!(reader.index_roots().unwrap().len(), 2);
                }
                let _ = tx.send(());
            });
            assert!(
                done.recv_timeout(Duration::from_secs(5)).is_ok(),
                "the root list waited on {which:?}"
            );
        });
    }
}

#[test]
fn index_roots_before_the_load_read_unread_or_blocked() {
    let (f, v, data, a, b) = two_scanned("roots-loading");
    v.set(&b, PULLED);
    look_at(&f, &b, 2);
    drop(f);
    let blocked = a.parent().unwrap().join("C");
    let index = index_dir(&data);
    super::super::load_hold::hold(&index);
    let f = start(&data, &[&a, &b, &blocked], None);
    f.core.files_set_blocked(&[&s(&blocked)]).unwrap();
    assert_eq!(f.status().state, IndexState::Loading);
    assert_eq!(
        states(&f),
        [RootState::Unread, RootState::Unread, RootState::Blocked],
        "nothing is read before the load"
    );
    super::super::load_hold::release(&index);
    f.core.flush(FLUSH).unwrap();
    assert_eq!(
        states(&f),
        [RootState::Read, RootState::Unreachable, RootState::Blocked]
    );
}
