//! Scenarios that need flash-core internals the bridge does not expose: an app thread racing `Core::shutdown`, a stalled writer, a database held by another
//! connection, the indexer's own knobs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use flash_search::Key;
use flash_store::rusqlite::Connection;

use crate::clock::CoreClock;
use crate::core::{Core, db_dir};
use crate::dangling::DanglingShortcuts;
use crate::error::{Error, ErrorKind};
use crate::notice::{NOTICE_CAP, Notice};
use crate::plugins::clipboard::{ClipItem, ClipKind};
use crate::plugins::files::test_support::{created, s, start, touch, tree};
use crate::plugins::files::{IndexState, MAX_CHANGE_PATH_BYTES, MAX_CHANGE_TEXT_BYTES};
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::events::{danglings, hold_search_thread, release};
use crate::test_support::records::app;
use crate::test_support::records::{apps, pair};
use crate::test_support::start::core_at;
use crate::test_support::start::{T0, config, temp_dir};
use crate::test_support::wait::barrier;
use crate::test_support::wait::wait_for;
use crate::writer::STOP_CAP;

const FLUSH: Duration = Duration::from_secs(10);

fn text_clip(text: &str) -> ClipItem<'_> {
    ClipItem {
        kind: ClipKind::Text,
        text,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "",
    }
}

#[test]
fn e2e_keys_from_app_thread_during_shutdown() {
    // Legal only at the Rust level: across the bridge, free must not race other calls.
    let dir = temp_dir("e2e-keys-shutdown");
    let core = Arc::new(Core::new(config(&dir, None, &Arc::new(CoreClock::fixed(T0)))).unwrap());
    core.snippet_add("Mail", "@@mail", "someone@example.com")
        .unwrap();
    let go = Arc::new(Barrier::new(2));
    let typing = {
        let core = Arc::clone(&core);
        let go = Arc::clone(&go);
        std::thread::spawn(move || {
            go.wait();
            let mut refused = 0_u32;
            for i in 0..200_000_u32 {
                let ch = ['@', '@', 'm', 'a', 'i', 'l'][(i % 6) as usize];
                match core.key_typed(Key::Char(ch)) {
                    Ok(_) => {}
                    Err(Error::ShuttingDown) => refused += 1,
                    Err(other) => panic!("unexpected {other:?}"),
                }
                if refused > 100 {
                    break;
                }
            }
            refused
        })
    };
    go.wait();
    let started = Instant::now();
    core.shutdown();
    assert!(started.elapsed() < STOP_CAP + Duration::from_secs(1));
    let refused = typing.join().unwrap();
    assert!(refused > 0, "keys after shutdown are refused");
    assert!(matches!(
        core.key_typed(Key::Char('a')),
        Err(Error::ShuttingDown)
    ));
    assert_eq!(
        core.flush(FLUSH).map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
}

#[test]
fn e2e_flush_timeout_with_stalled_writer() {
    // The writer stalls through WriterStats::delay_ms, which sleeps before each commit
    // (HeldLock::WriterHandle only blocks callers, never the writer thread itself).
    let dir = temp_dir("e2e-flush-stalled");
    let core = Core::new(config(&dir, None, &Arc::new(CoreClock::fixed(T0)))).unwrap();
    let stats = core.writer_stats().unwrap();
    stats.delay_ms.store(600, Ordering::Release);
    core.clipboard_changed(&text_clip("stalled write")).unwrap();
    assert_eq!(
        core.flush(Duration::from_millis(50)).map_err(|e| e.kind()),
        Err(ErrorKind::Timeout)
    );
    stats.delay_ms.store(0, Ordering::Release);
    core.flush(FLUSH).unwrap();
}

#[test]
fn e2e_shutdown_drops_work_past_cap() {
    let capture = crate::test_log::capture();
    let dir = temp_dir("e2e-shutdown-cap");
    let core = Core::new(config(&dir, None, &Arc::new(CoreClock::fixed(T0)))).unwrap();
    let stats = core.writer_stats().unwrap();
    // The next commit lasts until the cap counted from shutdown has run out, however long this
    // thread takes to get there, so the copies queued behind it are dropped. A fixed sleep raced
    // this thread: started late, the writer woke inside the cap and slept again on their commit.
    stats
        .should_hold_past_stop_cap
        .store(true, Ordering::SeqCst);
    core.clipboard_changed(&text_clip("queued past the cap 0"))
        .unwrap();
    crate::test_support::wait::wait_until("a commit to be held", || {
        stats.is_holding.load(Ordering::SeqCst)
    });
    for i in 1..4 {
        core.clipboard_changed(&text_clip(&format!("queued past the cap {i}")))
            .unwrap();
    }
    let started = Instant::now();
    core.shutdown();
    let took = started.elapsed();
    // The held commit ends at the cap; past it the writer only counts what it drops.
    assert!(
        took < STOP_CAP + Duration::from_secs(1),
        "shutdown returned after {took:?}"
    );
    assert!(stats.dropped.load(Ordering::SeqCst) >= 3);
    let lines = capture.all_lines();
    assert!(
        lines.iter().any(|l| l.contains("dropped")),
        "the dropped-work count is logged: {lines:?}"
    );
    assert!(!lines.iter().any(|l| l.contains("queued past the cap")));
}

#[test]
fn e2e_dangling_concurrent_triggers_never_go_backwards() {
    // The recount runs under the tracker mutex, so the last pair stored is the current one.
    let dir = temp_dir("e2e-dangling-race");
    let (core, rx, _gate) = core_at(&dir);
    let core = Arc::new(core);
    core.apps_sync(&apps()).unwrap();
    let _ = barrier(&core, &rx);
    let go = Arc::new(Barrier::new(2));
    let a = {
        let (core, go) = (Arc::clone(&core), Arc::clone(&go));
        std::thread::spawn(move || {
            go.wait();
            for i in 0..40 {
                let id = format!("com.flip.{}", i % 4);
                if i % 2 == 0 {
                    core.apps_changed(&[], &[id.as_str()]).unwrap();
                } else {
                    core.apps_changed(&[app(&id, "Flip")], &[]).unwrap();
                }
            }
        })
    };
    let b = {
        let (core, go) = (Arc::clone(&core), Arc::clone(&go));
        std::thread::spawn(move || {
            go.wait();
            for i in 0..20 {
                core.alias_add(&format!("apps:com.flip.{}", i % 4), &format!("fl{i}"))
                    .unwrap();
            }
        })
    };
    a.join().unwrap();
    b.join().unwrap();
    let fired = danglings(&barrier(&core, &rx));
    let pull = core.dangling_shortcuts().unwrap();
    // Aliases on com.flip.0 and .2 outlive their apps (those ids end removed), so the race must
    // have reported at least one pair past the armed zeros; an empty list is a silent recount.
    assert_ne!(pull, pair(0, 0), "the race leaves dangling aliases");
    assert_eq!(fired.last().copied(), Some(pull), "{fired:?}");
    for w in fired.windows(2) {
        assert_ne!(w[0], w[1], "an equal pair is never sent twice in a row");
    }
}

#[test]
fn e2e_dangling_survives_full_notice_queue() {
    let dir = temp_dir("e2e-dangling-flood");
    let (core, rx, gate) = core_at(&dir);
    core.apps_sync(&apps()).unwrap();
    assert_eq!(danglings(&barrier(&core, &rx)), vec![pair(0, 0)]);
    hold_search_thread(&core, &gate);
    for _ in 0..NOTICE_CAP + 5 {
        core.test_post(Notice::SettingsChanged("snippets"));
    }
    core.alias_add("apps:com.missing", "mm").unwrap();
    release(&gate);
    let events = barrier(&core, &rx);
    let at = events
        .iter()
        .position(|g| matches!(g, Got::Dangling(_)))
        .expect("the pair fired");
    assert!(events[at..].iter().all(|g| !matches!(g, Got::Settings(_))));
    assert_eq!(danglings(&events), vec![core.dangling_shortcuts().unwrap()]);
    // The same after a caught search-thread panic.
    *gate.panic_on.lock().unwrap() = Some("calculator");
    hold_search_thread(&core, &gate);
    core.test_post(Notice::SettingsChanged("calculator"));
    core.alias_add("apps:com.missing", "mm2").unwrap();
    release(&gate);
    assert_eq!(
        danglings(&barrier(&core, &rx)),
        vec![DanglingShortcuts {
            aliases: 2,
            hotkeys: 0
        }]
    );
}

#[test]
fn e2e_db_locked_by_other_connection() {
    let dir = temp_dir("e2e-db-locked");
    let (sink, rx) = channel_sink();
    let core = Core::new(config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)))).unwrap();
    core.writer_stats()
        .unwrap()
        .busy_timeout_ms
        .store(30, Ordering::Release);
    core.snippet_add("Kept", "@@kept", "x").unwrap();
    core.flush(FLUSH).unwrap();
    let other = Connection::open(db_dir(&dir).join("flash.db")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let busy = |r: Result<(), Error>| r.map_err(|e| e.kind());
    assert_eq!(
        core.snippet_add("New", "@@new", "x")
            .map(|_| ())
            .map_err(|e| e.kind()),
        Err(ErrorKind::DatabaseBusy)
    );
    assert_eq!(
        core.quicklink_add("q", "https://x/{query}")
            .map(|_| ())
            .map_err(|e| e.kind()),
        Err(ErrorKind::DatabaseBusy)
    );
    assert_eq!(busy(core.clear_learned()), Err(ErrorKind::DatabaseBusy));
    assert_eq!(
        core.clip_clear(crate::ClipClear::All)
            .map(|_| ())
            .map_err(|e| e.kind()),
        Err(ErrorKind::DatabaseBusy)
    );
    assert_eq!(core.snippets().unwrap().len(), 1, "nothing changed");
    core.clipboard_changed(&text_clip("dropped while locked"))
        .unwrap();
    let got = wait_for(&rx, |g| matches!(g, Got::Error { .. }));
    // The batch is dropped after the retries; the app hears the Busy error once (writer.rs).
    let Got::Error { kind, .. } = got else {
        unreachable!()
    };
    assert_eq!(kind, ErrorKind::DatabaseBusy);
    other.execute_batch("ROLLBACK").unwrap();
    core.snippet_add("New", "@@new", "x").unwrap();
}

#[test]
fn e2e_index_held_back_cursor() {
    // A batch cut by shutdown is dropped whole, later batches too, and no cursor past it is taken
    // (indexer.rs held_back).
    let (data, t) = tree("e2e-held-back");
    for i in 0..40 {
        touch(&t.join(format!("deep/d{i}/f.txt")));
    }
    {
        let f = start(&data, &[&t], Some(1));
        f.scan();
        f.changes(&[created(&s(&t.join("README.md")), false)], 7);
        f.core.flush(FLUSH).unwrap();
        let hold = crate::plugins::files::test_support::WalkHold::install(
            f.core.test_files().unwrap().shared(),
        );
        let deep = s(&t.join("deep"));
        let rescan = [crate::FileChange {
            kind: crate::FileChangeKind::RescanDir,
            is_dir: true,
            path: &deep,
            old_path: "",
        }];
        f.core.files_changed(&rescan, 8).unwrap();
        hold.wait_entered();
        f.core
            .files_changed(&[created(&s(&t.join("late.txt")), false)], 9)
            .unwrap();
        touch(&t.join("late.txt"));
        hold.shutdown_while_held(&f.core);
    }
    let f = start(&data, &[&t], Some(1));
    let deadline = Instant::now() + FLUSH;
    while f.status().state != IndexState::Ready {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    // The walk of `deep` needs over 4 s and shutdown comes a few ms after it is queued, and
    // walk() reports a cut once stop_walks is up even at its last folder (flash-index walk.rs),
    // so batch 8 is always cut. Accepting 9 would also accept the regression where batch 9
    // slips in before the deadline and its cursor passes the cut one.
    let cursor = f.status().cursor;
    assert_eq!(
        cursor, 7,
        "neither the cut batch's cursor (8) nor a later one (9) is taken"
    );
}

#[test]
fn e2e_index_queue_overflow() {
    // Waiting change text over the cap drops the batch, writes files.rescan and queues a
    // full rescan; after it the index is ready and the marker is gone.
    let (data, t) = tree("e2e-overflow");
    let f = start(&data, &[&t], Some(1));
    f.scan();
    let files = f.core.test_files().unwrap();
    // Hold the walk so all four 20 MB batches queue up and overflow the text cap deterministically.
    let hold = crate::plugins::files::test_support::WalkHold::install(files.shared());
    let deep = s(&t);
    let hold_change = [crate::FileChange {
        kind: crate::FileChangeKind::RescanDir,
        is_dir: true,
        path: &deep,
        old_path: "",
    }];
    f.core.files_changed(&hold_change, 1).unwrap();
    hold.wait_entered();
    // Every path is exactly at the cap whatever the checkout's depth, so one batch stays under the
    // text cap and four batches are over it waiting.
    let base = s(&t);
    let tail = "/0000.txt".len();
    let fill = MAX_CHANGE_PATH_BYTES
        .checked_sub(base.len() + tail)
        .expect("the scratch path leaves room for a file name");
    let long: Vec<String> = (0..5000)
        .map(|i| format!("{base}/{}{i:04}.txt", "x".repeat(fill)))
        .collect();
    assert!(long.iter().all(|p| p.len() == MAX_CHANGE_PATH_BYTES));
    let batch_text = long.len() * MAX_CHANGE_PATH_BYTES;
    assert!(batch_text <= MAX_CHANGE_TEXT_BYTES && 4 * batch_text > MAX_CHANGE_TEXT_BYTES);
    let batch: Vec<crate::FileChange<'_>> = long.iter().map(|p| created(p, false)).collect();
    for c in 2..6 {
        f.core.files_changed(&batch, c).unwrap();
    }
    // Checked while the walk still holds the queue: the same end state follows without a cap.
    let marker = crate::plugins::files::index_dir(&data).join("files.rescan");
    assert!(
        f.status().skipped >= 5000,
        "a whole batch was dropped: {:?}",
        f.status()
    );
    assert!(marker.exists(), "the owed rescan is on disk");
    crate::plugins::files::test_support::WalkHold::clear(files.shared());
    hold.open();
    f.core.flush(Duration::from_secs(60)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let st = f.status();
        let marker = crate::plugins::files::index_dir(&data).join("files.rescan");
        if st.state == IndexState::Ready && !marker.exists() {
            break;
        }
        assert!(Instant::now() < deadline, "{st:?}");
        std::thread::yield_now();
    }
}

#[test]
fn e2e_index_compaction_then_restart() {
    let (data, t) = tree("e2e-compact");
    let (entries, cursor) = {
        let f = start(&data, &[&t], None);
        f.scan();
        f.core
            .test_files()
            .unwrap()
            .shared()
            .compact_at
            .store(2, Ordering::Release);
        for i in 0..6 {
            let p = t.join(format!("added-{i}.txt"));
            touch(&p);
            f.changes(&[created(&s(&p), false)], 10 + i);
        }
        f.core.flush(FLUSH).unwrap();
        let st = f.status();
        (st.entries, st.cursor)
    };
    let f = start(&data, &[&t], None);
    let deadline = Instant::now() + FLUSH;
    while f.status().state != IndexState::Ready {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!((f.status().entries, f.status().cursor), (entries, cursor));
    assert_eq!(f.titles("added-5")[0], "added-5.txt");
}

#[test]
fn e2e_scan_replaced_by_newer() {
    // The walk is held through WalkHold, so the second request always finds the first running.
    let (data, t) = tree("e2e-replaced");
    for i in 0..8 {
        touch(&t.join(format!("slow/d{i}/f.txt")));
    }
    let f = start(&data, &[&t], Some(1));
    f.core.flush(FLUSH).unwrap();
    let _ = f.progress_up_to_barrier();
    let files = f.core.test_files().unwrap();
    let hold = crate::plugins::files::test_support::WalkHold::install(files.shared());
    f.core.index_scan().unwrap();
    hold.wait_entered();
    touch(&t.join("newest.txt"));
    crate::plugins::files::test_support::WalkHold::clear(files.shared());
    f.core.index_scan().unwrap();
    hold.open();
    f.core.flush(Duration::from_secs(30)).unwrap();
    let events = f.progress_up_to_barrier();
    let readies = events
        .iter()
        .filter(|st| st.state == IndexState::Ready)
        .count();
    assert_eq!(readies, 1, "{events:?}");
    assert_eq!(f.titles("newest")[0], "newest.txt");
}

#[test]
fn e2e_scan_io_error() {
    // No hook injects a walk error; making the new base unwritable takes the same scan_failed path.
    // Unix: a read-only index folder. Windows ignores the read-only attribute on folders, so a
    // folder sitting where the temporary base file goes makes its creation fail.
    let (data, t) = tree("e2e-scan-io");
    let f = start(&data, &[&t], None);
    f.scan();
    let index = crate::plugins::files::index_dir(&data);
    #[cfg(unix)]
    let restore = {
        use std::os::unix::fs::PermissionsExt;
        let before = std::fs::metadata(&index).unwrap().permissions();
        std::fs::set_permissions(&index, std::fs::Permissions::from_mode(0o555)).unwrap();
        move || std::fs::set_permissions(&index, before).unwrap()
    };
    #[cfg(not(unix))]
    let restore = {
        let blocker = index.join(flash_index::build::TEMP_FILE);
        std::fs::create_dir(&blocker).unwrap();
        move || std::fs::remove_dir(&blocker).unwrap()
    };
    touch(&t.join("after.txt"));
    f.core.index_scan().unwrap();
    let result = f.core.flush(FLUSH);
    restore();
    result.unwrap();
    assert_eq!(
        f.status().state,
        IndexState::Ready,
        "the previous state is restored"
    );
    // A successful scan ends the same way; only the error and the old index prove the failure.
    assert!(f.wait_error(FLUSH), "the scan's IO error is reported");
    assert!(
        f.titles("after").is_empty(),
        "the failed scan's base was never published"
    );
}

#[test]
fn e2e_clip_size_limits() {
    // flash.h flash_clipboard_changed: a PNG over 50 MiB is still OK but not stored.
    let dir = temp_dir("e2e-clip-size");
    let (sink, rx) = channel_sink();
    let core = Core::new(config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)))).unwrap();
    let mut png = vec![0_u8; 50 * 1024 * 1024 + 1];
    png[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Image,
        text: "",
        html: &[],
        rtf: &[],
        png: &png,
        paths: &[],
        source_app: "",
    })
    .unwrap();
    core.flush(FLUSH).unwrap();
    let n = core
        .search(&SearchRequest {
            text: "",
            scope: crate::abi::Scope::Clipboard,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let got = wait_for(
        &rx,
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == n),
    );
    let Got::Results { titles, .. } = got else {
        unreachable!()
    };
    assert!(titles.is_empty(), "{titles:?}");
    let _ = AtomicBool::new(false);
}
