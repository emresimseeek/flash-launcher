//! Keystrokes in a plugin's scope while misbehaving plugins run beside it, on real Node processes:
//! measured and reported, failing only above 1 ms, which would mean something blocks the search.
#![expect(
    clippy::unwrap_used,
    reason = "a test binary fails loudly on bad library output"
)]

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_core::abi::Scope;
use flash_core::{Core, CoreConfig, DecimalSeparator, Event, EventSink, SearchRequest};
use flash_testkit::Scratch;

/// Searches in the well-behaved plugin's scope, and in each misbehaving one's.
const NORMAL_SEARCHES: usize = 1000;
const BAD_SEARCHES: usize = 100;
/// Typing pace: one keystroke every 5 ms.
const KEY_GAP: Duration = Duration::from_millis(5);
/// A search that waited for a plugin would take a plugin's reply time; the search itself is tens
/// of microseconds, so above this something blocks.
const BLOCKED: Duration = Duration::from_millis(1);
const BAD_FIXTURES: [&str; 7] = [
    "flood", "stalled", "slow", "cpu", "throw", "noise", "midline",
];

fn flash_node() -> String {
    let node = std::env::var("FLASH_NODE").unwrap_or_default();
    assert!(
        Path::new(&node).is_absolute(),
        "FLASH_NODE must be an absolute Node.js 24.12 or newer: {node:?}"
    );
    node
}

fn percentile(sorted: &[Duration], per_cent: usize) -> Duration {
    sorted[(sorted.len() - 1) * per_cent / 100]
}

/// Every submit-to-block time of the searches, in order.
fn type_in(
    core: &Core,
    rx: &mpsc::Receiver<(u64, Instant)>,
    plugin: &str,
    count: usize,
) -> Vec<Duration> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let text = format!("q{}", i % 7);
        let started = Instant::now();
        let n = core
            .search(&SearchRequest {
                text: &text,
                scope: Scope::Plugin,
                limit: 0,
                offset: 0,
                plugin,
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        loop {
            let (query_no, at) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if query_no == n {
                out.push(at - started);
                break;
            }
        }
        std::thread::sleep(KEY_GAP);
    }
    out
}

#[test]
fn node_keystroke_p99() {
    let node = flash_node();
    let data = Scratch::new("flash-core-plugins-p99", "node-keystroke");
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event {
            let at = Instant::now();
            let query_no = u64::from_le_bytes(block[8..16].try_into().unwrap());
            let _ = tx.lock().unwrap().send((query_no, at));
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: data.path().to_owned(),
        events: Some(sink),
        clock: None,
        developer_mode: None,
        decimal_separator: DecimalSeparator::Dot,
        file_search_threads: None,
        home_dir: None,
        fallbacks: false,
        seed_web_searches: false,
        box_helper: None,
        ..CoreConfig::default()
    })
    .unwrap();
    core.setting_set("plugins.node", &format!("{node:?}"))
        .unwrap();
    let raw_fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("flash-plugin-host")
        .join("tests")
        .join("fixtures");
    let fixtures = std::fs::canonicalize(&raw_fixtures).unwrap_or(raw_fixtures);
    let fixtures = fixtures
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map_or(fixtures.clone(), PathBuf::from);
    for name in BAD_FIXTURES.iter().chain(&["normal"]) {
        core.plugin_install(&fixtures.join(name).to_string_lossy())
            .unwrap();
    }
    let mut all = Vec::new();
    for name in BAD_FIXTURES {
        all.extend(type_in(
            &core,
            &rx,
            &format!("fixture/{name}"),
            BAD_SEARCHES,
        ));
    }
    all.extend(type_in(&core, &rx, "fixture/normal", NORMAL_SEARCHES));
    all.sort_unstable();
    let (p50, p99, max) = (
        percentile(&all, 50),
        percentile(&all, 99),
        all[all.len() - 1],
    );
    println!(
        "node_keystroke_p99: {} searches, p50 {:?}, p99 {:?}, max {:?} (target p99 0.20 ms)",
        all.len(),
        p50,
        p99,
        max
    );
    assert!(p99 <= BLOCKED, "a plugin-scope search waited: p99 {p99:?}");
}
