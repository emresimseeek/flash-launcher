//! Core methods for the web panel: URL check, panel action list, history visit recording,
//! delete, and clear.

use crate::abi::{WEB_VISIT_FLAG_TITLE_ONLY, WEB_VISIT_FLAGS_MASK};
use crate::error::Error;
use crate::row_actions::RowAction;
use crate::web::{WebCheckResult, WebHistoryPlugin, web_actions, web_check};

use super::Core;

impl Core {
    pub(super) fn attach_web_history(&self, writer: crate::writer::WriterHandle) {
        let Some(web_history) = &self.web_history else {
            return;
        };
        web_history.attach(writer, super::db_dir(&self.data_dir));
        web_history.prune_startup();
    }

    fn web_history_plugin(&self) -> Result<&WebHistoryPlugin, Error> {
        self.builtin(self.web_history.as_ref(), "web_history")
    }

    /// Classifies one address for Flash's web panel. Pure, RAM-only, lock-free, allowed inside
    /// the event callback, never logs the address.
    pub fn web_check(&self, url: &str) -> Result<WebCheckResult, Error> {
        self.refuse_when_closing_lock_free()?;
        Ok(web_check(url))
    }

    /// Returns the web panel's ⌘K / Ctrl+K actions for `state`. Lock-free and allowed inside the
    /// event callback.
    pub fn web_actions(&self, state: u32) -> Result<Vec<RowAction>, Error> {
        self.refuse_when_closing_lock_free()?;
        web_actions(state)
    }

    /// Records a web panel visit (or title-only update) asynchronously through the writer thread.
    /// Never logs the address or title. Not allowed inside the event callback.
    pub fn web_visit(&self, url: &str, title: &str, flags: u32) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if flags & !WEB_VISIT_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument { what: "flags" });
        }
        let title_only = flags & WEB_VISIT_FLAG_TITLE_ONLY != 0;
        self.web_history_plugin()?
            .record_visit(url, title, title_only);
        Ok(())
    }

    /// Removes one web history entry by id, waits for disk commit, and posts `RESULTS_STALE`.
    pub fn web_history_delete(&self, id: i64) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.web_history_plugin()?.delete(id)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Removes every web history entry, waits for disk commit, posts `RESULTS_STALE`, and returns
    /// how many rows went.
    pub fn web_history_clear(&self) -> Result<u64, Error> {
        self.refuse_when_closing()?;
        let removed = self.web_history_plugin()?.clear()?;
        self.search.mark_stale();
        Ok(removed)
    }

    /// Whether the web history scope view is currently loaded in RAM (for tests).
    #[cfg(test)]
    pub(crate) fn web_history_has_view(&self) -> bool {
        self.web_history.as_ref().is_some_and(|w| w.has_view())
    }
}
