use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::thread;
use std::time::Duration;

use super::{Core, CoreConfig, Event, EventSink};
use crate::abi::{MAX_QUERY_BYTES, Scope};
use crate::error::ErrorKind;
use crate::search::SearchRequest;
use crate::test_support::events::Got;
use crate::test_support::start::temp_dir_in;
use crate::test_support::wait::{EVENT_WAIT, wait_for, wait_until};

fn temp_dir(name: &str) -> PathBuf {
    temp_dir_in("flash-core", name)
}

fn cfg(data_dir: PathBuf, events: Option<EventSink>) -> CoreConfig {
    CoreConfig {
        data_dir,
        events,
        ..CoreConfig::default()
    }
}

#[test]
fn core_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Core>();
}

#[test]
fn new_creates_a_nested_data_dir() {
    let dir = temp_dir("nested").join("a").join("b");
    let core = Core::new(cfg(dir.clone(), None)).unwrap();
    assert!(dir.is_dir());
    assert_eq!(core.data_dir(), dir);
}

#[test]
fn empty_data_dir_is_invalid() {
    let err = Core::new(cfg(PathBuf::new(), None)).err().unwrap();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn ids_differ() {
    let a = Core::new(cfg(temp_dir("ids-a"), None)).unwrap();
    let b = Core::new(cfg(temp_dir("ids-b"), None)).unwrap();
    assert_ne!(a.id(), b.id());
}

#[test]
fn fire_event_runs_the_sink_on_another_thread() {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        let Event::Results(block) = event else {
            return;
        };
        let name = thread::current().name().map(str::to_owned);
        tx.lock()
            .unwrap()
            .send((thread::current().id(), name, block.len()))
            .unwrap();
    });
    let core = Core::new(cfg(temp_dir("fire"), Some(sink))).unwrap();
    core.test_fire_event().unwrap();
    let (id, name, len) = rx.recv_timeout(EVENT_WAIT).unwrap();
    assert_ne!(id, thread::current().id());
    assert_eq!(name.as_deref(), Some("flash-test-event"));
    assert_eq!(len, core.test_dummy_block().unwrap().len());
}

#[test]
fn fire_event_without_sink_is_fine() {
    let core = Core::new(cfg(temp_dir("nosink"), None)).unwrap();
    core.test_fire_event().unwrap();
}

#[test]
fn drop_waits_for_an_in_flight_sink() {
    let done = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&done);
    let sink: EventSink = Arc::new(move |_event: Event| {
        thread::sleep(Duration::from_millis(50));
        flag.store(true, Ordering::SeqCst);
    });
    let core = Core::new(cfg(temp_dir("drop"), Some(sink))).unwrap();
    core.test_fire_event().unwrap();
    drop(core);
    assert!(done.load(Ordering::SeqCst));
}

#[test]
fn a_panicking_sink_does_not_poison_the_core() {
    let sink: EventSink = Arc::new(|_event: Event| panic!("sink panicked on purpose"));
    let core = Core::new(cfg(temp_dir("panic"), Some(sink))).unwrap();
    core.test_fire_event().unwrap();
    core.test_fire_event().unwrap();
    drop(core);
}

#[test]
fn work_started_during_shutdown_is_refused_and_never_fires() {
    let slot: Arc<OnceLock<Weak<Core>>> = Arc::new(OnceLock::new());
    let started = Arc::new(AtomicUsize::new(0));
    let finished = Arc::new(AtomicUsize::new(0));
    let reentry = Arc::new(Mutex::new(None));
    let sink: EventSink = {
        let (slot, started, finished, reentry) = (
            Arc::clone(&slot),
            Arc::clone(&started),
            Arc::clone(&finished),
            Arc::clone(&reentry),
        );
        Arc::new(move |event: Event| {
            // Only the test events; the index's start-up progress notice is not one of them.
            if !matches!(event, Event::Results(_)) {
                return;
            }
            if started.fetch_add(1, Ordering::SeqCst) == 0 {
                let core = slot.get().and_then(Weak::upgrade).unwrap();
                wait_until("shutdown to start", || core.is_workers_closing());
                *reentry.lock().unwrap() = Some(core.test_fire_event().map_err(|e| e.kind()));
            } else {
                thread::sleep(Duration::from_millis(50));
            }
            finished.fetch_add(1, Ordering::SeqCst);
        })
    };
    let core =
        Arc::new(Core::new(cfg(temp_dir("shutdown-reentry"), Some(Arc::clone(&sink)))).unwrap());
    slot.set(Arc::downgrade(&core)).unwrap();
    core.test_fire_event().unwrap();
    core.shutdown();
    // Only this test's clone and Core.events remain: every worker thread is joined, so no
    // late callback can still hold the sink.
    assert_eq!(Arc::strong_count(&sink), 2);
    assert_eq!(*reentry.lock().unwrap(), Some(Err(ErrorKind::Cancelled)));
    assert_eq!(
        core.test_fire_event().map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
}

#[test]
fn dropping_the_core_inside_its_own_callback_does_not_hang() {
    let holder: Arc<Mutex<Option<Core>>> = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = {
        let holder = Arc::clone(&holder);
        Arc::new(move |event: Event| {
            // Only the test event; the index's start-up progress notice may come first.
            if !matches!(event, Event::Results(_)) {
                return;
            }
            let core = holder.lock().unwrap().take();
            // This drop runs on the core's own worker thread and must skip joining it.
            drop(core);
            tx.lock().unwrap().send(()).unwrap();
        })
    };
    let core = Core::new(cfg(temp_dir("self-drop"), Some(sink))).unwrap();
    let mut slot = holder.lock().unwrap();
    // Fired while the holder is locked, so the callback cannot run before the core is in it.
    slot.insert(core).test_fire_event().unwrap();
    drop(slot);
    rx.recv_timeout(Duration::from_secs(5))
        .expect("dropping the core from its own callback hung");
    assert!(holder.lock().unwrap().is_none());
}

#[test]
fn startup_leaves_feature_plugin_readers_closed_until_first_use() {
    let mut config = cfg(temp_dir("lazy-readers"), None);
    config.calc_history = true;
    config.screenshots = true;
    config.text_in_images = true;
    config.web_panel = true;
    let core = Core::new(config).unwrap();
    assert!(
        !core.calc_history.as_ref().unwrap().is_reader_open(),
        "calc_history reader should stay closed at startup"
    );
    assert!(
        !core.screenshots.as_ref().unwrap().any_reader_open(),
        "screenshots readers should stay closed at startup"
    );
    assert!(
        !core.web_history.as_ref().unwrap().is_reader_open(),
        "web_history reader should stay closed at startup"
    );
    core.shutdown();
}

#[test]
fn a_root_search_keeps_1024_bytes_of_a_longer_query() {
    let (core, rx, _clock, _dir) = crate::test_support::start::apps_core("root-query-cap");
    let text = format!("safari{}", " \n".repeat(MAX_QUERY_BYTES));
    let query_no = core
        .search(&SearchRequest {
            text: &text,
            scope: Scope::Root,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let Got::Results {
        block_no, titles, ..
    } = wait_for(
        &rx,
        |g| matches!(g, Got::Results { query_no: n, .. } if *n == query_no),
    )
    else {
        unreachable!()
    };
    assert_eq!(titles.first().map(String::as_str), Some("Safari"));
    let kept = core.search.resolve(query_no, block_no, 0).unwrap();
    assert_eq!(kept.raw_query, text[..MAX_QUERY_BYTES]);
}
