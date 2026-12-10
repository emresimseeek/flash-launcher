//! Unit tests for calculator history storage, lazy mirror, pending buffer, delete/clear, and
//! row actions.

use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use flash_search::{Boosts, DefaultMatcher, FoldedQuery, Query, Sink};
use flash_store::{CalcHistoryRow, reads_on_this_thread};

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::plugin::Plugin;
use crate::row_actions::{RowActionKind, ShortcutKey};
use crate::search::SearchRequest;
use crate::sync::lock;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::wait_for;

use super::mirror::{CalcHistoryEntry, MirrorState};

fn start_core(
    dir: &std::path::Path,
    calc_history: bool,
    clock: Arc<CoreClock>,
) -> (Core, Receiver<Got>) {
    let (events, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(events),
        clock: Some(clock),
        calc_history,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn search_one(
    core: &Core,
    rx: &Receiver<Got>,
    scope: Scope,
    text: &str,
    blocks: usize,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let mut last = None;
    for _ in 0..blocks {
        let got = wait_for(
            rx,
            |g| matches!(g, Got::Results { query_no, .. } if *query_no == q),
        );
        if let Got::Results {
            query_no,
            block_no,
            rows,
            ..
        } = got
        {
            last = Some((query_no, block_no, rows));
        }
    }
    last.unwrap()
}

fn eval_and_activate(core: &Core, rx: &Receiver<Got>, expr: &str, pick: Pick) -> Action {
    let (qno, bno, rows) = search_one(core, rx, Scope::Root, expr, 1);
    assert!(!rows.is_empty(), "expected calc row for {expr:?}");
    core.activate(qno, bno, 0, pick).unwrap()
}

#[test]
fn activation_writes_one_entry_and_respects_flag_and_setting() {
    let dir_off = flash_testkit::held("flash-core", "calc_history_off");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir_off, false, Arc::clone(&clock));
    let action = eval_and_activate(&core, &rx, "12*7", Pick::Primary);
    assert_eq!(action, Action::CopyText("84".to_owned()));
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(
        core.search(&SearchRequest {
            text: "",
            scope: Scope::Calculator,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err()
        .kind(),
        ErrorKind::InvalidArgument
    );
    drop(core);

    // Reopen with flag on: nothing was written while flag was off.
    let (core, rx) = start_core(&dir_off, true, Arc::clone(&clock));
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), 0);

    // Now activate with flag on -> writes one entry.
    assert_eq!(
        eval_and_activate(&core, &rx, "12*7", Pick::Primary),
        Action::CopyText("84".to_owned())
    );
    core.flush(Duration::from_secs(5)).unwrap();
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "84");
    assert_eq!(rows[0].subtitle, "12*7");

    // Turn `[calculator] history = false` -> new activation is not recorded, existing stays.
    core.setting_set("calculator.history", "false").unwrap();
    assert_eq!(
        eval_and_activate(&core, &rx, "9+9", Pick::Primary),
        Action::CopyText("18".to_owned())
    );
    core.flush(Duration::from_secs(5)).unwrap();
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "84");
}

#[test]
fn a_repeated_expression_moves_up() {
    let dir = flash_testkit::held("flash-core", "calc_history_repeat");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));
    eval_and_activate(&core, &rx, "1+1", Pick::Primary);
    eval_and_activate(&core, &rx, "2+2", Pick::Primary);
    eval_and_activate(&core, &rx, "1+1", Pick::Alternate);
    core.flush(Duration::from_secs(5)).unwrap();

    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "2");
    assert_eq!(rows[0].subtitle, "1+1");
    assert_eq!(rows[1].title, "4");
    assert_eq!(rows[1].subtitle, "2+2");
}

#[test]
fn nothing_is_written_per_key_and_long_expressions_are_not_saved() {
    let dir = flash_testkit::held("flash-core", "calc_history_per_key");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));
    let _ = search_one(&core, &rx, Scope::Root, "12*7", 1);
    let _ = search_one(&core, &rx, Scope::Root, "100+200", 1);
    core.flush(Duration::from_secs(5)).unwrap();

    // Long expression (> 1024 bytes) is ignored, never saved to history.
    let history = core.calc_history.as_ref().unwrap();
    let huge = "1+".repeat(600);
    history.record(&huge, "600");
    core.flush(Duration::from_secs(5)).unwrap();

    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), 0);
}

#[test]
fn the_mirror_loads_on_first_scope_entry_and_fast_search_reads_zero_disk() {
    let dir = flash_testkit::held("flash-core", "calc_history_lazy");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));
    let history = core.calc_history.as_ref().unwrap();
    assert_eq!(history.test_ram_counts(), (false, 0, 0));

    // Before load, calling `search` directly on the view touches zero disk reads.
    let before = reads_on_this_thread();
    let view = history.view();
    let mut folded = FoldedQuery::new();
    folded.set("");
    let mut matcher = DefaultMatcher::new();
    let mut candidates = Vec::new();
    let boosts = Boosts::default();
    let mut q = Query {
        raw: "",
        folded: &folded,
        matcher: &mut matcher,
        candidates: &mut candidates,
        chunk: 64,
        boosts: &boosts,
    };
    let mut sink = Sink::new(50);
    view.search(&mut q, &mut sink);
    assert_eq!(reads_on_this_thread(), before);
    assert_eq!(sink.finish().len(), 0);

    // First scope entry loads the mirror via `search_slow`.
    let _ = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert!(history.test_ram_counts().0);
}

#[test]
fn pending_list_keeps_newest_8_and_merges_on_first_load() {
    let dir = flash_testkit::held("flash-core", "calc_history_pending");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));
    let history = core.calc_history.as_ref().unwrap();

    for i in 1..=10 {
        history.record(&format!("{i}+0"), &format!("{i}"));
    }
    let (loaded, _, pending) = history.test_ram_counts();
    assert!(!loaded);
    assert_eq!(pending, super::PENDING_HISTORY_SLOTS);

    core.flush(Duration::from_secs(5)).unwrap();
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0].title, "10");
    assert_eq!(rows[9].title, "1");
}

#[test]
fn empty_query_lists_newest_50_and_history_keeps_newest_1000() {
    let dir = flash_testkit::held("flash-core", "calc_history_cap");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));
    let history = core.calc_history.as_ref().unwrap();

    for i in 1..=1005 {
        history.record(&format!("{i}+1"), &format!("{}", i + 1));
    }
    core.flush(Duration::from_secs(5)).unwrap();

    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), super::HISTORY_SCOPE_ROWS);
    assert_eq!(rows[0].title, "1006");
    assert_eq!(rows[49].title, "957");
    assert_eq!(history.test_ram_counts().1, super::MAX_HISTORY_ENTRIES);
}

#[test]
fn delete_clear_malformed_keys_and_refusals() {
    let dir = flash_testkit::held("flash-core", "calc_history_delete");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));

    eval_and_activate(&core, &rx, "6*7", Pick::Primary);
    eval_and_activate(&core, &rx, "8*9", Pick::Primary);
    let (qno, bno, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), 2);
    let key = core.row_item_key(qno, bno, 0).unwrap();
    assert!(key.starts_with("calc_history:history:"));

    // Pin, alias, and hotkey are refused for calc_history keys.
    assert_eq!(
        core.pin_set(&key, 0).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.alias_add(&key, "ch").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.hotkey_set(&key, "alt+KeyC").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    // Malformed key is InvalidArgument; unknown well-formed key is NotFound.
    assert_eq!(
        core.calc_history_delete("bad:key").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.calc_history_delete("calc_history:history:short")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    let unknown = format!("calc_history:history:{}", "0".repeat(64));
    assert_eq!(
        core.calc_history_delete(&unknown).unwrap_err().kind(),
        ErrorKind::NotFound
    );

    // Delete first entry commits synchronously and removes it.
    core.calc_history_delete(&key).unwrap();
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "42");

    // Clear removes the remaining entry and returns 1.
    assert_eq!(core.calc_history_clear().unwrap(), 1);
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 1);
    assert_eq!(rows.len(), 0);
}

#[test]
fn row_actions_for_root_calc_and_history_rows() {
    let dir = flash_testkit::held("flash-core", "calc_history_actions");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));

    let (qno, bno, _) = search_one(&core, &rx, Scope::Root, "12*7", 1);
    let root_actions = core.row_actions(qno, bno, 0).unwrap();
    assert_eq!(root_actions.len(), 3);
    assert_eq!(root_actions[2].kind, RowActionKind::ShowCalcHistory);
    assert_eq!(root_actions[2].title, "Show History");

    core.activate(qno, bno, 0, Pick::Primary).unwrap();
    let (hist_query, hist_block, _) = search_one(&core, &rx, Scope::Calculator, "", 2);
    let hist_actions = core.row_actions(hist_query, hist_block, 0).unwrap();
    assert_eq!(hist_actions.len(), 3);
    assert_eq!(hist_actions[0].kind, RowActionKind::Activate);
    assert_eq!(hist_actions[0].pick, Pick::Primary);
    assert_eq!(hist_actions[1].kind, RowActionKind::Activate);
    assert_eq!(hist_actions[1].pick, Pick::Alternate);
    assert_eq!(hist_actions[2].kind, RowActionKind::DeleteCalcEntry);
    assert_eq!(
        hist_actions[2].shortcut.unwrap().key,
        ShortcutKey::Backspace
    );
}

#[test]
fn pending_entries_merge_on_first_load_without_prior_flush() {
    // Disk has one older row; two newer activations live only in `pending` (not flushed to disk).
    let mirror = MirrorState::new(1);
    let old_hash = *blake3::hash(b"1+1").as_bytes();
    let new_a = *blake3::hash(b"2+2").as_bytes();
    let new_b = *blake3::hash(b"3+3").as_bytes();
    {
        let mut state = lock(&mirror.lock);
        mirror.record_ram(
            CalcHistoryEntry::new(new_a, "2+2".to_owned(), "4".to_owned(), 200),
            &mut state,
        );
        mirror.record_ram(
            CalcHistoryEntry::new(new_b, "3+3".to_owned(), "6".to_owned(), 300),
            &mut state,
        );
    }

    let loaded = mirror.ensure_loaded_with(|| {
        (
            vec![CalcHistoryRow {
                hash: old_hash,
                expression: "1+1".to_owned(),
                answer: "2".to_owned(),
                used_at: 100,
            }],
            0,
        )
    });
    let answers: Vec<&str> = loaded.iter().map(|e| e.answer.as_str()).collect();
    assert_eq!(answers, vec!["6", "4", "2"]);
    assert_eq!(lock(&mirror.lock).pending.len(), 0);
}

#[test]
fn concurrent_delete_or_clear_during_load_forces_reread_and_never_resurrects() {
    let mirror = MirrorState::new(2);
    let hash_a = *blake3::hash(b"6*7").as_bytes();
    let hash_b = *blake3::hash(b"8*9").as_bytes();
    let row_a = CalcHistoryRow {
        hash: hash_a,
        expression: "6*7".to_owned(),
        answer: "42".to_owned(),
        used_at: 100,
    };
    let row_b = CalcHistoryRow {
        hash: hash_b,
        expression: "8*9".to_owned(),
        answer: "72".to_owned(),
        used_at: 200,
    };

    // Simulate a delete committing while the first SQLite read is in flight: the stale snapshot
    // containing `row_a` must be discarded and re-read so `row_a` is never resurrected in RAM.
    let mut reads = 0_u32;
    let loaded = mirror.ensure_loaded_with(|| {
        reads += 1;
        if reads == 1 {
            let mut state = lock(&mirror.lock);
            let _ = mirror.remove_ram(&hash_a, &mut state);
            (vec![row_b.clone(), row_a.clone()], 0)
        } else {
            (vec![row_b.clone()], 0)
        }
    });
    assert_eq!(reads, 2);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].answer, "72");

    // Same invariant for a concurrent clear during first load.
    let mirror_clear = MirrorState::new(3);
    let mut clear_reads = 0_u32;
    let loaded_after_clear = mirror_clear.ensure_loaded_with(|| {
        clear_reads += 1;
        if clear_reads == 1 {
            let mut state = lock(&mirror_clear.lock);
            let _ = mirror_clear.clear_ram(&mut state);
            (vec![row_b.clone()], 0)
        } else {
            (Vec::new(), 0)
        }
    });
    assert_eq!(clear_reads, 2);
    assert_eq!(loaded_after_clear.len(), 0);
}

#[test]
fn delete_immediately_after_record_without_flush_stays_deleted_after_restart() {
    let dir = flash_testkit::held("flash-core", "calc_history_record_then_delete");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));

    // Activate without flushing, then immediately delete by key.
    eval_and_activate(&core, &rx, "12*7", Pick::Primary);
    let hash = *blake3::hash(b"12*7").as_bytes();
    let key = format!("calc_history:{}", super::rows::format_stable_id(&hash));
    core.calc_history_delete(&key).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    drop(core);

    // Reopen on the same data directory: the deleted entry must not reappear from disk.
    let (core, rx) = start_core(&dir, true, Arc::clone(&clock));
    let (_, _, rows) = search_one(&core, &rx, Scope::Calculator, "", 2);
    assert_eq!(rows.len(), 0);
}
