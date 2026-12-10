//! The published snapshot: a base and the overlay on top, read the same way everywhere.

use std::path::is_separator;
use std::sync::Arc;

use flash_search::{KeySource, word_starts_of};

use crate::base::{Base, folded_range, name_in_str};
use crate::build::{Builder, children_by_parent};
use crate::format::{DIR, GIT_REPO, NO_PARENT, PACKAGE, Record, SYMLINK};
use crate::le::to_u32;
use crate::overlay::{Op, Overlay};

/// Deepest parent chain the index follows; an entry deeper than this counts as dead, so a walk up
/// the parents always ends, even through a moved-into-own-child cycle.
pub const MAX_DEPTH: usize = 256;

/// Bundle suffix hidden when its parent or grandparent is one of the app folders.
const APP_SUFFIX: &[u8] = b".app";
/// Number of app folders whose `.app` bundles are hidden from file search (`/Applications`, `~/Applications`).
const APP_DIR_COUNT: usize = 2;
/// Maximum depth and byte length packed into each byte of [`IndexKeys::title_len`].
const TITLE_PACK_MAX: usize = 255;
/// Bit shift placing depth in the high byte of [`IndexKeys::title_len`].
const TITLE_DEPTH_SHIFT: u32 = 8;

/// Walks an entry and its ancestors up to `MAX_DEPTH + 1` steps, stopping after a root or at [`NO_PARENT`].
struct Ancestors<'a> {
    view: &'a IndexView,
    next: u32,
    remaining: usize,
}

impl Iterator for Ancestors<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.next == NO_PARENT || self.remaining == 0 {
            return None;
        }
        let current = self.next;
        self.remaining -= 1;
        self.next = if self.view.is_root(current) {
            NO_PARENT
        } else {
            self.view.parent(current)
        };
        Some(current)
    }
}

/// A base (or none yet) plus the overlay of changes since it.
#[derive(Debug, Clone)]
pub struct IndexView {
    base: Option<Arc<Base>>,
    overlay: Arc<Overlay>,
}

impl Default for IndexView {
    fn default() -> Self {
        IndexView::empty()
    }
}

impl IndexView {
    /// The empty index: no base, nothing to find.
    #[must_use]
    pub fn empty() -> IndexView {
        IndexView {
            base: None,
            overlay: Arc::new(Overlay::new(0)),
        }
    }

    /// `base` with `overlay` on top.
    #[must_use]
    pub fn new(base: Arc<Base>, overlay: Arc<Overlay>) -> IndexView {
        IndexView {
            base: Some(base),
            overlay,
        }
    }

    /// The base, when there is one.
    #[must_use]
    pub fn base(&self) -> Option<&Arc<Base>> {
        self.base.as_ref()
    }

    /// The overlay.
    #[must_use]
    pub fn overlay(&self) -> &Arc<Overlay> {
        &self.overlay
    }

    /// Applies one op to this view's overlay, copying it first only when another view shares it,
    /// so a batch applied op by op clones the overlay once. Returns the id the op touched.
    pub fn apply_op(&mut self, op: &Op) -> u32 {
        Arc::make_mut(&mut self.overlay).apply_op(op)
    }

    /// True when there is no base.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.base.is_none()
    }

    /// Ids in use: base entries plus added ones.
    #[must_use]
    pub fn len(&self) -> u32 {
        if self.base.is_none() {
            return 0;
        }
        self.overlay.len()
    }

    /// Number of roots; their ids are `0..roots()`.
    #[must_use]
    pub fn roots(&self) -> u32 {
        self.base.as_ref().map_or(0, |b| b.roots())
    }

    fn base_len(&self) -> u32 {
        self.base.as_ref().map_or(0, |b| b.len())
    }

    /// The parent of `id`, after moves; [`NO_PARENT`] for a root or an unknown id.
    #[must_use]
    pub fn parent(&self, id: u32) -> u32 {
        if let Some((parent, _, _)) = self.overlay.place(id) {
            return parent;
        }
        match &self.base {
            Some(b) if id < b.len() => b.parent(id),
            _ => NO_PARENT,
        }
    }

    /// The original name of `id`, after moves. A root's name is its absolute path.
    #[must_use]
    pub fn name(&self, id: u32) -> &str {
        if let Some((_, name, _)) = self.overlay.place(id) {
            return name;
        }
        self.base.as_ref().map_or("", |b| b.name(id))
    }

    /// The folded copy of `id`'s name, when it has one.
    #[must_use]
    pub fn folded(&self, id: u32) -> Option<&str> {
        if let Some((_, _, folded)) = self.overlay.place(id) {
            return folded;
        }
        self.base.as_ref().and_then(|b| b.folded(id))
    }

    /// The flags of `id`.
    #[must_use]
    pub fn flags(&self, id: u32) -> u16 {
        if let Some(f) = self.overlay.flags(id) {
            return f;
        }
        self.base.as_ref().map_or(0, |b| b.flags(id))
    }

    /// Modification timestamp of `id` in signed Unix nanoseconds; 0 when unknown.
    #[must_use]
    pub fn mtime(&self, id: u32) -> i64 {
        self.overlay
            .mtime(id)
            .unwrap_or_else(|| self.base.as_ref().map_or(0, |b| b.mtime(id)))
    }

    /// Logical byte size of `id`; 0 when unknown or for folders.
    #[must_use]
    pub fn size(&self, id: u32) -> u64 {
        self.overlay
            .size(id)
            .unwrap_or_else(|| self.base.as_ref().map_or(0, |b| b.size(id)))
    }

    /// True when `id` is a directory containing a `.git` entry.
    #[must_use]
    pub fn is_git_repo(&self, id: u32) -> bool {
        let flags = self.flags(id);
        is_dir(flags) && flags & GIT_REPO != 0
    }

    /// True for a root id.
    #[must_use]
    pub fn is_root(&self, id: u32) -> bool {
        id < self.roots()
    }

    fn ancestors(&self, id: u32) -> Ancestors<'_> {
        Ancestors {
            view: self,
            next: id,
            remaining: MAX_DEPTH + 1,
        }
    }

    /// True when `id` and every ancestor are alive, within [`MAX_DEPTH`] steps. Asked for
    /// candidates only.
    #[must_use]
    pub fn is_alive(&self, id: u32) -> bool {
        if id >= self.len() {
            return false;
        }
        for at in self.ancestors(id) {
            if self.overlay.is_dead(at) {
                return false;
            }
            if self.is_root(at) {
                return true;
            }
        }
        false
    }

    /// Ancestors of `id` up to its root: 0 for a root. `None` past [`MAX_DEPTH`] or when the chain
    /// does not reach a root.
    #[must_use]
    pub fn depth(&self, id: u32) -> Option<usize> {
        for (depth, at) in self.ancestors(id).enumerate() {
            if self.is_root(at) {
                return Some(depth);
            }
        }
        None
    }

    /// Writes the absolute path of `id` into `out` (cleared first): the root's path, then each
    /// component after the OS separator. False when the chain is broken. Used for the visible rows
    /// only.
    pub fn path_into(&self, id: u32, out: &mut String) -> bool {
        out.clear();
        let mut chain = [0_u32; MAX_DEPTH + 1];
        let mut len = 0;
        let mut reached_root = false;
        for at in self.ancestors(id) {
            chain[len] = at;
            len += 1;
            if self.is_root(at) {
                reached_root = true;
                break;
            }
        }
        if !reached_root {
            return false;
        }
        for (i, &step) in chain[..len].iter().rev().enumerate() {
            if i > 0 && !out.ends_with(is_separator) {
                out.push(std::path::MAIN_SEPARATOR);
            }
            out.push_str(self.name(step));
        }
        true
    }

    /// The child `name` of `parent` at its current place: the overlay's entries first, then the
    /// base's table, where an entry that moved away no longer counts. The entry may be dead.
    #[must_use]
    pub fn child(&self, parent: u32, name: &str) -> Option<u32> {
        if let Some(id) = self.overlay.lookup(parent, name) {
            return Some(id);
        }
        let id = self.base.as_ref()?.lookup(parent, name)?;
        (!self.overlay.is_moved(id)).then_some(id)
    }

    /// The root `path` lies under and the rest of the path: the longest root that is a prefix of
    /// `path` at a separator boundary.
    #[must_use]
    pub fn split_root<'p>(&self, path: &'p str) -> Option<(u32, &'p str)> {
        let mut best: Option<(u32, &'p str, usize)> = None;
        for root in 0..self.roots() {
            let name = self.name(root);
            if let Some(rest) = under(path, name)
                && best.is_none_or(|(_, _, len)| name.len() > len)
            {
                best = Some((root, rest, name.len()));
            }
        }
        best.map(|(root, rest, _)| (root, rest))
    }

    /// The entry at `path`, component by component, dead or alive; `None` when a component
    /// is missing or the path is outside every root.
    #[must_use]
    pub fn locate(&self, path: &str) -> Option<u32> {
        let (mut at, rest) = self.split_root(path)?;
        for component in rest.split(is_separator).filter(|c| !c.is_empty()) {
            at = self.child(at, component)?;
        }
        Some(at)
    }

    /// The live entry at `path`.
    #[must_use]
    pub fn resolve(&self, path: &str) -> Option<u32> {
        self.locate(path).filter(|&id| self.is_alive(id))
    }

    /// Live files and folders, roots excluded. Walks every id once.
    #[must_use]
    pub fn live_count(&self) -> u64 {
        if self.overlay.is_empty() {
            return u64::from(self.len().saturating_sub(self.roots()));
        }
        (self.roots()..self.len())
            .filter(|&id| self.is_alive(id))
            .count() as u64
    }

    /// The search adapter over this view, with the '/' filter of `segments`.
    #[must_use]
    pub fn keys<'v, 'q>(&'v self, segments: &'q [&'q str]) -> IndexKeys<'v, 'q> {
        let (records, names): (&'v [Record], &'v str) = match &self.base {
            // One UTF-8 pass per query: the arena was checked whole at open, and a safe
            // `&str` cannot be kept next to the map it borrows.
            Some(b) => (
                b.records(),
                std::str::from_utf8(b.names_bytes()).unwrap_or(""),
            ),
            None => (&[], ""),
        };
        IndexKeys {
            view: self,
            records,
            names,
            is_plain: self.overlay.is_empty(),
            roots: self.roots(),
            base_len: self.base_len(),
            len: self.len(),
            segments,
            app_dirs: [NO_PARENT; APP_DIR_COUNT],
            hidden: None,
        }
    }
}

// The part of `path` after `root`, when `root` is a prefix of it at a separator boundary.
fn under<'p>(path: &'p str, root: &str) -> Option<&'p str> {
    let rest = path.strip_prefix(root)?;
    if rest.is_empty() || root.ends_with(is_separator) || rest.starts_with(is_separator) {
        Some(rest)
    } else {
        None
    }
}

/// [`KeySource`] over an [`IndexView`]: one key per entry, so slots are ids. Keys are the
/// names as stored, case kept: a FOLDED name's key is its folded copy.
#[derive(Debug, Clone, Copy)]
pub struct IndexKeys<'v, 'q> {
    view: &'v IndexView,
    records: &'v [Record],
    names: &'v str,
    is_plain: bool,
    roots: u32,
    base_len: u32,
    len: u32,
    segments: &'q [&'q str],
    app_dirs: [u32; APP_DIR_COUNT],
    hidden: Option<&'v HiddenIds>,
}

impl<'v> IndexKeys<'v, '_> {
    /// The same keys without `.app` packages whose parent or grandparent is one of `dirs`
    /// (`NO_PARENT` for none): the folders an app list already shows, so their bundles are not
    /// listed twice. Asked once per candidate: a flag test, a suffix compare and two lookups.
    #[must_use]
    pub fn hiding_apps_in(mut self, dirs: [u32; APP_DIR_COUNT]) -> Self {
        self.app_dirs = dirs;
        self
    }

    /// The same keys without the ids of `set`, the entries of roots that cannot be reached. With
    /// no set a candidate pays one compare; with one, one bit test.
    #[must_use]
    pub fn hiding(mut self, set: Option<&'v HiddenIds>) -> Self {
        self.hidden = set;
        self
    }

    fn is_hidden_app(&self, id: u32) -> bool {
        // A system app in /Applications is a link into the system volume, so its entry is a
        // SYMLINK, not a PACKAGE; both are the app the app list already shows.
        if self.app_dirs == [NO_PARENT; APP_DIR_COUNT]
            || self.view.flags(id) & (PACKAGE | SYMLINK) == 0
        {
            return false;
        }
        let name = self.title(id).as_bytes();
        if name.len() < APP_SUFFIX.len()
            || !name[name.len() - APP_SUFFIX.len()..].eq_ignore_ascii_case(APP_SUFFIX)
        {
            return false;
        }
        let parent = self.view.parent(id);
        let held = |dir: u32| dir != NO_PARENT && self.app_dirs.contains(&dir);
        held(parent) || (parent != NO_PARENT && held(self.view.parent(parent)))
    }
    #[inline]
    fn base_key(&self, i: u32) -> &'v str {
        let Some(r) = self.records.get(i as usize) else {
            return "";
        };
        if let Some((start, end)) = folded_range(self.names.as_bytes(), r) {
            return self.names.get(start..end).unwrap_or("");
        }
        name_in_str(self.names, r)
    }

    /// The original name of `id`, as the row shows it.
    #[must_use]
    pub fn title(&self, id: u32) -> &'v str {
        if self.is_plain {
            let Some(r) = self.records.get(id as usize) else {
                return "";
            };
            return name_in_str(self.names, r);
        }
        self.view.name(id)
    }

    // The '/' filter: every segment must occur, in order, as an ASCII-case-insensitive
    // substring of the ancestors' keys, top first, nearest ancestor last. Roots are paths, not
    // names, so they never count.
    fn segments_match(&self, id: u32) -> bool {
        if self.segments.is_empty() {
            return true;
        }
        let mut chain = [0_u32; MAX_DEPTH];
        let mut len = 0;
        for at in self.view.ancestors(self.view.parent(id)).take(MAX_DEPTH) {
            if self.view.is_root(at) {
                break;
            }
            chain[len] = at;
            len += 1;
        }
        let mut want = self.segments.iter().peekable();
        for &ancestor in chain[..len].iter().rev() {
            let Some(segment) = want.peek() else {
                break;
            };
            if contains_ignore_ascii_case(self.key(ancestor), segment) {
                want.next();
            }
        }
        want.peek().is_none()
    }
}

/// True when `needle` occurs in `hay`, comparing ASCII letters without case.
#[must_use]
pub fn contains_ignore_ascii_case(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() {
        return true;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

impl<'v> KeySource<'v> for IndexKeys<'v, '_> {
    const CASE_KEPT: bool = true;

    #[inline]
    fn len_keys(&self) -> usize {
        self.len as usize
    }

    #[inline]
    fn key(&self, i: u32) -> &'v str {
        if i < self.roots {
            return "";
        }
        if self.is_plain {
            return self.base_key(i);
        }
        let overlay = &**self.view.overlay();
        if overlay.is_dead(i) {
            return "";
        }
        if (i >= self.base_len || overlay.is_moved(i))
            && let Some((_, name, folded)) = overlay.place(i)
        {
            return folded.unwrap_or(name);
        }
        self.base_key(i)
    }

    #[inline]
    fn slot_of(&self, i: u32) -> u32 {
        i
    }

    fn len_items(&self) -> usize {
        self.len as usize
    }

    fn title_key(&self, slot: u32) -> u32 {
        slot
    }

    fn word_starts(&self, i: u32) -> u64 {
        word_starts_of(self.title(i))
    }

    fn title_len(&self, slot: u32) -> u16 {
        let depth = self
            .view
            .depth(slot)
            .unwrap_or(TITLE_PACK_MAX)
            .min(TITLE_PACK_MAX);
        let len = self.title(slot).len().min(TITLE_PACK_MAX);
        u16::try_from((depth << TITLE_DEPTH_SHIFT) | len).unwrap_or(u16::MAX)
    }

    fn admits(&self, slot: u32) -> bool {
        self.hidden.is_none_or(|h| !h.contains(slot))
            && (self.is_plain || self.view.is_alive(slot))
            && self.segments_match(slot)
            && !self.is_hidden_app(slot)
    }
}

/// True for a folder record (not a package or a link).
#[must_use]
pub fn is_dir(flags: u16) -> bool {
    flags & DIR != 0
}

/// Ids below the roots a mask names, one bit per id of the view it was built from, and how many
/// of them are live non-root entries. Built on the indexer thread, read by every key test.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HiddenIds {
    bits: Vec<u64>,
    len: u32,
    live: u64,
}

impl HiddenIds {
    /// True when `id` lies below a masked root; an id past the set reads as not hidden, since an
    /// id added after the build lies outside every hidden root.
    #[inline]
    #[must_use]
    pub fn contains(&self, id: u32) -> bool {
        id < self.len
            && self
                .bits
                .get((id / 64) as usize)
                .is_some_and(|w| w >> (id % 64) & 1 == 1)
    }

    /// The live files and folders it hides, roots left out.
    #[must_use]
    pub fn hidden_live(&self) -> u64 {
        self.live
    }

    /// Ids the set was built over.
    #[must_use]
    pub fn len(&self) -> u32 {
        self.len
    }

    /// True when it was built over no id.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

// Per-id marks of the hidden-set build.
const DECIDED: u8 = 1;
const HIDDEN: u8 = 2;
const LIVE: u8 = 4;

const fn mark(is_hidden: bool, is_live: bool) -> u8 {
    DECIDED | if is_hidden { HIDDEN } else { 0 } | if is_live { LIVE } else { 0 }
}

/// A graft asks whether to stop once per this many ids.
const GRAFT_CANCEL_EVERY: u32 = 65_536;

impl IndexView {
    /// The ids below every root whose bit is set in `mask` (bit r = root id r). One pass over the
    /// ids; each walks its parent chain only up to the first id already decided, so canonical
    /// base ids decide at their first step and only moved or added ones walk further.
    #[must_use]
    pub fn hidden_ids(&self, mask: u64) -> HiddenIds {
        let len = self.len();
        let n = len as usize;
        let roots = self.roots();
        let mut state = vec![0_u8; n];
        let mut depth = vec![0_u16; n];
        let mut chain: Vec<u32> = Vec::with_capacity(MAX_DEPTH + 2);
        let max_roots = u32::try_from(crate::MAX_ROOTS).unwrap_or(u32::MAX);
        for id in 0..len {
            if state[id as usize] != 0 {
                continue;
            }
            chain.clear();
            let mut at = id;
            // What the first decided id (or the root) above the chain says.
            let top = loop {
                let m = state[at as usize];
                if m != 0 {
                    break Some((m, depth[at as usize]));
                }
                if at < roots {
                    let hidden = at < max_roots && mask >> at & 1 == 1;
                    let live = !self.overlay.is_dead(at);
                    let m = mark(hidden, live);
                    state[at as usize] = m;
                    break Some((m, 0));
                }
                chain.push(at);
                if chain.len() > MAX_DEPTH + 1 {
                    break None;
                }
                let parent = self.parent(at);
                if parent == NO_PARENT || parent >= len {
                    break Some((DECIDED, u16::MAX));
                }
                at = parent;
            };
            let Some((top_mark, top_depth)) = top else {
                // A cycle or a chain past the depth cap: decide this id alone, as `is_alive` does.
                let reach = self.root_of(id);
                let hidden = reach.is_some_and(|r| r < max_roots && mask >> r & 1 == 1);
                let live = self.is_alive(id);
                state[id as usize] = mark(hidden, live);
                depth[id as usize] = self
                    .depth(id)
                    .map_or(u16::MAX, |d| u16::try_from(d).unwrap_or(u16::MAX));
                continue;
            };
            let hidden = top_mark & HIDDEN != 0;
            let mut live = top_mark & LIVE != 0;
            let mut d = top_depth;
            for &c in chain.iter().rev() {
                d = d.saturating_add(1);
                live = live && !self.overlay.is_dead(c) && usize::from(d) <= MAX_DEPTH;
                state[c as usize] = mark(hidden, live);
                depth[c as usize] = d;
            }
        }
        let mut bits = vec![0_u64; n.div_ceil(64)];
        let mut hidden_live = 0_u64;
        for (id, &m) in state.iter().enumerate() {
            if m & HIDDEN != 0 {
                bits[id / 64] |= 1 << (id % 64);
                if m & LIVE != 0 && id >= roots as usize {
                    hidden_live += 1;
                }
            }
        }
        HiddenIds {
            bits,
            len,
            live: hidden_live,
        }
    }

    // The root `id` reaches within the depth cap.
    fn root_of(&self, id: u32) -> Option<u32> {
        self.ancestors(id).find(|&at| self.is_root(at))
    }

    /// Copies the live entries below each `(root of this view, root of builder)` pair into
    /// `builder`, breadth-first with their names and kind flags, so a scan that could not read a
    /// root keeps what the index held for it. `None` once `cancel` answers true; it is asked once
    /// per 65 536 ids.
    pub fn graft(
        &self,
        builder: &mut Builder,
        pairs: &[(u32, u32)],
        cancel: &dyn Fn() -> bool,
    ) -> Option<()> {
        if pairs.is_empty() {
            return Some(());
        }
        let len = self.len();
        let n = len as usize;
        let roots = self.roots();
        let mut cancelled = false;
        let (start, children) = children_by_parent(n, |raw_id| {
            let id = to_u32(raw_id);
            if id < roots {
                return None;
            }
            if id.is_multiple_of(GRAFT_CANCEL_EVERY) && cancel() {
                cancelled = true;
                return None;
            }
            if cancelled {
                return None;
            }
            self.is_alive(id).then(|| self.parent(id))
        });
        if cancelled {
            return None;
        }
        for &(root, into) in pairs {
            if root < self.roots() && self.flags(root) & GIT_REPO != 0 {
                builder.mark_git_repo(into);
            }
        }
        let mut queue: std::collections::VecDeque<(u32, u32)> = pairs
            .iter()
            .copied()
            .filter(|&(root, _)| root < self.roots())
            .collect();
        let mut visited = 0_u32;
        while let Some((id, into)) = queue.pop_front() {
            visited = visited.wrapping_add(1);
            if visited.is_multiple_of(GRAFT_CANCEL_EVERY) && cancel() {
                return None;
            }
            let (from, to) = (start[id as usize] as usize, start[id as usize + 1] as usize);
            for &child in &children[from..to] {
                let flags = self.flags(child) & (DIR | PACKAGE | SYMLINK | GIT_REPO);
                if let Some(new) = builder.add_with_meta(
                    into,
                    self.name(child),
                    flags,
                    self.mtime(child),
                    self.size(child),
                ) {
                    queue.push_back((child, new));
                }
            }
        }
        (!cancel()).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_rows_count_toward_the_entry_cap() {
        let mut b = Builder::new(&["/s".to_owned()]);
        for name in ["a", "b", "c", "d", "e"] {
            b.add(0, name, 0);
        }
        let dir = flash_testkit::Scratch::new("flash-index-view", "graft-cap");
        b.finish(0, 0, 1).write_atomic(dir.path()).unwrap();
        let base = Arc::new(Base::open(&crate::build::base_path(dir.path())).unwrap());
        let v = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
        let mut grafted = Builder::new(&["/s".to_owned()]);
        v.graft(&mut grafted, &[(0, 0)], &|| false).unwrap();
        assert_eq!(grafted.len(), 6);
        assert!(grafted.finish_with(4, 0, 0, 2).is_truncated());
    }

    #[test]
    fn ancestors_stops_at_max_depth_and_dead_parent() {
        let mut b = Builder::new(&["/r".to_owned()]);
        let mut parent = 0;
        for i in 0..=(MAX_DEPTH + 2) {
            parent = b.add(parent, &format!("d{i}"), DIR).unwrap();
        }
        let dir = flash_testkit::Scratch::new("flash-index-view", "ancestors-depth");
        b.finish(0, 0, 1).write_atomic(dir.path()).unwrap();
        let base = Arc::new(Base::open(&crate::build::base_path(dir.path())).unwrap());
        let deep_id = base.len() - 1;
        let view = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
        assert_eq!(view.ancestors(deep_id).count(), MAX_DEPTH + 1);
        assert!(!view.is_alive(deep_id));
        assert_eq!(view.depth(deep_id), None);

        let mid = 3;
        let killed = Overlay::new(base.len()).apply(&[Op::Kill { id: mid }]);
        let view_killed = IndexView::new(base, Arc::new(killed));
        assert!(!view_killed.is_alive(mid + 1));
    }
}
