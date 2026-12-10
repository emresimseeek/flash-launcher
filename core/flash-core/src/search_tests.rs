//! The search thread end to end inside the core, with test plugins.

#[path = "../../flash-search/benches/support/mod.rs"]
#[expect(dead_code, reason = "only the corpus loader is used here")]
mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use flash_search::{
    Boosts, CHUNK, DefaultMatcher, FoldedQuery, KeySet, Matcher, Query, Sink, search_keys,
};

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugin::{Plugin, Speed};
use crate::plugins::apps::AppRecord;
use crate::search::SearchRequest;
use crate::test_support::block::read_block;
use crate::test_support::fakes::{
    Behaviour, SearchEvent as Got, TestPlugin, block_for, results_for, search_channel_sink,
    search_notice_barrier, search_query_barrier, wait_stale,
};
use crate::test_support::query::req;
use crate::test_support::records::{app, kind as kind_of};
use crate::test_support::start::temp_dir_in;
use crate::test_support::wait::{EVENT_WAIT, wait_until};

fn temp_dir(name: &str) -> std::path::PathBuf {
    temp_dir_in("flash-core-search", name)
}

fn core_with(name: &str, plugins: Vec<Arc<dyn Plugin>>) -> (Core, Receiver<Got>) {
    let (sink, rx) = search_channel_sink();
    let core = Core::with_plugins(
        CoreConfig {
            data_dir: temp_dir(name),
            events: Some(sink),
            ..CoreConfig::default()
        },
        plugins,
    )
    .unwrap();
    (core, rx)
}

fn apps_core(name: &str) -> (Core, Receiver<Got>) {
    let (sink, rx) = search_channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: temp_dir(name),
        events: Some(sink),
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

#[test]
fn query_numbers_start_at_one_and_increase_across_threads() {
    let (core, _rx) = apps_core("numbers");
    let core = Arc::new(core);
    assert_eq!(core.search(&req("a")).unwrap(), 1);
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let core = Arc::clone(&core);
            thread::spawn(move || {
                (0..100)
                    .map(|_| core.search(&req("a")).unwrap())
                    .collect::<Vec<u64>>()
            })
        })
        .collect();
    let mut all: Vec<u64> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 800);
    assert_eq!((all[0], all[799]), (2, 801));
}

#[test]
fn search_finds_apps_and_activate_opens_them() {
    let (core, rx) = apps_core("apps");
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
    ])
    .unwrap();
    let n = core.search(&req("saf")).unwrap();
    let (b, titles, plugins) = block_for(&rx, n);
    assert_eq!(titles, ["Safari"]);
    assert_eq!(plugins, [crate::abi::PluginId::APPS]);
    assert_eq!(
        core.activate(n, b, 0, Pick::Primary).unwrap(),
        Action::OpenApp("/Applications/Safari.app".into())
    );
    assert_eq!(
        core.activate(n + 1, b, 0, Pick::Primary)
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        core.activate(n, b, 1, Pick::Primary).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    // The item left the data after the block was shown.
    core.apps_changed(&[], &["com.apple.Safari"]).unwrap();
    assert_eq!(
        core.activate(n, b, 0, Pick::Primary).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn empty_query_gets_an_empty_block_from_the_search_thread() {
    let (core, rx) = apps_core("empty");
    core.apps_sync(&[app("a", "Safari")]).unwrap();
    let n = core.search(&req("   ")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            Got::Results {
                query_no,
                titles,
                thread,
                ..
            } if query_no == n => {
                assert!(titles.is_empty(), "{titles:?}");
                assert_eq!(thread, "flash-search");
                break;
            }
            _ => {}
        }
    }
}

#[test]
fn the_latest_slot_drops_stale_queries() {
    let slow = TestPlugin::new(
        100,
        "slow",
        Speed::Slow,
        &["alpha", "beta"],
        Behaviour::Sleepy { chunks: 10, ms: 5 },
    );
    let (core, rx) = core_with("latest", vec![slow as Arc<dyn Plugin>]);
    let mut last = 0;
    for i in 0..50 {
        last = core.search(&req(&format!("q{i}"))).unwrap();
    }
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while seen.last() != Some(&last) {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Results { query_no, .. }) => {
                if seen.last() != Some(&query_no) {
                    seen.push(query_no);
                }
            }
            Ok(Got::Stale { .. } | Got::Settings(_) | Got::Error) => {}
            Err(e) => panic!("last query never delivered ({seen:?}): {e}"),
        }
    }
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
    assert!(seen.len() < 50, "{} blocks for 50 queries", seen.len());
    assert_eq!(*seen.last().unwrap(), last);
}

#[test]
fn a_running_search_sees_the_newer_query() {
    let slow = TestPlugin::new(
        100,
        "slow",
        Speed::Slow,
        &["alpha"],
        Behaviour::Sleepy { chunks: 15, ms: 5 },
    );
    let running = Arc::clone(&slow.view.running);
    let saw = Arc::clone(&slow.view.saw_cancel);
    let (core, rx) = core_with("cancel", vec![slow as Arc<dyn Plugin>]);
    core.search(&req("a")).unwrap();
    wait_until("slow search to start", || running.load(Ordering::SeqCst));
    let second = core.search(&req("b")).unwrap();
    results_for(&rx, second);
    assert!(saw.load(Ordering::SeqCst));
}

#[test]
fn fast_then_slow_gives_two_blocks_with_one_number() {
    let fast = TestPlugin::new(100, "fast", Speed::Fast, &["safari"], Behaviour::Keys);
    let slow = TestPlugin::new(
        101,
        "slow",
        Speed::Slow,
        &["safe notes", "sat"],
        Behaviour::Keys,
    );
    let (core, rx) = core_with(
        "two-blocks",
        vec![slow as Arc<dyn Plugin>, fast as Arc<dyn Plugin>],
    );
    let n = core.search(&req("sa")).unwrap();
    let (first, first_plugins) = results_for(&rx, n);
    assert_eq!(first, ["safari"]);
    assert_eq!(first_plugins, [100]);
    let (b, second, _) = block_for(&rx, n);
    assert_eq!(second.len(), 3);
    assert!(second.contains(&"safe notes".to_owned()));
    assert!(search_notice_barrier(&core, &rx).is_empty());
    let row = u32::try_from(second.iter().position(|t| t == "safe notes").unwrap()).unwrap();
    assert_eq!(
        core.activate(n, b, row, Pick::Primary).unwrap(),
        Action::OpenApp("slow/safe notes".into())
    );
}

fn two_phase(name: &'static str, behaviour: Behaviour) -> Arc<TestPlugin> {
    TestPlugin::new(
        100,
        name,
        Speed::FastThenSlow,
        &["alpha fast", "alpha slow"],
        behaviour,
    )
}

// Before block numbers, a click on the fast block that landed after the slow block arrived
// resolved against the slow block and opened another item.
#[test]
fn each_block_of_a_two_phase_query_resolves_to_what_it_showed() {
    let plugin = two_phase("two", Behaviour::TwoPhase { hold_first: false });
    let (core, rx) = core_with("two-phase-blocks", vec![plugin as Arc<dyn Plugin>]);
    let older = core.search(&req("al")).unwrap();
    let (older_fast, ..) = block_for(&rx, older);
    let (older_slow, ..) = block_for(&rx, older);

    let n = core.search(&req("alpha")).unwrap();
    let (fast_no, fast, _) = block_for(&rx, n);
    let (slow_no, slow, _) = block_for(&rx, n);
    assert_eq!(fast, ["alpha fast"]);
    assert_eq!(slow, ["alpha slow", "alpha fast"]);
    assert_eq!(slow_no, fast_no + 1, "consecutive numbers per core");
    assert_eq!(older_slow, older_fast + 1);
    assert_eq!(fast_no, older_slow + 1, "numbers grow across queries");
    assert!(search_notice_barrier(&core, &rx).is_empty());

    // The slow block is already delivered: the fast row still opens the fast item.
    assert_eq!(
        core.activate(n, fast_no, 0, Pick::Primary).unwrap(),
        Action::OpenApp("two/alpha fast".into())
    );
    assert_eq!(
        core.activate(n, slow_no, 0, Pick::Primary).unwrap(),
        Action::OpenApp("two/alpha slow".into())
    );
    assert_eq!(
        core.activate(n, slow_no, 1, Pick::Primary).unwrap(),
        Action::OpenApp("two/alpha fast".into())
    );
    assert_eq!(
        kind_of(core.activate(n, fast_no, 1, Pick::Primary)),
        Err(ErrorKind::InvalidArgument),
        "row past the fast block's count"
    );
    for (query, block) in [
        (n, 0),
        (n, older_slow),
        (older, older_slow),
        (older, fast_no),
    ] {
        assert_eq!(
            kind_of(core.activate(query, block, 0, Pick::Primary)),
            Err(ErrorKind::NotFound),
            "query {query} block {block}"
        );
    }
}

#[test]
fn a_superseded_two_phase_query_uses_no_number_and_its_block_is_gone() {
    let plugin = two_phase("two", Behaviour::TwoPhase { hold_first: true });
    let saw = Arc::clone(&plugin.view.saw_cancel);
    let slow_calls = Arc::clone(&plugin.view.slow_calls);
    let (core, rx) = core_with("two-phase-superseded", vec![plugin as Arc<dyn Plugin>]);
    let first = core.search(&req("alpha")).unwrap();
    let (first_fast, ..) = block_for(&rx, first);
    // A newer query sent before the slow half starts could skip it, so wait until it runs.
    let deadline = Instant::now() + Duration::from_secs(30);
    while slow_calls.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline, "the slow half never started");
        thread::yield_now();
    }
    // It is held now; a newer query cuts it.
    let second = core.search(&req("alpha")).unwrap();
    let (second_fast, ..) = block_for(&rx, second);
    let (second_slow, ..) = block_for(&rx, second);
    assert!(saw.load(Ordering::SeqCst));
    assert_eq!(
        second_fast,
        first_fast + 1,
        "the cut slow block took no number"
    );
    assert_eq!(second_slow, second_fast + 1);
    assert_eq!(
        kind_of(core.activate(first, first_fast, 0, Pick::Primary)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        core.activate(second, second_fast, 0, Pick::Primary)
            .unwrap(),
        Action::OpenApp("two/alpha fast".into())
    );
}

#[test]
fn a_panicking_slow_half_sends_no_second_block() {
    let plugin = two_phase("two", Behaviour::PanicInSlowHalf);
    let (core, rx) = core_with("slow-half-panic", vec![plugin as Arc<dyn Plugin>]);
    let n = core.search(&req("alpha")).unwrap();
    let (fast_no, fast, _) = block_for(&rx, n);
    assert_eq!(fast, ["alpha fast"]);
    assert!(
        search_notice_barrier(&core, &rx).is_empty(),
        "no second block"
    );
    assert_eq!(
        core.activate(n, fast_no, 0, Pick::Primary).unwrap(),
        Action::OpenApp("two/alpha fast".into())
    );
    let next = core.search(&req("alpha")).unwrap();
    assert_eq!(block_for(&rx, next).0, fast_no + 1);
}

// The scope has a slow phase whether or not that plugin's view could be pinned, so
// the app still gets the second block it waits for.
#[test]
fn a_slow_plugin_whose_view_panics_still_sends_the_second_block() {
    let fast = TestPlugin::new(100, "fast", Speed::Fast, &["safari"], Behaviour::Keys);
    let slow = TestPlugin::new(
        101,
        "slow",
        Speed::Slow,
        &["sailing"],
        Behaviour::PanicInView,
    );
    let (core, rx) = core_with(
        "slow-view-panic",
        vec![slow as Arc<dyn Plugin>, fast as Arc<dyn Plugin>],
    );
    let n = core.search(&req("sa")).unwrap();
    let (first_no, first, _) = block_for(&rx, n);
    let (second_no, second, plugins) = block_for(&rx, n);
    assert_eq!(first, ["safari"]);
    assert_eq!(second, first);
    assert_eq!(plugins, [100]);
    assert_ne!(first_no, second_no);
    assert!(search_notice_barrier(&core, &rx).is_empty());
    assert_rows_open_what_they_show(&core, n, second_no, &second);
}

// The cache of a plugin that does not learn would pin its old view between its queries, and its
// boosts are empty anyway.
#[test]
fn boost_caches_keep_only_the_views_of_learning_plugins() {
    let learning = TestPlugin::new(100, "learning", Speed::Fast, &["safari"], Behaviour::Keys);
    let mut silent = TestPlugin::build(101, "silent", Speed::Fast, &["sandbox"], Behaviour::Keys);
    silent.learns = false;
    let silent = Arc::new(silent);
    let (core, rx) = core_with(
        "boost-views",
        vec![
            Arc::clone(&learning) as Arc<dyn Plugin>,
            Arc::clone(&silent) as Arc<dyn Plugin>,
        ],
    );
    let n = core.search(&req("sa")).unwrap();
    assert_eq!(results_for(&rx, n).0.len(), 2);
    // The empty root query pins no views, and the one search thread starts it only after the
    // query above dropped its pins.
    let idle = core.search(&req("")).unwrap();
    results_for(&rx, idle);
    assert_eq!(
        Arc::strong_count(&silent.view),
        1,
        "only the plugin holds it"
    );
    assert_eq!(
        Arc::strong_count(&learning.view),
        2,
        "the plugin and its boost cache"
    );
}

#[test]
fn a_fast_plugin_is_cut_at_its_budget_and_keeps_its_rows() {
    let lazy = TestPlugin::new(
        100,
        "lazy",
        Speed::Fast,
        &[
            "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10", "a11",
        ],
        Behaviour::Sleepy { chunks: 12, ms: 5 },
    );
    let (core, rx) = core_with("budget", vec![lazy as Arc<dyn Plugin>]);
    let started = Instant::now();
    let n = core.search(&req("a")).unwrap();
    let (titles, _) = results_for(&rx, n);
    let took = started.elapsed();
    // Uncut it would push 12 rows over 60 ms; cut at 30 ms it keeps the first five or six.
    assert!((1..=9).contains(&titles.len()), "{titles:?}");
    assert!(took < Duration::from_secs(1), "took {took:?}");
}

#[test]
fn a_panicking_plugin_loses_only_its_own_rows() {
    let good = TestPlugin::new(100, "good", Speed::Fast, &["safari"], Behaviour::Keys);
    let bad = TestPlugin::new(
        101,
        "bad",
        Speed::Fast,
        &["sailing"],
        Behaviour::PanicAfterPush,
    );
    let (core, rx) = core_with(
        "panic",
        vec![bad as Arc<dyn Plugin>, good as Arc<dyn Plugin>],
    );
    let n = core.search(&req("sa")).unwrap();
    let (titles, plugins) = results_for(&rx, n);
    assert_eq!(titles, ["safari"]);
    assert_eq!(plugins, [100]);
    let n = core.search(&req("saf")).unwrap();
    assert_eq!(results_for(&rx, n).0, ["safari"]);
}

/// Every row of the block for `query_no` activates the item it shows, and nothing else came in.
fn assert_rows_open_what_they_show(core: &Core, query_no: u64, block_no: u64, titles: &[String]) {
    for (row, title) in titles.iter().enumerate() {
        let action = core
            .activate(
                query_no,
                block_no,
                u32::try_from(row).unwrap(),
                Pick::Primary,
            )
            .unwrap();
        let Action::OpenApp(arg) = action else {
            panic!("unexpected action {action:?}");
        };
        assert!(arg.ends_with(&format!("/{title}")), "row {row}: {arg}");
    }
}

#[test]
fn a_panicking_row_loses_only_its_own_rows() {
    let good = TestPlugin::new(100, "good", Speed::Fast, &["safari"], Behaviour::Keys);
    let bad = TestPlugin::new(101, "bad", Speed::Fast, &["sailing"], Behaviour::PanicInRow);
    let (core, rx) = core_with(
        "row-panic",
        vec![bad as Arc<dyn Plugin>, good as Arc<dyn Plugin>],
    );
    let n = core.search(&req("sa")).unwrap();
    let (b, titles, plugins) = block_for(&rx, n);
    assert_eq!(titles, ["safari"]);
    assert_eq!(plugins, [100]);
    assert_rows_open_what_they_show(&core, n, b, &titles);
    let n = core.search(&req("saf")).unwrap();
    assert_eq!(results_for(&rx, n).0, ["safari"]);
}

#[test]
fn a_panicking_view_loses_only_its_own_plugin() {
    let bad = TestPlugin::new(
        101,
        "bad",
        Speed::Fast,
        &["sailing"],
        Behaviour::PanicInView,
    );
    let first = TestPlugin::new(100, "first", Speed::Fast, &["safari"], Behaviour::Keys);
    let second = TestPlugin::new(102, "second", Speed::Fast, &["sandbox"], Behaviour::Keys);
    // The bad plugin sits first, so a later plugin paired with the wrong view would show here.
    let (core, rx) = core_with(
        "view-panic",
        vec![
            bad as Arc<dyn Plugin>,
            first as Arc<dyn Plugin>,
            second as Arc<dyn Plugin>,
        ],
    );
    let n = core.search(&req("sa")).unwrap();
    let (b, titles, plugins) = block_for(&rx, n);
    let mut sorted = titles.clone();
    sorted.sort();
    assert_eq!(sorted, ["safari", "sandbox"]);
    assert!(!plugins.contains(&101), "{plugins:?}");
    assert_rows_open_what_they_show(&core, n, b, &titles);
    let n = core.search(&req("sand")).unwrap();
    assert_eq!(results_for(&rx, n).0, ["sandbox"]);
}

#[test]
fn paging_delivers_and_activates_the_requested_window() {
    let (core, rx) = apps_core("paging");
    let names = [
        "Alpha", "Atlas", "Anvil", "Amber", "Arrow", "Aspen", "Azure", "Acorn", "Agate", "Aloe",
    ];
    let apps: Vec<AppRecord> = names
        .iter()
        .map(|name| app(&format!("id.{name}"), name))
        .collect();
    core.apps_sync(&apps).unwrap();
    let n = core.search(&req("a")).unwrap();
    let (all, _) = results_for(&rx, n);
    // Every command whose title holds an "a" matches too, ranked after the apps whose names
    // start with it.
    let whats_new = format!("What's New in Flash {}", env!("CARGO_PKG_VERSION"));
    // Windows titles two of them differently; they still match through their macOS alternative names.
    let (empty_trash, sleep_displays) = if cfg!(windows) {
        ("Empty Recycle Bin", "Turn Off Display")
    } else {
        ("Empty Trash", "Sleep Displays")
    };
    let mut commands = vec![
        "Clipboard History",
        "Eject All Disks",
        empty_trash,
        "Flash Settings",
        "Quit Flash",
        "Reload Apps",
        "Restart",
        "Search Files",
        sleep_displays,
        "Start Screen Saver",
        whats_new.as_str(),
    ];
    commands.sort_unstable();
    assert_eq!(all.len(), names.len() + commands.len());
    let mut tail = all[names.len()..].to_vec();
    tail.sort();
    assert_eq!(tail, commands);
    let n = core
        .search(&SearchRequest {
            text: "a",
            scope: Scope::Root,
            limit: 3,
            offset: 2,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let (b, page, _) = block_for(&rx, n);
    assert_eq!(page, all[2..5]);
    for (row, title) in page.iter().enumerate() {
        assert_eq!(
            core.activate(n, b, u32::try_from(row).unwrap(), Pick::Primary)
                .unwrap(),
            Action::OpenApp(format!("/Applications/{title}.app"))
        );
    }
    assert_eq!(
        core.activate(n, b, 3, Pick::Primary).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn the_callback_may_search_and_activate() {
    let slot: Arc<OnceLock<Weak<Core>>> = Arc::new(OnceLock::new());
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = {
        let slot = Arc::clone(&slot);
        Arc::new(move |event: Event| {
            let Event::Results(block) = event else {
                return;
            };
            let decoded = read_block(&block);
            let (query_no, block_no) = (decoded.query_no, decoded.block_no);
            let Some(core) = slot.get().and_then(Weak::upgrade) else {
                return;
            };
            if query_no == 1 {
                let action = core
                    .activate(query_no, block_no, 0, Pick::Primary)
                    .map_err(|e| e.kind());
                let next = core.search(&req("sl")).map_err(|e| e.kind());
                let _ = tx.lock().unwrap().send((action, next));
            }
        })
    };
    let core = Arc::new(
        Core::new(CoreConfig {
            data_dir: temp_dir("reentry"),
            events: Some(sink),
            ..CoreConfig::default()
        })
        .unwrap(),
    );
    slot.set(Arc::downgrade(&core)).unwrap();
    core.apps_sync(&[app("s", "Safari"), app("k", "Slack")])
        .unwrap();
    assert_eq!(core.search(&req("saf")).unwrap(), 1);
    let (action, next) = rx.recv_timeout(EVENT_WAIT).expect("re-entry deadlocked");
    assert_eq!(
        action,
        Ok(Action::OpenApp("/Applications/Safari.app".into()))
    );
    assert_eq!(next, Ok(2));
}

#[test]
fn nothing_fires_after_drop() {
    let count = Arc::new(AtomicUsize::new(0));
    let sink: EventSink = {
        let count = Arc::clone(&count);
        Arc::new(move |_event: Event| {
            thread::sleep(Duration::from_millis(10));
            count.fetch_add(1, Ordering::SeqCst);
        })
    };
    let core = Core::new(CoreConfig {
        data_dir: temp_dir("after-drop"),
        events: Some(Arc::clone(&sink)),
        ..CoreConfig::default()
    })
    .unwrap();
    core.apps_sync(&[app("s", "Safari")]).unwrap();
    for _ in 0..5 {
        core.search(&req("s")).unwrap();
    }
    drop(core);
    // Every thread that held a clone of the sink has been joined and Core.events dropped.
    assert_eq!(Arc::strong_count(&sink), 1);
}

#[test]
fn drop_during_a_slow_search_returns_quickly() {
    let slow = TestPlugin::new(
        100,
        "slow",
        Speed::Slow,
        &["alpha"],
        Behaviour::Sleepy { chunks: 400, ms: 5 },
    );
    let running = Arc::clone(&slow.view.running);
    let (core, _rx) = core_with("drop-slow", vec![slow as Arc<dyn Plugin>]);
    core.search(&req("a")).unwrap();
    wait_until("slow search to start", || running.load(Ordering::SeqCst));
    let started = Instant::now();
    drop(core);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn data_changes_raise_one_stale_event_from_the_search_thread() {
    let (core, rx) = apps_core("stale");
    core.apps_sync(&[app("a", "Safari"), app("b", "Slack")])
        .unwrap();
    assert_eq!(wait_stale(&rx), "flash-search");
    assert!(
        search_query_barrier(&core, &rx)
            .iter()
            .all(|ev| !matches!(ev, Got::Stale { .. }))
    );

    core.apps_changed(&[], &["a"]).unwrap();
    assert_eq!(wait_stale(&rx), "flash-search");
    assert!(
        search_query_barrier(&core, &rx)
            .iter()
            .all(|ev| !matches!(ev, Got::Stale { .. }))
    );

    // Two quick changes may coalesce into one event, never more than two.
    core.apps_changed(&[app("c", "Calendar")], &[]).unwrap();
    core.apps_changed(&[app("d", "Notes")], &[]).unwrap();
    wait_stale(&rx);
    let extra = search_query_barrier(&core, &rx)
        .iter()
        .filter(|ev| matches!(ev, Got::Stale { .. }))
        .count();
    assert!(
        extra <= 1,
        "expected at most one extra stale event, got {extra}"
    );

    // Removing an unknown id changes nothing.
    core.apps_changed(&[], &["nobody"]).unwrap();
    assert!(
        search_query_barrier(&core, &rx)
            .iter()
            .all(|ev| !matches!(ev, Got::Stale { .. }))
    );
}

#[test]
fn shutdown_refuses_new_searches() {
    let (core, _rx) = apps_core("closed");
    core.shutdown();
    assert_eq!(
        core.search(&req("a")).map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
}

/// The pure runner's top title for `query` over the corpus (flash-search's quality path).
fn pure_top(set: &KeySet, titles: &[String], query: &str) -> Option<String> {
    let mut folded = FoldedQuery::new();
    folded.set(query);
    let mut matcher = DefaultMatcher::new();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let mut sink = Sink::new(50);
    let mut q = Query {
        raw: query,
        folded: &folded,
        matcher: &mut matcher,
        candidates: &mut candidates,
        chunk: CHUNK,
        boosts: Boosts::EMPTY,
    };
    search_keys(set, 1, &mut q, &mut sink);
    sink.finish()
        .first()
        .map(|h| titles[h.slot as usize].clone())
}

#[test]
fn the_core_wiring_ranks_like_the_pure_runner() {
    let corpus = support::corpus();
    let records: Vec<AppRecord> = corpus
        .iter()
        .map(|a| AppRecord {
            stable_id: a.id.clone(),
            name: a.name.clone(),
            alt_names: a.alt.clone(),
            launch: a.id.clone(),
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: a.id.clone(),
        })
        .collect();
    let mut b = KeySet::builder();
    for a in &corpus {
        let alts: Vec<&str> = a.alt.iter().map(String::as_str).collect();
        b.push_item(&a.name, &alts);
    }
    let set = b.build();
    let titles: Vec<String> = corpus.iter().map(|a| a.name.clone()).collect();

    let (core, rx) = apps_core("wiring");
    core.apps_sync(&records).unwrap();
    for query in ["saf", "gc", "chorme", "muzik", "微信"] {
        let n = core.search(&req(query)).unwrap();
        let (got, _) = results_for(&rx, n);
        let want = pure_top(&set, &titles, query);
        assert!(want.is_some(), "{query}");
        assert_eq!(got.first().cloned(), want, "{query}");
    }
}

// The action list resolves each block of a two-phase query by what it showed, as activation
// does, and refuses a row past the fast block.
#[test]
fn two_block_query_resolves_each_block() {
    use crate::row_actions::RowActionKind;
    let plugin = two_phase("two", Behaviour::TwoPhase { hold_first: false });
    let (core, rx) = core_with("two-block-actions", vec![plugin as Arc<dyn Plugin>]);
    let n = core.search(&req("alpha")).unwrap();
    let (fast_no, fast, _) = block_for(&rx, n);
    let (slow_no, slow, _) = block_for(&rx, n);
    assert_eq!((fast.len(), slow.len()), (1, 2));
    let kinds = |block: u64, row: u32| -> Result<Vec<RowActionKind>, ErrorKind> {
        core.row_actions(n, block, row)
            .map(|list| list.into_iter().map(|a| a.kind).collect())
            .map_err(|e| e.kind())
    };
    assert_eq!(kinds(fast_no, 0), Ok(vec![RowActionKind::Activate]));
    assert_eq!(kinds(slow_no, 1), Ok(vec![RowActionKind::Activate]));
    assert_eq!(kinds(fast_no, 1), Err(ErrorKind::InvalidArgument));
    assert_eq!(kinds(slow_no + 1, 0), Err(ErrorKind::NotFound));
}

#[test]
fn a_short_query_never_matches_a_command_with_gaps() {
    // "saf" holds s, a and f of "Search Files" in order: three scattered letters of a command's
    // name are noise next to an app whose name starts with them, so only the app is listed.
    let (core, rx) = apps_core("short-gapped");
    core.apps_sync(&[app("com.apple.Safari", "Safari")])
        .unwrap();
    let n = core.search(&req("saf")).unwrap();
    let (_, titles, _) = block_for(&rx, n);
    assert_eq!(titles, ["Safari"]);
    // Contiguous and word-start matches of a short query still find the command; four letters
    // may match with gaps.
    for (query, want) in [
        ("sea", "Search Files"),
        ("sf", "Search Files"),
        ("srch", "Search Files"),
    ] {
        let n = core.search(&req(query)).unwrap();
        let (_, titles, _) = block_for(&rx, n);
        assert!(titles.iter().any(|t| t == want), "{query}: {titles:?}");
    }
}
