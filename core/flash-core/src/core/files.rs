//! File-index methods on `Core`.

use flash_index::Priority as IndexPriority;

use super::Core;
use crate::error::Error;
use crate::plugins::files::{self, FileChange, FilesPlugin, IndexRoot, IndexStatus, IndexerHandle};
use crate::sync::lock;

impl Core {
    fn files_plugin(&self) -> Result<&FilesPlugin, Error> {
        self.builtin(self.files.as_ref(), "files")
    }

    fn indexer(&self) -> Result<IndexerHandle, Error> {
        self.files_plugin()?;
        lock(&self.indexer)
            .as_ref()
            .map(|(h, _)| h.clone())
            .ok_or(Error::ShuttingDown)
    }

    /// Queues a walk of the `[files]` roots on the indexer thread and returns at once.
    /// Progress arrives as [`crate::Event::IndexProgress`]; a scan asked for while one runs
    /// replaces it. The core never scans on its own.
    pub fn index_scan(&self) -> Result<(), Error> {
        self.indexer()?.scan()
    }

    /// Hands one batch of OS file changes to the indexer and returns at once: the
    /// batch is checked and copied (one text buffer, one record vector), never applied here. A
    /// path that is not absolute or has an empty, `.` or `..` component is
    /// [`Error::InvalidArgument`] for the whole call, and nothing is applied. `cursor` (0 = none)
    /// is the OS position after this batch.
    pub fn files_changed(&self, changes: &[FileChange<'_>], cursor: u64) -> Result<(), Error> {
        let indexer = self.indexer()?;
        let batch = files::own_batch(changes, cursor)?;
        let dropped = indexer.batch(batch)?;
        if dropped > 0
            && let Some(files) = &self.files
        {
            files.shared().add_skipped(dropped as u64);
        }
        Ok(())
    }

    /// Replaces the folders the app cannot read without a system prompt: walks list such a folder
    /// but never open, stat or list it or anything below it, a change there is skipped and
    /// counted before the disk is touched, and entries already indexed below it are removed by
    /// the indexer, after its load. A root at or below a blocked path is listed and never read. The
    /// list is not persisted: the app sets it after every start, before its first scan or batch.
    /// Up to 64 paths, each absolute with no empty, `.` or `..` component and at most 4096 bytes;
    /// anything else is [`Error::InvalidArgument`] and nothing changes.
    pub fn files_set_blocked(&self, paths: &[&str]) -> Result<(), Error> {
        let files = self.files_plugin()?;
        if paths.len() > files::MAX_BLOCKED {
            return Err(Error::InvalidArgument {
                what: "paths.count",
            });
        }
        if paths.iter().any(|p| {
            p.is_empty() || p.len() > files::MAX_CHANGE_PATH_BYTES || !files::is_clean_absolute(p)
        }) {
            return Err(Error::InvalidArgument { what: "paths.path" });
        }
        if files.set_blocked(paths) {
            self.indexer()?.set_blocked()?;
        }
        let blocked = flash_index::Blocked::new(paths.iter().map(|s| (*s).to_owned()));
        if let Some(projects) = &self.projects {
            projects.set_blocked(blocked.clone());
        }
        if let Some(obsidian) = &self.obsidian {
            obsidian.set_blocked(blocked.clone());
        }
        if let Some(browser_history) = &self.browser_history {
            browser_history.set_blocked(blocked.clone());
        }
        if let Some(bookmarks) = &self.bookmarks {
            bookmarks.set_blocked(blocked);
        }
        Ok(())
    }

    /// Sets how hard scans and the indexer work. A running walk takes the change at the next
    /// folder each of its threads reads; search threads are never touched.
    pub fn set_index_priority(&self, priority: IndexPriority) -> Result<(), Error> {
        self.files_plugin()?.set_priority(priority);
        Ok(())
    }

    /// Lowers the indexer's waiting-text cap so a test can overflow it with a few changes.
    #[cfg(test)]
    pub(crate) fn test_set_index_text_cap(&self, cap: usize) -> Result<(), Error> {
        self.indexer()?.test_set_text_cap(cap);
        Ok(())
    }

    /// Counts changes the bridge skipped before they reached [`Core::files_changed`] (paths that
    /// are not UTF-8), so the status reports them.
    pub fn count_skipped_changes(&self, skipped: u64) -> Result<(), Error> {
        self.files_plugin()?.shared().add_skipped(skipped);
        Ok(())
    }

    /// The index's state, counts, cursor and flags.
    pub fn index_status(&self) -> Result<IndexStatus, Error> {
        Ok(self.files_plugin()?.shared().status())
    }

    /// Every root `[files] roots` expands to, in config order and the core's spelling (the
    /// prefixes change paths must start with), each with its state. Reads RAM only, so it is
    /// cheap, lock-free and allowed inside the event callback; it follows a settings change at
    /// once.
    pub fn index_roots(&self) -> Result<Vec<IndexRoot>, Error> {
        // The closing atomic, not the workers lock: the call is allowed inside the event callback
        // and on any thread, so it must never wait on a lock another thread holds.
        self.refuse_when_closing_lock_free()?;
        let files = self
            .files
            .as_deref()
            .ok_or(Error::NotFound { what: "files" })?;
        Ok(files.shared().index_roots())
    }
}
