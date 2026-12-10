//! Clipboard shutdown, WAL cleanup, missing-plugin errors and same-millisecond use stamps.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::capture::hash_of;
use super::super::test_support::{T0, fixture, id_of, start_in, temp_dir, text_item};
use super::super::{ClipClear, ClipKind, hex};
use crate::abi::{Pick, Scope};
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::test_support::records::kind;

#[test]
fn a_queued_copy_survives_free_and_a_late_copy_is_refused() {
    let dir = temp_dir("shutdown");
    let clock = Arc::new(CoreClock::fixed(T0));
    let (core, _rx) = start_in(&dir, &clock);
    core.clipboard_changed(&text_item("queued at free"))
        .unwrap();
    let started = Instant::now();
    core.shutdown();
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(
        kind(core.clipboard_changed(&text_item("late"))),
        Err(ErrorKind::Cancelled)
    );
    assert_eq!(
        kind(core.clip_get(&hex(&[1; 32]))),
        Err(ErrorKind::Cancelled)
    );
    drop(core);
    let (core, _rx) = start_in(&dir, &clock);
    let id = hex(&hash_of(ClipKind::Text, "queued at free", &[], &[]));
    assert_eq!(core.clip_get(&id).unwrap().text, "queued at free");
}

#[test]
fn a_freed_core_leaves_no_wal_behind() {
    let f = fixture("shutdown-wal");
    f.copy_text("wal check");
    f.flush();
    // Both clipboard readers have read, so each holds the WAL open.
    assert_eq!(
        f.core.clip_get(&id_of("wal check")).unwrap().text,
        "wal check"
    );
    let (_, second) = f.clip_blocks("wal check");
    assert_eq!(second.rows.len(), 1);
    f.core.shutdown();
    let db = flash_store::DB_FILE;
    for suffix in ["-wal", "-shm"] {
        let path = crate::db_dir(&f.dir).join(format!("{db}{suffix}"));
        assert!(!path.exists(), "{} is left", path.display());
    }
    assert_eq!(
        kind(f.core.clip_get(&id_of("wal check"))),
        Err(ErrorKind::Cancelled)
    );
}

#[test]
fn a_registry_without_the_plugin_says_not_found() {
    let dir = temp_dir("no-plugin");
    let core = Core::with_plugins(
        CoreConfig {
            data_dir: dir,
            ..CoreConfig::default()
        },
        Vec::new(),
    )
    .unwrap();
    assert_eq!(
        kind(core.clipboard_changed(&text_item("x"))),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        kind(core.clip_clear(ClipClear::All)),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn a_same_millisecond_paste_leads_in_ram_on_disk_and_after_a_restart() {
    // Three pairs, so the mirror's hash tie-break and the disk's id tie-break disagree in at least
    // one of them on a shared stamp.
    for (older, newer) in [
        ("a", "newer copy text"),
        ("alpha one", "alpha two"),
        ("alpha two", "alpha one"),
    ] {
        let f = fixture("same-ms-paste");
        f.copy_text(older);
        f.tick();
        f.core.clipboard_changed(&text_item(newer)).unwrap();
        let n = f.search(older, Scope::Clipboard, 0);
        let block = f.block(n);
        // The fake clock still reads `t`: the paste shares the newer copy's millisecond.
        f.core
            .activate(n, block.block_no, 0, Pick::Primary)
            .unwrap();
        f.flush();
        let before = f.browse();
        let restarted = f.restart();
        assert_eq!(
            before,
            [older, newer],
            "before restart ({older:?}, {newer:?})"
        );
        assert_eq!(
            restarted.browse(),
            [older, newer],
            "after restart ({older:?}, {newer:?})"
        );
        // The clock still reads `t`, behind the paste's stamp on disk: a copy after the restart
        // must still lead.
        restarted
            .core
            .clipboard_changed(&text_item("third"))
            .unwrap();
        restarted.flush();
        assert_eq!(
            restarted.browse(),
            ["third", older, newer],
            "{older:?}, {newer:?}"
        );
        let again = restarted.restart();
        assert_eq!(
            again.browse(),
            ["third", older, newer],
            "{older:?}, {newer:?}"
        );
    }
}
