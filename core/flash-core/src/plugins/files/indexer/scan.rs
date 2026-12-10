//! Full scans, base writing and overlay compaction for the indexer thread.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use flash_index::{
    Base, Builder, GIT_REPO, IndexError, IndexView, Journal, NO_PARENT, Overlay, Reach, RootLook,
    RootRecord, WalkCounters, WalkRules, base_path, journal_path, temp_path, walk,
};
use tracing::{info, warn};

use super::super::{
    FilesSettings, INDEX_FLAG_STALE, INDEX_FLAG_TRUNCATED, IndexState, default_search_threads,
    fingerprint,
};
use super::apply::KIND_FLAGS;
use super::queue::{Control, post_progress, published, scan_owed_path};
use super::roots::{absent_record, is_failed_look, record_for_look, record_of};
use super::{Indexer, io_notice, kind_of};

/// How often a running scan reports its counts.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// The overlay size that always compacts: `max(this, entries / COMPACT_OVERLAY_SHARE)`.
const COMPACT_MIN_ENTRIES: usize = 16_384;
/// Overlay entries above `base_len / this` trigger compaction so search never scans a huge overlay.
pub(super) const COMPACT_OVERLAY_SHARE: usize = 32;
/// Compaction looks at the stop and scan flags once per this many entries.
const CANCEL_EVERY_ENTRIES: u32 = 65_536;

impl Indexer {
    pub(super) fn scan(&mut self, seq: u64) {
        let latest = || self.ctl.latest_scan.load(Ordering::Acquire);
        if seq != latest() || self.ctl.stopping() {
            return;
        }
        // A request or a stop that landed between the check and the clear has already raised its
        // cancel; checking again keeps exactly one READY per newest request, and a stop can never
        // be cleared away into a full walk that shutdown then waits for. The swap reads
        // stop's raise, so its deadline, set before that raise, is visible here.
        self.ctl.is_scan_cancelled.swap(false, Ordering::AcqRel);
        if seq != latest() || self.ctl.stopping() {
            return;
        }
        self.ctl.has_overflowed.store(false, Ordering::Release);
        // This scan is the follow-up a lost event asked for; a later loss queues the next one.
        self.ctl.has_follow_up.store(false, Ordering::Release);
        self.ctl.is_scanning.store(true, Ordering::Release);
        self.run_scan();
        self.ctl.is_scanning.store(false, Ordering::Release);
    }

    fn run_scan(&mut self) {
        let before = self.files().status().state;
        self.files().set_state(IndexState::Scanning);
        self.files().set_scanned(0);
        post_progress(self.files());
        let settings = self.files().settings.load_full();
        let cursor_at_start = self.last_cursor;
        let (mut rules, fingerprint, looks) = self.look_at_roots(&settings);
        rules.unread_roots = settings
            .roots
            .iter()
            .zip(&looks)
            .filter(|(_, look)| matches!(look, Some((_, Reach::Absent))))
            .map(|(root, _)| root.clone())
            .collect();
        let Some(builder) = self.walk_with_progress(&settings, &rules, &looks, before) else {
            return;
        };
        self.finish_scan(
            builder,
            &settings,
            &looks,
            fingerprint,
            cursor_at_start,
            before,
        );
    }

    fn look_at_roots(
        &self,
        settings: &FilesSettings,
    ) -> (WalkRules, u64, Vec<Option<(RootLook, Reach)>>) {
        let rules = self.walk_rules(settings);
        // The base records the list this walk followed, so a later change of it reads as STALE.
        let fp = fingerprint(settings, &rules.blocked);
        // Each root that is not blocked is looked at before the walk: one whose volume is absent is
        // listed and not read, and keeps its entries below.
        let looks = settings
            .roots
            .iter()
            .map(|root| {
                (!rules.blocked.covers(root)).then(|| {
                    let stored = record_of(&self.records, root).map(|r| r.anchor.as_str());
                    self.files().look_at_root(root, stored)
                })
            })
            .collect();
        (rules, fp, looks)
    }

    fn walk_with_progress(
        &self,
        settings: &FilesSettings,
        rules: &WalkRules,
        looks: &[Option<(RootLook, Reach)>],
        before: IndexState,
    ) -> Option<Builder> {
        let counters = WalkCounters::default();
        let threads = default_search_threads();
        #[cfg(test)]
        let threads = match self.files().walk_threads.load(Ordering::Acquire) {
            0 => threads,
            n => n,
        };
        let walked = thread::scope(|scope| {
            let (done_tx, done_rx) = mpsc::channel::<()>();
            let (roots, counters, cancel) =
                (&settings.roots, &counters, &self.ctl.is_scan_cancelled);
            let worker = scope.spawn(move || {
                let out = walk(roots, rules, threads, cancel, counters);
                let _ = done_tx.send(());
                out
            });
            while let Err(RecvTimeoutError::Timeout) = done_rx.recv_timeout(PROGRESS_EVERY) {
                self.files()
                    .set_scanned(counters.scanned.load(Ordering::Relaxed));
                post_progress(self.files());
            }
            worker.join().unwrap_or(Err(IndexError::Cancelled))
        });
        // An absent root's failed look counts as the walk would have counted its metadata call.
        let failed_absent = looks
            .iter()
            .filter(|look| matches!(look, Some((l, Reach::Absent)) if is_failed_look(*l)))
            .count() as u64;
        self.files()
            .add_skipped(counters.skipped.load(Ordering::Relaxed) + failed_absent);
        match walked {
            Ok(builder) => Some(builder),
            Err(err) => {
                self.scan_stopped(before, err);
                None
            }
        }
    }

    fn finish_scan(
        &mut self,
        mut builder: Builder,
        settings: &FilesSettings,
        looks: &[Option<(RootLook, Reach)>],
        fp: u64,
        cursor_at_start: u64,
        before: IndexState,
    ) {
        if self.ctl.is_scan_cancelled.load(Ordering::Acquire) {
            return self.scan_stopped(before, IndexError::Cancelled);
        }
        let Some(records) = self.keep_absent_roots(&settings.roots, looks, &mut builder) else {
            return self.scan_stopped(before, IndexError::Cancelled);
        };
        if let Err(err) = self.write_base(builder, fp, cursor_at_start, Some(records)) {
            return self.scan_stopped(before, err);
        }
        // A newer request raised the cancel after the last check: its own scan clears the marker.
        // So does a follow-up for events this walk may have missed.
        if !self.ctl.is_scan_cancelled.load(Ordering::Acquire)
            && !self.ctl.has_follow_up.load(Ordering::Acquire)
        {
            let _ = std::fs::remove_file(scan_owed_path(&self.config.dir));
            self.files().is_scan_owed.store(false, Ordering::Release);
        }
        info!(target: "flash::core", core_id = self.config.core_id, entries = self.files().status().entries, "file scan finished");
        self.files().set_scanned(0);
        self.files().set_state(IndexState::Ready);
        self.files()
            .set_flag(INDEX_FLAG_STALE, self.files().stale_now());
        post_progress(self.files());
        self.config.search.mark_stale();
        published(self.files());
    }

    // Gives every root that is not blocked its record and copies the entries of each absent root
    // from the current view into `builder`, matched by path. An absent root that has been
    // unreachable for 30 days is not copied and reads EXPIRED. `None` when the copy was cancelled.
    fn keep_absent_roots(
        &self,
        roots: &[String],
        looks: &[Option<(RootLook, Reach)>],
        builder: &mut Builder,
    ) -> Option<Vec<RootRecord>> {
        let now = self.files().wall_now_secs();
        let current = self.view();
        let probe = self.files().probe();
        let mut pairs = Vec::new();
        let mut records = Vec::with_capacity(roots.len());
        for (i, (root, look)) in roots.iter().zip(looks).enumerate() {
            let Some((_, reach)) = look else {
                continue;
            };
            let prev = record_of(&self.records, root);
            let prev_anchor = prev.map_or_else(String::new, |p| p.anchor.clone());
            let (state, since, anchor) =
                if let Some((state, since, anchor)) = record_for_look(*reach, root, &*probe) {
                    (state, since, anchor.unwrap_or(prev_anchor))
                } else {
                    let (state, since, graft) = absent_record(prev, now, &current, root, i);
                    if let Some(pair) = graft {
                        pairs.push(pair);
                    }
                    (state, since, prev_anchor)
                };
            records.push(RootRecord {
                path: root.clone(),
                anchor,
                state,
                since,
            });
        }
        let ctl = &self.ctl;
        current.graft(builder, &pairs, &|| ctl.base_unwanted())?;
        Some(records)
    }

    pub(super) fn walk_rules(&self, settings: &FilesSettings) -> WalkRules {
        let files = self.files();
        let mut rules = settings.rules.clone();
        rules.blocked = (**files.blocked.load()).clone();
        rules.pace = Some(Arc::clone(&files.pace));
        #[cfg(test)]
        {
            rules
                .test_refuse
                .clone_from(&crate::sync::lock(&files.refuse_dir));
            rules
                .test_hook
                .clone_from(&crate::sync::lock(&files.walk_hook));
        }
        rules
    }

    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            reason = "tests override the compaction floor through self.files()"
        )
    )]
    pub(super) fn compact_min(&self) -> usize {
        #[cfg(test)]
        {
            let knob = self.files().compact_at.load(Ordering::Acquire);
            if knob > 0 {
                return knob;
            }
        }
        COMPACT_MIN_ENTRIES
    }

    // The one end of every scan that failed or was cancelled (a newer scan, a stop), so none
    // can leave out the closing progress.
    fn scan_stopped(&self, before: IndexState, err: IndexError) {
        let failed = match err {
            IndexError::Cancelled => None,
            err => {
                warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "the file scan failed");
                Some(err)
            }
        };
        self.files().set_scanned(0);
        self.files().set_state(before);
        // The app's last progress said SCANNING; the closing one tells it the state the index
        // really has again. Posted before any error: a progress notice replaces a waiting
        // one in place, so only this order is the same on every run.
        post_progress(self.files());
        if let Some(err) = failed {
            self.config.search.post(io_notice("scanning folders", err));
        }
    }

    // Writes a new base with the next generation and publishes it with an empty overlay. A scan
    // passes the roots' new records; they take effect, and reach the roots file, only once the
    // base is in place, so a cancelled scan changes no state.
    fn write_base(
        &mut self,
        builder: Builder,
        fingerprint: u64,
        cursor: u64,
        records: Option<Vec<RootRecord>>,
    ) -> Result<(), IndexError> {
        let dir = &self.config.dir;
        std::fs::create_dir_all(dir).map_err(IndexError::io("creating the index folder"))?;
        let generation = self.view().base().map_or(0, |b| b.generation()) + 1;
        if self.ctl.base_unwanted() {
            return Err(IndexError::Cancelled);
        }
        let built = builder.finish(fingerprint, cursor, generation);
        if self.ctl.base_unwanted() {
            return Err(IndexError::Cancelled);
        }
        built.write_atomic(dir)?;
        let truncated = built.is_truncated();
        drop(built);
        let base = Arc::new(Base::open(&base_path(dir))?);
        self.journal = Some(Journal::create(&journal_path(dir), generation)?);
        self.files().set_flag(INDEX_FLAG_TRUNCATED, truncated);
        // New ids: a set built over the old base would hide the wrong entries.
        self.is_hidden_dirty = true;
        if let Some(records) = records
            && records != self.records
        {
            self.records = records;
            self.write_roots();
        }
        let len = base.len();
        self.publish(IndexView::new(base, Arc::new(Overlay::new(len))));
        Ok(())
    }

    // Folds the overlay into a new base when it holds at least `threshold` entries.
    pub(super) fn compact_if(&mut self, threshold: usize) {
        let view = self.view();
        let Some(base) = view.base() else {
            return;
        };
        if view.overlay().entries() < threshold || self.ctl.stopping() {
            return;
        }
        let fingerprint = base.settings_hash();
        let Some(mut builder) = live_tree(&view, &self.ctl) else {
            return;
        };
        if base.is_truncated() {
            builder.mark_truncated();
        }
        if let Err(err) = self.write_base(builder, fingerprint, self.last_cursor, None) {
            let _ = std::fs::remove_file(temp_path(&self.config.dir));
            if !matches!(err, IndexError::Cancelled) {
                warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "index compaction failed");
            }
        }
    }
}

/// The live entries of `view` as a builder, breadth-first from the roots, so a compacted base
/// gets canonical ids again. Paths never change, so ranking keys stay valid. `None`
/// when a stop or a scan request arrived meanwhile.
fn live_tree(view: &IndexView, ctl: &Control) -> Option<Builder> {
    let roots: Vec<String> = (0..view.roots()).map(|r| view.name(r).to_owned()).collect();
    let mut builder = Builder::new(&roots);
    let len = view.len() as usize;
    let mut children: Vec<Vec<u32>> = vec![Vec::new(); len];
    for id in view.roots()..view.len() {
        if id.is_multiple_of(CANCEL_EVERY_ENTRIES) && ctl.base_unwanted() {
            return None;
        }
        let parent = view.parent(id);
        if parent != NO_PARENT && (parent as usize) < len && view.is_alive(id) {
            children[parent as usize].push(id);
        }
    }
    let mut map = vec![u32::MAX; len];
    let mut queue: std::collections::VecDeque<u32> = (0..view.roots()).collect();
    for r in 0..view.roots() {
        map[r as usize] = r;
        if view.flags(r) & GIT_REPO != 0 {
            builder.mark_git_repo(r);
        }
    }
    let mut visited = 0_u32;
    while let Some(id) = queue.pop_front() {
        visited = visited.wrapping_add(1);
        if visited.is_multiple_of(CANCEL_EVERY_ENTRIES) && ctl.base_unwanted() {
            return None;
        }
        for &child in &children[id as usize] {
            let flags = view.flags(child) & (KIND_FLAGS | GIT_REPO);
            if let Some(new) = builder.add_with_meta(
                map[id as usize],
                view.name(child),
                flags,
                view.mtime(child),
                view.size(child),
            ) {
                map[child as usize] = new;
                queue.push_back(child);
            }
        }
    }
    if ctl.base_unwanted() {
        return None;
    }
    Some(builder)
}
