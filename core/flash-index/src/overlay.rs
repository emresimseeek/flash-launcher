//! Changes since the base: an immutable value per applied batch, shared as `Arc`.

use std::collections::HashMap;

use crate::format::needs_folded;
use crate::le::to_u32;

/// One effect of a change, as the journal stores it. Replaying the same ops on the same
/// base gives the same ids, since added ids are handed out in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// A new entry under `parent`; its id is the next free one.
    Add {
        /// The parent id.
        parent: u32,
        /// One path component.
        name: String,
        /// Record flags (DIR, PACKAGE, SYMLINK).
        flags: u16,
    },
    /// The entry is gone; its descendants die with it through liveness.
    Kill {
        /// The entry.
        id: u32,
    },
    /// The entry exists again (or changed type) with these flags.
    Revive {
        /// The entry.
        id: u32,
        /// Its flags now.
        flags: u16,
    },
    /// The entry was renamed or moved; descendants follow through their parent ids.
    Move {
        /// The entry.
        id: u32,
        /// Its new parent.
        parent: u32,
        /// Its new name.
        name: String,
    },
    /// The entry's modification timestamp changed.
    Touch {
        /// The entry.
        id: u32,
        /// Signed Unix nanoseconds.
        mtime_ns: i64,
    },
    /// The entry's logical byte size changed.
    SetSize {
        /// The entry.
        id: u32,
        /// Byte size.
        size_bytes: u64,
    },
}

/// A name stored in the overlay's arena, with its folded copy when it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NameRef {
    off: u32,
    len: u32,
    folded_len: u32,
}

#[derive(Debug, Clone, Copy)]
struct Added {
    parent: u32,
    name: NameRef,
    flags: u16,
}

#[derive(Debug, Clone, Copy)]
struct Placed {
    parent: u32,
    name: NameRef,
}

/// A bit per id; ids past the end read as unset, so an empty overlay allocates nothing.
#[derive(Debug, Clone, Default)]
struct Bits(Vec<u64>);

impl Bits {
    #[inline]
    fn get(&self, id: u32) -> bool {
        self.0
            .get(id as usize / 64)
            .is_some_and(|w| w & (1 << (id % 64)) != 0)
    }

    fn set(&mut self, id: u32, is_set: bool) -> bool {
        let word = id as usize / 64;
        if word >= self.0.len() {
            if !is_set {
                return false;
            }
            self.0.resize(word + 1, 0);
        }
        let mask = 1_u64 << (id % 64);
        let was = self.0[word] & mask != 0;
        if is_set {
            self.0[word] |= mask;
        } else {
            self.0[word] &= !mask;
        }
        was
    }
}

/// Every change applied on top of one base.
#[derive(Debug, Clone, Default)]
pub struct Overlay {
    base_len: u32,
    dead: Bits,
    dead_count: usize,
    moved_bits: Bits,
    moved: HashMap<u32, Placed>,
    adds: Vec<Added>,
    flags: HashMap<u32, u16>,
    mtimes: HashMap<u32, i64>,
    sizes: HashMap<u32, u64>,
    arena: String,
    lookup: HashMap<(u32, Box<str>), u32>,
}

impl Overlay {
    /// No changes on a base of `base_len` entries.
    #[must_use]
    pub fn new(base_len: u32) -> Overlay {
        Overlay {
            base_len,
            ..Overlay::default()
        }
    }

    /// True when nothing changed, so the view reads the base alone (the fast path).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.adds.is_empty()
            && self.dead_count == 0
            && self.moved.is_empty()
            && self.flags.is_empty()
    }

    /// Adds + dead + moved: what compaction compares against its threshold.
    #[must_use]
    pub fn entries(&self) -> usize {
        self.adds.len() + self.dead_count + self.moved.len()
    }

    /// The base this overlay sits on has this many entries; added ids start here.
    #[must_use]
    pub fn base_len(&self) -> u32 {
        self.base_len
    }

    /// Base entries plus added ones.
    #[must_use]
    pub fn len(&self) -> u32 {
        self.base_len.saturating_add(to_u32(self.adds.len()))
    }

    /// The overlay with `ops` applied; `self` stays as it was (views keep reading it).
    #[must_use]
    pub fn apply(&self, ops: &[Op]) -> Overlay {
        let mut next = self.clone();
        for op in ops {
            next.apply_op(op);
        }
        next
    }

    /// Applies one op in place and returns the id it touched (the new id for an Add).
    pub fn apply_op(&mut self, op: &Op) -> u32 {
        match op {
            Op::Add {
                parent,
                name,
                flags,
            } => {
                let id = self.len();
                let stored = self.store(name);
                self.adds.push(Added {
                    parent: *parent,
                    name: stored,
                    flags: *flags,
                });
                self.lookup.insert((*parent, name.as_str().into()), id);
                id
            }
            Op::Kill { id } => {
                if !self.dead.set(*id, true) {
                    self.dead_count += 1;
                }
                *id
            }
            Op::Revive { id, flags } => {
                if self.dead.set(*id, false) {
                    self.dead_count -= 1;
                }
                if *id >= self.base_len {
                    if let Some(a) = self.adds.get_mut((*id - self.base_len) as usize) {
                        a.flags = *flags;
                    }
                } else {
                    self.flags.insert(*id, *flags);
                }
                *id
            }
            Op::Move { id, parent, name } => {
                if let Some((old_parent, old_name)) = self.own_place(*id) {
                    let key = (old_parent, Box::<str>::from(old_name));
                    if self.lookup.get(&key) == Some(id) {
                        self.lookup.remove(&key);
                    }
                }
                let stored = self.store(name);
                self.moved_bits.set(*id, true);
                self.moved.insert(
                    *id,
                    Placed {
                        parent: *parent,
                        name: stored,
                    },
                );
                self.lookup.insert((*parent, name.as_str().into()), *id);
                *id
            }
            Op::Touch { id, mtime_ns } => {
                self.mtimes.insert(*id, *mtime_ns);
                *id
            }
            Op::SetSize { id, size_bytes } => {
                self.sizes.insert(*id, *size_bytes);
                *id
            }
        }
    }

    // The place of an entry the overlay itself names (an added or a moved one).
    fn own_place(&self, id: u32) -> Option<(u32, &str)> {
        self.place(id).map(|(parent, name, _)| (parent, name))
    }

    fn added(&self, id: u32) -> Option<&Added> {
        id.checked_sub(self.base_len)
            .and_then(|i| self.adds.get(i as usize))
    }

    fn store(&mut self, name: &str) -> NameRef {
        let off = to_u32(self.arena.len());
        self.arena.push_str(name);
        let mut folded = String::new();
        let folded_len = if needs_folded(name, &mut folded) {
            self.arena.push_str(&folded);
            u32::try_from(folded.len()).unwrap_or(0)
        } else {
            0
        };
        NameRef {
            off,
            len: u32::try_from(name.len()).unwrap_or(0),
            folded_len,
        }
    }

    fn text(&self, off: u32, len: u32) -> &str {
        let start = off as usize;
        self.arena.get(start..start + len as usize).unwrap_or("")
    }

    /// True when `id` was killed and not revived.
    #[inline]
    #[must_use]
    pub fn is_dead(&self, id: u32) -> bool {
        self.dead.get(id)
    }

    /// True when `id` was renamed or moved.
    #[inline]
    #[must_use]
    pub fn is_moved(&self, id: u32) -> bool {
        self.moved_bits.get(id)
    }

    /// `(parent, name, folded copy)` of an added or moved entry; `None` for an untouched base one.
    #[must_use]
    pub fn place(&self, id: u32) -> Option<(u32, &str, Option<&str>)> {
        let (parent, name) = if let Some(p) = self.moved.get(&id) {
            (p.parent, p.name)
        } else {
            let a = self.added(id)?;
            (a.parent, a.name)
        };
        let original = self.text(name.off, name.len);
        let folded = (name.folded_len > 0).then(|| self.text(name.off + name.len, name.folded_len));
        Some((parent, original, folded))
    }

    /// Flags of an added entry, or the new flags of a revived base one.
    #[must_use]
    pub fn flags(&self, id: u32) -> Option<u16> {
        if let Some(a) = self.added(id) {
            return Some(a.flags);
        }
        self.flags.get(&id).copied()
    }

    /// Updated modification timestamp in nanoseconds if touched or added in this overlay.
    #[must_use]
    pub fn mtime(&self, id: u32) -> Option<i64> {
        self.mtimes.get(&id).copied()
    }

    /// Updated byte size if set or updated in this overlay.
    #[must_use]
    pub fn size(&self, id: u32) -> Option<u64> {
        self.sizes.get(&id).copied()
    }

    /// The overlay's own entry at `(parent, name)`: an added one, or a moved one at its new place.
    #[must_use]
    pub fn lookup(&self, parent: u32, name: &str) -> Option<u32> {
        // A borrowed tuple key needs an owned box; this runs per path component of an event,
        // never per keystroke.
        self.lookup.get(&(parent, Box::<str>::from(name))).copied()
    }

    /// Ids of every moved entry, for the subtree pass of a folder rescan.
    pub fn moved_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.moved.keys().copied()
    }

    /// Approximate heap bytes held, for status and the heap report.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        // Bitset storage uses one u64 word per 64 entries.
        const BITSET_WORD_BYTES: usize = std::mem::size_of::<u64>();
        // HashMap bucket estimate for `u32 -> Moved`/`u16` maps (key + value + control byte).
        const SMALL_MAP_ENTRY_BYTES: usize = 16;
        // HashMap bucket estimate for `(u32, Box<str>) -> u32` lookup entries.
        const LOOKUP_ENTRY_BYTES: usize = 40;
        self.dead.0.capacity() * BITSET_WORD_BYTES
            + self.moved_bits.0.capacity() * BITSET_WORD_BYTES
            + self.adds.capacity() * std::mem::size_of::<Added>()
            + self.arena.capacity()
            + (self.moved.capacity()
                + self.flags.capacity()
                + self.mtimes.capacity()
                + self.sizes.capacity())
                * SMALL_MAP_ENTRY_BYTES
            + self.lookup.capacity() * LOOKUP_ENTRY_BYTES
    }
}

#[cfg(test)]
mod tests {
    use super::{Op, Overlay};

    /// An overlay of 10 base entries that adds `Müzik.mp3` under 0, kills 3 and moves 4 under the
    /// new entry as `Notes.txt`.
    fn add_kill_move() -> Overlay {
        Overlay::new(10).apply(&[
            Op::Add {
                parent: 0,
                name: "Müzik.mp3".to_owned(),
                flags: 0,
            },
            Op::Kill { id: 3 },
            Op::Move {
                id: 4,
                parent: 10,
                name: "Notes.txt".to_owned(),
            },
        ])
    }

    #[test]
    fn apply_leaves_the_old_overlay_alone() {
        let base = Overlay::new(10);
        assert!(base.is_empty());
        let _next = base.apply(&[Op::Kill { id: 3 }]);
        assert!(base.is_empty());
    }

    #[test]
    fn ops_count_ids_and_entries() {
        let next = add_kill_move();
        assert_eq!(next.len(), 11);
        assert_eq!(next.entries(), 3);
    }

    #[test]
    fn an_add_takes_the_next_id_with_its_place_and_folded_name() {
        let next = add_kill_move();
        assert_eq!(next.lookup(0, "Müzik.mp3"), Some(10));
        assert_eq!(next.place(10), Some((0, "Müzik.mp3", Some("muzik.mp3"))));
    }

    #[test]
    fn a_move_gives_the_new_place() {
        let next = add_kill_move();
        assert_eq!(next.place(4), Some((10, "Notes.txt", None)));
        assert_eq!(next.lookup(10, "Notes.txt"), Some(4));
    }

    #[test]
    fn a_kill_marks_only_its_entry_dead() {
        let next = add_kill_move();
        assert!(next.is_dead(3));
        assert!(!next.is_dead(4));
    }

    #[test]
    fn a_revive_brings_an_entry_back_with_its_flags() {
        let revived = add_kill_move().apply(&[Op::Revive { id: 3, flags: 1 }]);
        assert!(!revived.is_dead(3));
        assert_eq!(revived.flags(3), Some(1));
        assert_eq!(revived.entries(), 2);
    }

    #[test]
    fn moving_an_added_entry_frees_its_old_place_in_the_lookup() {
        let moved = add_kill_move()
            .apply(&[Op::Revive { id: 3, flags: 1 }])
            .apply(&[Op::Move {
                id: 10,
                parent: 1,
                name: "x".to_owned(),
            }]);
        assert_eq!(moved.lookup(0, "Müzik.mp3"), None);
        assert_eq!(moved.lookup(1, "x"), Some(10));
    }
}
