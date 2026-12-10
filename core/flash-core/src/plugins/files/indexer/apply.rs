//! Incremental change application (`Apply`) and folded path matching.

use std::path::{Path, is_separator};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
#[cfg(test)]
use std::sync::atomic::Ordering;

use flash_index::blocked::at_or_below;
use flash_index::{
    DIR, GIT_REPO, IndexView, MAX_ROOTS, Op, PACKAGE, RootRecord, RootState, SYMLINK, WalkRules,
    is_package,
};

use super::super::{FilesSettings, FilesShared, same_folder_key};
use super::rescans::RescanRun;
use super::roots::{absent_state, is_failed_look, mask_of, record_for_look, record_of};

// The kind bits only: a base record also carries storage bits (FOLDED), which a scan of the disk
// never reports, so comparing raw flags would call every folded name a kind change.
pub(super) const KIND_FLAGS: u16 = DIR | PACKAGE | SYMLINK;

/// Inputs shared across an `Apply` pass.
pub(super) struct ApplyContext<'a> {
    pub(super) settings: Arc<FilesSettings>,
    pub(super) rules: WalkRules,
    pub(super) cancel: &'a AtomicBool,
    pub(super) files: &'a FilesShared,
}

/// One batch being applied to a working copy of the view.
pub(super) struct Apply<'a> {
    pub(super) work: IndexView,
    pub(super) ops: Vec<Op>,
    pub(super) renames: Vec<(String, String, bool)>,
    pub(super) skipped: u64,
    pub(super) needs_rescan_all: bool,
    pub(super) is_aborted: bool,
    ctx: &'a ApplyContext<'a>,
    records: &'a mut Vec<RootRecord>,
    // Bit r set while root r of `work` is UNREACHABLE or EXPIRED, updated as soon as a root's
    // RESCAN_DIR sets its state, so a later change in the same batch sees it.
    mask: u64,
    pub(super) has_state_changes: bool,
    pub(super) rescans: RescanRun,
}

impl<'a> Apply<'a> {
    pub(super) fn new(
        work: IndexView,
        ctx: &'a ApplyContext<'a>,
        records: &'a mut Vec<RootRecord>,
    ) -> Apply<'a> {
        let mask = mask_of(&work, records);
        Apply {
            work,
            ops: Vec::new(),
            renames: Vec::new(),
            skipped: 0,
            needs_rescan_all: false,
            is_aborted: false,
            ctx,
            records,
            mask,
            has_state_changes: false,
            rescans: RescanRun::default(),
        }
    }

    pub(super) fn rules(&self) -> &WalkRules {
        &self.ctx.rules
    }

    pub(super) fn cancel(&self) -> &AtomicBool {
        self.ctx.cancel
    }

    #[cfg(test)]
    pub(super) fn files(&self) -> &FilesShared {
        self.ctx.files
    }
}

/// What a path's place is: its root and its components. Each folder carries the byte length of
/// the path prefix that ends with it, so a revived folder can be walked at its own path.
struct Place<'p> {
    root: u32,
    path: &'p str,
    parents: Vec<(&'p str, usize)>,
    name: &'p str,
}

impl Apply<'_> {
    // At or below a blocked or excluded path: skipped and counted before anything on disk is read.
    fn blocked(&mut self, path: &str) -> bool {
        if self.ctx.rules.blocked.covers(path) || self.ctx.rules.exclude.covers(path) {
            self.skipped += 1;
            return true;
        }
        false
    }

    // Below a root whose volume cannot be reached: skipped and counted, and nothing on disk is
    // read. A bit test against the working mask; it allocates nothing.
    fn unreachable(&mut self, path: &str) -> bool {
        if self.mask == 0 {
            return false;
        }
        let limit = u32::try_from(MAX_ROOTS).unwrap_or(u32::MAX);
        match self.work.split_root(path) {
            Some((root, _)) if root < limit && self.mask >> root & 1 == 1 => {
                self.skipped += 1;
                true
            }
            _ => false,
        }
    }

    // Sets the record of root `root` (spelled `path`); a change also moves the working mask.
    fn set_root_state(
        &mut self,
        root: u32,
        path: &str,
        state: RootState,
        since: u64,
        anchor: Option<String>,
    ) {
        let at = if let Some(at) = self.records.iter().position(|r| r.path == path) {
            at
        } else {
            self.records.push(RootRecord {
                path: path.to_owned(),
                anchor: String::new(),
                state: RootState::Unread,
                since: 0,
            });
            self.records.len() - 1
        };
        let record = &mut self.records[at];
        let anchor = anchor.unwrap_or_else(|| record.anchor.clone());
        if record.state != state || record.since != since || record.anchor != anchor {
            record.state = state;
            record.since = since;
            record.anchor = anchor;
            self.has_state_changes = true;
        }
        let limit = u32::try_from(MAX_ROOTS).unwrap_or(u32::MAX);
        if root < limit {
            if state.is_unreachable() {
                self.mask |= 1 << root;
            } else {
                self.mask &= !(1 << root);
            }
        }
    }

    // A RESCAN_DIR naming a root looks at it again: a root that is there is walked and merged into
    // what is kept, one whose folder is gone on a mounted volume empties, and one whose volume is
    // absent keeps its entries unread.
    // The Absent arm stays separate from a full scan's expiry rule: `batch` runs `expire_roots`
    // right after apply, and `expire_roots` kills entries only for UNREACHABLE records; marking
    // EXPIRED here without killing entries would leave them hidden forever.
    fn root_look(&mut self, root: u32, path: &str) {
        let stored = record_of(self.records, path)
            .map(|r| r.anchor.clone())
            .filter(|a| !a.is_empty());
        let (look, reach) = self.ctx.files.look_at_root(path, stored.as_deref());
        if matches!(
            reach,
            flash_index::Reach::Present | flash_index::Reach::Missing
        ) {
            self.rescan_deferred(root, path);
            if self.is_aborted {
                return;
            }
            if let Some((state, since, anchor)) =
                record_for_look(reach, path, &*self.ctx.files.probe())
            {
                self.set_root_state(root, path, state, since, anchor);
            }
            return;
        }
        // The walk would have counted the failed metadata call.
        if is_failed_look(look) {
            self.skipped += 1;
        }
        let prev = record_of(self.records, path).cloned();
        let (state, since) = absent_state(prev.as_ref(), self.ctx.files.wall_now_secs());
        self.set_root_state(root, path, state, since, None);
    }

    pub(super) fn disk_read(&self) {
        #[cfg(test)]
        self.ctx.files.disk_reads.fetch_add(1, Ordering::Relaxed);
        #[cfg(not(test))]
        let _ = self.ctx.files;
    }

    fn flags_on_disk(&self, path: &str, is_dir: bool) -> (u16, i64, u64) {
        self.disk_read();
        flags_and_meta_on_disk(path, is_dir)
    }

    pub(super) fn op(&mut self, op: Op) -> u32 {
        let id = self.work.apply_op(&op);
        self.ops.push(op);
        id
    }

    // The path's root and components, when it lies under a configured root and no rule excludes
    // it: a skip name or a hidden folder among its folders, a package folder above it.
    fn place<'p>(&self, path: &'p str, is_dir: bool) -> Option<Place<'p>> {
        let (root, rest) = self.work.split_root(path)?;
        let root_name = self.work.name(root);
        if !self.ctx.settings.roots.iter().any(|r| r == root_name) {
            return None;
        }
        // `rest` is a suffix of `path` and every separator is one byte, so the ends add up.
        let mut end = path.len() - rest.len();
        let mut parts: Vec<(&'p str, usize)> = Vec::new();
        for piece in rest.split(is_separator) {
            end += piece.len();
            if !piece.is_empty() {
                parts.push((piece, end));
            }
            end += 1;
        }
        let (name, _) = parts.pop()?;
        for (folder, _) in &parts {
            if self.ctx.rules.skips_dir(folder) || is_package(folder) {
                return None;
            }
        }
        if is_dir && self.ctx.rules.skips_dir(name) {
            return None;
        }
        Some(Place {
            root,
            path,
            parents: parts,
            name,
        })
    }

    // Revives an existing folder entry and walks it so gone children stay dead; `None` when
    // shutdown cuts the walk.
    fn revive_folder(&mut self, id: u32, folder_path: &str) -> Option<()> {
        self.op(Op::Revive { id, flags: DIR });
        // Descendants die only through liveness, so a bare revive would bring every gone child
        // back; a walk keeps only what is on disk.
        self.rescan_immediate(id, folder_path, true);
        (!self.is_aborted).then_some(())
    }

    // The folder that holds `place`, adding missing folders and reviving dead ones, and whether a
    // revived one was walked (it then covers everything below it); `None` under a link or a
    // package already in the index, or when shutdown cut a walk.
    fn parent_of(&mut self, place: &Place<'_>) -> Option<(u32, bool)> {
        let mut at = place.root;
        let mut walked = false;
        for &(folder, end) in &place.parents {
            let Some(id) = self.work.child(at, folder) else {
                at = self.op(Op::Add {
                    parent: at,
                    name: folder.to_owned(),
                    flags: DIR,
                });
                continue;
            };
            let flags = self.work.flags(id);
            if flags & (SYMLINK | PACKAGE) != 0 {
                return None;
            }
            if self.work.overlay().is_dead(id) || flags & DIR == 0 {
                let folder_path = place.path.get(..end).unwrap_or(place.path);
                self.revive_folder(id, folder_path)?;
                walked = true;
            }
            at = id;
        }
        Some((at, walked))
    }

    pub(super) fn created(&mut self, path: &str, is_dir: bool) {
        if self.blocked(path) || self.unreachable(path) {
            return;
        }
        // Without the leaf's own rule `place` refuses only what it refuses for every kind of
        // entry, so a path below a skip name, a hidden folder or a package, or outside the roots,
        // costs no stat.
        if self.place(path, false).is_none() {
            self.maybe_mark_git_parent(path);
            self.skipped += 1;
            return;
        }
        self.flush_rescans_if_touching(path);
        let (flags, mtime_ns, size_bytes) = self.flags_on_disk(path, is_dir);
        self.created_with(path, flags, mtime_ns, size_bytes);
    }

    fn maybe_mark_git_parent(&mut self, path: &str) {
        let p = Path::new(path);
        let repo_path = if p.file_name().is_some_and(|n| n == ".git") {
            p.parent()
        } else if p.file_name().is_some_and(|n| n == "HEAD")
            && p.parent()
                .is_some_and(|gp| gp.file_name().is_some_and(|n| n == ".git"))
        {
            p.parent().and_then(Path::parent)
        } else {
            None
        };
        let Some(repo_str) = repo_path.and_then(Path::to_str) else {
            return;
        };
        if let Some(id) = self.work.locate(repo_str)
            && self.work.is_alive(id)
        {
            let cur = self.work.flags(id);
            if cur & DIR != 0 && cur & GIT_REPO == 0 {
                self.op(Op::Revive {
                    id,
                    flags: cur | GIT_REPO,
                });
            }
        }
    }

    fn clear_git_repo_flag(&mut self, id: u32) {
        if self.work.is_alive(id) {
            let cur = self.work.flags(id);
            if cur & GIT_REPO != 0 {
                self.op(Op::Revive {
                    id,
                    flags: cur & !GIT_REPO,
                });
            }
        }
    }

    fn maybe_clear_git_parent(&mut self, path: &str) {
        let p = Path::new(path);
        if p.file_name().is_none_or(|n| n != ".git") {
            return;
        }
        let Some(repo_str) = p.parent().and_then(Path::to_str) else {
            return;
        };
        if let Some(id) = self.work.locate(repo_str) {
            self.clear_git_repo_flag(id);
        }
    }

    // `created` once the flags, timestamp, and size of what is at `path` are read.
    fn created_with(&mut self, path: &str, flags: u16, mtime_ns: i64, size_bytes: u64) {
        let Some(place) = self.place(path, flags & DIR != 0) else {
            self.maybe_mark_git_parent(path);
            self.skipped += 1;
            return;
        };
        let Some((parent, _)) = self.parent_of(&place) else {
            if !self.is_aborted {
                self.skipped += 1;
            }
            return;
        };
        if place.name == ".git" {
            let cur = self.work.flags(parent);
            if cur & DIR != 0 && cur & GIT_REPO == 0 {
                self.op(Op::Revive {
                    id: parent,
                    flags: cur | GIT_REPO,
                });
            }
        }
        let Some(id) = self.work.child(parent, place.name) else {
            let id = self.op(Op::Add {
                parent,
                name: place.name.to_owned(),
                flags,
            });
            if mtime_ns != 0 {
                self.op(Op::Touch { id, mtime_ns });
            }
            if size_bytes != 0 {
                self.op(Op::SetSize { id, size_bytes });
            }
            if flags & DIR != 0 {
                // A folder moved in from outside arrives as one event.
                self.rescan_immediate(id, path, false);
            }
            return;
        };
        let cur = self.work.flags(id);
        let old = cur & KIND_FLAGS;
        if !self.work.overlay().is_dead(id) && old == flags {
            if mtime_ns != 0 && mtime_ns != self.work.mtime(id) {
                self.op(Op::Touch { id, mtime_ns });
            }
            if size_bytes != self.work.size(id) {
                self.op(Op::SetSize { id, size_bytes });
            }
            return;
        }
        let git = if flags & DIR != 0 { cur & GIT_REPO } else { 0 };
        self.op(Op::Revive {
            id,
            flags: flags | git,
        });
        if mtime_ns != 0 {
            self.op(Op::Touch { id, mtime_ns });
        }
        if size_bytes != self.work.size(id) {
            self.op(Op::SetSize { id, size_bytes });
        }
        if flags & DIR != 0 {
            // A folder that comes back, or a file that became one, is walked, so gone children
            // stay dead and its contents appear.
            self.rescan_immediate(id, path, true);
        } else if old & DIR != 0 {
            // A folder that is now a leaf keeps no children.
            self.kill_unseen_immediate(id, &[]);
        }
    }

    pub(super) fn removed(&mut self, path: &str, is_dir: bool) {
        // Nothing below a blocked path is indexed, so there is nothing to remove.
        if self.blocked(path) || self.unreachable(path) {
            return;
        }
        if self.place(path, is_dir).is_none() {
            // Outside the roots or excluded, so never indexed.
            if Path::new(path).file_name().is_some_and(|n| n == ".git") {
                self.flush_rescans_if_touching(path);
                self.maybe_clear_git_parent(path);
            }
            self.skipped += 1;
            return;
        }
        self.flush_rescans_if_touching(path);
        if let Some(id) = self.work.locate(path)
            && !self.work.is_root(id)
            && self.work.is_alive(id)
        {
            let parent = self.work.parent(id);
            let is_dot_git = self.work.name(id) == ".git";
            self.op(Op::Kill { id });
            if is_dot_git {
                self.clear_git_repo_flag(parent);
            }
        } else {
            self.maybe_clear_git_parent(path);
        }
    }

    pub(super) fn renamed(&mut self, old: &str, new: &str, is_dir: bool) {
        // Across the border of a blocked folder a rename is only half visible: into it, the old
        // entry goes; out of it, the new one comes as if created.
        let blocked = (
            self.ctx.rules.blocked.covers(old) || self.ctx.rules.exclude.covers(old),
            self.ctx.rules.blocked.covers(new) || self.ctx.rules.exclude.covers(new),
        );
        // Either end below a root that cannot be reached: the move is skipped once, unread.
        if blocked != (true, true) && (self.unreachable(old) || self.unreachable(new)) {
            return;
        }
        match blocked {
            (true, true) => {
                self.skipped += 1;
                return;
            }
            (false, true) => {
                self.skipped += 1;
                return self.removed(old, is_dir);
            }
            (true, false) => return self.created(new, is_dir),
            (false, false) => {}
        }
        self.flush_rescans_if_touching(old);
        self.flush_rescans_if_touching(new);
        let from = self.place(old, is_dir).map(|_| ());
        // The new path's rules come before its stat, as in `created`.
        let to = match self.place(new, false) {
            Some(_) => {
                let (flags, mtime_ns, size_bytes) = self.flags_on_disk(new, is_dir);
                self.place(new, flags & DIR != 0)
                    .map(|target| (target, flags, mtime_ns, size_bytes))
            }
            None => None,
        };
        let Some((target, flags, mtime_ns, size_bytes)) = to else {
            if from.is_some() {
                self.removed(old, is_dir);
            } else {
                self.skipped += 1;
            }
            return;
        };
        let source = from
            .and_then(|()| self.work.locate(old))
            .filter(|&id| self.work.is_alive(id) && !self.work.is_root(id));
        let Some(id) = source else {
            if Path::new(old).file_name().is_some_and(|n| n == ".git") {
                self.maybe_clear_git_parent(old);
            }
            self.created_with(new, flags, mtime_ns, size_bytes);
            return;
        };
        let Some((parent, _)) = self.parent_of(&target) else {
            if !self.is_aborted {
                self.removed(old, is_dir);
            }
            return;
        };
        if let Some(existing) = self.work.child(parent, target.name)
            && existing != id
            && self.work.is_alive(existing)
        {
            self.op(Op::Kill { id: existing });
        }
        let before = self.work.flags(id) & KIND_FLAGS;
        let subtree = before & DIR != 0;
        self.op(Op::Move {
            id,
            parent,
            name: target.name.to_owned(),
        });
        if mtime_ns != 0 && mtime_ns != self.work.mtime(id) {
            self.op(Op::Touch { id, mtime_ns });
        }
        if size_bytes != self.work.size(id) {
            self.op(Op::SetSize { id, size_bytes });
        }
        self.renames.push((old.to_owned(), new.to_owned(), subtree));
        if flags != before {
            // A folder renamed to a package name is a leaf now, and a package renamed to a plain
            // name a folder, as a scan of the same disk would list them.
            let git = if flags & DIR != 0 {
                self.work.flags(id) & GIT_REPO
            } else {
                0
            };
            self.op(Op::Revive {
                id,
                flags: flags | git,
            });
            if flags & DIR != 0 {
                self.rescan_immediate(id, new, true);
            } else if subtree {
                self.kill_unseen_immediate(id, &[]);
            }
        }
    }

    pub(super) fn rescan_dir(&mut self, path: &str) {
        if self.blocked(path) {
            return;
        }
        // A root has no components for `place`; folder-level events name it whenever something
        // directly inside it changes. A root look probes the root's state and is never skipped as
        // a repeat.
        if let Some((root, rest)) = self.work.split_root(path)
            && rest.split(is_separator).all(str::is_empty)
        {
            let root_path = self.work.name(root).to_owned();
            if self.ctx.settings.roots.contains(&root_path) {
                self.flush_rescans_if_touching(&root_path);
                self.root_look(root, &root_path);
            } else {
                self.skipped += 1;
            }
            return;
        }
        if self.unreachable(path) {
            return;
        }
        // A folder already walked in the current run needs no stat or second walk.
        if self.rescans.covers(&self.work, path) {
            #[cfg(test)]
            self.ctx
                .files
                .rescan_seams
                .walks_skipped
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        // The OS also names a folder after it is gone (the event outlives it); walking a path that
        // is not there would add it, and its missing parents, as empty folders. Checked after the
        // root case, so a vanished root still empties instead of dying, and before the leaf case,
        // so a gone package is not added back as one. A path below what is now a file fails as
        // NotADirectory on Unix (NotFound on Windows) and is just as absent; walking it would turn
        // that file into a folder. Any other error (permission) says nothing about whether the
        // folder is there, and keeps the old path.
        if self.place(path, false).is_none() {
            // Every way through below ends here too, so the rules cost no disk read.
            self.skipped += 1;
            return;
        }
        self.flush_rescans_if_touching(path);
        self.disk_read();
        let meta = std::fs::symlink_metadata(path);
        if meta.as_ref().is_err_and(|e| {
            matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            )
        }) {
            self.removed(path, true);
            return;
        }
        let flags = flags_of(path, meta.as_ref(), true);
        let mtime_ns = mtime_of(meta.as_ref());
        let size_bytes = size_of(meta.as_ref(), flags);
        if flags & DIR == 0 {
            // A package, a link or a file is never walked: the event only says
            // something changed at this path, which is what Created brings in line with the disk.
            self.created_with(path, flags, mtime_ns, size_bytes);
            return;
        }
        let Some(place) = self.place(path, true) else {
            self.skipped += 1;
            return;
        };
        let Some((parent, walked)) = self.parent_of(&place) else {
            if !self.is_aborted {
                self.skipped += 1;
            }
            return;
        };
        let id = match self.work.child(parent, place.name) {
            Some(id) => {
                let live_dir = !self.work.overlay().is_dead(id) && self.work.flags(id) & DIR != 0;
                if walked && live_dir {
                    // The revived ancestor's walk already went through this folder.
                    return;
                }
                if !live_dir {
                    self.op(Op::Revive { id, flags: DIR });
                }
                id
            }
            None => self.op(Op::Add {
                parent,
                name: place.name.to_owned(),
                flags: DIR,
            }),
        };
        self.rescan_deferred(id, path);
    }
}

// The record flags, modification timestamp, and byte size of what is at `path` now.
fn flags_and_meta_on_disk(path: &str, is_dir: bool) -> (u16, i64, u64) {
    let meta = std::fs::symlink_metadata(path);
    let flags = flags_of(path, meta.as_ref(), is_dir);
    let mtime_ns = if flags & DIR == 0 {
        mtime_of(meta.as_ref())
    } else {
        0
    };
    let size_bytes = size_of(meta.as_ref(), flags);
    (flags, mtime_ns, size_bytes)
}

fn size_of(meta: Result<&std::fs::Metadata, &std::io::Error>, flags: u16) -> u64 {
    if flags & (DIR | PACKAGE | SYMLINK) != 0 {
        return 0;
    }
    meta.ok().map_or(0, std::fs::Metadata::len)
}

fn mtime_of(meta: Result<&std::fs::Metadata, &std::io::Error>) -> i64 {
    meta.ok()
        .and_then(|m| m.modified().ok())
        .map_or(0, flash_index::mtime::system_time_to_ns)
}

// The flags `flags_on_disk` gives for one `symlink_metadata` answer, so a caller that needs the
// answer itself reads the disk once.
fn flags_of(path: &str, meta: Result<&std::fs::Metadata, &std::io::Error>, is_dir: bool) -> u16 {
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    match meta {
        Ok(meta) if meta.file_type().is_symlink() => SYMLINK,
        Ok(meta) if !meta.is_dir() => 0,
        Err(_) if !is_dir => 0,
        Ok(_) | Err(_) => {
            if is_package(name) {
                PACKAGE
            } else {
                DIR
            }
        }
    }
}

fn mark_folded(view: &IndexView, root: u32, parts: &[String], out: &mut Vec<u32>) {
    let len = view.len() as usize;
    // depth[id] = how many components of `parts` the path of `id` matches, for ids on the way.
    let mut depth = vec![0_usize; len];
    let mut on_way = vec![false; len];
    on_way[root as usize] = true;
    loop {
        let mut grew = false;
        for id in view.roots()..view.len() {
            let i = id as usize;
            let parent = view.parent(id) as usize;
            if on_way[i] || parent >= len || !on_way[parent] || !view.is_alive(id) {
                continue;
            }
            let d = depth[parent];
            if d >= parts.len() || same_folder_key(view.name(id)) != parts[d] {
                continue;
            }
            on_way[i] = true;
            depth[i] = d + 1;
            grew = true;
            if d + 1 == parts.len() {
                out.push(id);
            }
        }
        if !grew {
            break;
        }
    }
}

/// The live entries below a root whose path names one of `paths` by the folded comparison
/// (case and separator spelling ignored). One forward pass over the ids per depth of the deepest
/// path, repeated while a moved entry still marks new ones; run only when the list changes.
pub(crate) fn folded_matches(view: &IndexView, paths: &[String]) -> Vec<u32> {
    let mut out = Vec::new();
    for path in paths {
        let Some((root, rest)) = (0..view.roots()).find_map(|r| {
            let name = view.name(r);
            at_or_below(path, name).then(|| (r, path.get(name.len()..).unwrap_or("")))
        }) else {
            continue;
        };
        let parts: Vec<String> = rest
            .split(is_separator)
            .filter(|p| !p.is_empty())
            .map(same_folder_key)
            .collect();
        if parts.is_empty() {
            continue;
        }
        mark_folded(view, root, &parts, &mut out);
    }
    out
}
