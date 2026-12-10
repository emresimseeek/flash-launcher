//! A plugin's rows in its own scope. Each reply becomes a numbered snapshot in a ring of the last
//! few, so a click on a list that is a few replies old still finds what it showed; the search
//! pins the newest snapshot and never waits for the plugin.
//!
//! A reply must never be lost between a search and its delivery: the search stores its query
//! number before it pins the snapshot, and a reply publishes before it reads that number, both
//! with sequentially consistent fences. Either the search sees the reply, or the reply sees the
//! search's number and marks the results stale.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_plugin_host::PluginRows;
use flash_plugin_protocol::limits::ROWS_PER_REPLY;
use flash_plugin_protocol::row::CheckedRow;

/// Snapshots a plugin keeps: enough for a click on a list a few fast replies old.
pub const RING_LEN: usize = 4;

/// The separator between the plugin id and the row id in a row's stable id; a plugin id never
/// holds it.
pub const ROW_ID_SEPARATOR: char = '#';

/// The command switches a slot remembers: commands change far less often than queries go out, so
/// a reply a few switches old is rare, and it then only loses the larger query cap.
const ASKED_LEN: usize = 4;

/// Which of the plugin's views a reply's query was for.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum AskedBy {
    /// Before anything was asked, or older than every switch the slot still remembers.
    #[default]
    Unknown,
    /// The plugin's scope, through this command when it named one.
    Scope(Option<Box<str>>),
    /// A pushed page; its reply reaches the scope's rows only after the page closed.
    Page,
}

/// One reply, numbered from 1 per plugin.
#[derive(Debug, Default)]
pub struct Snapshot {
    /// 0 before the first reply.
    pub number: u64,
    /// The rows; empty before the first reply.
    pub rows: Arc<PluginRows>,
    /// The command whose query the rows answered.
    pub asked_by: AskedBy,
}

impl Snapshot {
    /// True when the rows asked for multiline input and answered `command`'s scope; one command's
    /// editor never widens another's query.
    #[must_use]
    pub fn multiline_for(&self, command: Option<&str>) -> bool {
        self.rows.rows.multiline
            && matches!(&self.asked_by, AskedBy::Scope(asked) if asked.as_deref() == command)
    }

    /// The row with this id.
    #[must_use]
    pub fn row(&self, row_id: &str) -> Option<&CheckedRow> {
        self.rows.rows.rows.iter().find(|r| r.id == row_id)
    }
}

/// One plugin's rows: the newest snapshot, the ring, and the newest scope query that pinned it.
pub struct RowsSlot {
    /// The plugin id, kept here so a search names the plugin without copying the id.
    pub id: Box<str>,
    scope_query: AtomicU64,
    latest: ArcSwap<Snapshot>,
    ring: Mutex<VecDeque<Arc<Snapshot>>>,
    /// The first query number of each recent switch between commands or pages, oldest first.
    /// Query numbers only grow, so a reply belongs to the last switch at or before its number;
    /// that also covers a refresh, whose number the core reserved without asking a query.
    asked: Mutex<VecDeque<(u64, AskedBy)>>,
    #[cfg(test)]
    pub(crate) pin_pause: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl std::fmt::Debug for RowsSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowsSlot")
            .field("snapshot", &self.latest.load().number)
            .finish_non_exhaustive()
    }
}

impl RowsSlot {
    /// An empty slot for `id`.
    #[must_use]
    pub fn new(id: &str) -> RowsSlot {
        RowsSlot {
            id: id.into(),
            scope_query: AtomicU64::new(0),
            latest: ArcSwap::from_pointee(Snapshot::default()),
            ring: Mutex::new(VecDeque::with_capacity(RING_LEN)),
            asked: Mutex::new(VecDeque::with_capacity(ASKED_LEN)),
            #[cfg(test)]
            pin_pause: Mutex::new(None),
        }
    }

    fn ring(&self) -> std::sync::MutexGuard<'_, VecDeque<Arc<Snapshot>>> {
        crate::sync::lock(&self.ring)
    }

    /// Records that query `query_no` searches this plugin's scope, then pins the newest snapshot.
    #[must_use]
    pub fn pin_for(&self, query_no: u64) -> Arc<Snapshot> {
        self.scope_query.store(query_no, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        #[cfg(test)]
        if let Some(pause) = crate::sync::lock(&self.pin_pause).clone() {
            pause();
        }
        self.latest.load_full()
    }

    /// Looks up the snapshot for `query_no` without changing the pinned query number.
    pub fn snapshot_for_query(&self, query_no: u64) -> Arc<Snapshot> {
        if query_no != 0 {
            let ring = self.ring();
            if let Some(found) = ring.iter().rev().find(|s| s.rows.query_no == query_no) {
                return Arc::clone(found);
            }
        }
        self.latest.load_full()
    }

    /// Records that query `query_no` asks the plugin for `asked`. The core notes a query when it
    /// is queued and again when the search thread sends it, so a note older than the newest switch
    /// adds nothing.
    pub fn note_query(&self, query_no: u64, asked: AskedBy) {
        let mut switches = crate::sync::lock(&self.asked);
        if switches
            .back()
            .is_some_and(|(from, last)| query_no < *from || *last == asked)
        {
            return;
        }
        if switches.len() == ASKED_LEN {
            switches.pop_front();
        }
        switches.push_back((query_no, asked));
    }

    fn asked_by(&self, query_no: u64) -> AskedBy {
        let asked = crate::sync::lock(&self.asked);
        // Only a test feed answers query 0; it stands in for a reply to the scope's newest query.
        let switch = if query_no == 0 {
            asked.back()
        } else {
            asked.iter().rev().find(|(from, _)| *from <= query_no)
        };
        switch.map_or(AskedBy::Unknown, |(_, asked)| asked.clone())
    }

    /// Publishes a reply as the newest snapshot; true when the newest scope query is `latest`,
    /// whose results then went stale.
    pub fn publish(&self, rows: Arc<PluginRows>, latest: impl FnOnce() -> u64) -> bool {
        let asked_by = self.asked_by(rows.query_no);
        {
            let mut ring = self.ring();
            let number = ring.back().map_or(0, |s| s.number) + 1;
            let snapshot = Arc::new(Snapshot {
                number,
                rows,
                asked_by,
            });
            if ring.len() == RING_LEN {
                ring.pop_front();
            }
            ring.push_back(Arc::clone(&snapshot));
            self.latest.store(snapshot);
        }
        fence(Ordering::SeqCst);
        let pinned_by = self.scope_query.load(Ordering::SeqCst);
        pinned_by != 0 && pinned_by == latest()
    }

    /// The snapshot with this number, while the ring still holds it.
    #[must_use]
    pub fn snapshot(&self, number: u64) -> Option<Arc<Snapshot>> {
        self.ring().iter().find(|s| s.number == number).cloned()
    }

    /// Forgets every snapshot and command switch, as for a plugin that was turned off or removed:
    /// its old rows resolve to nothing, and nothing it asked for carries over.
    pub fn clear(&self) {
        crate::sync::lock(&self.asked).clear();
        let mut ring = self.ring();
        let next = ring.back().map_or(0, |s| s.number);
        ring.clear();
        // The number keeps counting, so an old block's argument never names a newer snapshot.
        self.latest.store(Arc::new(Snapshot {
            number: next,
            rows: Arc::default(),
            asked_by: AskedBy::Unknown,
        }));
    }
}

/// A row's score in the plugin's order: strictly falling with its index, so the shared rank order
/// keeps the plugin's order before title length or key can decide.
#[must_use]
pub fn order_score(index: usize) -> u16 {
    u16::try_from(ROWS_PER_REPLY.saturating_sub(index)).unwrap_or(0)
}

/// Splits a row's stable id into the plugin id and the row id.
#[must_use]
pub fn split_stable_id(stable_id: &str) -> Option<(&str, &str)> {
    stable_id.split_once(ROW_ID_SEPARATOR)
}
