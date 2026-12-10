//! Shared by the flash-core integration tests that drive a real `Core`.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_core::abi::Scope;
use flash_core::settings::{Table, Value};
use flash_core::{
    AppRecord, ClipItem, ClipKind, Core, CoreConfig, DecimalSeparator, Event, EventSink,
    SearchRequest,
};

#[path = "../../../flash-search/benches/support/mod.rs"]
#[expect(dead_code, reason = "only the corpus and case loaders are used here")]
pub mod support;

#[path = "../../src/test_support/block.rs"]
mod block;

pub use block::{Block, Row, read_block};

pub const BLOCK_WAIT: Duration = Duration::from_secs(10);

/// Parses a `tests/search/<name>` TOML fixture into a `Table`.
pub fn load_set(name: &str) -> Table {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/search")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    flash_core::settings::read_document(&text)
        .unwrap_or_else(|e| panic!("parsing {}: {e}", path.display()))
}

/// Optional string lookup on a parsed TOML value.
pub fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Required string lookup on a parsed TOML value.
pub fn req_str<'a>(value: &'a Value, key: &str) -> &'a str {
    str_of(value, key).unwrap_or_else(|| panic!("missing {key}"))
}

/// Titles of every row in `block`, in block order.
pub fn titles_of(block: &Block) -> Vec<String> {
    block.rows.iter().map(|r| r.title.clone()).collect()
}

/// The corpus of tests/search/apps.toml as app records.
pub fn corpus() -> Vec<AppRecord> {
    support::corpus()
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
        .collect()
}

/// Copies 2000 clips that name the corpus apps ("Safari note 12"), so a root case that ever saw
/// a clip would show it: the clipboard answers only in its own scope.
pub fn capture_clips(core: &Core, apps: &[AppRecord]) {
    for i in 0..2000 {
        let name = apps
            .get(i % apps.len().max(1))
            .map_or("clip", |a| a.name.as_str());
        let text = format!("{name} note {i}");
        core.clipboard_changed(&ClipItem {
            kind: ClipKind::Text,
            text: &text,
            html: &[],
            rtf: &[],
            png: &[],
            paths: &[],
            source_app: "",
        })
        .unwrap_or_else(|e| panic!("capture: {e}"));
    }
}

/// A fresh scratch folder for one test.
pub fn scratch(name: &str) -> PathBuf {
    flash_testkit::held("core-tests", name)
}

/// A running core whose result blocks arrive on `rx`.
pub struct Live {
    pub core: Core,
    rx: Receiver<Block>,
}

impl Live {
    /// Starts a core with `config`, wiring its `events` sink to the block channel.
    pub fn start_with(config: CoreConfig) -> Live {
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
            events: Some(sink),
            ..config
        })
        .unwrap_or_else(|e| panic!("core: {e}"));
        Live { core, rx }
    }

    /// With the corpus synced and 2000 clips captured.
    pub fn start(name: &str, sep: DecimalSeparator) -> Live {
        let live = Live::start_with(CoreConfig {
            data_dir: scratch(name),
            decimal_separator: sep,
            ..CoreConfig::default()
        });
        let apps = corpus();
        live.core
            .apps_sync(&apps)
            .unwrap_or_else(|e| panic!("sync: {e}"));
        capture_clips(&live.core, &apps);
        live
    }

    pub fn search(&self, text: &str) -> Block {
        self.search_in(text, Scope::Root, 1)
    }

    /// The `blocks`-th block of `text` in `scope`.
    pub fn search_in(&self, text: &str, scope: Scope, blocks: usize) -> Block {
        let n = self
            .core
            .search(&SearchRequest {
                text,
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap_or_else(|e| panic!("search {text:?}: {e}"));
        let mut got = 0;
        loop {
            match self.rx.recv_timeout(BLOCK_WAIT) {
                Ok(block) if block.query_no == n => {
                    got += 1;
                    if got == blocks {
                        return block;
                    }
                }
                Ok(_) => {}
                Err(e) => panic!("no block for {text:?}: {e}"),
            }
        }
    }

    /// Waits up to `BLOCK_WAIT` for one block of `query_no`.
    pub fn block(&self, query_no: u64) -> Option<Block> {
        let deadline = Instant::now() + BLOCK_WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(block) if block.query_no == query_no => return Some(block),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }

    /// Up to `wanted` blocks of `text` in `scope`.
    pub fn blocks(&self, text: &str, scope: Scope, wanted: usize) -> Vec<Block> {
        self.blocks_with_kinds(text, scope, 0, wanted)
    }

    pub fn blocks_with_kinds(
        &self,
        text: &str,
        scope: Scope,
        clip_kinds: u32,
        wanted: usize,
    ) -> Vec<Block> {
        let n = self
            .core
            .search(&SearchRequest {
                text,
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds,
                tag: "",
            })
            .unwrap_or_else(|e| panic!("search {text:?}: {e}"));
        (0..wanted).filter_map(|_| self.block(n)).collect()
    }

    /// Every row of every block of a root query until `quiet` passes without one, plus the last
    /// block alone.
    pub fn search_all(&self, text: &str, quiet: Duration) -> (Vec<Row>, Block) {
        let n = self
            .core
            .search(&SearchRequest {
                text,
                scope: Scope::Root,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap_or_else(|e| panic!("search {text:?}: {e}"));
        let mut rows = Vec::new();
        let mut last: Option<Block> = None;
        loop {
            let wait = if last.is_some() { quiet } else { BLOCK_WAIT };
            match self.rx.recv_timeout(wait) {
                Ok(block) if block.query_no == n => {
                    rows.extend(block.rows.iter().cloned());
                    last = Some(block);
                }
                Ok(_) => {}
                Err(e) => match last {
                    Some(block) => return (rows, block),
                    None => panic!("no block for {text:?}: {e}"),
                },
            }
        }
    }
}
