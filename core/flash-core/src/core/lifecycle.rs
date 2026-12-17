//! Core flush and ordered shutdown.

use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::error;

use super::{Core, MAX_FLUSH};
use crate::error::Error;
use crate::sync::lock;
use crate::writer;

impl Core {
    // The apps ask for row lists on their main thread once per delivered block, so these calls
    // read the flag the key path reads instead of taking the workers lock. Shutdown sets it before
    // the workers flag, so it refuses no later.
    pub(super) fn refuse_when_closing_lock_free(&self) -> Result<(), Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        Ok(())
    }

    pub(super) fn refuse_when_closing(&self) -> Result<(), Error> {
        if lock(&self.workers).is_closing {
            return Err(Error::ShuttingDown);
        }
        Ok(())
    }

    /// Returns once every file batch and scan queued before the call is done and every write queued
    /// before it is on disk, so a running scan counts toward `timeout`. Expiry is
    /// [`Error::Timeout`]; once shutdown has started it is [`Error::ShuttingDown`]. Safe inside
    /// the event callback: callbacks run on the search thread, never on the writer.
    pub fn flush(&self, timeout: Duration) -> Result<(), Error> {
        if timeout.is_zero() || timeout > MAX_FLUSH {
            return Err(Error::InvalidArgument { what: "timeout" });
        }
        if lock(&self.workers).is_closing {
            return Err(Error::ShuttingDown);
        }
        let started = Instant::now();
        // The indexer first: a rename's ranking writes reach the writer before its own barrier.
        let indexer = lock(&self.indexer).as_ref().map(|(h, _)| h.clone());
        if let Some(indexer) = indexer {
            let (ack, done) = std::sync::mpsc::channel();
            indexer.flush(ack)?;
            writer::wait_flush(&done, timeout)?;
        }
        let timeout = timeout.saturating_sub(started.elapsed());
        if timeout.is_zero() {
            return Err(Error::Timeout { what: "flushing" });
        }
        let guard = lock(&self.writer);
        let Some((writer, _)) = guard.as_ref() else {
            return Err(Error::ShuttingDown);
        };
        // Sent under the lock (cheap), waited on outside it, so shutdown is never blocked by a
        // flush that waits.
        let (ack, done) = std::sync::mpsc::channel();
        writer.flush_request(ack)?;
        drop(guard);
        writer::wait_flush(&done, timeout)
    }

    // Joining ourselves would deadlock; freeing from the callback is a misuse, this only keeps a
    // misuse from hanging.
    fn join(&self, worker: JoinHandle<()>) {
        if worker.thread().id() == thread::current().id() {
            error!(
                target: "flash::core",
                core_id = self.id,
                "core freed from inside its own event callback"
            );
            return;
        }
        if worker.join().is_err() {
            error!(target: "flash::core", core_id = self.id, "a core thread panicked");
        }
    }

    /// Refuses new background work and stops every core thread in a fixed order, so no event
    /// fires after this returns. Idempotent; `Drop` calls it too.
    ///
    /// It takes `&self` because callbacks still hold the core while they finish: the bridge
    /// calls this before it drops the handle, so nothing is borrowed mutably while they run.
    pub fn shutdown(&self) {
        let started = Instant::now();
        // Before the workers lock, so the key path sees it without ever taking that lock.
        self.is_closing.store(true, Ordering::Release);
        lock(&self.workers).is_closing = true;
        // Stop cloud callbacks immediately (waits only for an in-flight host/event call, never
        // for the network).
        if let Some(cloud) = &self.cloud {
            cloud.shutdown();
        }
        self.calendar.shutdown();
        self.agents.shutdown();
        self.ai.shutdown();
        self.mcp.shutdown();
        self.browser_bridge.shutdown();
        self.studio.shutdown();
        self.oauth.close();
        if let Some(rates) = &self.rates {
            rates.shutdown();
        }
        if let Some(store) = &self.store {
            store.runtime().stop();
        }
        // Lock Bitwarden within its bounded quit wait before stopping other short-lived programs.
        if let Some(passwords) = &self.passwords {
            passwords.shutdown_bitwarden_lock();
        }
        // Stop any running short-lived programs immediately so their trees die while the writer drains.
        self.program_runs.stop_all();
        if let Some(projects) = &self.projects {
            projects.shutdown();
        }
        if let Some(obsidian) = &self.obsidian {
            obsidian.shutdown();
        }
        if let Some(browser_history) = &self.browser_history {
            browser_history.shutdown();
        }
        if let Some(bookmarks) = &self.bookmarks {
            bookmarks.shutdown();
        }
        if let Some(browser_tabs) = &self.browser_tabs {
            browser_tabs.leave_scope();
        }
        // A share left open would keep its port reachable on the LAN after the app quit.
        if let Some(lan_drop) = self.pack36_b.lan_drop_state() {
            lan_drop.stop_share();
        }
        // A manifest read that returns after this changes nothing, deletes nothing, posts nothing.
        if let Some(external) = &self.external {
            external.stop_loader();
        }
        // The watcher only posts notices, but stopping it first means no reload can start
        // while the threads below wind down.
        if let Some(watcher) = lock(&self.watcher).take() {
            watcher.stop();
        }
        // The search thread is told first so it stops at its next checkpoint, not after a whole
        // query; once it is joined, nothing can call the app any more.
        self.search.close();
        if let Some(handle) = lock(&self.search_thread).take() {
            self.join(handle);
        }
        // No search can ask a plugin for rows any more; the plugins wind down while the indexer
        // and the writer drain. Drain every in-flight Core capability worker (and cancel pending OS
        // RPC calls) BEFORE tearing down memory-mapped index views, SQLite readers, and the writer.
        if let Some(external) = &self.external {
            external.begin_stop();
            external.drain_core_caps(started + writer::STOP_CAP);
        }
        // Before the writer, so a rename's ranking writes still reach it; queued batches apply only
        // until the deadline the writer shares.
        if let Some((indexer, handle)) = lock(&self.indexer).take() {
            indexer.stop(started + writer::STOP_CAP);
            self.join(handle);
        }
        // Release any memory-mapped file index view once search and indexer threads have stopped.
        if let Some(files) = &self.files {
            files.clear_view();
        }
        // Before the writer, so its connection closes last and removes the WAL.
        if let Some(clipboard) = &self.clipboard {
            clipboard.detach_readers();
        }
        if let Some(screenshots) = &self.screenshots {
            screenshots.detach_readers();
        }
        if let Some(calc_history) = &self.calc_history {
            calc_history.detach_reader();
        }
        if let Some(web_history) = &self.web_history {
            web_history.detach_reader();
        }
        // Bounded by the writer's own 2 s cap.
        let writer = lock(&self.writer).take();
        if let Some((writer, handle)) = writer {
            writer.stop_at(started);
            self.join(handle);
        }
        // Inside the deadline the indexer and the writer already share, never past it.
        if let Some(external) = &self.external {
            external.finish_stop(started + writer::STOP_CAP);
        }
        loop {
            let batch = std::mem::take(&mut lock(&self.workers).handles);
            if batch.is_empty() {
                return;
            }
            // Joined outside the lock: a callback that re-enters takes it and must not deadlock.
            for worker in batch {
                self.join(worker);
            }
        }
    }
}
