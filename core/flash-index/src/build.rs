//! Builds a base file in memory.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::base::name_in;
use crate::error::IndexError;
use crate::format::{
    DIR, EMPTY_SLOT, FLAG_TRUNCATED, FOLDED, GIT_REPO, HEADER_LEN, Header, NO_PARENT, RECORD_LEN,
    Record, SLOT_LEN, align8, encode_folded_len, needs_folded, table_slots_for,
};
use crate::hash::{bucket, place_hash};
use crate::le::to_u32;

/// Most entries one base holds; a larger scan keeps the first ones in canonical order and
/// sets TRUNCATED.
pub const MAX_ENTRIES: usize = 16_000_000;

/// Extra name-arena reserve fraction (`1 / 16` = 6.25 %) for folded copies of non-ASCII names.
const FOLDED_SLACK_DIVISOR: usize = 16;

/// Metadata written into a base file's header.
#[derive(Debug, Clone, Copy)]
struct BaseStamp {
    settings_hash: u64,
    cursor: u64,
    generation: u64,
}

/// Groups child ids `0..n` by parent in one counting pass: `start[p]..start[p + 1]` in `children`.
pub(crate) fn children_by_parent(
    n: usize,
    mut parent_of: impl FnMut(usize) -> Option<u32>,
) -> (Vec<u32>, Vec<u32>) {
    let mut start = vec![0_u32; n + 1];
    for id in 0..n {
        if let Some(parent) = parent_of(id)
            && (parent as usize) < n
        {
            start[parent as usize + 1] += 1;
        }
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut children = vec![0_u32; start[n] as usize];
    for id in 0..n {
        if let Some(parent) = parent_of(id)
            && (parent as usize) < n
        {
            children[fill[parent as usize] as usize] = to_u32(id);
            fill[parent as usize] += 1;
        }
    }
    (start, children)
}

/// The base file's name inside the index folder.
pub const BASE_FILE: &str = "files.idx";
/// The temp file a base is written to before the rename.
pub const TEMP_FILE: &str = "files.idx.tmp";

/// Where the base of `dir` lives. Every base path goes through here, so the generation-named
/// fallback for Windows stays a local change.
#[must_use]
pub fn base_path(dir: &Path) -> PathBuf {
    dir.join(BASE_FILE)
}

/// Where a base is written before it replaces [`base_path`].
#[must_use]
pub fn temp_path(dir: &Path) -> PathBuf {
    dir.join(TEMP_FILE)
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    parent: u32,
    off: u32,
    len: u16,
    flags: u16,
}

/// Collects entries in any order; [`Builder::finish`] gives them canonical ids.
#[derive(Debug, Default)]
pub struct Builder {
    names: String,
    entries: Vec<Pending>,
    mtimes: Vec<i64>,
    sizes: Vec<u64>,
    roots: u32,
    // A compaction rebuilds from a base that already stopped at the cap: what the cap left out
    // is still missing, so the new base must say so too.
    is_truncated: bool,
}

impl Builder {
    /// A builder whose ids `0..roots.len()` are the roots, in config order. A root's name is its
    /// absolute path.
    #[must_use]
    pub fn new(roots: &[String]) -> Builder {
        let mut b = Builder::default();
        for root in roots {
            b.push(NO_PARENT, root, DIR);
        }
        b.roots = to_u32(roots.len());
        b
    }

    /// Marks the result as truncated even when it fits: its entries come from a base that already
    /// stopped at [`MAX_ENTRIES`], so the tree on disk holds more than they do.
    pub fn mark_truncated(&mut self) {
        self.is_truncated = true;
    }

    /// Reserves room for about `entries` more entries with `bytes` of names.
    pub fn reserve(&mut self, entries: usize, bytes: usize) {
        self.entries.reserve(entries);
        self.names.reserve(bytes);
    }

    /// Adds `name` under `parent` (an id this builder returned, or a root) and returns its
    /// builder id. A name longer than `u16::MAX` bytes is not added and returns `None`; callers
    /// count it as skipped. Each name is added once per parent.
    pub fn add(&mut self, parent: u32, name: &str, flags: u16) -> Option<u32> {
        self.add_with_mtime(parent, name, flags, 0)
    }

    /// Adds `name` under `parent` along with its signed modification timestamp in Unix nanoseconds.
    pub fn add_with_mtime(
        &mut self,
        parent: u32,
        name: &str,
        flags: u16,
        mtime_ns: i64,
    ) -> Option<u32> {
        self.add_with_meta(parent, name, flags, mtime_ns, 0)
    }

    /// Adds `name` under `parent` along with its modification timestamp (`mtime_ns`) and byte size (`size_bytes`).
    pub fn add_with_meta(
        &mut self,
        parent: u32,
        name: &str,
        flags: u16,
        mtime_ns: i64,
        size_bytes: u64,
    ) -> Option<u32> {
        if name.len() > usize::from(u16::MAX) || parent as usize >= self.entries.len() {
            return None;
        }
        Some(self.push_with_meta(parent, name, flags & !FOLDED, mtime_ns, size_bytes))
    }

    /// Marks folder `id` as containing a `.git` entry.
    pub fn mark_git_repo(&mut self, id: u32) {
        if let Some(entry) = self.entries.get_mut(id as usize)
            && entry.flags & DIR != 0
        {
            entry.flags |= GIT_REPO;
        }
    }

    fn push(&mut self, parent: u32, name: &str, flags: u16) -> u32 {
        self.push_with_meta(parent, name, flags, 0, 0)
    }

    fn push_with_meta(
        &mut self,
        parent: u32,
        name: &str,
        flags: u16,
        mtime_ns: i64,
        size_bytes: u64,
    ) -> u32 {
        let id = to_u32(self.entries.len());
        if mtime_ns != 0 || !self.mtimes.is_empty() {
            self.mtimes.resize(self.entries.len(), 0);
            self.mtimes.push(mtime_ns);
        }
        if size_bytes != 0 || !self.sizes.is_empty() {
            self.sizes.resize(self.entries.len(), 0);
            self.sizes.push(size_bytes);
        }
        let off = to_u32(self.names.len());
        self.names.push_str(name);
        self.entries.push(Pending {
            parent,
            off,
            len: u16::try_from(name.len()).unwrap_or(u16::MAX),
            flags,
        });
        id
    }

    /// Recorded modification timestamp for `id` in signed Unix nanoseconds; 0 when unset.
    #[must_use]
    pub fn entry_mtime(&self, id: u32) -> i64 {
        self.mtimes.get(id as usize).copied().unwrap_or(0)
    }

    /// Recorded byte size for `id`; 0 when unset or for folders.
    #[must_use]
    pub fn entry_size(&self, id: u32) -> u64 {
        self.sizes.get(id as usize).copied().unwrap_or(0)
    }

    /// Number of entries, roots included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when not even a root was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of roots.
    #[must_use]
    pub fn roots(&self) -> u32 {
        self.roots
    }

    /// Entry `id` as `(parent, name, flags)`, in add order, so a parent always comes before its
    /// children.
    #[must_use]
    pub fn entry(&self, id: u32) -> Option<(u32, &str, u16)> {
        let e = self.entries.get(id as usize)?;
        Some((e.parent, self.name_of(e), e.flags))
    }

    fn name_bytes(&self, e: &Pending) -> &[u8] {
        let start = e.off as usize;
        self.names
            .as_bytes()
            .get(start..start + usize::from(e.len))
            .unwrap_or(&[])
    }

    fn name_of(&self, e: &Pending) -> &str {
        let start = e.off as usize;
        self.names
            .get(start..start + usize::from(e.len))
            .unwrap_or("")
    }

    /// Lays the entries out as a base file: roots first in config order, then breadth-first with
    /// each folder's children sorted by name bytes, so `parent < id` and two builds of one tree
    /// give the same bytes. Folded copies are made here, once per name.
    #[must_use]
    pub fn finish(self, settings_hash: u64, cursor: u64, generation: u64) -> Built {
        self.finish_with(MAX_ENTRIES, settings_hash, cursor, generation)
    }

    pub(crate) fn finish_with(
        self,
        max: usize,
        settings_hash: u64,
        cursor: u64,
        generation: u64,
    ) -> Built {
        let n = self.entries.len();
        let (child_start, mut children) = children_by_parent(n, |id| Some(self.entries[id].parent));
        // `order[new id] = builder id`, filled breadth-first.
        let roots = (self.roots as usize).min(n);
        let mut order: Vec<u32> = Vec::with_capacity(n.min(max));
        order.extend((0..roots).map(to_u32));
        let mut next = 0;
        let mut is_truncated = self.is_truncated;
        while next < order.len() {
            let id = order[next] as usize;
            next += 1;
            let kids = &mut children[child_start[id] as usize..child_start[id + 1] as usize];
            kids.sort_unstable_by(|&a, &b| {
                self.name_bytes(&self.entries[a as usize])
                    .cmp(self.name_bytes(&self.entries[b as usize]))
            });
            let room = max.saturating_sub(order.len());
            if kids.len() > room {
                is_truncated = true;
            }
            order.extend(kids.iter().take(room));
        }
        drop(children);
        drop(child_start);
        let mut new_id = vec![u32::MAX; n];
        for (new, &old) in order.iter().enumerate() {
            new_id[old as usize] = to_u32(new);
        }
        let stamp = BaseStamp {
            settings_hash,
            cursor,
            generation,
        };
        let (records, names) = self.lay_records(&order, &new_id);
        drop(new_id);
        let mtimes = if self.mtimes.is_empty() {
            Vec::new()
        } else {
            order
                .iter()
                .map(|&old| self.mtimes.get(old as usize).copied().unwrap_or(0))
                .collect()
        };
        let sizes = if self.sizes.is_empty() {
            Vec::new()
        } else {
            order
                .iter()
                .map(|&old| self.sizes.get(old as usize).copied().unwrap_or(0))
                .collect()
        };
        drop(order);
        drop(self);
        let slots = table_slots_for(records.len().saturating_sub(roots));
        let sidecars = Sidecars { mtimes, sizes };
        assemble(records, names, slots, sidecars, roots, is_truncated, stamp)
    }

    fn lay_records(&self, order: &[u32], new_id: &[u32]) -> (Vec<Record>, Vec<u8>) {
        let mut names: Vec<u8> =
            Vec::with_capacity(self.names.len() + self.names.len() / FOLDED_SLACK_DIVISOR);
        let mut records: Vec<Record> = Vec::with_capacity(order.len());
        let mut scratch = String::new();
        for &old in order {
            let e = &self.entries[old as usize];
            let name = self.name_of(e);
            let parent = if e.parent == NO_PARENT {
                NO_PARENT
            } else {
                new_id[e.parent as usize]
            };
            let mut flags = e.flags & !FOLDED;
            let off = to_u32(names.len());
            names.extend_from_slice(name.as_bytes());
            // Roots never match, so their keys need no fold.
            if parent != NO_PARENT
                && needs_folded(name, &mut scratch)
                && let Some(len) = encode_folded_len(scratch.len())
            {
                names.extend_from_slice(&len);
                names.extend_from_slice(scratch.as_bytes());
                flags |= FOLDED;
            }
            records.push(Record {
                name_off: off,
                name_len: e.len,
                flags,
                parent,
            });
        }
        (records, names)
    }
}

fn fill_table(table: &mut [u32], records: &[Record], names: &[u8], roots: usize) {
    if table.is_empty() {
        return;
    }
    let mask = table.len() - 1;
    for (id, r) in records.iter().enumerate().skip(roots) {
        let name = name_in(names, r);
        let mut at = bucket(place_hash(r.parent, name), mask);
        while table[at] != EMPTY_SLOT {
            at = (at + 1) & mask;
        }
        table[at] = to_u32(id);
    }
}

struct Sidecars {
    mtimes: Vec<i64>,
    sizes: Vec<u64>,
}

fn assemble(
    records: Vec<Record>,
    names: Vec<u8>,
    slots: u32,
    sidecars: Sidecars,
    roots: usize,
    is_truncated: bool,
    stamp: BaseStamp,
) -> Built {
    let count = records.len();
    let records_off = HEADER_LEN as u64;
    let table_off = align8(records_off + (RECORD_LEN as u64) * count as u64);
    let names_off = table_off + (SLOT_LEN as u64) * u64::from(slots);
    let header = Header {
        generation: stamp.generation,
        entry_count: to_u32(count),
        root_count: to_u32(roots),
        table_slots: slots,
        flags: if is_truncated { FLAG_TRUNCATED } else { 0 },
        records_off,
        table_off,
        names_off,
        names_len: names.len() as u64,
        settings_hash: stamp.settings_hash,
        cursor: stamp.cursor,
    };
    let table_off_usize = usize::try_from(table_off).unwrap_or(0);
    let names_off_usize = usize::try_from(names_off).unwrap_or(0);
    let total = names_off_usize + names.len();
    let mut bytes = Vec::with_capacity(total);
    bytes.extend_from_slice(&header.encode());
    bytes.extend_from_slice(bytemuck::cast_slice(&records));
    bytes.resize(table_off_usize, 0);
    // `EMPTY_SLOT` is `u32::MAX` (`0xFFFF_FFFF`), so filling with `0xFF` initializes the table
    // in place without allocating and copying a separate 8 MiB `Vec<u32>`.
    debug_assert_eq!(EMPTY_SLOT.to_le_bytes(), [0xFF; 4]);
    bytes.resize(names_off_usize, 0xFF);
    if let Ok(table) =
        bytemuck::try_cast_slice_mut::<u8, u32>(&mut bytes[table_off_usize..names_off_usize])
    {
        fill_table(table, &records, &names, roots);
    } else {
        let mut table = vec![EMPTY_SLOT; slots as usize];
        fill_table(&mut table, &records, &names, roots);
        bytes[table_off_usize..names_off_usize].copy_from_slice(bytemuck::cast_slice(&table));
    }
    drop(records);
    bytes.extend_from_slice(&names);
    drop(names);
    Built {
        bytes,
        generation: stamp.generation,
        mtimes: sidecars.mtimes,
        sizes: sidecars.sizes,
        entries: count,
        is_truncated,
    }
}

/// A finished base, laid out exactly as the file.
#[derive(Debug)]
pub struct Built {
    bytes: Vec<u8>,
    generation: u64,
    mtimes: Vec<i64>,
    sizes: Vec<u64>,
    entries: usize,
    is_truncated: bool,
}

impl Built {
    /// The file bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Number of entries, roots included.
    #[must_use]
    pub fn entries(&self) -> usize {
        self.entries
    }

    /// True when the build stopped at [`MAX_ENTRIES`].
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.is_truncated
    }

    /// Writes `files.idx.tmp` in `dir`, syncs it, renames it over `files.idx` and syncs the
    /// folder, so a crash leaves the old base or the new one, never half of one. A base
    /// already mapped by a view keeps its old inode on Unix.
    pub fn write_atomic(&self, dir: &Path) -> Result<(), IndexError> {
        let temp = temp_path(dir);
        let temp_mtime = crate::mtime::temp_mtime_path(dir);
        let temp_size = crate::size::temp_size_path(dir);
        let result = (|| {
            if !self.mtimes.is_empty() {
                let mut mfile = BufWriter::new(
                    File::create(&temp_mtime).map_err(IndexError::io("writing the file mtimes"))?,
                );
                crate::mtime::write_to(self.generation, &self.mtimes, &mut mfile)
                    .map_err(IndexError::io("writing the file mtimes"))?;
                let mfile = mfile
                    .into_inner()
                    .map_err(|e| IndexError::io("writing the file mtimes")(e.into_error()))?;
                mfile
                    .sync_all()
                    .map_err(IndexError::io("writing the file mtimes"))?;
                drop(mfile);
                std::fs::rename(&temp_mtime, crate::mtime::mtime_path(dir))
                    .map_err(IndexError::io("replacing the file mtimes"))?;
            }
            if !self.sizes.is_empty() {
                let mut sfile = BufWriter::new(
                    File::create(&temp_size).map_err(IndexError::io("writing the file sizes"))?,
                );
                crate::size::write_to(self.generation, &self.sizes, &mut sfile)
                    .map_err(IndexError::io("writing the file sizes"))?;
                let sfile = sfile
                    .into_inner()
                    .map_err(|e| IndexError::io("writing the file sizes")(e.into_error()))?;
                sfile
                    .sync_all()
                    .map_err(IndexError::io("writing the file sizes"))?;
                drop(sfile);
                std::fs::rename(&temp_size, crate::size::size_path(dir))
                    .map_err(IndexError::io("replacing the file sizes"))?;
            }
            let mut file = File::create(&temp).map_err(IndexError::io("writing the file index"))?;
            file.write_all(&self.bytes)
                .map_err(IndexError::io("writing the file index"))?;
            file.sync_all()
                .map_err(IndexError::io("writing the file index"))?;
            drop(file);
            std::fs::rename(&temp, base_path(dir))
                .map_err(IndexError::io("replacing the file index"))?;
            sync_dir(dir);
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
            let _ = std::fs::remove_file(&temp_mtime);
            let _ = std::fs::remove_file(&temp_size);
        }
        result
    }
}

// The rename is only durable once the folder entry is; Windows cannot open a folder this way and
// commits the rename itself.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(test)]
mod tests {
    use super::{Builder, children_by_parent};
    use crate::format::{DIR, FOLDED, HEADER_LEN, Header, NO_PARENT, RECORD_LEN, Record};

    fn records(bytes: &[u8]) -> (Header, Vec<Record>) {
        let h = Header::decode(bytes).unwrap();
        let start = usize::try_from(h.records_off).unwrap();
        let recs: &[Record] =
            bytemuck::cast_slice(&bytes[start..start + RECORD_LEN * h.entry_count as usize]);
        (h, recs.to_vec())
    }

    fn name<'a>(bytes: &'a [u8], h: &Header, r: &Record) -> &'a str {
        let start = usize::try_from(h.names_off).unwrap() + r.name_off as usize;
        std::str::from_utf8(&bytes[start..start + usize::from(r.name_len)]).unwrap()
    }

    #[test]
    fn ids_are_canonical_whatever_the_add_order() {
        let roots = vec!["/r".to_owned()];
        let mut first = Builder::new(&roots);
        let docs = first.add(0, "docs", DIR).unwrap();
        first.add(docs, "b.txt", 0).unwrap();
        let apps = first.add(0, "apps", DIR).unwrap();
        first.add(docs, "a.txt", 0).unwrap();
        first.add(apps, "z", 0).unwrap();
        let mut second = Builder::new(&roots);
        let apps2 = second.add(0, "apps", DIR).unwrap();
        second.add(apps2, "z", 0).unwrap();
        let docs2 = second.add(0, "docs", DIR).unwrap();
        second.add(docs2, "a.txt", 0).unwrap();
        second.add(docs2, "b.txt", 0).unwrap();
        let x = first.finish(1, 2, 3);
        let y = second.finish(1, 2, 3);
        assert_eq!(x.bytes(), y.bytes());
        let (h, recs) = records(x.bytes());
        let names: Vec<&str> = recs.iter().map(|r| name(x.bytes(), &h, r)).collect();
        assert_eq!(names, ["/r", "apps", "docs", "z", "a.txt", "b.txt"]);
        let parents: Vec<u32> = recs.iter().map(|r| r.parent).collect();
        assert_eq!(parents, [NO_PARENT, 0, 0, 1, 2, 2]);
        assert!(
            recs.iter()
                .enumerate()
                .skip(1)
                .all(|(id, r)| (r.parent as usize) < id)
        );
        assert_eq!(usize::try_from(h.records_off).unwrap(), HEADER_LEN);
        assert_eq!(h.table_off % 8, 0);
        assert_eq!(h.names_off % 8, 0);
    }

    #[test]
    fn folded_is_set_exactly_for_names_the_fold_changes() {
        let roots = vec!["/r".to_owned()];
        let mut b = Builder::new(&roots);
        for n in [
            "Çağrı.txt",
            "Café.md",
            "double  space.txt",
            "Budget-2026.xlsx",
        ] {
            b.add(0, n, 0).unwrap();
        }
        let built = b.finish(0, 0, 1);
        let (h, recs) = records(built.bytes());
        for r in &recs[1..] {
            let n = name(built.bytes(), &h, r);
            assert_eq!(r.flags & FOLDED != 0, n != "Budget-2026.xlsx", "{n}");
        }
    }

    #[test]
    fn a_rebuild_of_a_truncated_base_stays_truncated() {
        let roots = vec!["/r".to_owned()];
        let mut b = Builder::new(&roots);
        b.add(0, "a", 0).unwrap();
        b.mark_truncated();
        let built = b.finish(0, 0, 2);
        assert!(built.is_truncated());
        let (h, recs) = records(built.bytes());
        assert_eq!(h.flags, crate::format::FLAG_TRUNCATED);
        assert_eq!(recs.len(), 2, "nothing is cut: the flag is carried over");
    }

    #[test]
    fn truncation_keeps_canonical_order() {
        let roots = vec!["/r".to_owned()];
        let mut b = Builder::new(&roots);
        let d = b.add(0, "d", DIR).unwrap();
        for n in ["c", "a", "b"] {
            b.add(d, n, 0).unwrap();
        }
        b.add(0, "e", 0).unwrap();
        let built = b.finish_with(4, 0, 0, 1);
        assert!(built.is_truncated());
        let (h, recs) = records(built.bytes());
        let names: Vec<&str> = recs.iter().map(|r| name(built.bytes(), &h, r)).collect();
        assert_eq!(names, ["/r", "d", "e", "a"]);
        assert_eq!(h.flags, crate::format::FLAG_TRUNCATED);
    }

    #[test]
    fn an_orphan_or_an_overlong_name_is_not_added() {
        let mut b = Builder::new(&["/r".to_owned()]);
        assert_eq!(b.add(99, "orphan", 0), None);
        assert_eq!(b.add(0, &"x".repeat(70_000), 0), None);
        assert_eq!(b.len(), 1);
    }

    #[test]
    fn children_by_parent_handles_empty_and_single_root() {
        let (start, children) = children_by_parent(0, |_| None);
        assert_eq!(start, vec![0]);
        assert_eq!(children, [] as [u32; 0]);

        let (start, children) = children_by_parent(1, |_| Some(NO_PARENT));
        assert_eq!(start, vec![0, 0]);
        assert_eq!(children, [] as [u32; 0]);
    }
}
