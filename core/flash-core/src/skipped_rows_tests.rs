//! Unreadable database rows through a real core: the start-up report,
//! the run-time warn and the heal on a repeat copy.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use crate::abi::Scope;
use crate::core::Core;
use crate::error::ErrorKind;
use crate::plugins::clipboard::{ClipItem, ClipKind};
use crate::search::SearchRequest;
use crate::test_support::events::Got;
use crate::test_support::records::{db_reader, db_writer};
use crate::test_support::start::{T0, core_at as gated_core_at, temp_dir};
use crate::test_support::wait::{EVENT_WAIT, FLUSH_WAIT};

fn core_at(dir: &Path) -> (Core, Receiver<Got>) {
    let (core, rx, _gate) = gated_core_at(dir);
    (core, rx)
}

fn tamper(dir: &Path, sql: &str) {
    db_writer(dir).execute_batch(sql).unwrap();
}

fn copy(core: &Core, text: &str) {
    // A distinct time per copy, so browse order is the copy order.
    static TICK: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
    let tick = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    core.test_set_clock(T0 + tick * 1000).unwrap();
    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "com.example.editor",
    })
    .unwrap();
}

/// Every event until the block of one clipboard browse, and that block's titles.
fn browse(core: &Core, rx: &Receiver<Got>) -> (Vec<Got>, Vec<String>) {
    core.flush(FLUSH_WAIT).unwrap();
    let n = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Clipboard,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    let mut seen = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Results {
                query_no, titles, ..
            }) if query_no == n => return (seen, titles),
            Ok(g) => seen.push(g),
            Err(e) => panic!("no block: {e}"),
        }
    }
}

fn hex_of_clip(dir: &Path, id: i64) -> String {
    let hash: Vec<u8> = db_reader(dir)
        .query_row("SELECT hash FROM clip WHERE id = ?1", [id], |r| r.get(0))
        .unwrap();
    hash.iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[test]
fn start_up_reports_skipped_rows_once_with_counts_only() {
    let dir = temp_dir("skipped-report");
    let (core, rx) = core_at(&dir);
    core.snippet_add("Mail", "@@mail", "someone@example.com")
        .unwrap();
    core.snippet_add("Sign", "@@sig", "Regards").unwrap();
    for t in ["alpha", "beta", "gamma"] {
        copy(&core, t);
    }
    let _ = browse(&core, &rx);
    drop(core);
    tamper(
        &dir,
        "UPDATE snippet SET text = CAST(x'ff' AS TEXT) WHERE id = 2; \
         UPDATE clip SET text = CAST(x'ff' AS TEXT) WHERE id = 1;",
    );
    let (core, rx) = core_at(&dir);
    let (events, titles) = browse(&core, &rx);
    let errors: Vec<&Got> = events
        .iter()
        .filter(|g| matches!(g, Got::Error { .. }))
        .collect();
    assert_eq!(errors.len(), 1, "{events:?}");
    let Got::Error {
        kind,
        message,
        details,
    } = errors[0]
    else {
        unreachable!()
    };
    assert_eq!(*kind, ErrorKind::DatabaseCorrupt);
    assert_eq!(message, "unreadable rows skipped");
    assert_eq!(details, "snippets 1, quicklinks 0, clips 1, ranking 0");
    assert_eq!(titles, vec!["gamma", "beta"]);
    assert_eq!(core.snippets().unwrap().len(), 1);
    // A new snippet never reuses the skipped id 2.
    assert_eq!(core.snippet_add("New", "@@new", "x").unwrap(), 3);
    // A second browse of the same core reports nothing again.
    let (events, _) = browse(&core, &rx);
    assert!(
        !events.iter().any(|g| matches!(g, Got::Error { .. })),
        "{events:?}"
    );
}

#[test]
fn an_unreadable_clip_met_at_run_time_warns_once_and_posts_nothing() {
    let capture = crate::test_log::capture();
    let dir = temp_dir("skipped-runtime");
    let (core, rx) = core_at(&dir);
    copy(&core, "kiwi juice");
    copy(&core, "kiwi tea");
    let _ = browse(&core, &rx);
    let hex = hex_of_clip(&dir, 1);
    // Damaged while the core runs: the mirror holds it, the disk does not read.
    tamper(
        &dir,
        "UPDATE clip SET text = CAST(x'ff' AS TEXT) WHERE id = 1",
    );
    for _ in 0..3 {
        assert_eq!(
            core.clip_get(&hex).map_err(|e| e.kind()),
            Err(ErrorKind::NotFound)
        );
    }
    let (events, _) = browse(&core, &rx);
    assert!(
        !events.iter().any(|g| matches!(g, Got::Error { .. })),
        "{events:?}"
    );
    let warns = capture
        .all_lines()
        .into_iter()
        .filter(|l| l.contains("an unreadable clipboard row was skipped"))
        .count();
    assert_eq!(warns, 1);
    assert!(
        !capture
            .all_lines()
            .iter()
            .any(|l| l.contains(&hex) || l.contains("kiwi")),
        "no id or text in the log"
    );
}

#[test]
fn a_repeat_copy_heals_an_unreadable_clip_for_good() {
    let dir = temp_dir("skipped-heal");
    let (core, rx) = core_at(&dir);
    copy(&core, "kiwi juice");
    copy(&core, "tea");
    let _ = browse(&core, &rx);
    drop(core);
    tamper(
        &dir,
        "UPDATE clip SET text = CAST(x'ff' AS TEXT) WHERE id = 1",
    );
    let (core, rx) = core_at(&dir);
    assert_eq!(browse(&core, &rx).1, vec!["tea"]);
    copy(&core, "kiwi juice");
    assert_eq!(browse(&core, &rx).1, vec!["kiwi juice", "tea"]);
    drop(core);
    let (core, rx) = core_at(&dir);
    let (events, titles) = browse(&core, &rx);
    assert_eq!(titles, vec!["kiwi juice", "tea"]);
    assert!(
        !events.iter().any(|g| matches!(g, Got::Error { .. })),
        "healed, so nothing is skipped now: {events:?}"
    );
}

#[test]
fn a_clip_bad_past_its_head_is_skipped_and_a_repeat_copy_heals_it() {
    let dir = temp_dir("skipped-tail");
    let long = "kiwi ".repeat(1000);
    let (core, rx) = core_at(&dir);
    copy(&core, &long);
    copy(&core, "tea");
    let _ = browse(&core, &rx);
    drop(core);
    // The first 4096 characters stay valid; only the tail is not UTF-8.
    tamper(
        &dir,
        "UPDATE clip SET text = CAST(CAST(text AS BLOB) || x'ff' AS TEXT) WHERE id = 1",
    );
    let hex = hex_of_clip(&dir, 1);
    let (core, rx) = core_at(&dir);
    let (events, titles) = browse(&core, &rx);
    assert_eq!(titles, vec!["tea"], "skipped at load, not listed");
    assert!(
        events.iter().any(|g| matches!(g, Got::Error { .. })),
        "the skipped row is reported: {events:?}"
    );
    // Not in the mirror, so the repeat copy is a put, which heals the row.
    copy(&core, &long);
    core.flush(FLUSH_WAIT).unwrap();
    assert_eq!(core.clip_get(&hex).unwrap().text, long);
    drop(core);
    let (core, rx) = core_at(&dir);
    let (events, titles) = browse(&core, &rx);
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert!(
        !events.iter().any(|g| matches!(g, Got::Error { .. })),
        "healed for good: {events:?}"
    );
    assert_eq!(core.clip_get(&hex).unwrap().text, long);
}

#[test]
fn a_copy_after_a_restart_is_stamped_past_an_unreadable_newest_clip() {
    let dir = temp_dir("skipped-newest-stamp");
    let (core, rx) = core_at(&dir);
    copy(&core, "kiwi juice");
    copy(&core, "tea");
    let _ = browse(&core, &rx);
    drop(core);
    // The newest stamp on disk belongs to a row the start-up load skips, and the clock reads far
    // behind it.
    let newest = T0 + 1_000_000_000;
    tamper(
        &dir,
        &format!(
            "UPDATE clip SET text = CAST(x'ff' AS TEXT), last_used_at = {newest} WHERE id = 1"
        ),
    );
    let (core, rx) = core_at(&dir);
    copy(&core, "plum");
    let _ = browse(&core, &rx);
    let stamp: i64 = db_reader(&dir)
        .query_row(
            "SELECT last_used_at FROM clip WHERE text = 'plum'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(stamp > newest, "{stamp} must be past {newest}");
}
