//! Ranking, the writer thread, background notices and start-up inside the core.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, Query, Sink, search_keys};
use flash_store::WriteOp;

use crate::abi::{Pick, RecordKind};
use crate::action::Action;
use crate::clock::{CoreClock, MS_PER_DAY, days};
use crate::core::{Core, Event, EventSink};
use crate::error::{Error, ErrorKind};
use crate::notice::Notice;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::{pick, req, search};
use crate::test_support::records::{app, db_writer};
use crate::test_support::start::{T0, apps_core, config, temp_dir};
use crate::test_support::wait::{barrier, notice_barrier, wait_for, wait_until};

fn has_pick(core: &Core, query: &str, key: &str) -> bool {
    core.ranking_snapshot()
        .picks_for(query)
        .iter()
        .any(|(k, _)| &**k == key)
}

// --- activation ---------------------------------------------------------------------------------

#[test]
fn activation_records_the_block_query_folded() {
    let (core, rx, _, _) = apps_core("activate-folded");
    let (n, titles) = search(&core, &rx, "  Slack  ");
    assert_eq!(titles[0], "Slack");
    core.activate(n.query_no, n.block_no, 0, Pick::Primary)
        .unwrap();
    let snap = core.ranking_snapshot();
    assert_eq!(snap.generation(), 1);
    assert!(has_pick(&core, "slack", "apps:com.tinyspeck.slackmacgap"));
    assert!(
        snap.frecency_of("apps")
            .unwrap()
            .contains_key("com.tinyspeck.slackmacgap")
    );
    assert_eq!(snap.picks_for("  Slack  ").len(), 0);
}

#[test]
fn failed_activation_records_nothing() {
    let (core, rx, _, _) = apps_core("activate-failed");
    let (n, _) = search(&core, &rx, "safari");
    assert_eq!(
        core.activate(n.query_no + 7, n.block_no, 0, Pick::Primary)
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    core.apps_changed(&[], &["com.apple.Safari"]).unwrap();
    assert_eq!(
        core.activate(n.query_no, n.block_no, 0, Pick::Primary)
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(core.ranking_snapshot().generation(), 0);
}

#[test]
fn alternate_records_too() {
    let (core, rx, _, _) = apps_core("activate-alternate");
    // Notes has a file, so its alternate pick is a reveal, and a reveal is a use like any other.
    let (n, titles) = search(&core, &rx, "notes");
    let row = u32::try_from(titles.iter().position(|t| t == "Notes").unwrap()).unwrap();
    assert_eq!(
        core.activate(n.query_no, n.block_no, row, Pick::Alternate)
            .unwrap()
            .kind(),
        crate::abi::ActionKind::RevealFile
    );
    assert!(has_pick(&core, "notes", "apps:com.apple.Notes"));
}

#[test]
fn a_pick_sends_no_stale_event() {
    let (core, rx, _, _) = apps_core("activate-no-stale");
    pick(&core, &rx, "slack", "Slack", Pick::Primary);
    let events = barrier(&core, &rx);
    assert!(
        !events.iter().any(|g| matches!(g, Got::Stale)),
        "{events:?}"
    );
}

// --- the search thread's boost cache --------------------------------------------------------------

/// A plugin whose view counts `slot_of` calls and records the boosts it was lent.
struct Counting {
    current: ArcSwap<CountingView>,
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<(f64, f64)>>>,
}

struct CountingView {
    keys: KeySet,
    titles: Vec<&'static str>,
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<(f64, f64)>>>,
}

impl Counting {
    fn new(titles: &[&'static str]) -> Arc<Counting> {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        Arc::new(Counting {
            current: ArcSwap::from_pointee(CountingView::new(titles, &calls, &seen)),
            calls,
            seen,
        })
    }

    fn replace(&self, titles: &[&'static str]) {
        self.current
            .store(Arc::new(CountingView::new(titles, &self.calls, &self.seen)));
    }

    fn take_calls(&self) -> usize {
        self.calls.swap(0, Ordering::SeqCst)
    }
}

impl CountingView {
    fn new(
        titles: &[&'static str],
        calls: &Arc<AtomicUsize>,
        seen: &Arc<Mutex<Vec<(f64, f64)>>>,
    ) -> CountingView {
        let mut b = KeySet::builder();
        for t in titles {
            b.push_item(t, &[]);
        }
        CountingView {
            keys: b.build(),
            titles: titles.to_vec(),
            calls: Arc::clone(calls),
            seen: Arc::clone(seen),
        }
    }
}

impl Plugin for Counting {
    fn id(&self) -> u16 {
        9
    }
    fn name(&self) -> &'static str {
        "count"
    }
    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }
    fn activate(&self, _stable_id: &str, _arg: &str, _pick: Pick) -> Result<Action, Error> {
        Ok(Action::None)
    }
}

impl PluginView for CountingView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        *self.seen.lock().unwrap() = (0..self.titles.len())
            .map(|slot| q.boosts.get(u32::try_from(slot).unwrap()))
            .collect();
        search_keys(&self.keys, 9, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let title = self.titles.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Command,
            title,
            subtitle: "",
            icon_key: "",
            accessory: "",
            stable_id: title,
            title_is_key: true,
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.titles
            .iter()
            .position(|t| *t == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

fn counting_core(name: &str, plugin: &Arc<Counting>) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::with_plugins(
        config(&temp_dir(name), Some(sink), &clock),
        vec![Arc::clone(plugin) as Arc<dyn Plugin>],
    )
    .unwrap();
    (core, rx)
}

#[test]
fn the_boost_cache_rebuilds_only_after_a_new_view_or_a_pick() {
    let plugin = Counting::new(&["alpha", "beta", "gamma"]);
    let (core, rx) = counting_core("boost-cache", &plugin);
    pick(&core, &rx, "alpha", "alpha", Pick::Primary);
    plugin.take_calls();

    // The pick changed the generation: one frecency entry is mapped once.
    search(&core, &rx, "beta");
    assert_eq!(plugin.take_calls(), 1);
    search(&core, &rx, "beta");
    search(&core, &rx, "gamma");
    assert_eq!(plugin.take_calls(), 0, "nothing changed, nothing rebuilt");
    // A query with a pick maps that pick, but frecency stays cached.
    search(&core, &rx, "alpha");
    assert_eq!(plugin.take_calls(), 1);

    plugin.replace(&["alpha", "beta", "gamma", "delta"]);
    search(&core, &rx, "beta");
    assert_eq!(plugin.take_calls(), 1, "a new view rebuilds");
    search(&core, &rx, "beta");
    assert_eq!(plugin.take_calls(), 0);

    pick(&core, &rx, "beta", "beta", Pick::Primary);
    plugin.take_calls();
    search(&core, &rx, "gamma");
    assert_eq!(
        plugin.take_calls(),
        2,
        "a new generation rebuilds both entries"
    );
}

#[test]
fn picks_apply_only_to_their_exact_query() {
    let plugin = Counting::new(&["alpha", "alps"]);
    let (core, rx) = counting_core("picks-exact", &plugin);
    pick(&core, &rx, "al", "alps", Pick::Primary);
    search(&core, &rx, "al");
    let seen = plugin.seen.lock().unwrap().clone();
    assert!(seen[1].0.is_finite(), "pick lent for \"al\": {seen:?}");
    assert!(seen[1].1.is_finite(), "frecency lent: {seen:?}");
    search(&core, &rx, "alp");
    let seen = plugin.seen.lock().unwrap().clone();
    assert!(seen[1].0.is_infinite(), "no pick for \"alp\": {seen:?}");
    assert!(
        seen[1].1.is_finite(),
        "frecency is not query-bound: {seen:?}"
    );
    assert!(seen[0].0.is_infinite() && seen[0].1.is_infinite());
}

#[test]
fn a_pick_moves_its_item_up_within_the_tier() {
    let (core, rx, _, _) = apps_core("pick-reorders");
    // Safari and Slack are both Prefix for "s"; the shorter title wins without ranking data.
    assert_eq!(search(&core, &rx, "s").1[0], "Slack");
    pick(&core, &rx, "s", "Safari", Pick::Primary);
    assert_eq!(search(&core, &rx, "s").1[0], "Safari");
}

// --- the writer thread ----------------------------------------------------------------------------

fn frecency_op(i: usize) -> WriteOp {
    WriteOp::Frecency {
        item_key: format!("apps:item{i}"),
        stamp: days(T0),
    }
}

#[test]
fn ten_quick_writes_share_one_transaction() {
    let (core, _rx, _, _) = apps_core("writer-batch");
    let stats = core.writer_stats().unwrap();
    let before = stats.commits.load(Ordering::SeqCst);
    for i in 0..10 {
        core.test_write(frecency_op(i));
    }
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(stats.commits.load(Ordering::SeqCst) - before, 1);
}

#[test]
fn a_hundred_writes_need_at_least_two_transactions() {
    let (core, _rx, _, _) = apps_core("writer-cap");
    let stats = core.writer_stats().unwrap();
    let before = stats.commits.load(Ordering::SeqCst);
    for i in 0..100 {
        core.test_write(frecency_op(i));
    }
    core.flush(Duration::from_secs(5)).unwrap();
    assert!(stats.commits.load(Ordering::SeqCst) - before >= 2);
}

#[test]
fn flush_returns_after_the_commit() {
    let (core, rx, _, dir) = apps_core("writer-flush");
    pick(&core, &rx, "slack", "Slack", Pick::Primary);
    core.flush(Duration::from_secs(5)).unwrap();
    let rows = flash_store::open_reader(&crate::db_dir(&dir))
        .unwrap()
        .load_ranking()
        .unwrap();
    assert_eq!(rows.frecency.len(), 1);
    assert_eq!(rows.picks[0].0, "slack");
    assert_eq!(rows.picks[0].1, "apps:com.tinyspeck.slackmacgap");
}

#[test]
fn flush_inside_the_event_callback_does_not_deadlock() {
    let holder: Arc<OnceLock<Weak<Core>>> = Arc::new(OnceLock::new());
    let (tx, rx) = mpsc::channel();
    let sink: EventSink = {
        let holder = Arc::clone(&holder);
        let tx = Mutex::new(tx);
        Arc::new(move |event: Event| {
            if let Event::Results(_) = event
                && let Some(core) = holder.get().and_then(Weak::upgrade)
            {
                let outcome = core.flush(Duration::from_secs(5)).map_err(|e| e.kind());
                let _ = tx.lock().unwrap().send(outcome);
            }
        })
    };
    let clock = Arc::new(CoreClock::fixed(T0));
    let core =
        Arc::new(Core::new(config(&temp_dir("flush-callback"), Some(sink), &clock)).unwrap());
    holder.set(Arc::downgrade(&core)).unwrap();
    core.test_write(frecency_op(1));
    core.search(&req("x")).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), Ok(()));
}

#[test]
fn flush_after_shutdown_is_cancelled() {
    let (core, _rx, _, _) = apps_core("flush-after-shutdown");
    core.shutdown();
    assert_eq!(
        core.flush(Duration::from_secs(1)).map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
    assert_eq!(
        core.flush(Duration::ZERO).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn stopping_is_bounded_and_counts_what_it_drops() {
    let (core, _rx, _, _) = apps_core("writer-bounded-stop");
    let stats = core.writer_stats().unwrap();
    stats.delay_ms.store(500, Ordering::SeqCst);
    for i in 0..640 {
        core.test_write(frecency_op(i));
    }
    let started = Instant::now();
    drop(core);
    let took = started.elapsed();
    assert!(took < Duration::from_millis(3500), "shutdown took {took:?}");
    assert!(stats.dropped.load(Ordering::SeqCst) > 0);
}

#[test]
fn stopping_stays_within_the_cap_while_another_process_holds_the_lock() {
    let (core, rx, _, dir) = apps_core("writer-busy-stop");
    let stats = core.writer_stats().unwrap();
    let other = db_writer(&dir);
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    pick(&core, &rx, "slack", "Slack", Pick::Primary);
    // Wait until the batch commit begins and blocks on the SQLite write lock.
    wait_until("writer commit to begin", || {
        stats.commits_started.load(Ordering::SeqCst) >= 1
    });
    let started = Instant::now();
    drop(core);
    let took = started.elapsed();
    // The 2 s cap, plus SQLite's busy sleeps (up to 100 ms each) and the joins; unbounded it took
    // about 6.7 s.
    assert!(took < Duration::from_millis(3000), "shutdown took {took:?}");
    // The batch that could not be written counts as dropped, like ops still queued.
    assert_eq!(stats.dropped.load(Ordering::SeqCst), 2);
    other.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn a_stopping_writer_gives_up_on_a_locked_database_at_the_cap() {
    // Stop raised before the commit starts: the commit waits for the lock only until the cap.
    let (core, _rx, _, dir) = apps_core("writer-busy-queued");
    let stats = core.writer_stats().unwrap();
    let other = db_writer(&dir);
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    for i in 0..10 {
        core.test_write(frecency_op(i));
    }
    let started = Instant::now();
    drop(core);
    let took = started.elapsed();
    // The 2 s cap, plus SQLite's busy sleeps (up to 100 ms each) and the joins; unbounded it took
    // about 6.7 s.
    assert!(took < Duration::from_millis(3000), "shutdown took {took:?}");
    assert_eq!(stats.dropped.load(Ordering::SeqCst), 10);
    other.execute_batch("ROLLBACK").unwrap();
}

// --- shutdown and start-up -------------------------------------------------------------------------

#[test]
fn no_event_of_any_kind_after_drop() {
    let fired = Arc::new(AtomicUsize::new(0));
    let sink: EventSink = {
        let fired = Arc::clone(&fired);
        Arc::new(move |_event: Event| {
            fired.fetch_add(1, Ordering::SeqCst);
        })
    };
    let clock = Arc::new(CoreClock::fixed(T0));
    let dir = temp_dir("no-event-after-drop");
    let core = Core::new(config(&dir, Some(Arc::clone(&sink)), &clock)).unwrap();
    std::fs::write(dir.join("config.toml"), "[core]\ndeveloper_mode = true\n").unwrap();
    for _ in 0..10 {
        core.test_post(Notice::SettingsChanged("core"));
    }
    core.search(&req("x")).unwrap();
    drop(core);
    // Every thread that held a clone of the sink has been joined and Core.events dropped.
    assert_eq!(Arc::strong_count(&sink), 1);
}

#[test]
fn a_corrupt_database_is_reported_once_before_the_first_block() {
    let dir = temp_dir("corrupt-start");
    std::fs::create_dir_all(crate::db_dir(&dir)).unwrap();
    std::fs::write(crate::db_dir(&dir).join("flash.db"), vec![7_u8; 4096]).unwrap();
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();
    let n = core.search(&req("x")).unwrap();
    let mut events = Vec::new();
    loop {
        let g = wait_for(&rx, |_| true);
        let is_our_block = matches!(&g, Got::Results { query_no, .. } if *query_no == n);
        events.push(g);
        if is_our_block {
            break;
        }
    }
    events.extend(notice_barrier(&core, &rx));
    let errors: Vec<&Got> = events
        .iter()
        .filter(|g| matches!(g, Got::Error { .. }))
        .collect();
    assert_eq!(errors.len(), 1, "{events:?}");
    let Got::Error { kind, details, .. } = &events[0] else {
        panic!("the notice must come first: {events:?}")
    };
    assert_eq!(*kind, ErrorKind::DatabaseCorrupt);
    assert_eq!(details, "flash.db.corrupt-2026-11-25");
    assert!(
        matches!(events.get(1), Some(Got::Results { .. })),
        "{events:?}"
    );
    assert!(
        crate::db_dir(&dir)
            .join("flash.db.corrupt-2026-11-25")
            .exists()
    );
}

#[test]
fn damage_in_a_table_page_is_moved_aside_and_the_core_still_starts() {
    let dir = temp_dir("corrupt-table-start");
    let clock = Arc::new(CoreClock::fixed(T0));
    {
        let core = Core::new(config(&dir, None, &clock)).unwrap();
        for i in 0..20_000 {
            core.test_write(frecency_op(i));
        }
        core.flush(Duration::from_secs(30)).unwrap();
    }
    // The last connection checkpointed on close, so every row is in flash.db itself.
    let path = crate::db_dir(&dir).join("flash.db");
    let mut bytes = std::fs::read(&path).unwrap();
    assert!(bytes.len() > 20 * 4096, "{} bytes", bytes.len());
    bytes[10 * 4096..20 * 4096].fill(0xa5);
    std::fs::write(&path, &bytes).unwrap();

    let (sink, rx) = channel_sink();
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();
    core.search(&req("x")).unwrap();
    let event = wait_for(&rx, |g| matches!(g, Got::Error { .. }));
    let Got::Error { kind, details, .. } = event else {
        unreachable!()
    };
    assert_eq!(kind, ErrorKind::DatabaseCorrupt);
    assert_eq!(details, "flash.db.corrupt-2026-11-25");
    assert!(core.ranking_snapshot().frecency_of("apps").is_none());
    drop(core);
    // The next start finds the fresh file sound: it moves nothing aside, so the one damaged copy
    // stays and no second one appears (older copies are deleted only when a new one is made).
    let core = Core::new(config(&dir, None, &clock)).unwrap();
    drop(core);
    assert!(
        !crate::db_dir(&dir)
            .join("flash.db.corrupt-2026-11-25-2")
            .exists()
    );
    assert!(
        crate::db_dir(&dir)
            .join("flash.db.corrupt-2026-11-25")
            .exists()
    );
}

#[test]
fn a_newer_database_fails_creation_before_anything_starts() {
    let dir = temp_dir("too-new-start");
    std::fs::create_dir_all(crate::db_dir(&dir)).unwrap();
    {
        let conn = db_writer(&dir);
        conn.execute_batch("PRAGMA user_version = 26;").unwrap();
    }
    let before = std::fs::read(crate::db_dir(&dir).join("flash.db")).unwrap();
    let clock = Arc::new(CoreClock::fixed(T0));
    let err = Core::new(config(&dir, None, &clock)).err().unwrap();
    assert_eq!(err.kind(), ErrorKind::DatabaseTooNew);
    assert!(matches!(
        err,
        Error::DatabaseTooNew {
            found: 26,
            known: 25
        }
    ));
    assert_eq!(
        std::fs::read(crate::db_dir(&dir).join("flash.db")).unwrap(),
        before
    );
    // Settings come after the database: no config file means no later step (and no thread) ran.
    assert!(!dir.join("config.toml").exists());
}

#[test]
fn start_up_prunes_rows_older_than_three_hundred_days() {
    let (core, rx, clock, dir) = apps_core("prune-at-start");
    pick(&core, &rx, "slack", "Slack", Pick::Primary);
    core.flush(Duration::from_secs(5)).unwrap();
    drop(core);

    clock.set_fake(T0 + 299 * MS_PER_DAY);
    let core = Core::new(config(&dir, None, &clock)).unwrap();
    assert!(has_pick(&core, "slack", "apps:com.tinyspeck.slackmacgap"));
    drop(core);

    clock.set_fake(T0 + 301 * MS_PER_DAY);
    let core = Core::new(config(&dir, None, &clock)).unwrap();
    assert_eq!(core.ranking_snapshot().picks_for("slack").len(), 0);
    assert!(core.ranking_snapshot().frecency_of("apps").is_none());
    drop(core);
    let rows = flash_store::open_reader(&crate::db_dir(&dir))
        .unwrap()
        .load_ranking()
        .unwrap();
    assert!(rows.frecency.is_empty() && rows.picks.is_empty());
}

#[test]
fn ranking_survives_a_restart() {
    let (core, rx, clock, dir) = apps_core("restart");
    pick(&core, &rx, "s", "Safari", Pick::Primary);
    core.flush(Duration::from_secs(5)).unwrap();
    drop(core);
    let (sink, rx) = channel_sink();
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
    ])
    .unwrap();
    assert_eq!(search(&core, &rx, "s").1[0], "Safari");
}

#[test]
fn dropping_the_core_inside_a_results_callback_does_not_hang() {
    // The search thread is joined at its own fixed point of shutdown; a free from inside
    // its callback must still skip joining itself and still stop the writer and watcher.
    let holder: Arc<Mutex<Option<Core>>> = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel();
    let sink: EventSink = {
        let holder = Arc::clone(&holder);
        let tx = Mutex::new(tx);
        Arc::new(move |event: Event| {
            if let Event::Results(_) = event {
                let core = holder.lock().unwrap().take();
                let on_search = std::thread::current().name() == Some("flash-search");
                drop(core);
                let _ = tx.lock().unwrap().send(on_search);
            }
        })
    };
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(config(&temp_dir("self-drop-search"), Some(sink), &clock)).unwrap();
    let mut slot = holder.lock().unwrap();
    // Searched while the holder is locked, so the callback cannot run before the core is in it.
    slot.insert(core).search(&req("x")).unwrap();
    drop(slot);
    let on_search = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("dropping the core from its own search callback hung");
    assert!(on_search);
    assert!(holder.lock().unwrap().is_none());
}
