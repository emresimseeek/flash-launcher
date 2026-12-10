//! Shared by the flash-core benches: a core over the generated apps with its blocks counted at
//! the sink, and the ranking data the ranked benches start from.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_core::abi::{Pick, Scope};
use flash_core::{
    AppRecord, Core, CoreClock, CoreConfig, DecimalSeparator, Event, EventSink, SearchRequest,
};

use crate::support;

/// 2026-11-25T08:00:00Z: a fixed clock, so seeded stamps are the same on every run.
pub const BENCH_NOW_MS: i64 = 1_795_593_600_000;

/// A delivered block: its query number, its block number and titles.
pub struct Block {
    pub query_no: u64,
    pub number: u64,
    pub titles: Vec<String>,
}

fn u32_at(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, |s| u32::from_le_bytes(s) as usize)
}

pub fn read_block(block: &[u8]) -> Block {
    let query_no = block
        .get(8..16)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes);
    let number = block
        .get(24..32)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes);
    let count = u32_at(block, 4);
    let text = u32_at(block, 16);
    let titles = (0..count)
        .map(|i| {
            let r = 32 + 52 * i;
            let (off, len) = (u32_at(block, r + 12), u32_at(block, r + 16));
            block
                .get(text + off..text + off + len)
                .map_or_else(String::new, |b| String::from_utf8_lossy(b).into_owned())
        })
        .collect();
    Block {
        query_no,
        number,
        titles,
    }
}

/// A fresh core in `core/target/bench-tmp/<name>` (wiped first, so no ranking data leaks between
/// runs or benches) holding `apps(1000)`; every block reaches the returned receiver.
pub fn apps_core(name: &str, clock: Option<Arc<CoreClock>>) -> (Core, Receiver<Block>) {
    apps_core_seeded(name, clock, |_| {})
}

/// [`apps_core`], with `seed` writing into the fresh data folder before the core opens it (rows go straight into `db/flash.db` through `flash_store`).
pub fn apps_core_seeded(
    name: &str,
    clock: Option<Arc<CoreClock>>,
    seed: impl FnOnce(&std::path::Path),
) -> (Core, Receiver<Block>) {
    apps_core_with(name, clock, seed, false)
}

/// [`apps_core_seeded`] on a core whose root blocks end with the fallback rows when `fallbacks`.
pub fn apps_core_with(
    name: &str,
    clock: Option<Arc<CoreClock>>,
    seed: impl FnOnce(&std::path::Path),
    fallbacks: bool,
) -> (Core, Receiver<Block>) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    seed(&dir);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(read_block(&block));
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock,
        developer_mode: None,
        decimal_separator: DecimalSeparator::Dot,
        file_search_threads: None,
        home_dir: None,
        fallbacks,
        seed_web_searches: false,
        box_helper: None,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let apps: Vec<AppRecord> = support::apps(1000)
        .into_iter()
        .map(|a| AppRecord {
            launch: a.id.clone(),
            stable_id: a.id.clone(),
            name: a.name,
            alt_names: a.alt,
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: a.id.clone(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    (core, rx)
}

pub fn request(text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

/// Waits for the block of `query_no`.
pub fn wait_for(rx: &Receiver<Block>, query_no: u64) -> Block {
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(block) if block.query_no == query_no => return block,
            Ok(_) => {}
            Err(e) => panic!("no block for query {query_no}: {e}"),
        }
    }
}

pub fn search(core: &Core, rx: &Receiver<Block>, text: &str) -> Block {
    let n = core
        .search(&request(text))
        .unwrap_or_else(|e| panic!("search: {e}"));
    wait_for(rx, n)
}

/// Searches `text` and activates the row titled `title`, as a user would.
pub fn pick(core: &Core, rx: &Receiver<Block>, text: &str, title: &str) {
    let block = search(core, rx, text);
    let row = block
        .titles
        .iter()
        .position(|t| t == title)
        .unwrap_or_else(|| panic!("{title:?} not shown for {text:?}"));
    core.activate(
        block.query_no,
        block.number,
        u32::try_from(row).unwrap_or(u32::MAX),
        Pick::Primary,
    )
    .unwrap_or_else(|e| panic!("activate: {e}"));
}

/// Gives 300 apps frecency (each picked once by its own name) and 3 apps picks for "gc", through
/// real searches and activations on a fixed clock, then flushes.
pub fn seed_ranking(core: &Core, rx: &Receiver<Block>) {
    for app in support::apps(1000).iter().step_by(3).take(300) {
        pick(core, rx, &app.name, &app.name);
    }
    let gc = search(core, rx, "gc");
    for title in gc.titles.iter().skip(3).take(3) {
        pick(core, rx, "gc", title);
    }
    core.flush(Duration::from_secs(30))
        .unwrap_or_else(|e| panic!("flush: {e}"));
}

/// Adds picks for `count` distinct queries (prefixes of the app names, three letters or more).
pub fn seed_queries(core: &Core, rx: &Receiver<Block>, count: usize) {
    let apps = support::apps(1000);
    let mut seen = HashSet::new();
    'outer: for len in 3.. {
        let before = seen.len();
        for app in &apps {
            let Some(prefix) = app.name.get(..len) else {
                continue;
            };
            if prefix.ends_with(' ') || !seen.insert(prefix.to_owned()) {
                continue;
            }
            let block = search(core, rx, prefix);
            if block.titles.is_empty() {
                continue;
            }
            core.activate(block.query_no, block.number, 0, Pick::Primary)
                .unwrap_or_else(|e| panic!("activate: {e}"));
            if seen.len() >= count {
                break 'outer;
            }
        }
        if seen.len() == before {
            break;
        }
    }
    assert!(seen.len() >= count, "only {} distinct queries", seen.len());
    core.flush(Duration::from_secs(30))
        .unwrap_or_else(|e| panic!("flush: {e}"));
}
