//! Lazy RAM mirror and view for calculator history.
//!
//! Nothing is read from disk until the first query enters the Calculator History scope.
//! Activations made before that load wait in a bounded pending list and merge into the loaded
//! snapshot on first load.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwapOption;
use flash_search::{Hit, NO_KEY, Query, Sink, Tier, fold};
use flash_store::{CalcHistoryRow, LazyReader};
use tracing::warn;

use crate::abi::PluginId;
use crate::clock::CoreClock;
use crate::plugin::{PluginView, Row, RowInput, RowScratch};
use crate::sync::lock;

use super::rows::{build_row, format_stable_id};
use super::{HISTORY_SCOPE_ROWS, MAX_HISTORY_ENTRIES, PENDING_HISTORY_SLOTS};

/// One entry in the calculator history mirror or pending list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CalcHistoryEntry {
    pub(crate) hash: [u8; 32],
    pub(crate) stable_id: String,
    pub(crate) expression: String,
    pub(crate) answer: String,
    pub(crate) folded_expr: String,
    pub(crate) folded_answer: String,
    pub(crate) used_at: i64,
}

impl CalcHistoryEntry {
    pub(crate) fn new(hash: [u8; 32], expression: String, answer: String, used_at: i64) -> Self {
        let folded_expr = fold(&expression);
        let folded_answer = fold(&answer);
        let stable_id = format_stable_id(&hash);
        Self {
            hash,
            stable_id,
            expression,
            answer,
            folded_expr,
            folded_answer,
            used_at,
        }
    }

    fn from_row(row: CalcHistoryRow) -> Self {
        Self::new(row.hash, row.expression, row.answer, row.used_at)
    }

    fn matches(&self, q: &Query<'_>) -> bool {
        if q.folded.is_empty() {
            return true;
        }
        q.folded
            .atoms()
            .all(|atom| self.folded_expr.contains(atom) || self.folded_answer.contains(atom))
    }
}

/// Shared mirror state behind `CalcHistoryPlugin`.
pub(crate) struct MirrorState {
    // `None` until the first slow-phase load completes; `Some` afterwards for lock-free fast search.
    pub(crate) loaded: ArcSwapOption<Vec<CalcHistoryEntry>>,
    // Guards mutations to `pending` and `loaded` (and coordinates delete/clear with writer).
    pub(crate) lock: Mutex<PendingAndLoaded>,
    // Read-only connection opened lazily on the search thread's first `search_slow`.
    pub(crate) reader: Mutex<LazyReader>,
    pub(crate) core_id: u64,
}

pub(crate) struct PendingAndLoaded {
    pub(crate) is_loaded: bool,
    // Bumped on every delete/clear so an in-flight `ensure_loaded()` cannot publish a stale
    // SQLite snapshot read before the mutation committed.
    pub(crate) mutation_gen: u64,
    // Activations recorded before the first scope load; at most `PENDING_HISTORY_SLOTS`, newest first.
    pub(crate) pending: Vec<CalcHistoryEntry>,
}

impl MirrorState {
    pub(crate) fn new(core_id: u64) -> Self {
        Self {
            loaded: ArcSwapOption::empty(),
            lock: Mutex::new(PendingAndLoaded {
                is_loaded: false,
                mutation_gen: 0,
                pending: Vec::new(),
            }),
            reader: Mutex::new(LazyReader::default()),
            core_id,
        }
    }

    pub(crate) fn attach_reader(&self, db_dir: PathBuf) {
        *lock(&self.reader) = LazyReader::new(db_dir);
    }

    pub(crate) fn detach_reader(&self) {
        lock(&self.reader).close();
    }

    #[cfg(test)]
    pub(crate) fn is_reader_open(&self) -> bool {
        lock(&self.reader).is_open()
    }

    /// Upserts `entry` into the loaded mirror if loaded, else into the bounded pending list.
    pub(crate) fn record_ram(&self, entry: CalcHistoryEntry, state: &mut PendingAndLoaded) {
        if state.is_loaded {
            let mut next = self
                .loaded
                .load_full()
                .map_or_else(Vec::new, |v| (*v).clone());
            upsert_sorted(&mut next, entry, MAX_HISTORY_ENTRIES);
            self.loaded.store(Some(Arc::new(next)));
        } else {
            upsert_sorted(&mut state.pending, entry, PENDING_HISTORY_SLOTS);
        }
    }

    /// Removes `hash` from whichever RAM list holds it. Returns `true` if it was present in RAM.
    pub(crate) fn remove_ram(&self, hash: &[u8; 32], state: &mut PendingAndLoaded) -> bool {
        state.mutation_gen = state.mutation_gen.wrapping_add(1);
        if state.is_loaded {
            let Some(current) = self.loaded.load_full() else {
                return false;
            };
            if !current.iter().any(|e| &e.hash == hash) {
                return false;
            }
            let mut next: Vec<CalcHistoryEntry> = (*current).clone();
            next.retain(|e| &e.hash != hash);
            self.loaded.store(Some(Arc::new(next)));
            true
        } else {
            let before = state.pending.len();
            state.pending.retain(|e| &e.hash != hash);
            state.pending.len() != before
        }
    }

    /// Clears whichever RAM list holds entries. Returns how many entries were in RAM.
    pub(crate) fn clear_ram(&self, state: &mut PendingAndLoaded) -> u64 {
        state.mutation_gen = state.mutation_gen.wrapping_add(1);
        if state.is_loaded {
            let count = self.loaded.load_full().map_or(0, |v| v.len());
            self.loaded.store(Some(Arc::new(Vec::new())));
            u64::try_from(count).unwrap_or(u64::MAX)
        } else {
            let count = state.pending.len();
            state.pending.clear();
            u64::try_from(count).unwrap_or(u64::MAX)
        }
    }

    fn read_disk(&self) -> (Vec<CalcHistoryRow>, u64) {
        let mut guard = lock(&self.reader);
        match guard.get_or_open() {
            Ok(Some(reader)) => match reader.load_calc_history(MAX_HISTORY_ENTRIES) {
                Ok(res) => res,
                Err(err) => {
                    let err = crate::error::Error::from(err);
                    warn!(
                        target: "flash::core",
                        core_id = self.core_id,
                        kind = ?err.kind(),
                        "loading calculator history failed"
                    );
                    (Vec::new(), 0)
                }
            },
            Ok(None) => (Vec::new(), 0),
            Err(err) => {
                let err = crate::error::Error::from(err);
                warn!(
                    target: "flash::core",
                    core_id = self.core_id,
                    kind = ?err.kind(),
                    "opening calculator history reader failed"
                );
                (Vec::new(), 0)
            }
        }
    }

    /// Loads the mirror from disk on the first slow-phase query, merging any pending activations.
    pub(crate) fn ensure_loaded(&self) -> Arc<Vec<CalcHistoryEntry>> {
        self.ensure_loaded_with(|| self.read_disk())
    }

    pub(crate) fn ensure_loaded_with(
        &self,
        mut read_disk: impl FnMut() -> (Vec<CalcHistoryRow>, u64),
    ) -> Arc<Vec<CalcHistoryEntry>> {
        if let Some(existing) = self.loaded.load_full() {
            return existing;
        }
        loop {
            let generation = {
                let state = lock(&self.lock);
                if let Some(existing) = self.loaded.load_full() {
                    return existing;
                }
                state.mutation_gen
            };
            // Read from SQLite without holding `self.lock`, then verify no delete/clear committed
            // while reading before merging pending entries and publishing `self.loaded`.
            let (rows, skipped) = read_disk();
            if skipped > 0 {
                warn!(
                    target: "flash::core",
                    core_id = self.core_id,
                    skipped,
                    "unreadable calculator history rows skipped"
                );
            }
            let mut state = lock(&self.lock);
            if let Some(existing) = self.loaded.load_full() {
                return existing;
            }
            if state.mutation_gen != generation {
                continue;
            }
            let mut entries: Vec<CalcHistoryEntry> =
                rows.into_iter().map(CalcHistoryEntry::from_row).collect();
            for pending in state.pending.drain(..) {
                upsert_sorted(&mut entries, pending, MAX_HISTORY_ENTRIES);
            }
            state.is_loaded = true;
            let arc = Arc::new(entries);
            self.loaded.store(Some(Arc::clone(&arc)));
            return arc;
        }
    }
}

/// Upserts `entry` into `list`, keeping newest `used_at` first (ties broken by newer insertion
/// first), and truncating to `cap`.
fn upsert_sorted(list: &mut Vec<CalcHistoryEntry>, entry: CalcHistoryEntry, cap: usize) {
    list.retain(|e| e.hash != entry.hash);
    let pos = list
        .iter()
        .position(|e| e.used_at <= entry.used_at)
        .unwrap_or(list.len());
    list.insert(pos, entry);
    if list.len() > cap {
        list.truncate(cap);
    }
}

/// Snapshot view for one query in `Scope::Calculator`.
pub struct CalcHistoryView {
    // Present when the mirror was already loaded before this query started (fast phase).
    fast: Option<Arc<Vec<CalcHistoryEntry>>>,
    // Filled by `search_slow` when `fast` was `None`, so `row()` reads the exact same snapshot.
    slow: OnceLock<Arc<Vec<CalcHistoryEntry>>>,
    mirror: Arc<MirrorState>,
    clock: Arc<CoreClock>,
}

impl CalcHistoryView {
    pub(crate) fn new(mirror: Arc<MirrorState>, clock: Arc<CoreClock>) -> Self {
        let fast = mirror.loaded.load_full();
        Self {
            fast,
            slow: OnceLock::new(),
            mirror,
            clock,
        }
    }

    fn entries(&self) -> Option<&[CalcHistoryEntry]> {
        self.fast
            .as_deref()
            .or_else(|| self.slow.get().map(Arc::as_ref))
            .map(Vec::as_slice)
    }

    fn emit_matches<'v>(entries: &'v [CalcHistoryEntry], q: &Query<'_>, out: &mut Sink<'v>) {
        let mut pushed = 0_usize;
        for (idx, entry) in entries.iter().enumerate() {
            if pushed >= HISTORY_SCOPE_ROWS {
                break;
            }
            if out.cancelled() {
                return;
            }
            if !entry.matches(q) {
                continue;
            }
            let slot = u32::try_from(idx).unwrap_or(u32::MAX);
            #[expect(
                clippy::cast_precision_loss,
                reason = "Unix ms stay below 2^53 until the year 287 396, so f64 preserves order"
            )]
            let recency = entry.used_at as f64;
            out.push(Hit {
                tier: Tier::Exact,
                // Strictly decreasing score preserves newest-first order even on equal timestamps.
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                title_len: 0,
                key: "",
                plugin: PluginId::CALC_HISTORY,
                slot,
                key_index: NO_KEY,
                pick: f64::NEG_INFINITY,
                frecency: recency,
                exactness: 0,
            });
            pushed += 1;
        }
    }
}

impl PluginView for CalcHistoryView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let Some(entries) = self.fast.as_deref() else {
            return;
        };
        Self::emit_matches(entries, q, out);
    }

    fn search_slow<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // Fast phase already answered when `fast` is `Some`.
        if self.fast.is_some() {
            return;
        }
        let loaded = self.mirror.ensure_loaded();
        let entries = self.slow.get_or_init(|| loaded);
        Self::emit_matches(entries, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entries = self.entries()?;
        let entry = entries.get(hit.slot as usize)?;
        Some(build_row(entry, self.clock.now_ms(), scratch))
    }
}
