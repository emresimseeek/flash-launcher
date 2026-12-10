//! The search thread's own read connection: the FTS phase and the rows of disk hits.
//! App-thread calls use another connection, so an app call can never stall typing.

#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use flash_store::{ReaderConn, StoreError};
use tracing::error;

use super::mirror::{age_of, icon_key_of, title_of};
use super::{ClipKind, hex};
use crate::abi::RecordKind;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::notice::Notice;
use crate::plugin::{Row, RowScratch};
use crate::search::Shared;

/// A test's callback per streamed FTS row.
#[cfg(test)]
pub(crate) type RowHook = Box<dyn FnMut(u64) + Send>;

/// What only the search thread touches; the lock is never contended.
#[derive(Default)]
pub(crate) struct SearchDisk {
    pub(crate) reader: Option<ReaderConn>,
    // Reused for every FTS query, so building one allocates nothing once warm.
    pub(crate) query: String,
}

/// The search-thread reader and what the FTS phase reports.
#[derive(Default)]
pub(crate) struct ClipDisk {
    search: Mutex<SearchDisk>,
    shared: OnceLock<Arc<Shared>>,
    // The core clock an image row's age is read against.
    clock: OnceLock<Arc<CoreClock>>,
    // One notice per core run, not one per keystroke.
    has_reported: AtomicBool,
    #[cfg(test)]
    pub(crate) skipped_phases: AtomicUsize,
    #[cfg(test)]
    pub(crate) rows_streamed: AtomicUsize,
    // Called with the row count as FTS rows stream in, so a test can supersede mid-stream.
    #[cfg(test)]
    pub(crate) row_hook: Mutex<Option<RowHook>>,
}

impl ClipDisk {
    pub(crate) fn attach(&self, reader: ReaderConn, shared: Arc<Shared>, clock: Arc<CoreClock>) {
        lock(&self.search).reader = Some(reader);
        let _ = self.shared.set(shared);
        let _ = self.clock.set(clock);
    }

    /// The core clock's now, once attached.
    pub(crate) fn now_ms(&self) -> Option<i64> {
        self.clock.get().map(|c| c.now_ms())
    }

    /// Closes the search reader; shutdown calls it once the search thread is joined.
    pub(crate) fn detach(&self) {
        lock(&self.search).reader = None;
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, SearchDisk> {
        lock(&self.search)
    }

    #[cfg(test)]
    pub(crate) fn on_row(&self, rows: u64) {
        if let Some(hook) = lock(&self.row_hook).as_mut() {
            hook(rows);
        }
    }

    /// Logs a failed FTS phase by kind only, and posts the first one of this core run.
    pub(crate) fn report(&self, err: &StoreError) {
        let notice = match err {
            StoreError::Corrupt => Error::DatabaseCorrupt {
                context: "searching clipboard history",
            },
            other => Error::Io {
                context: "searching clipboard history",
                source: std::io::Error::other(other.to_string()),
            },
        };
        error!(target: "flash::core", kind = ?notice.kind(), "the clipboard history search failed");
        if !self.has_reported.swap(true, Ordering::AcqRel)
            && let Some(shared) = self.shared.get()
        {
            shared.post(Notice::Error(notice));
        }
    }

    /// The row of disk hit `id`, read on the search thread; `None` when the row is gone.
    pub(crate) fn row<'a>(&self, id: i64, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let found = {
            let guard = self.lock();
            let reader = guard.reader.as_ref()?;
            reader.clip_row_by_id(id)
        };
        let row = match found {
            Ok(row) => row?,
            Err(err) => {
                self.report(&err);
                return None;
            }
        };
        let kind = ClipKind::from_u8(row.kind)?;
        if row.title.is_empty() {
            title_of(
                kind,
                &row.text_head,
                u64::from(row.line_breaks),
                (row.width, row.height),
                &mut scratch.title,
            );
            if kind == ClipKind::Image
                && let Some(now) = self.now_ms()
            {
                age_of(now, row.last_used_at, &mut scratch.subtitle);
            }
        } else {
            scratch.title.push_str(&row.title);
            title_of(
                kind,
                &row.text_head,
                u64::from(row.line_breaks),
                (row.width, row.height),
                &mut scratch.subtitle,
            );
        }
        scratch.stable_id.push_str(&hex(&row.hash));
        scratch
            .icon_key
            .push_str(&icon_key_of(kind, &row.hash, &row.source_app));
        Some(Row {
            kind: RecordKind::Clip,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: "",
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    crate::sync::lock(m)
}
