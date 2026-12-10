//! Deferred folder-rescan runs: one kill pass over the index handles a run of non-nested folder
//! rescans, and a repeated rescan of a folder already walked in the same run is skipped in RAM.

#[cfg(test)]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use flash_index::blocked::at_or_below;
use flash_index::{DIR, GIT_REPO, IndexError, IndexView, Op, WalkCounters, walk};

use super::apply::{Apply, KIND_FLAGS};

/// Test-only counters for deferred rescan runs.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct RescanTestSeams {
    pub(crate) kill_passes: AtomicU64,
    pub(crate) walks_skipped: AtomicU64,
}

struct PendingFolder {
    id: u32,
    path: String,
}

/// Non-nested folders walked in the current run whose unseen-descendant kill pass is deferred.
#[derive(Default)]
pub(super) struct RescanRun {
    pending: Vec<PendingFolder>,
    seen: Vec<bool>,
}

impl RescanRun {
    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// True when `path` is at, below, or above any pending folder in the current run.
    pub(super) fn touches(&self, path: &str) -> bool {
        self.pending
            .iter()
            .any(|folder| at_or_below(path, &folder.path) || at_or_below(&folder.path, path))
    }

    /// True when `path` resolves in RAM to a live folder entry already walked in this run (either
    /// a pending folder itself or a folder seen during one of its walks).
    pub(super) fn covers(&self, view: &IndexView, path: &str) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        let Some(id) = view.locate(path) else {
            return false;
        };
        if !view.is_alive(id) || view.flags(id) & DIR == 0 {
            return false;
        }
        self.pending.iter().any(|folder| folder.id == id)
            || self.seen.get(id as usize).copied().unwrap_or(false)
    }
}

impl Apply<'_> {
    /// Ends the current run if `path` touches any pending folder, so later changes or an ancestor
    /// walk see the exact post-kill index state.
    pub(super) fn flush_rescans_if_touching(&mut self, path: &str) {
        if self.rescans.touches(path) {
            self.flush_rescans();
        }
    }

    /// Runs one kill pass for every pending folder in the current run and resets the run.
    pub(super) fn flush_rescans(&mut self) {
        if self.rescans.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.rescans.pending);
        let seen = std::mem::take(&mut self.rescans.seen);
        let dirs: Vec<u32> = pending.into_iter().map(|folder| folder.id).collect();
        self.kill_unseen_many(&dirs, &seen);
        #[cfg(test)]
        self.files()
            .rescan_seams
            .kill_passes
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Walks `dir` at `path` into the current run, deferring its kill pass until the run ends.
    pub(super) fn rescan_deferred(&mut self, dir: u32, path: &str) {
        let mut seen = std::mem::take(&mut self.rescans.seen);
        let walked = self.walk_into(dir, path, &mut seen);
        self.rescans.seen = seen;
        if walked {
            self.rescans.pending.push(PendingFolder {
                id: dir,
                path: path.to_owned(),
            });
        }
    }

    /// Walks `dir` at `path` and runs its kill pass immediately when `had_children` is set.
    pub(super) fn rescan_immediate(&mut self, dir: u32, path: &str, had_children: bool) {
        let mut seen = Vec::new();
        if self.walk_into(dir, path, &mut seen) && had_children {
            self.kill_unseen_immediate(dir, &seen);
        }
    }

    /// Kills the top-most live descendants of `dir` not in `seen` immediately (not part of a run).
    pub(super) fn kill_unseen_immediate(&mut self, dir: u32, seen: &[bool]) {
        self.kill_unseen_many(&[dir], seen);
    }

    // Walks `path` with one thread, adds what is missing, revives what came back and marks every
    // seen descendant in `seen`. Returns false when shutdown cut the walk or the walk failed.
    fn walk_into(&mut self, dir: u32, path: &str, seen: &mut Vec<bool>) -> bool {
        self.disk_read();
        let counters = WalkCounters::default();
        let builder = match walk(
            &[path.to_owned()],
            self.rules(),
            1,
            self.cancel(),
            &counters,
        ) {
            Ok(b) => b,
            Err(IndexError::Cancelled) => {
                self.is_aborted = true;
                return false;
            }
            Err(_) => return false,
        };
        self.skipped += counters.skipped.load(Ordering::Relaxed);
        if let Some((_, _, root_flags)) = builder.entry(0) {
            let cur_flags = self.work.flags(dir);
            if (cur_flags & GIT_REPO) != (root_flags & GIT_REPO) {
                self.op(Op::Revive {
                    id: dir,
                    flags: (cur_flags & !GIT_REPO) | (root_flags & GIT_REPO),
                });
            }
        }
        let mut map = vec![u32::MAX; builder.len()];
        map[0] = dir;
        for bid in 1..u32::try_from(builder.len()).unwrap_or(0) {
            let Some((bparent, name, flags)) = builder.entry(bid) else {
                continue;
            };
            let mtime_ns = builder.entry_mtime(bid);
            let size_bytes = builder.entry_size(bid);
            let parent = map[bparent as usize];
            if parent == u32::MAX {
                continue;
            }
            let id = if let Some(id) = self.work.child(parent, name) {
                if self.work.overlay().is_dead(id)
                    || self.work.flags(id) & (KIND_FLAGS | GIT_REPO) != flags
                {
                    self.op(Op::Revive { id, flags });
                }
                if mtime_ns != 0 && mtime_ns != self.work.mtime(id) {
                    self.op(Op::Touch { id, mtime_ns });
                }
                if size_bytes != self.work.size(id) {
                    self.op(Op::SetSize { id, size_bytes });
                }
                id
            } else {
                let id = self.op(Op::Add {
                    parent,
                    name: name.to_owned(),
                    flags,
                });
                if mtime_ns != 0 {
                    self.op(Op::Touch { id, mtime_ns });
                }
                if size_bytes != 0 {
                    self.op(Op::SetSize { id, size_bytes });
                }
                id
            };
            map[bid as usize] = id;
            if id as usize >= seen.len() {
                seen.resize(id as usize + 1, false);
            }
            seen[id as usize] = true;
        }
        true
    }

    // Kills the top-most live descendants of every folder in `dirs` that `seen` does not hold;
    // deeper descendants die through liveness. Folders in `dirs` are pairwise disjoint, so one
    // forward pass over the index suffices for all of them.
    fn kill_unseen_many(&mut self, dirs: &[u32], seen: &[bool]) {
        let len = self.work.len() as usize;
        let mut is_root_dir = vec![false; len];
        let mut under = vec![false; len];
        let mut any = false;
        for &dir in dirs {
            if (dir as usize) < len {
                is_root_dir[dir as usize] = true;
                under[dir as usize] = true;
                any = true;
            }
        }
        if !any {
            return;
        }
        // One forward pass finds all non-moved descendants since parent < id; repeat only while a
        // moved entry still marks new descendants.
        loop {
            let mut grew = false;
            for id in 0..len {
                let parent = self.work.parent(u32::try_from(id).unwrap_or(u32::MAX)) as usize;
                if !under[id] && parent < len && under[parent] {
                    under[id] = true;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        for (id, &inside) in under.iter().enumerate() {
            let id32 = u32::try_from(id).unwrap_or(u32::MAX);
            if !inside || is_root_dir[id] || seen.get(id).copied().unwrap_or(false) {
                continue;
            }
            let parent = self.work.parent(id32) as usize;
            let top = is_root_dir.get(parent).copied().unwrap_or(false)
                || seen.get(parent).copied().unwrap_or(false);
            if top && !self.work.overlay().is_dead(id32) {
                self.op(Op::Kill { id: id32 });
            }
        }
    }
}
