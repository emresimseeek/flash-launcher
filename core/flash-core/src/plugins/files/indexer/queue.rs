//! Queue types, shared control flags and handle for the indexer thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use tracing::{info, warn};

use super::super::{FileChangeKind, FilesShared, MAX_CHANGE_TEXT_BYTES};
use super::Indexer;
use crate::error::Error;
use crate::notice::Notice;
use crate::ranking::Ranking;
use crate::search::Shared;
use crate::writer::WriterHandle;

/// Present while a scan the core queued for lost events has not finished.
pub(crate) const SCAN_OWED_FILE: &str = "files.rescan";

/// Where the owed-scan marker of the index folder `dir` lives.
pub(crate) fn scan_owed_path(dir: &Path) -> PathBuf {
    dir.join(SCAN_OWED_FILE)
}

/// One change, its paths as ranges of the batch's text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OwnedChange {
    pub(crate) kind: FileChangeKind,
    pub(crate) is_dir: bool,
    pub(crate) path: (u32, u32),
    pub(crate) old: (u32, u32),
}

/// One batch, copied out of the caller's memory in two allocations.
#[derive(Debug, Default)]
pub(crate) struct OwnedBatch {
    pub(crate) text: String,
    pub(crate) changes: Vec<OwnedChange>,
    pub(crate) cursor: u64,
}

impl OwnedBatch {
    pub(crate) fn push_text(&mut self, s: &str) -> (u32, u32) {
        let start = u32::try_from(self.text.len()).unwrap_or(u32::MAX);
        self.text.push_str(s);
        (start, u32::try_from(s.len()).unwrap_or(0))
    }

    pub(super) fn get(&self, (start, len): (u32, u32)) -> &str {
        let s = start as usize;
        self.text.get(s..s + len as usize).unwrap_or("")
    }
}

/// The indexer's queue, processed in order.
pub(crate) enum IndexOp {
    Load,
    Scan(u64),
    Batch(OwnedBatch),
    // The blocked list changed: entries below a blocked path go. Queued like a batch, so it
    // always runs after the load and in order with the batches around it.
    SetBlocked,
    // `[files] exclude` changed: entries at or below an excluded path go at once.
    SetExcluded,
    Flush(Sender<()>),
    Stop,
}

/// What the core and the indexer thread share besides the queue.
#[derive(Debug, Default)]
pub(super) struct Control {
    // The newest scan request; an older queued Scan is skipped and a running walk stops.
    pub(super) latest_scan: AtomicU64,
    pub(super) is_scan_cancelled: AtomicBool,
    // Raised by stop only: a folder rescan inside a batch must not end because a scan was asked for.
    pub(super) should_stop_walks: AtomicBool,
    pub(super) stop_deadline: OnceLock<Instant>,
    pub(super) pending_text_bytes: AtomicUsize,
    // Set when a batch over the text cap was replaced by a rescan, until that rescan runs.
    pub(super) has_overflowed: AtomicBool,
    // A scan is walking or writing its base.
    pub(super) is_scanning: AtomicBool,
    // A scan for lost events waits behind the running one; at most one ever waits.
    pub(super) has_follow_up: AtomicBool,
    // The waiting-text cap; 0 means the shipped one. Tests lower it to cause an overflow cheaply.
    #[cfg(test)]
    pub(super) text_cap_bytes: AtomicUsize,
    // The owed-scan marker; empty in a handle without an index folder.
    pub(super) owed: PathBuf,
}

impl Control {
    pub(super) fn stopping(&self) -> bool {
        self.stop_deadline.get().is_some()
    }

    // A base being written is thrown away for a stop or a newer scan request: the scan
    // replaces it anyway, and quitting must not wait for it.
    pub(super) fn base_unwanted(&self) -> bool {
        self.stopping() || self.is_scan_cancelled.load(Ordering::Acquire)
    }

    pub(super) fn past_deadline(&self) -> bool {
        self.stop_deadline
            .get()
            .is_some_and(|d| Instant::now() >= *d)
    }

    // Written before any later cursor can be journaled: from then on the persisted cursor no
    // longer says which events the index holds, so a restart must ask for the scan again.
    pub(super) fn owe_scan(&self) {
        if !self.owed.as_os_str().is_empty() && std::fs::write(&self.owed, b"").is_err() {
            warn!(target: "flash::core", "the owed-scan marker could not be written");
        }
    }
}

/// The core's end of the indexer.
#[derive(Debug, Clone)]
pub(crate) struct IndexerHandle {
    tx: Sender<IndexOp>,
    ctl: Arc<Control>,
}

impl IndexerHandle {
    fn next_scan_seq(&self) -> u64 {
        self.ctl.latest_scan.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Queues a scan; a running one stops at its next folder and the newest wins.
    pub(crate) fn scan(&self) -> Result<(), Error> {
        let seq = self.next_scan_seq();
        // Raised after bumping the sequence so a scan just starting cannot clear this cancel and
        // run to completion.
        self.ctl.is_scan_cancelled.store(true, Ordering::Release);
        self.tx
            .send(IndexOp::Scan(seq))
            .map_err(|_| Error::ShuttingDown)
    }

    /// Queues a scan for events that were lost. A scan that is already running is not stopped: it
    /// may have missed them, so one more scan waits behind it, and a flood of lost events during
    /// a long scan can never restart it forever. The owed marker is written first.
    pub(crate) fn scan_for_lost_events(&self) -> Result<(), Error> {
        self.ctl.owe_scan();
        if !self.ctl.is_scanning.load(Ordering::Acquire) {
            self.scan()?;
            info!(
                target: "flash::core",
                waits_behind_scan = 0_u8,
                "a full rescan for lost file changes is queued"
            );
            return Ok(());
        }
        if self.ctl.has_follow_up.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let seq = self.next_scan_seq();
        self.tx
            .send(IndexOp::Scan(seq))
            .map_err(|_| Error::ShuttingDown)?;
        info!(
            target: "flash::core",
            waits_behind_scan = 1_u8,
            "a full rescan for lost file changes is queued"
        );
        Ok(())
    }

    /// Queues the removal of entries below the blocked paths.
    pub(crate) fn set_blocked(&self) -> Result<(), Error> {
        self.tx
            .send(IndexOp::SetBlocked)
            .map_err(|_| Error::ShuttingDown)
    }

    /// Queues the immediate removal of entries at or below excluded paths.
    pub(crate) fn set_excluded(&self) -> Result<(), Error> {
        self.tx
            .send(IndexOp::SetExcluded)
            .map_err(|_| Error::ShuttingDown)
    }

    #[cfg(test)]
    pub(crate) fn test_set_text_cap(&self, cap: usize) {
        self.ctl.text_cap_bytes.store(cap, Ordering::Release);
    }

    fn text_cap(&self) -> usize {
        #[cfg(test)]
        {
            let cap = self.ctl.text_cap_bytes.load(Ordering::Acquire);
            if cap > 0 {
                return cap;
            }
        }
        #[cfg(not(test))]
        let _ = self;
        MAX_CHANGE_TEXT_BYTES
    }

    /// Queues one batch and returns at once. Past the waiting-text cap the batch is dropped and a
    /// full rescan is queued instead; the count of dropped changes is returned.
    pub(crate) fn batch(&self, batch: OwnedBatch) -> Result<usize, Error> {
        let len = batch.text.len();
        let waiting = self.ctl.pending_text_bytes.load(Ordering::Acquire);
        if waiting.saturating_add(len) > self.text_cap() {
            let dropped = batch.changes.len();
            if !self.ctl.has_overflowed.swap(true, Ordering::AcqRel) {
                warn!(target: "flash::core", dropped, "file changes over the queue cap; a full rescan is queued");
                self.scan_for_lost_events()?;
            }
            return Ok(dropped);
        }
        self.ctl.pending_text_bytes.fetch_add(len, Ordering::AcqRel);
        self.tx
            .send(IndexOp::Batch(batch))
            .map_err(|_| Error::ShuttingDown)?;
        Ok(0)
    }

    /// Queues a barrier; `ack` hears once every op queued before it is done.
    pub(crate) fn flush(&self, ack: Sender<()>) -> Result<(), Error> {
        self.tx
            .send(IndexOp::Flush(ack))
            .map_err(|_| Error::ShuttingDown)
    }

    /// Stops the thread: a running walk quits, queued batches still apply until `deadline`.
    pub(crate) fn stop(&self, deadline: Instant) {
        let _ = self.ctl.stop_deadline.set(deadline);
        self.ctl.is_scan_cancelled.store(true, Ordering::Release);
        self.ctl.should_stop_walks.store(true, Ordering::Release);
        let _ = self.tx.send(IndexOp::Stop);
    }

    /// Whether shutdown has asked running walks to stop.
    #[cfg(test)]
    pub(crate) fn is_stopping_walks(&self) -> bool {
        self.ctl.should_stop_walks.load(Ordering::Acquire)
    }
}

/// What the indexer thread needs from the core.
pub(crate) struct IndexerConfig {
    pub(crate) dir: PathBuf,
    pub(crate) files: Arc<FilesShared>,
    pub(crate) search: Arc<Shared>,
    pub(crate) ranking: Arc<Ranking>,
    pub(crate) writer: WriterHandle,
    pub(crate) core_id: u64,
}

/// Starts `flash-index` and queues its `Load`. `Core::new` touches no index file itself,
/// so start-up time does not grow with the index.
pub(crate) fn spawn(config: IndexerConfig) -> std::io::Result<(IndexerHandle, JoinHandle<()>)> {
    let (tx, rx) = mpsc::channel();
    let ctl = Arc::new(Control {
        owed: scan_owed_path(&config.dir),
        ..Control::default()
    });
    let handle = IndexerHandle {
        tx: tx.clone(),
        ctl: Arc::clone(&ctl),
    };
    let _ = config.files.notices.set(Arc::clone(&config.search));
    let _ = tx.send(IndexOp::Load);
    let indexer = Indexer::new(config, ctl, rx, handle.clone());
    let thread = thread::Builder::new()
        .name("flash-index".to_owned())
        .spawn(move || indexer.run())?;
    Ok((handle, thread))
}

// Every publish that can change what a `files:` key resolves to runs this, or a shortcut armed
// before it keeps a stale dangling pair.
pub(super) fn published(files: &FilesShared) {
    if let Some(hook) = files.on_published.get() {
        hook();
    }
}

/// Posts one `INDEX_PROGRESS` notice with the current status; a waiting one is replaced.
pub(crate) fn post_progress(files: &FilesShared) {
    #[cfg(test)]
    crate::sync::lock(&files.posted).push(files.status().state);
    if let Some(search) = files.notices.get() {
        search.post(Notice::IndexProgress(files.status()));
    }
}
