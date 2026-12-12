//! Shared queue messages, stop deadline tracking, unstored-clip buffer, and test counters for
//! [`crate::writer`].

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use flash_store::{ClipClear, ClipImageTextSaved, RemovedClip, SetClipPinned, StoreError, WriteOp};

use crate::error::Error;
use crate::plugins::clipboard::{ClipCipher, SideFile};

/// How long a stopping writer keeps draining queued ops: caps shutdown wait time.
pub(crate) const STOP_CAP: Duration = Duration::from_secs(2);

/// Waits for a flush barrier's answer, at most `timeout`. A writer that exits without
/// answering (shutdown dropped the barrier) is [`Error::ShuttingDown`].
pub(crate) fn wait_flush(done: &Receiver<()>, timeout: Duration) -> Result<(), Error> {
    match done.recv_timeout(timeout) {
        Ok(()) => Ok(()),
        Err(RecvTimeoutError::Timeout) => Err(Error::Timeout { what: "flushing" }),
        Err(RecvTimeoutError::Disconnected) => Err(Error::ShuttingDown),
    }
}

/// The error a failed batch reports; corruption found here is a run-time write, not the
/// start-up open the plain conversion names. A batch holding a clip op names the
/// clipboard.
pub(crate) fn batch_error(err: StoreError, clips: bool) -> Error {
    match err {
        StoreError::Corrupt => Error::DatabaseCorrupt {
            context: if clips {
                "writing clipboard rows"
            } else {
                "writing ranking rows"
            },
        },
        other => Error::from(other),
    }
}

/// The error a failed commit answers with; it names the write, not the start-up open.
pub(crate) fn commit_error(err: StoreError) -> Error {
    match err {
        StoreError::Corrupt => Error::DatabaseCorrupt {
            context: "writing user content",
        },
        other => Error::from(other),
    }
}

/// Folds an optional user title and body text into one FTS5 index string.
pub(crate) fn fold_title_and_body(title: &str, body: &str) -> Option<String> {
    let mut combined = String::new();
    if !title.is_empty() {
        combined.push_str(&flash_search::fold(title));
    }
    if !body.is_empty() {
        if !combined.is_empty() {
            combined.push(' ');
        }
        combined.push_str(&flash_search::fold(body));
    }
    (!combined.is_empty()).then_some(combined)
}

/// A synchronous writer operation that commits any open batch first, runs on the writer thread,
/// and sends its outcome on `ack`.
pub(crate) enum SyncOp {
    /// User content writes as their own transaction.
    Commit {
        ops: Vec<WriteOp>,
        ack: Sender<Result<(), Error>>,
    },
    /// Clip removal (one clip, clear, or recent window) followed by side-file deletion.
    ClipRemove {
        job: ClipRemoveJob,
        ack: Sender<Result<Vec<RemovedClip>, Error>>,
    },
    /// Pin or unpin one clip synchronously.
    ClipPin {
        hash: [u8; 32],
        pinned: bool,
        max_pinned: usize,
        ack: Sender<Result<SetClipPinned, Error>>,
    },
    /// Set or clear one clip's title and update its FTS row synchronously.
    ClipTitle {
        hash: [u8; 32],
        title: String,
        skip_fts: bool,
        ack: Sender<Result<bool, Error>>,
    },
    /// Encrypt or decrypt every stored clip row, update or wipe `clip_fts`, and migrate side files.
    ClipMigrateEncryption {
        cipher: Arc<ClipCipher>,
        encrypt: bool,
        ack: Sender<Result<(), Error>>,
    },
    /// Replace all snippets, quicklinks, and seed marks in one transaction (backup restore).
    RestoreBackup {
        snippets: Vec<flash_store::SnippetRow>,
        quicklinks: Vec<flash_store::QuicklinkRow>,
        seeds: Vec<String>,
        ack: Sender<Result<(), Error>>,
    },
    /// Delete one calculator history entry synchronously.
    CalcHistoryDelete {
        hash: [u8; 32],
        ack: Sender<Result<bool, Error>>,
    },
    /// Delete all calculator history entries synchronously.
    CalcHistoryClear {
        ack: Sender<Result<u64, Error>>,
    },
    WebHistoryDelete {
        id: i64,
        ack: Sender<Result<bool, Error>>,
    },
    WebHistoryClear {
        ack: Sender<Result<u64, Error>>,
    },
    WebHistoryPrune {
        min_last_ms: i64,
        max_entries: usize,
        ack: Sender<Result<u64, Error>>,
    },
    /// Save OCR text and state on an image clip in state 1 and update its FTS row.
    ClipImageText {
        hash: [u8; 32],
        state: u8,
        text: String,
        skip_fts: bool,
        ack: Sender<Result<ClipImageTextSaved, Error>>,
    },
    /// Save OCR text and state on a screenshot file and update `screenshot_fts`.
    ScreenshotTextSave {
        job: ScreenshotTextJob,
        ack: Sender<Result<bool, Error>>,
    },
    /// Delete stale screenshot text rows and prune deleted files within the fed time range.
    ScreenshotTextSync {
        stale_paths: Vec<String>,
        min_created_ms: i64,
        keep_paths: HashSet<String>,
        ack: Sender<Result<u64, Error>>,
    },
    /// Drop every stored image clip text and screenshot text (Text in Images uninstalled).
    ImageTextClearAll {
        ack: Sender<Result<(), Error>>,
    },
}

impl SyncOp {
    pub(crate) fn drop_shutting_down(self) -> usize {
        match self {
            Self::Commit { ops, ack } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                ops.len()
            }
            Self::ClipRemove { ack, .. } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                1
            }
            Self::ClipPin { ack, .. } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                1
            }
            Self::ClipTitle { ack, .. }
            | Self::CalcHistoryDelete { ack, .. }
            | Self::WebHistoryDelete { ack, .. }
            | Self::ScreenshotTextSave { ack, .. } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                1
            }
            Self::RestoreBackup { ack, .. }
            | Self::ImageTextClearAll { ack }
            | Self::ClipMigrateEncryption { ack, .. } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                1
            }
            Self::CalcHistoryClear { ack }
            | Self::WebHistoryClear { ack }
            | Self::WebHistoryPrune { ack, .. }
            | Self::ScreenshotTextSync { ack, .. } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                1
            }
            Self::ClipImageText { ack, .. } => {
                let _ = ack.send(Err(Error::ShuttingDown));
                1
            }
        }
    }
}

/// What the writer thread receives.
pub(crate) enum Op {
    /// One row write.
    Write(WriteOp),
    /// Commit everything queued before this, then answer.
    Flush(Sender<()>),
    /// A clipboard row and the side files it needs on disk first. The files stay in
    /// this crate, so flash-store stays SQLite-only.
    Clip(Queued),
    /// A synchronous operation that runs after any open batch commits.
    Sync(SyncOp),
    /// Deletes orphan side files; queued once as the first op after start.
    Sweep,
    /// Removes expired unpinned clips older than this Unix-ms cutoff (best-effort background op).
    PruneExpiredClips(i64),
    /// Wakes the thread after [`StopSignal`] was raised.
    Stop,
}

/// A queued clipboard write with its side files.
#[derive(Debug)]
pub(crate) struct Queued {
    pub(crate) op: WriteOp,
    pub(crate) files: Vec<SideFile>,
}

/// Inputs for [`SyncOp::ScreenshotTextSave`].
#[derive(Debug)]
pub(crate) struct ScreenshotTextJob {
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) created_ms: i64,
    pub(crate) state: u8,
    pub(crate) text: String,
    pub(crate) generation: u64,
}

/// What a `ClipRemove` removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClipRemoveJob {
    /// The clip with this hash.
    One([u8; 32]),
    /// Every clip the mode names.
    Clear(ClipClear),
    /// Every unpinned clip last used at or after this Unix ms.
    DeleteRecent(i64),
}

/// Out of band, because a `Stop` queued behind thousands of writes would only be seen after them,
/// and the 2 s cap counts from when shutdown asked.
#[derive(Debug, Default)]
pub(crate) struct StopSignal {
    is_raised: AtomicBool,
    at: OnceLock<Instant>,
}

impl StopSignal {
    pub(crate) fn raise_at(&self, at: Instant) {
        let _ = self.at.set(at);
        self.is_raised.store(true, Ordering::Release);
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        if self.is_raised.load(Ordering::Acquire) {
            self.at.get().map(|at| *at + STOP_CAP)
        } else {
            None
        }
    }
}

/// Clips whose capture the writer dropped because their image could not be written. The
/// clipboard plugin takes them out of its mirror under its own lock, which the writer never takes:
/// delete and clear hold that lock while they wait for the writer.
#[derive(Debug, Default)]
pub(crate) struct Unstored {
    // Read on every clipboard query, so the common case is one load with no lock.
    has_pending: AtomicBool,
    hashes: Mutex<Vec<[u8; 32]>>,
}

impl Unstored {
    pub(crate) fn push(&self, hash: [u8; 32]) {
        let mut hashes = crate::sync::lock(&self.hashes);
        if !hashes.contains(&hash) {
            hashes.push(hash);
        }
        self.has_pending.store(true, Ordering::Release);
    }

    // A later capture of the same clip that did reach the batch: its mirror entry is real again.
    pub(crate) fn forget(&self, hash: &[u8; 32]) {
        if !self.is_pending() {
            return;
        }
        let mut hashes = crate::sync::lock(&self.hashes);
        hashes.retain(|h| h != hash);
        self.has_pending
            .store(!hashes.is_empty(), Ordering::Release);
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.has_pending.load(Ordering::Acquire)
    }

    /// Every hash since the last take; empty, with no allocation, when none is pending.
    pub(crate) fn take(&self) -> Vec<[u8; 32]> {
        if !self.is_pending() {
            return Vec::new();
        }
        let mut hashes = crate::sync::lock(&self.hashes);
        self.has_pending.store(false, Ordering::Release);
        std::mem::take(&mut *hashes)
    }
}

/// Counters and a slowdown knob for the writer tests.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct WriterStats {
    pub(crate) commits: AtomicUsize,
    pub(crate) commits_started: AtomicUsize,
    pub(crate) commit_sends: AtomicUsize,
    pub(crate) dropped: AtomicUsize,
    pub(crate) delay_ms: AtomicU64,
    // Holds the next commit until the stop cap has run out, however late the stop comes, so a
    // test can queue work that is surely past the cap.
    pub(crate) should_hold_past_stop_cap: AtomicBool,
    // Tells the test that whatever it queues from now on waits behind the held commit.
    pub(crate) is_holding: AtomicBool,
    // Replaces the 2 s busy_timeout when non-zero, so a Busy test fails fast.
    pub(crate) busy_timeout_ms: AtomicU64,
    // What the writer did, in order, for the durability-order tests.
    pub(crate) events: Mutex<Vec<&'static str>>,
}

#[cfg(test)]
impl WriterStats {
    pub(crate) fn note(&self, event: &'static str) {
        crate::sync::lock(&self.events).push(event);
    }

    /// Blocks while `should_hold_past_stop_cap` is set and the cap counted from the stop has not run
    /// out. Panics the writer thread past `HOLD_LIMIT`.
    pub(crate) fn hold_until_the_cap(&self, stop: &StopSignal) {
        // Polled: shutdown raises the stop from its own thread and wakes nothing.
        const POLL: Duration = Duration::from_millis(1);
        // A test reaches shutdown within a second or two and the cap is 2 s; a stop that never
        // comes fails here instead of hanging until the test runner's own kill.
        const HOLD_LIMIT: Duration = Duration::from_secs(10);
        if !self.should_hold_past_stop_cap.load(Ordering::SeqCst) {
            return;
        }
        self.is_holding.store(true, Ordering::SeqCst);
        let started = Instant::now();
        while stop
            .deadline()
            .is_none_or(|deadline| Instant::now() < deadline)
        {
            assert!(
                started.elapsed() < HOLD_LIMIT,
                "the held commit saw no stop within {HOLD_LIMIT:?}"
            );
            std::thread::sleep(POLL);
        }
    }
}
