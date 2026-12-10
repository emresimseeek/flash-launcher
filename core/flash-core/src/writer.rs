//! The single writer thread `flash-writer`.
//!
//! Every write to flash.db goes through this one thread and its one connection. Ops arriving
//! within 100 ms of the first one (at most 64) share a transaction, so a burst of picks costs one
//! commit. `Flush` is the barrier tests and the bridge use instead of sleeping.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use flash_store::{
    ClipImageTextSaved, RemovedClip, SetClipPinned, StoreError, WriteOp, WriterConn,
};
use tracing::{info, warn};

use crate::error::Error;
use crate::notice::Notice;
use crate::plugins::clipboard::{self, FORMAT_PNG};
use crate::search::Shared;
#[cfg(test)]
pub(crate) use crate::writer_state::WriterStats;
pub(crate) use crate::writer_state::{
    ClipRemoveJob, Op, Queued, STOP_CAP, ScreenshotTextJob, StopSignal, SyncOp, Unstored,
    fold_title_and_body,
};

/// How long a batch stays open after its first op: coalesces rapid bursts into one commit.
pub(crate) const BATCH_WINDOW: Duration = Duration::from_millis(100);
/// Most ops in one transaction: bounds memory and commit latency under heavy write bursts.
pub(crate) const BATCH_MAX: usize = 64;
/// Extra attempts after `busy_timeout` expires: rides out brief external database locks.
const BUSY_RETRIES: u32 = 2;
/// Pause between `BUSY_RETRIES` attempts: yields the CPU before retrying a busy database.
const BUSY_PAUSE: Duration = Duration::from_millis(100);
/// SQLite busy timeout on the writer connection: long enough to survive a checkpoint without hanging.
// Restored never: once lowered for a stop, the thread exits after its drain.
const BUSY_TIMEOUT: Duration = Duration::from_millis(2000);
/// Pre-allocated capacity for mid-batch flush acknowledgements so writer memory does not depend on timing.
const FLUSH_ACKS_CAP: usize = 4;

type WebVisitCommitHook = Arc<dyn Fn() -> bool + Send + Sync>;
type ClipImageWantedHook = Arc<dyn Fn([u8; 32]) + Send + Sync>;

/// The sending side the core keeps. A clone lets a caller wait for a commit without holding the
/// core's writer lock, which shutdown needs.
#[derive(Clone)]
pub(crate) struct WriterHandle {
    tx: Sender<Op>,
    stop: Arc<StopSignal>,
    unstored: Arc<Unstored>,
    on_web_visit_committed: Arc<OnceLock<WebVisitCommitHook>>,
    on_clip_image_wanted: Arc<OnceLock<ClipImageWantedHook>>,
    image_text_generation: Arc<AtomicU64>,
    #[cfg(test)]
    pub(crate) stats: Arc<WriterStats>,
}

impl WriterHandle {
    /// Registers a callback invoked after any batch containing a web visit commits.
    pub(crate) fn set_on_web_visit_committed(&self, hook: WebVisitCommitHook) {
        let _ = self.on_web_visit_committed.set(hook);
    }

    /// Registers a callback invoked after a batch commits any newly-wanted image clip.
    pub(crate) fn set_on_clip_image_wanted(&self, hook: ClipImageWantedHook) {
        let _ = self.on_clip_image_wanted.set(hook);
    }
    /// Queues one write; a closed channel (shutdown) drops it, which only loses this one pick.
    pub(crate) fn send(&self, op: WriteOp) {
        let _ = self.tx.send(Op::Write(op));
    }

    /// Queues a flush barrier; `ack` hears once every write queued before it is committed.
    pub(crate) fn flush_request(&self, ack: Sender<()>) -> Result<(), Error> {
        self.tx
            .send(Op::Flush(ack))
            .map_err(|_| Error::ShuttingDown)
    }

    /// Commits `ops` and waits for the writer's answer, with no shorter timeout of its own: a
    /// caller that gave up while the writer still committed would report failure for a row that
    /// is on disk. The writer always answers, so the wait is bounded by its own
    /// limits (Busy retries, the 2 s stop cap).
    pub(crate) fn commit(&self, ops: Vec<WriteOp>) -> Result<(), Error> {
        self.send_commit(ops)?
            .recv()
            .map_err(|_| Error::ShuttingDown)?
    }

    // Split from `commit` so a test can tell the writer's own ShuttingDown answer from a sender
    // dropped without one; `commit` maps both to ShuttingDown for the caller.
    pub(crate) fn send_commit(
        &self,
        ops: Vec<WriteOp>,
    ) -> Result<Receiver<Result<(), Error>>, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::Commit { ops, ack }))
            .map_err(|_| Error::ShuttingDown)?;
        #[cfg(test)]
        self.stats.commit_sends.fetch_add(1, Ordering::SeqCst);
        Ok(answer)
    }

    /// Queues one clipboard write with its side files; dropped like `send` after shutdown.
    pub(crate) fn send_clip(&self, queued: Queued) {
        let _ = self.tx.send(Op::Clip(queued));
    }

    /// Clips the writer could not store, for the clipboard plugin.
    pub(crate) fn unstored(&self) -> &Unstored {
        &self.unstored
    }

    /// Queues the orphan sweep.
    pub(crate) fn sweep(&self) {
        let _ = self.tx.send(Op::Sweep);
    }

    /// Removes clips and waits for the writer's answer, with no timeout of its own, like
    /// `commit`.
    pub(crate) fn remove_clips(&self, job: ClipRemoveJob) -> Result<Vec<RemovedClip>, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::ClipRemove { job, ack }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Sets or clears a clip's pinned state on disk and waits for the writer's answer.
    pub(crate) fn set_clip_pinned(
        &self,
        hash: [u8; 32],
        pinned: bool,
        max_pinned: usize,
    ) -> Result<SetClipPinned, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::ClipPin {
                hash,
                pinned,
                max_pinned,
                ack,
            }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Sets or clears a clip's title on disk and updates its FTS row.
    pub(crate) fn set_clip_title(&self, hash: [u8; 32], title: String) -> Result<bool, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::ClipTitle { hash, title, ack }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Replaces every snippet, quicklink and seed mark in one transaction (backup restore).
    pub(crate) fn restore_backup(
        &self,
        snippets: Vec<flash_store::SnippetRow>,
        quicklinks: Vec<flash_store::QuicklinkRow>,
        seeds: Vec<String>,
    ) -> Result<(), Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::RestoreBackup {
                snippets,
                quicklinks,
                seeds,
                ack,
            }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Deletes one calculator history entry on disk after committing any pending batch.
    pub(crate) fn delete_calc_history(&self, hash: [u8; 32]) -> Result<bool, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::CalcHistoryDelete { hash, ack }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Deletes every calculator history entry on disk after committing any pending batch.
    pub(crate) fn clear_calc_history(&self) -> Result<u64, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::CalcHistoryClear { ack }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Deletes one web history entry on disk after committing any pending batch.
    pub(crate) fn delete_web_history(&self, id: i64) -> Result<bool, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::WebHistoryDelete { id, ack }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Deletes every web history entry on disk after committing any pending batch.
    pub(crate) fn clear_web_history(&self) -> Result<u64, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::WebHistoryClear { ack }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    /// Prunes expired and excess web history entries on disk after committing any pending batch.
    pub(crate) fn prune_web_history(
        &self,
        min_last_ms: i64,
        max_entries: usize,
    ) -> Result<u64, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(SyncOp::WebHistoryPrune {
                min_last_ms,
                max_entries,
                ack,
            }))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    fn sync_call<T>(
        &self,
        build: impl FnOnce(Sender<Result<T, Error>>) -> SyncOp,
    ) -> Result<T, Error> {
        let (ack, answer) = mpsc::channel();
        self.tx
            .send(Op::Sync(build(ack)))
            .map_err(|_| Error::ShuttingDown)?;
        answer.recv().map_err(|_| Error::ShuttingDown)?
    }

    pub(crate) fn set_clip_image_text(
        &self,
        hash: [u8; 32],
        state: u8,
        text: String,
    ) -> Result<ClipImageTextSaved, Error> {
        self.sync_call(|ack| SyncOp::ClipImageText {
            hash,
            state,
            text,
            ack,
        })
    }

    /// Returns the current image-text clear generation (bumped after each `ImageTextClearAll`).
    pub(crate) fn image_text_generation(&self) -> u64 {
        self.image_text_generation.load(Ordering::Acquire)
    }

    pub(crate) fn save_screenshot_text(&self, job: ScreenshotTextJob) -> Result<bool, Error> {
        self.sync_call(|ack| SyncOp::ScreenshotTextSave { job, ack })
    }

    pub(crate) fn sync_screenshot_texts(
        &self,
        stale_paths: Vec<String>,
        min_created_ms: i64,
        keep_paths: HashSet<String>,
    ) -> Result<u64, Error> {
        self.sync_call(|ack| SyncOp::ScreenshotTextSync {
            stale_paths,
            min_created_ms,
            keep_paths,
            ack,
        })
    }

    pub(crate) fn clear_all_image_text(&self) -> Result<(), Error> {
        self.sync_call(|ack| SyncOp::ImageTextClearAll { ack })
    }

    /// Asks the thread to finish: commit, drain until the 2 s cap counted from `at` (the moment
    /// shutdown began) runs out, exit. The indexer's drain before it and the writer's share that
    /// cap.
    pub(crate) fn stop_at(&self, at: Instant) {
        self.stop.raise_at(at);
        let _ = self.tx.send(Op::Stop);
    }
}

/// Waits for a flush barrier's answer, at most `timeout`. A writer that exits without
/// answering (shutdown dropped the barrier) is [`Error::ShuttingDown`].
pub(crate) fn wait_flush(done: &Receiver<()>, timeout: Duration) -> Result<(), Error> {
    match done.recv_timeout(timeout) {
        Ok(()) => Ok(()),
        Err(RecvTimeoutError::Timeout) => Err(Error::Timeout { what: "flushing" }),
        Err(RecvTimeoutError::Disconnected) => Err(Error::ShuttingDown),
    }
}

/// Starts `flash-writer` with the migrated connection.
pub(crate) fn spawn(
    conn: WriterConn,
    shared: Arc<Shared>,
    core_id: u64,
    data_dir: PathBuf,
) -> std::io::Result<(WriterHandle, JoinHandle<()>)> {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(StopSignal::default());
    let unstored = Arc::new(Unstored::default());
    let on_web_visit_committed = Arc::new(OnceLock::new());
    let on_clip_image_wanted = Arc::new(OnceLock::new());
    let image_text_generation = Arc::new(AtomicU64::new(1));
    #[cfg(test)]
    let stats = Arc::new(WriterStats::default());
    let mut writer = Writer {
        conn,
        rx,
        stop: Arc::clone(&stop),
        shared,
        core_id,
        batch: Vec::with_capacity(BATCH_MAX),
        dropped: 0,
        acks: Vec::with_capacity(FLUSH_ACKS_CAP),
        held: None,
        data_dir,
        has_failed_side_file: false,
        unstored: Arc::clone(&unstored),
        on_web_visit_committed: Arc::clone(&on_web_visit_committed),
        on_clip_image_wanted: Arc::clone(&on_clip_image_wanted),
        image_text_generation: Arc::clone(&image_text_generation),
        #[cfg(test)]
        stats: Arc::clone(&stats),
    };
    let handle = thread::Builder::new()
        .name("flash-writer".to_owned())
        .spawn(move || writer.run())?;
    Ok((
        WriterHandle {
            tx,
            stop,
            unstored,
            on_web_visit_committed,
            on_clip_image_wanted,
            image_text_generation,
            #[cfg(test)]
            stats,
        },
        handle,
    ))
}

struct Writer {
    conn: WriterConn,
    rx: Receiver<Op>,
    stop: Arc<StopSignal>,
    shared: Arc<Shared>,
    core_id: u64,
    batch: Vec<WriteOp>,
    // Ops lost after the stop was raised; reported in the one shutdown line.
    dropped: usize,
    acks: Vec<Sender<()>>,
    // A sync op that arrived while a batch was open; it runs right after that batch.
    held: Option<SyncOp>,
    // Where side files live.
    data_dir: PathBuf,
    // Set when a side file of the open batch failed; one Io notice per batch.
    has_failed_side_file: bool,
    unstored: Arc<Unstored>,
    on_web_visit_committed: Arc<OnceLock<WebVisitCommitHook>>,
    on_clip_image_wanted: Arc<OnceLock<ClipImageWantedHook>>,
    image_text_generation: Arc<AtomicU64>,
    #[cfg(test)]
    stats: Arc<WriterStats>,
}

/// Why a write with retries gave up.
enum Failure {
    // The stop cap ran out before the database could be written.
    OutOfTime,
    Store(StoreError),
}

/// How one batch ended.
enum Outcome {
    Written(Vec<[u8; 32]>),
    // The stop cap ran out before the database could be written.
    OutOfTime,
    Failed(StoreError),
}

/// The error a failed batch reports; corruption found here is a run-time write, not the
/// start-up open the plain conversion names. A batch holding a clip op names the
/// clipboard.
fn batch_error(err: StoreError, clips: bool) -> Error {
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
fn commit_error(err: StoreError) -> Error {
    match err {
        StoreError::Corrupt => Error::DatabaseCorrupt {
            context: "writing user content",
        },
        other => Error::from(other),
    }
}

impl Writer {
    fn run(&mut self) {
        loop {
            if let Some(deadline) = self.stop.deadline() {
                self.drain(deadline);
                return;
            }
            let Ok(first) = self.rx.recv() else {
                // Every sender is gone: the core is gone, nothing more can arrive.
                self.commit();
                return;
            };
            match first {
                Op::Write(op) => self.batch.push(op),
                Op::Clip(queued) => self.take_clip(queued),
                Op::Flush(ack) => {
                    // Nothing is pending (the batch commits before the next `recv`), so it is
                    // already true that every earlier write is committed.
                    let _ = ack.send(());
                    continue;
                }
                Op::Stop => continue,
                Op::Sync(sync_op) => {
                    self.run_sync(sync_op);
                    continue;
                }
                Op::Sweep => {
                    self.sweep();
                    continue;
                }
            }
            self.collect();
            self.commit();
            if let Some(sync_op) = self.held.take() {
                self.run_sync(sync_op);
            }
        }
    }

    fn run_sync(&mut self, sync_op: SyncOp) {
        match sync_op {
            SyncOp::Commit { ops, ack } => self.run_commit(&ops, &ack),
            SyncOp::ClipRemove { job, ack } => self.run_clip_remove(job, &ack),
            SyncOp::ClipPin {
                hash,
                pinned,
                max_pinned,
                ack,
            } => self.run_clip_pin(hash, pinned, max_pinned, &ack),
            SyncOp::ClipTitle { hash, title, ack } => self.run_clip_title(hash, &title, &ack),
            SyncOp::RestoreBackup {
                snippets,
                quicklinks,
                seeds,
                ack,
            } => self.run_restore_backup(&snippets, &quicklinks, &seeds, &ack),
            SyncOp::CalcHistoryDelete { hash, ack } => self.run_calc_history_delete(hash, &ack),
            SyncOp::CalcHistoryClear { ack } => self.run_calc_history_clear(&ack),
            SyncOp::WebHistoryDelete { id, ack } => self.run_web_history_delete(id, &ack),
            SyncOp::WebHistoryClear { ack } => self.run_web_history_clear(&ack),
            SyncOp::WebHistoryPrune {
                min_last_ms,
                max_entries,
                ack,
            } => self.run_web_history_prune(min_last_ms, max_entries, &ack),
            SyncOp::ClipImageText {
                hash,
                state,
                text,
                ack,
            } => {
                self.commit();
                let outcome = self.retrying(|conn| {
                    conn.set_clip_image_text(&hash, state, &text, fold_title_and_body)
                });
                self.finish_sync(outcome, &ack);
            }
            SyncOp::ScreenshotTextSave { job, ack } => self.run_screenshot_text_save(&job, &ack),
            SyncOp::ScreenshotTextSync {
                stale_paths,
                min_created_ms,
                keep_paths,
                ack,
            } => {
                self.commit();
                let outcome = self.retrying(|conn| {
                    conn.sync_screenshot_texts(&stale_paths, min_created_ms, &keep_paths)
                });
                self.finish_sync(outcome, &ack);
            }
            SyncOp::ImageTextClearAll { ack } => self.run_image_text_clear_all(&ack),
        }
    }

    /// Writes a capture's side files, then adds its row to the batch: a failed rich file
    /// drops only its format bit, a failed image drops the whole op, so no row ever points at a
    /// missing file.
    fn take_clip(&mut self, queued: Queued) {
        let Queued { mut op, files } = queued;
        let mut keep = true;
        for file in &files {
            if clipboard::write_side_file(file).is_ok() {
                continue;
            }
            self.has_failed_side_file = true;
            warn!(
                target: "flash::core",
                core_id = self.core_id,
                kind = if file.format == FORMAT_PNG { "image" } else { "rich" },
                "a clipboard side file could not be written"
            );
            if file.format == FORMAT_PNG {
                keep = false;
            } else if let WriteOp::ClipPut(put) = &mut op {
                put.formats &= !file.format;
            }
        }
        #[cfg(test)]
        if !files.is_empty() {
            self.stats.note("side files written");
        }
        match &op {
            WriteOp::ClipPut(put) if keep => self.unstored.forget(&put.hash),
            WriteOp::ClipPut(put) => {
                // The mirror already shows this clip; until the plugin drops it, it is a row that
                // can never paste, and every repeat copy would only touch a row that never came.
                self.unstored.push(put.hash);
                self.shared.mark_stale();
            }
            _ => {}
        }
        if keep {
            self.batch.push(op);
        }
    }

    /// Removes clips after the pending batch, then deletes their side files (row first, then
    /// file, so a crash leaves an orphan file for the sweep, never a row without its file), and answers.
    fn run_clip_remove(
        &mut self,
        job: ClipRemoveJob,
        ack: &Sender<Result<Vec<RemovedClip>, Error>>,
    ) {
        self.commit();
        let outcome = self.retrying(|conn| match job {
            ClipRemoveJob::One(hash) => conn.remove_clip(&hash).map(|r| r.into_iter().collect()),
            ClipRemoveJob::Clear(mode) => conn.clear_clips(mode),
            ClipRemoveJob::DeleteRecent(since_ms) => conn.delete_recent_clips(since_ms),
        });
        #[cfg(test)]
        self.after_commit();
        let answer = match outcome {
            Ok(removed) => {
                #[cfg(test)]
                self.stats.note("clip rows removed");
                let failed = self.delete_side_files(&removed);
                #[cfg(test)]
                self.stats.note("side files deleted");
                if failed > 0 {
                    warn!(target: "flash::core", core_id = self.core_id, failed, "clipboard side files left for the next sweep");
                }
                Ok(removed)
            }
            Err(Failure::OutOfTime) => {
                self.dropped += 1;
                Err(Error::ShuttingDown)
            }
            Err(Failure::Store(err)) => Err(commit_error(err)),
        };
        let _ = ack.send(answer);
    }

    fn finish_sync<T>(&mut self, outcome: Result<T, Failure>, ack: &Sender<Result<T, Error>>) {
        #[cfg(test)]
        self.after_commit();
        let answer = match outcome {
            Ok(v) => Ok(v),
            Err(Failure::OutOfTime) => {
                self.dropped += 1;
                Err(Error::ShuttingDown)
            }
            Err(Failure::Store(err)) => Err(commit_error(err)),
        };
        let _ = ack.send(answer);
    }

    fn run_clip_pin(
        &mut self,
        hash: [u8; 32],
        pinned: bool,
        max_pinned: usize,
        ack: &Sender<Result<SetClipPinned, Error>>,
    ) {
        self.commit();
        let outcome = self.retrying(|conn| conn.set_clip_pinned(&hash, pinned, max_pinned));
        self.finish_sync(outcome, ack);
    }

    fn run_clip_title(&mut self, hash: [u8; 32], title: &str, ack: &Sender<Result<bool, Error>>) {
        self.commit();
        let outcome = self.retrying(|conn| {
            conn.set_clip_title(&hash, title, |t, text, image_text, kind| {
                let body = if kind == clipboard::ClipKind::Image as u8 {
                    image_text
                } else {
                    text
                };
                fold_title_and_body(t, body)
            })
        });
        self.finish_sync(outcome, ack);
    }

    fn run_restore_backup(
        &mut self,
        snippets: &[flash_store::SnippetRow],
        quicklinks: &[flash_store::QuicklinkRow],
        seeds: &[String],
        ack: &Sender<Result<(), Error>>,
    ) {
        self.commit();
        let outcome = self.retrying(|conn| conn.restore_backup(snippets, quicklinks, seeds));
        self.finish_sync(outcome, ack);
    }

    fn run_calc_history_delete(&mut self, hash: [u8; 32], ack: &Sender<Result<bool, Error>>) {
        self.commit();
        let outcome = self.retrying(|conn| conn.delete_calc_history(&hash));
        self.finish_sync(outcome, ack);
    }

    fn run_calc_history_clear(&mut self, ack: &Sender<Result<u64, Error>>) {
        self.commit();
        let outcome = self.retrying(WriterConn::clear_calc_history);
        self.finish_sync(outcome, ack);
    }

    fn run_web_history_delete(&mut self, id: i64, ack: &Sender<Result<bool, Error>>) {
        self.commit();
        let outcome = self.retrying(|conn| conn.delete_web_history(id));
        self.finish_sync(outcome, ack);
    }

    fn run_web_history_clear(&mut self, ack: &Sender<Result<u64, Error>>) {
        self.commit();
        let outcome = self.retrying(WriterConn::clear_web_history);
        self.finish_sync(outcome, ack);
    }

    fn run_screenshot_text_save(
        &mut self,
        job: &ScreenshotTextJob,
        ack: &Sender<Result<bool, Error>>,
    ) {
        self.commit();
        if job.generation != self.image_text_generation.load(Ordering::Acquire) {
            let _ = ack.send(Ok(false));
            return;
        }
        let fts = (!job.text.is_empty()).then(|| flash_search::fold(&job.text));
        let outcome = self.retrying(|conn| {
            conn.save_screenshot_text(
                &job.path,
                job.size_bytes,
                job.created_ms,
                job.state,
                &job.text,
                fts.as_deref(),
            )
        });
        self.finish_sync(outcome, ack);
    }

    fn run_image_text_clear_all(&mut self, ack: &Sender<Result<(), Error>>) {
        self.commit();
        let outcome = self.retrying(|conn| {
            conn.clear_all_clip_image_text(|t| (!t.is_empty()).then(|| flash_search::fold(t)))?;
            conn.clear_all_screenshot_text()?;
            Ok(())
        });
        if outcome.is_ok() {
            self.image_text_generation.fetch_add(1, Ordering::AcqRel);
        }
        self.finish_sync(outcome, ack);
    }

    fn run_web_history_prune(
        &mut self,
        min_last_ms: i64,
        max_entries: usize,
        ack: &Sender<Result<u64, Error>>,
    ) {
        self.commit();
        let outcome = self.retrying(|conn| conn.prune_web_history(min_last_ms, max_entries));
        self.finish_sync(outcome, ack);
    }

    fn delete_side_files(&self, removed: &[RemovedClip]) -> u64 {
        let mut failed = 0_u64;
        for clip in removed {
            for path in clipboard::side_files_of(&self.data_dir, clip) {
                if clipboard::delete_side_file(&path).is_err() {
                    failed += 1;
                }
            }
        }
        failed
    }

    /// The orphan sweep: counts only in the log.
    fn sweep(&mut self) {
        let conn = &self.conn;
        let swept =
            clipboard::sweep_side_files(&self.data_dir, |hash| conn.clip_hash_formats(hash).ok());
        if swept.tmp_files + swept.orphan_files + swept.failed_deletes > 0 {
            info!(
                target: "flash::core",
                core_id = self.core_id,
                tmp = swept.tmp_files,
                orphans = swept.orphan_files,
                failed = swept.failed_deletes,
                "clipboard side files swept"
            );
        }
        #[cfg(test)]
        self.stats.note("swept");
    }

    /// Fills the batch for up to 100 ms after its first op, 64 ops, a flush or a stop.
    fn collect(&mut self) {
        let closes = Instant::now() + BATCH_WINDOW;
        while self.batch.len() < BATCH_MAX && self.stop.deadline().is_none() {
            let left = closes.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            match self.rx.recv_timeout(left) {
                Ok(Op::Write(op)) => self.batch.push(op),
                Ok(Op::Flush(ack)) => {
                    self.acks.push(ack);
                    return;
                }
                Ok(Op::Clip(queued)) => self.take_clip(queued),
                Ok(Op::Sync(sync_op)) => {
                    self.held = Some(sync_op);
                    return;
                }
                Ok(Op::Sweep) => self.sweep(),
                Ok(Op::Stop) | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return;
                }
            }
        }
    }

    /// After a stop: keep committing what is queued until `deadline`, then drop and count the rest.
    fn drain(&mut self, deadline: Instant) {
        self.commit();
        while Instant::now() < deadline {
            let mut empty = false;
            while self.batch.len() < BATCH_MAX {
                match self.rx.try_recv() {
                    Ok(Op::Write(op)) => self.batch.push(op),
                    Ok(Op::Clip(queued)) => self.take_clip(queued),
                    Ok(Op::Flush(ack)) => self.acks.push(ack),
                    Ok(Op::Stop | Op::Sweep) => {}
                    Ok(Op::Sync(sync_op)) => self.run_sync(sync_op),
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                        empty = true;
                        break;
                    }
                }
            }
            self.commit();
            if empty {
                break;
            }
        }
        while let Ok(op) = self.rx.try_recv() {
            match op {
                Op::Write(_) | Op::Clip(_) => self.dropped += 1,
                Op::Sync(sync_op) => self.dropped += sync_op.drop_shutting_down(),
                Op::Flush(_) | Op::Stop | Op::Sweep => {}
            }
        }
        let dropped = self.dropped;
        if dropped > 0 {
            #[cfg(test)]
            self.stats.dropped.store(dropped, Ordering::SeqCst);
            warn!(target: "flash::core", core_id = self.core_id, dropped, "writes dropped at shutdown");
        }
    }

    /// Writes the batch as one transaction, then answers the flushes that waited for it.
    fn commit(&mut self) {
        if !self.batch.is_empty() {
            let has_web_visit = self
                .batch
                .iter()
                .any(|op| matches!(op, WriteOp::WebHistoryVisit(_)));
            let batch = std::mem::take(&mut self.batch);
            let outcome = self.apply_ops(&batch);
            self.batch = batch;
            #[cfg(test)]
            self.after_commit();
            let stopping = self.stop.deadline().is_some();
            match outcome {
                Outcome::Written(wanted_clips) => {
                    if has_web_visit
                        && let Some(hook) = self.on_web_visit_committed.get()
                        && hook()
                        && !stopping
                    {
                        self.shared.mark_stale();
                    }
                    if !stopping
                        && !wanted_clips.is_empty()
                        && let Some(hook) = self.on_clip_image_wanted.get()
                    {
                        for hash in wanted_clips {
                            hook(hash);
                        }
                    }
                }
                // Only a stop has a cap to run out of. After it nobody hears a notice any more:
                // the search thread that fires them is joined.
                Outcome::OutOfTime => self.dropped += self.batch.len(),
                Outcome::Failed(_) if stopping => self.dropped += self.batch.len(),
                Outcome::Failed(err) => {
                    // The RAM mirror keeps the picks; only the disk copy of this batch is lost.
                    let err = batch_error(err, self.batch.iter().any(WriteOp::is_clip));
                    warn!(
                        target: "flash::core",
                        core_id = self.core_id,
                        ops = self.batch.len(),
                        kind = ?err.kind(),
                        "a write batch was dropped"
                    );
                    self.shared.post(Notice::Error(err));
                }
            }
            self.batch.clear();
        }
        if std::mem::take(&mut self.has_failed_side_file) && self.stop.deadline().is_none() {
            self.shared.post(Notice::Error(Error::Io {
                context: "writing clipboard files",
                source: std::io::Error::other("a side file could not be written"),
            }));
        }
        for ack in self.acks.drain(..) {
            let _ = ack.send(());
        }
    }

    #[cfg(test)]
    fn after_commit(&self) {
        self.stats.commits.fetch_add(1, Ordering::SeqCst);
        self.stats.hold_until_the_cap(&self.stop);
        let delay = self.stats.delay_ms.load(Ordering::SeqCst);
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
    }

    /// One user change after the pending batch: its own transaction, answered with the outcome
    /// and no notice. Past the stop cap it is `ShuttingDown` and counted as dropped.
    fn run_commit(&mut self, ops: &[WriteOp], ack: &Sender<Result<(), Error>>) {
        self.commit();
        let outcome = self.apply_ops(ops);
        #[cfg(test)]
        self.after_commit();
        let answer = match outcome {
            Outcome::Written(_) => Ok(()),
            Outcome::OutOfTime => {
                self.dropped += ops.len();
                Err(Error::ShuttingDown)
            }
            Outcome::Failed(err) => Err(commit_error(err)),
        };
        let _ = ack.send(answer);
    }

    /// [`Writer::retrying`] around one batch.
    fn apply_ops(&mut self, ops: &[WriteOp]) -> Outcome {
        #[cfg(test)]
        {
            self.stats.commits_started.fetch_add(1, Ordering::SeqCst);
            if ops.iter().any(WriteOp::is_clip) {
                self.stats.note("clip batch committed");
            }
        }
        match self.retrying(|conn| conn.apply_returning_wanted_clips(ops)) {
            Ok(wanted) => Outcome::Written(wanted),
            Err(Failure::OutOfTime) => Outcome::OutOfTime,
            Err(Failure::Store(err)) => Outcome::Failed(err),
        }
    }

    /// One transaction with its Busy retries. Once the stop is raised, every attempt waits
    /// for the lock only as long as the 2 s cap has left and is not retried, so a lock held by
    /// another process cannot stretch `flash_core_free` past the cap.
    fn retrying<T>(
        &mut self,
        mut write: impl FnMut(&mut WriterConn) -> Result<T, StoreError>,
    ) -> Result<T, Failure> {
        let mut attempt = 0;
        loop {
            #[cfg(test)]
            let wait_cap = {
                let knob = self.stats.busy_timeout_ms.load(Ordering::SeqCst);
                if knob > 0 && self.stop.deadline().is_none() {
                    Duration::from_millis(knob)
                } else {
                    BUSY_TIMEOUT
                }
            };
            #[cfg(not(test))]
            let wait_cap = BUSY_TIMEOUT;
            let now = Instant::now();
            let deadline = match self.stop.deadline() {
                Some(stop_deadline) => {
                    if stop_deadline <= now {
                        return Err(Failure::OutOfTime);
                    }
                    stop_deadline.min(now + wait_cap)
                }
                None => now + wait_cap,
            };
            self.conn
                .set_busy_deadline(deadline)
                .map_err(Failure::Store)?;
            match write(&mut self.conn) {
                Ok(value) => return Ok(value),
                Err(StoreError::Busy)
                    if attempt < BUSY_RETRIES && self.stop.deadline().is_none() =>
                {
                    attempt += 1;
                    thread::sleep(BUSY_PAUSE);
                }
                Err(err) => return Err(Failure::Store(err)),
            }
        }
    }
}

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
