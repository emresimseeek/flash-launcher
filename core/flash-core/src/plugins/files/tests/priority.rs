use std::sync::Arc;

use flash_index::base_path;

use super::super::test_support::*;
use super::super::{IndexState, index_dir};

#[test]
fn walk_threads_run_at_utility_by_default() {
    let (data, t) = tree("qos-default");
    let f = start(&data, &[&t], None);
    let seen = recorded_scan(&f);
    assert!(
        seen.iter().any(|s| !s.is_helper),
        "the scan thread walks too"
    );
    for s in &seen {
        if cfg!(target_os = "macos") {
            assert_eq!(s.class, flash_index::qos::QOS_CLASS_UTILITY, "{s:?}");
        } else {
            assert_eq!(s.class, 0, "{s:?}");
        }
    }
}

#[test]
fn low_priority_runs_one_background_thread() {
    let (data, t) = tree("qos-low");
    for i in 0..20 {
        touch(&t.join(format!("many/d{i}/f.txt")));
    }
    let f = start(&data, &[&t], None);
    let files = shared_of(&f);
    // Helpers exist whatever the core count, and yielding before each folder gives them a chance
    // to contend, so the check below has helpers to refuse.
    files
        .walk_threads
        .store(4, std::sync::atomic::Ordering::Release);
    *crate::sync::lock(&files.walk_hook) = Some(flash_index::TestHook(Arc::new(|_| {
        std::thread::yield_now();
    })));
    f.core
        .set_index_priority(crate::IndexPriority::Low)
        .unwrap();
    let seen = recorded_scan(&f);
    assert_ne!(seen.len(), 0);
    // The thread count follows the priority on every OS: only the scan thread reads folders.
    assert!(seen.iter().all(|s| !s.is_helper), "{seen:?}");
    if cfg!(target_os = "macos") {
        assert!(
            seen.iter()
                .all(|s| s.class == flash_index::qos::QOS_CLASS_BACKGROUND),
            "{seen:?}"
        );
    }
    assert_eq!(f.status().state, IndexState::Ready);
}

#[test]
fn walk_threads_turn_off_dataless_materialization() {
    let (data, t) = tree("qos-dataless");
    let f = start(&data, &[&t], None);
    let seen = recorded_scan(&f);
    assert_ne!(seen.len(), 0);
    for s in &seen {
        if cfg!(target_os = "macos") {
            assert_eq!(s.dataless, flash_index::qos::DATALESS_OFF, "{s:?}");
        } else {
            assert_eq!(s.dataless, -1, "{s:?}");
        }
    }
}

#[test]
fn a_refused_dataless_folder_counts_as_skipped() {
    let (data, t) = tree("qos-refused");
    let f = start(&data, &[&t], None);
    refuse(&f, "archive");
    f.scan();
    assert_eq!(f.status().skipped, 1);
    assert_eq!(f.titles("archive"), ["archive"], "the folder stays a row");
    assert_eq!(f.titles("budget-2025-draft"), Vec::<String>::new());
}

#[test]
fn priority_change_applies_mid_scan() {
    let (data, t) = tree("qos-mid-scan");
    for i in 0..20 {
        touch(&t.join(format!("slow/d{i}/f.txt")));
    }
    let f = start(&data, &[&t], None);
    f.core.flush(FLUSH).unwrap();
    let files = shared_of(&f);
    files
        .walk_threads
        .store(4, std::sync::atomic::Ordering::Release);
    // The walk is held where the test chooses: the first folder a helper takes goes through, and
    // every other folder waits at the gate until the priority has changed, so the switch lands
    // after a helper read and before most of the tree, on any machine.
    let gate = Arc::new(WalkGate::default());
    let hook = Arc::clone(&gate);
    *files.walk_hook.lock().unwrap() = Some(flash_index::TestHook(Arc::new(move |helper| {
        hook.pass(helper);
    })));
    files.pace.record(true);
    f.core.index_scan().unwrap();
    gate.wait_held();
    f.core
        .set_index_priority(crate::IndexPriority::Low)
        .unwrap();
    gate.open();
    f.core.flush(FLUSH).unwrap();
    files.pace.record(false);
    let seen = files.pace.seen();
    assert!(
        seen.iter().any(|s| s.is_helper),
        "a helper read before the switch"
    );
    let tail = &seen[seen.len().saturating_sub(5)..];
    assert!(
        tail.iter().all(|s| !s.is_helper),
        "one thread at the end: {seen:?}"
    );
    if cfg!(target_os = "macos") {
        assert!(
            seen.iter()
                .any(|s| s.class == flash_index::qos::QOS_CLASS_UTILITY)
        );
        assert!(
            tail.iter()
                .all(|s| s.class == flash_index::qos::QOS_CLASS_BACKGROUND),
            "{seen:?}"
        );
    }
    assert_eq!(f.status().state, IndexState::Ready);
}

#[test]
fn low_priority_scan_produces_the_same_base() {
    let base = root("qos-same-base");
    let t = base.join("tree");
    for i in 0..30 {
        touch(&t.join(format!("d{}/e{}/f{i}.txt", i % 5, i % 3)));
    }
    let mut bytes = Vec::new();
    for low in [false, true] {
        let data = base.join(format!("data-{low}"));
        let f = start(&data, &[&t], None);
        if low {
            f.core
                .set_index_priority(crate::IndexPriority::Low)
                .unwrap();
        }
        f.scan();
        drop(f);
        bytes.push(std::fs::read(base_path(&index_dir(&data))).unwrap());
    }
    assert!(
        bytes[0] == bytes[1],
        "the base does not depend on the priority"
    );
}

#[test]
fn indexer_thread_runs_at_utility() {
    let (data, t) = tree("qos-indexer");
    let f = start(&data, &[&t], None);
    // A flush walks nothing, so the class it leaves is the one the indexer set for itself.
    f.core.flush(FLUSH).unwrap();
    let files = shared_of(&f);
    let class = || {
        files
            .indexer_class
            .load(std::sync::atomic::Ordering::Acquire)
    };
    if cfg!(target_os = "macos") {
        assert_eq!(class(), flash_index::qos::QOS_CLASS_UTILITY);
    } else {
        assert_eq!(class(), 0);
    }
    f.core
        .set_index_priority(crate::IndexPriority::Low)
        .unwrap();
    f.core.flush(FLUSH).unwrap();
    if cfg!(target_os = "macos") {
        assert_eq!(class(), flash_index::qos::QOS_CLASS_BACKGROUND);
    } else {
        assert_eq!(class(), 0);
    }
}
