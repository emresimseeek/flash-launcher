//! Shared fixture and helpers for the clipboard plugin tests.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_search::fold;
use flash_store::ClipPut;

use super::capture::hash_of;
use super::{ClipItem, ClipKind, ClipboardPlugin, hex};
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::core::Core;
use crate::error::ErrorKind;
use crate::search::SearchRequest;
use crate::test_support::block::Block;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::records::seed_writer;
use crate::test_support::start::{config, temp_dir_in};
use crate::test_support::wait::{EVENT_WAIT, notice_barrier};

pub(super) const T0: i64 = 1_764_000_000_000;
pub(super) const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
];
const CLIP_FLUSH_WAIT: Duration = Duration::from_secs(10);

pub(super) fn temp_dir(name: &str) -> PathBuf {
    temp_dir_in("flash-core-clipboard", name)
}

pub(super) fn start_in(dir: &Path, clock: &Arc<CoreClock>) -> (Core, Receiver<Got>) {
    let (events, rx) = channel_sink();
    let core = Core::new(config(dir, Some(events), clock)).unwrap();
    (core, rx)
}

pub(super) struct Fixture {
    pub(super) core: Arc<Core>,
    pub(super) rx: Receiver<Got>,
    pub(super) clock: Arc<CoreClock>,
    pub(super) dir: PathBuf,
    pub(super) now: Mutex<i64>,
    // Error events the block helpers passed over, so `errors` still sees them.
    seen_errors: Mutex<Vec<ErrorKind>>,
}

pub(super) fn fixture(name: &str) -> Fixture {
    let dir = temp_dir(name);
    let clock = Arc::new(CoreClock::fixed(T0));
    let (core, rx) = start_in(&dir, &clock);
    Fixture {
        core: Arc::new(core),
        rx,
        clock,
        dir,
        now: Mutex::new(T0),
        seen_errors: Mutex::new(Vec::new()),
    }
}

pub(super) fn text_item(text: &str) -> ClipItem<'_> {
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

impl Fixture {
    /// Drops this core and starts a fresh one on the same data folder and fake clock.
    pub(super) fn restart(self) -> Fixture {
        let dir = self.dir.clone();
        let clock = Arc::clone(&self.clock);
        let now = *self.now.lock().unwrap();
        drop(self);
        let (core, rx) = start_in(&dir, &clock);
        Fixture {
            core: Arc::new(core),
            rx,
            clock,
            dir,
            now: Mutex::new(now),
            seen_errors: Mutex::new(Vec::new()),
        }
    }

    /// Moves the fake clock one second on, so every copy has its own last use.
    pub(super) fn tick(&self) -> i64 {
        let mut now = self.now.lock().unwrap();
        *now += 1000;
        self.clock.set_fake(*now);
        *now
    }

    pub(super) fn copy(&self, item: &ClipItem<'_>) {
        self.tick();
        self.core.clipboard_changed(item).unwrap();
    }

    pub(super) fn copy_text(&self, text: &str) {
        self.copy(&text_item(text));
    }

    pub(super) fn flush(&self) {
        self.core.flush(CLIP_FLUSH_WAIT).unwrap();
    }

    pub(super) fn search(&self, text: &str, scope: Scope, limit: u32) -> u64 {
        self.core
            .search(&SearchRequest {
                text,
                scope,
                limit,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap()
    }

    /// The next block of `query_no`, skipping other events.
    pub(super) fn block(&self, query_no: u64) -> Block {
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Got::Results {
                    query_no: q,
                    block_no,
                    rows,
                    ..
                }) if q == query_no => {
                    return Block {
                        query_no: q,
                        block_no,
                        rows,
                    };
                }
                Ok(Got::Error { kind, .. }) => self.seen_errors.lock().unwrap().push(kind),
                Ok(_) => {}
                Err(e) => panic!("no block for query {query_no}: {e}"),
            }
        }
    }

    /// The first block of `query_no` and any more that arrive before a notice barrier.
    pub(super) fn blocks(&self, query_no: u64) -> Vec<Block> {
        let mut out = vec![self.block(query_no)];
        out.extend(self.more(query_no));
        out
    }

    /// Any further blocks of `query_no` that arrive before a notice barrier, without superseding
    /// the query under test.
    pub(super) fn more(&self, query_no: u64) -> Vec<Block> {
        let mut out = Vec::new();
        for ev in notice_barrier(&self.core, &self.rx) {
            match ev {
                Got::Results {
                    query_no: q,
                    block_no,
                    rows,
                    ..
                } if q == query_no => {
                    out.push(Block {
                        query_no: q,
                        block_no,
                        rows,
                    });
                }
                Got::Error { kind, .. } => self.seen_errors.lock().unwrap().push(kind),
                _ => {}
            }
        }
        out
    }

    /// Both blocks of a clipboard query.
    pub(super) fn clip_blocks(&self, text: &str) -> (Block, Block) {
        let n = self.search(text, Scope::Clipboard, 0);
        let first = self.block(n);
        let second = self.block(n);
        (first, second)
    }

    pub(super) fn browse(&self) -> Vec<String> {
        let n = self.search("", Scope::Clipboard, 0);
        self.block(n).titles()
    }

    /// All error events seen so far plus any posted before a notice barrier.
    pub(super) fn errors(&self) -> Vec<ErrorKind> {
        let mut out = std::mem::take(&mut *self.seen_errors.lock().unwrap());
        for ev in notice_barrier(&self.core, &self.rx) {
            if let Got::Error { kind, .. } = ev {
                out.push(kind);
            }
        }
        out
    }

    pub(super) fn plugin(&self) -> Arc<ClipboardPlugin> {
        self.core.test_clipboard().unwrap()
    }

    pub(super) fn put_on_disk(&self, puts: &[ClipPut]) {
        let mut writer = seed_writer(&self.dir);
        writer.put_clips(puts).unwrap();
    }
}

pub(super) fn id_of(text: &str) -> String {
    hex(&hash_of(ClipKind::Text, text, &[], &[]))
}

pub(super) fn disk_put(text: &str, at_ms: i64) -> ClipPut {
    ClipPut {
        hash: hash_of(ClipKind::Text, text, &[], &[]),
        kind: 1,
        text: text.to_owned(),
        fts_body: Some(fold(text)),
        formats: 0,
        source_app: String::new(),
        at_ms,
        width: 0,
        height: 0,
        image_text_wanted: false,
        tags: String::new(),
    }
}
