//! The indexer thread `flash-index`: loads, scans, applies change batches, writes the journal,
//! compacts and posts progress. It never calls the app: progress goes into the search slot like
//! every notice.

mod apply;
mod queue;
mod rescans;
mod roots;
mod scan;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use flash_index::blocked::at_or_below;
use flash_index::roots as root_file;
use flash_index::{
    Base, HiddenIds, IndexError, IndexView, Journal, Op, Overlay, Priority, RootRecord, RootState,
    base_path, journal_path, temp_path,
};
use tracing::{info, warn};

use super::{
    FileChangeKind, FilesShared, INDEX_FLAG_DISCARDED, INDEX_FLAG_STALE, INDEX_FLAG_TRUNCATED,
    IndexState,
};
use crate::error::Error;
use crate::notice::Notice;

pub(crate) use self::apply::folded_matches;
#[cfg(test)]
pub(crate) use self::queue::SCAN_OWED_FILE;
pub(crate) use self::queue::{
    IndexerConfig, IndexerHandle, OwnedBatch, OwnedChange, post_progress, spawn,
};
#[cfg(test)]
pub(crate) use self::rescans::RescanTestSeams;
pub(crate) use self::roots::EXPIRE_AFTER_SECS;
#[cfg(test)]
pub(crate) use self::roots::SECS_PER_DAY;
pub use self::roots::UNREACHABLE_KEEP_DAYS;
pub(super) use self::roots::record_of;

use self::apply::{Apply, ApplyContext};
use self::queue::{Control, IndexOp, published, scan_owed_path};
use self::roots::{is_stamp_reset, mask_of};
use self::scan::COMPACT_OVERLAY_SHARE;

/// No batch for this long and a small overlay is folded into a new base.
const IDLE_COMPACT_AFTER: Duration = Duration::from_secs(120);
/// The idle compaction's minimum overlay size.
const IDLE_COMPACT_MIN_ENTRIES: usize = 1_024;

fn kind_of(err: &IndexError) -> &'static str {
    match err {
        IndexError::Io { .. } => "Io",
        IndexError::Corrupt { .. } => "Corrupt",
        IndexError::Format { .. } => "Format",
        IndexError::TooLarge => "TooLarge",
        IndexError::Cancelled => "Cancelled",
    }
}

fn io_notice(context: &'static str, err: IndexError) -> Notice {
    let source = match err {
        IndexError::Io { source, .. } => source,
        other => std::io::Error::other(other.to_string()),
    };
    Notice::Error(Error::Io { context, source })
}

fn append(
    files: &FilesShared,
    journal: &mut Journal,
    cursor: u64,
    ops: &[Op],
) -> Result<(), IndexError> {
    #[cfg(not(test))]
    let _ = files;
    #[cfg(test)]
    if files.fail_journal.load(Ordering::Acquire) {
        return Err(IndexError::Io {
            context: "appending to the index journal",
            source: std::io::Error::other("a test failure"),
        });
    }
    journal.append(cursor, ops)
}

struct BatchOutcome {
    work: IndexView,
    ops: Vec<Op>,
    renames: Vec<(String, String, bool)>,
    skipped: u64,
    needs_rescan_all: bool,
    is_aborted: bool,
    has_state_changes: bool,
    records: Vec<RootRecord>,
}

/// Tracks one-shot warning logs per indexer lifetime so repeated failures do not flood the log.
#[derive(Default)]
pub(super) struct LoggedFailures {
    pub(super) has_qos: bool,
    pub(super) has_dataless: bool,
    pub(super) has_roots: bool,
}

struct Indexer {
    config: IndexerConfig,
    ctl: Arc<Control>,
    rx: Receiver<IndexOp>,
    handle: IndexerHandle,
    journal: Option<Journal>,
    last_cursor: u64,
    dropped: u64,
    // Set once shutdown cut a batch: every later one is dropped too, or its cursor would pass the
    // cut one and the app would never replay it.
    is_held_back: bool,
    // The priority this thread runs at now; it builds bases and applies batches, so it follows
    // the priority like the walks do.
    applied: Option<Priority>,
    logged_failures: LoggedFailures,
    // Each root's state, anchor and unreachable stamp: the roots file's contents, matched to the
    // roots by path because a new base may order them differently.
    records: Vec<RootRecord>,
    // Bit i set while `records[i]` is UNREACHABLE, so the 30-day check costs one test when none is.
    unreachable: u64,
    // The hidden-id set of the last publish and the mask it was built for.
    hidden: Option<(u64, Arc<HiddenIds>)>,
    // Set by every change that can move an id into, out of or within a hidden root without the
    // guard: a state change, a new base, the blocked list, a 30-day drop, the load.
    is_hidden_dirty: bool,
}

impl Indexer {
    fn new(
        config: IndexerConfig,
        ctl: Arc<Control>,
        rx: Receiver<IndexOp>,
        handle: IndexerHandle,
    ) -> Indexer {
        Indexer {
            config,
            ctl,
            rx,
            handle,
            journal: None,
            last_cursor: 0,
            dropped: 0,
            is_held_back: false,
            applied: None,
            logged_failures: LoggedFailures::default(),
            records: Vec::new(),
            unreachable: 0,
            hidden: None,
            is_hidden_dirty: true,
        }
    }

    fn files(&self) -> &FilesShared {
        &self.config.files
    }

    fn is_cut(&self) -> bool {
        self.ctl.past_deadline() || self.is_held_back
    }

    fn apply_context(&self) -> ApplyContext<'_> {
        let settings = self.files().settings.load_full();
        let rules = self.walk_rules(&settings);
        ApplyContext {
            settings,
            rules,
            cancel: &self.ctl.should_stop_walks,
            files: self.config.files.as_ref(),
        }
    }

    fn journal_ops(&mut self, cursor: u64, ops: &[Op]) {
        if let Some(journal) = &mut self.journal
            && let Err(err) = append(self.config.files.as_ref(), journal, cursor, ops)
        {
            // Replayed ids count every earlier Add, so nothing may follow a missing batch: the
            // journal stops here and the next base starts a new one.
            self.journal = None;
            warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "an index journal write failed; changes are kept until the next base");
        }
    }

    fn announce_changes(&self, states_changed: bool) {
        self.config.search.mark_stale();
        published(self.files());
        if states_changed {
            post_progress(self.files());
        }
    }

    fn run(mut self) {
        loop {
            let op = match self.rx.recv_timeout(IDLE_COMPACT_AFTER) {
                Ok(op) => op,
                Err(RecvTimeoutError::Timeout) => {
                    self.expire_roots();
                    self.compact_if(IDLE_COMPACT_MIN_ENTRIES);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.follow_priority();
            match op {
                IndexOp::Load => self.load(),
                IndexOp::Scan(seq) => self.scan(seq),
                IndexOp::Batch(batch) => self.batch(batch),
                IndexOp::SetBlocked => self.set_blocked(),
                IndexOp::SetExcluded => self.set_excluded(),
                IndexOp::Flush(ack) => {
                    let _ = ack.send(());
                }
                IndexOp::Stop => {
                    if self.dropped > 0 {
                        warn!(target: "flash::core", core_id = self.config.core_id, dropped = self.dropped, "file changes dropped at shutdown");
                    }
                    return;
                }
            }
        }
    }

    fn view(&self) -> IndexView {
        self.files().view.load().index.clone()
    }

    fn follow_priority(&mut self) {
        let pace = &self.config.files.pace;
        let now = pace.get();
        if self.applied != Some(now) {
            pace.apply_to_current_thread(now);
            self.applied = Some(now);
        }
        #[cfg(test)]
        self.config
            .files
            .indexer_class
            .store(flash_index::qos::current_thread_class(), Ordering::Release);
        let (qos, dataless) = pace.failures();
        if qos > 0 && !self.logged_failures.has_qos {
            self.logged_failures.has_qos = true;
            warn!(target: "flash::core", core_id = self.config.core_id, kind = "qos", "a thread priority could not be set");
        }
        if dataless > 0 && !self.logged_failures.has_dataless {
            self.logged_failures.has_dataless = true;
            warn!(target: "flash::core", core_id = self.config.core_id, kind = "dataless", "a thread's cloud-file policy could not be set");
        }
    }

    // Publishes `index` with the roots the records hide. The hidden set is rebuilt only after a
    // change the guard cannot keep out of hidden roots; between those, no id enters, leaves or dies
    // inside one, and every id added since lies outside them, so the old set stays exact.
    fn publish(&mut self, index: IndexView) {
        let mask = mask_of(&index, &self.records);
        let hidden = if mask == 0 {
            None
        } else {
            match &self.hidden {
                Some((built_for, set)) if !self.is_hidden_dirty && *built_for == mask => {
                    Some(Arc::clone(set))
                }
                _ => {
                    #[cfg(test)]
                    self.files().hidden_builds.fetch_add(1, Ordering::AcqRel);
                    Some(Arc::new(index.hidden_ids(mask)))
                }
            }
        };
        self.hidden = hidden.as_ref().map(|set| (mask, Arc::clone(set)));
        self.is_hidden_dirty = false;
        let entries = index
            .live_count()
            .saturating_sub(hidden.as_ref().map_or(0, |set| set.hidden_live()));
        self.files().publish(index, mask, hidden);
        self.files().set_entries(entries);
        self.share_records();
    }

    fn load(&mut self) {
        #[cfg(test)]
        crate::test_support::load_hold::wait(&self.config.dir);
        let dir = self.config.dir.clone();
        let dir = &dir;
        let _ = std::fs::remove_file(temp_path(dir));
        let _ = std::fs::remove_file(root_file::roots_temp_path(dir));
        match Base::open(&base_path(dir)) {
            Ok(base) => {
                let base = Arc::new(base);
                let (overlay, cursor, journal) = match Journal::replay(
                    &journal_path(dir),
                    base.generation(),
                    base.len(),
                ) {
                    Ok(r) => (r.overlay, r.cursor, Some(r.journal)),
                    Err(err) => {
                        warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "the index journal could not be read");
                        (Overlay::new(base.len()), None, None)
                    }
                };
                self.journal = journal;
                self.last_cursor = cursor.unwrap_or_else(|| base.cursor());
                self.files().set_cursor(self.last_cursor);
                self.files()
                    .set_flag(INDEX_FLAG_TRUNCATED, base.is_truncated());
                self.files()
                    .is_scan_owed
                    .store(scan_owed_path(dir).exists(), Ordering::Release);
                // Read before the first publish, so the loaded view is already masked and the
                // first progress carries the flag; no probe runs here. A damaged file reads as
                // none, and the next write replaces it.
                let roots: Vec<&str> = (0..base.roots()).map(|r| base.name(r)).collect();
                self.records = root_file::read(dir)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| roots.contains(&r.path.as_str()))
                    .collect();
                self.is_hidden_dirty = true;
                self.publish(IndexView::new(base, Arc::new(overlay)));
                // Before READY, so the pair is stored by the time the app sees the index loaded.
                published(self.files());
                self.files().set_state(IndexState::Ready);
            }
            Err(IndexError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                self.files().set_state(IndexState::Empty);
            }
            Err(err @ (IndexError::Format { .. } | IndexError::Corrupt { .. })) => {
                // Nothing is lost: the index is rebuilt from the folders when the app scans.
                for path in [
                    base_path(dir),
                    journal_path(dir),
                    temp_path(dir),
                    scan_owed_path(dir),
                    root_file::roots_path(dir),
                ] {
                    let _ = std::fs::remove_file(path);
                }
                warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "the file index was unreadable and was deleted");
                self.files().set_flag(INDEX_FLAG_DISCARDED, true);
                self.files().set_state(IndexState::Empty);
            }
            Err(err) => {
                warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "the file index could not be opened");
                self.files().set_state(IndexState::Empty);
                self.config
                    .search
                    .post(io_notice("opening the file index", err));
            }
        }
        self.files()
            .set_flag(INDEX_FLAG_STALE, self.files().stale_now());
        post_progress(self.files());
        // Only a loaded index changes what a search finds.
        if !self.view().is_empty() {
            self.config.search.mark_stale();
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the batch is the queue item; taking it frees its text when applied"
    )]
    fn batch(&mut self, batch: OwnedBatch) {
        self.ctl
            .pending_text_bytes
            .fetch_sub(batch.text.len(), Ordering::AcqRel);
        if self.is_cut() {
            self.dropped += batch.changes.len() as u64;
            return;
        }
        let current = self.view();
        if current.is_empty() {
            // Nothing to patch and nowhere to keep a cursor; the next scan covers it.
            self.files().add_skipped(batch.changes.len() as u64);
            return;
        }
        let outcome = self.apply_changes(current, &batch);
        if outcome.is_aborted {
            // A folder walk cut by shutdown would leave the folder without its contents; the batch
            // is dropped whole and its cursor not taken, so the app replays it next time.
            self.dropped += batch.changes.len() as u64;
            self.is_held_back = true;
            return;
        }
        let (changed, states_changed, renames, needs_rescan_all) =
            self.commit(batch.cursor, outcome);
        self.follow_ups(changed, states_changed, renames, needs_rescan_all);
    }

    fn apply_changes(&self, current: IndexView, batch: &OwnedBatch) -> BatchOutcome {
        let ctx = self.apply_context();
        // A working copy: a batch cut by shutdown changes no root's state either.
        let mut records = self.records.clone();
        let mut apply = Apply::new(current, &ctx, &mut records);
        for change in &batch.changes {
            let path = batch.get(change.path);
            let old = batch.get(change.old);
            match change.kind {
                FileChangeKind::Created => apply.created(path, change.is_dir),
                FileChangeKind::Removed => apply.removed(path, change.is_dir),
                FileChangeKind::Renamed => apply.renamed(old, path, change.is_dir),
                FileChangeKind::RescanDir => apply.rescan_dir(path),
                FileChangeKind::RescanAll => apply.needs_rescan_all = true,
            }
        }
        if !apply.is_aborted {
            apply.flush_rescans();
        }
        let Apply {
            work,
            ops,
            renames,
            skipped,
            needs_rescan_all,
            is_aborted,
            has_state_changes,
            ..
        } = apply;
        BatchOutcome {
            work,
            ops,
            renames,
            skipped,
            needs_rescan_all,
            is_aborted,
            has_state_changes,
            records,
        }
    }

    fn commit(
        &mut self,
        cursor: u64,
        outcome: BatchOutcome,
    ) -> (bool, bool, Vec<(String, String, bool)>, bool) {
        self.files().add_skipped(outcome.skipped);
        if outcome.needs_rescan_all {
            self.ctl.owe_scan();
        }
        // A batch with no effects still records its cursor, so the persisted one never lags.
        self.journal_ops(cursor, &outcome.ops);
        // A root's state changed even when no op came of it (a look that found it absent): the
        // view is published again for its mask, and the app hears of it.
        if outcome.has_state_changes {
            self.records = outcome.records;
            self.is_hidden_dirty = true;
            self.write_roots();
        }
        let changed = !outcome.ops.is_empty() || outcome.has_state_changes;
        if changed {
            self.publish(outcome.work);
        }
        if cursor != 0 {
            self.last_cursor = cursor;
            self.files().set_cursor(cursor);
        }
        (
            changed,
            outcome.has_state_changes,
            outcome.renames,
            outcome.needs_rescan_all,
        )
    }

    fn follow_ups(
        &mut self,
        changed: bool,
        states_changed: bool,
        renames: Vec<(String, String, bool)>,
        needs_rescan_all: bool,
    ) {
        for (old, new, subtree) in renames {
            let writer = &self.config.writer;
            self.config.ranking.rename(
                &format!("files:{old}"),
                &format!("files:{new}"),
                subtree,
                |ops| {
                    for op in ops {
                        writer.send(op);
                    }
                },
            );
        }
        if changed {
            self.announce_changes(states_changed);
        }
        if needs_rescan_all {
            let _ = self.handle.scan_for_lost_events();
        }
        // Here as well as at the idle wake-up, so a machine that never idles still drops them.
        self.expire_roots();
        let base_len = self.view().base().map_or(0, |b| b.len() as usize);
        self.compact_if((base_len / COMPACT_OVERLAY_SHARE).max(self.compact_min()));
    }

    // Drops the kept entries of every root unreachable for 30 days in a row; it reads only the
    // clock and the stamps, never the disk. A stamp of 0 or one later than now (a clock set back)
    // becomes now and drops nothing, so a clock jump never drops early.
    fn expire_roots(&mut self) {
        if self.unreachable == 0 || self.is_cut() {
            return;
        }
        let current = self.view();
        if current.is_empty() {
            return;
        }
        let now = self.files().wall_now_secs();
        let mut reset = false;
        let mut expired: Vec<String> = Vec::new();
        for record in &mut self.records {
            if record.state != RootState::Unreachable {
                continue;
            }
            if is_stamp_reset(now, record.since) {
                record.since = now;
                reset = true;
            } else if now - record.since >= EXPIRE_AFTER_SECS {
                record.state = RootState::Expired;
                expired.push(record.path.clone());
            }
        }
        if expired.is_empty() {
            if reset {
                // Nothing visible changed: the stamps alone are written.
                self.write_roots();
            }
            return;
        }
        let (work, ops) = {
            let ctx = self.apply_context();
            let mut records = self.records.clone();
            let mut apply = Apply::new(current, &ctx, &mut records);
            for root in 0..apply.work.roots() {
                if expired.iter().any(|p| p == apply.work.name(root)) {
                    apply.kill_unseen_immediate(root, &[]);
                }
            }
            (apply.work, apply.ops)
        };
        if !ops.is_empty() {
            self.journal_ops(self.last_cursor, &ops);
        }
        info!(target: "flash::core", core_id = self.config.core_id, roots_expired = expired.len(), "unreachable file index folders expired");
        self.is_hidden_dirty = true;
        self.write_roots();
        self.publish(work);
        self.announce_changes(true);
    }

    // Removes what lies below each blocked path: the folder itself stays a row, its contents go,
    // and a root at or below one keeps no children. Journaled like a batch at the current cursor,
    // so a restart keeps the removal.
    fn set_blocked(&mut self) {
        if self.is_cut() {
            return;
        }
        let current = self.view();
        if current.is_empty() {
            return;
        }
        let blocked = self.files().blocked.load_full();
        if blocked.is_empty() {
            return;
        }
        // A blocked root loses its mark and stamp with its children, and is never probed while it
        // stays blocked: it reads BLOCKED from the list.
        let before = self.records.len();
        self.records.retain(|r| !blocked.covers(&r.path));
        let states_changed = self.records.len() != before;
        let (work, ops) = {
            let ctx = self.apply_context();
            let mut records = self.records.clone();
            let mut apply = Apply::new(current, &ctx, &mut records);
            let roots = apply.work.roots();
            for path in blocked.paths() {
                for root in 0..roots {
                    if at_or_below(apply.work.name(root), path) {
                        apply.kill_unseen_immediate(root, &[]);
                    }
                }
            }
            // Folded like every other blocked-path test: NTFS and APFS ignore case by default, and
            // on a case-sensitive volume folding only blocks more, which never touches a protected
            // folder.
            for id in folded_matches(&apply.work, blocked.paths()) {
                apply.kill_unseen_immediate(id, &[]);
            }
            (apply.work, apply.ops)
        };
        if ops.is_empty() && !states_changed {
            return;
        }
        if !ops.is_empty() {
            self.journal_ops(self.last_cursor, &ops);
        }
        // The kills may reach into a hidden root, which the guard never lets a batch do.
        self.is_hidden_dirty = true;
        if states_changed {
            self.write_roots();
        }
        self.publish(work);
        self.announce_changes(states_changed);
    }

    // Removes each excluded path itself and everything below it from the live view immediately,
    // journaling the kills and posting RESULTS_STALE so any open search drops those rows.
    fn set_excluded(&mut self) {
        if self.is_cut() {
            return;
        }
        let current = self.view();
        if current.is_empty() {
            return;
        }
        let exclude = self.files().settings.load().rules.exclude.clone();
        if exclude.is_empty() {
            return;
        }
        let (work, ops) = {
            let ctx = self.apply_context();
            let mut records = self.records.clone();
            let mut apply = Apply::new(current, &ctx, &mut records);
            for id in folded_matches(&apply.work, exclude.paths()) {
                if !apply.work.overlay().is_dead(id) {
                    apply.op(flash_index::Op::Kill { id });
                }
            }
            (apply.work, apply.ops)
        };
        if ops.is_empty() {
            return;
        }
        self.journal_ops(self.last_cursor, &ops);
        self.is_hidden_dirty = true;
        self.publish(work);
        self.announce_changes(false);
    }
}
