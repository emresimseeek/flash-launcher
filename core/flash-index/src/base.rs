//! The memory-mapped base.

use std::fs::File;
use std::path::Path;

use memmap2::Mmap;

use crate::error::IndexError;
use crate::format::{
    EMPTY_SLOT, FLAG_TRUNCATED, FOLDED, HEADER_LEN, Header, NO_PARENT, Record, SLOT_LEN,
    decode_folded_len,
};
use crate::hash::{bucket, place_hash};

/// A read-only base file. Every read is bounds-checked: a damaged record reads as an empty name,
/// which never matches, and never panics.
#[derive(Debug)]
pub struct Base {
    map: Mmap,
    header: Header,
    mtimes: Option<Mmap>,
    sizes: Option<Mmap>,
}

fn corrupt(context: &'static str) -> IndexError {
    IndexError::Corrupt { context }
}

impl Base {
    /// Maps and checks `path`: the header (magic, version, checksum), that every section lies
    /// inside the file, 8-aligned and in order, that the sizes match the counts, and that the
    /// whole name arena is UTF-8 (one pass). Another version is [`IndexError::Format`];
    /// anything else wrong is [`IndexError::Corrupt`].
    pub fn open(path: &Path) -> Result<Base, IndexError> {
        let file = File::open(path).map_err(IndexError::io("opening the file index"))?;
        let meta = file
            .metadata()
            .map_err(IndexError::io("opening the file index"))?;
        // On Linux opening a directory succeeds; report it as an I/O error rather than a short
        // or unmappable file so callers never treat it as corrupt index bytes.
        if meta.is_dir() {
            return Err(IndexError::Io {
                context: "opening the file index",
                source: std::io::Error::from(std::io::ErrorKind::IsADirectory),
            });
        }
        let len = meta.len();
        if len < HEADER_LEN as u64 {
            return Err(corrupt("file length"));
        }
        // SAFETY: the file lives in flash's own data folder and flash never writes a mapped base
        // in place: a new base is written to a temp file and renamed over it, so the inode this
        // maps is never modified by flash. Every read below is bounds-checked. Another process
        // writing the file is the risk every file mapping carries; it is accepted here.
        let map = unsafe { Mmap::map(&file) }.map_err(IndexError::io("mapping the file index"))?;
        let header = Header::decode(&map)?;
        check_sections(&header, map.len() as u64)?;
        let base = Base {
            map,
            header,
            mtimes: None,
            sizes: None,
        };
        if bytemuck::try_cast_slice::<u8, Record>(
            base.section(header.records_off, header.records_len()),
        )
        .is_err()
        {
            return Err(corrupt("records"));
        }
        if bytemuck::try_cast_slice::<u8, u32>(base.section(header.table_off, header.table_len()))
            .is_err()
        {
            return Err(corrupt("path table"));
        }
        if std::str::from_utf8(base.names_bytes()).is_err() {
            return Err(corrupt("names"));
        }
        if header.root_count > header.entry_count {
            return Err(corrupt("roots"));
        }
        let mtimes = crate::mtime::open_for_base(path, header.generation, header.entry_count);
        let sizes = crate::size::open_for_base(path, header.generation, header.entry_count);
        Ok(Base {
            map: base.map,
            header: base.header,
            mtimes,
            sizes,
        })
    }

    fn section(&self, off: u64, len: u64) -> &[u8] {
        usize::try_from(off)
            .ok()
            .zip(usize::try_from(off.saturating_add(len)).ok())
            .and_then(|(s, e)| self.map.get(s..e))
            .unwrap_or(&[])
    }

    /// The parsed header.
    #[must_use]
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Number of entries, roots included.
    #[must_use]
    pub fn len(&self) -> u32 {
        self.header.entry_count
    }

    /// True when the base holds no entry at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.header.entry_count == 0
    }

    /// Number of roots; their ids are `0..roots()`.
    #[must_use]
    pub fn roots(&self) -> u32 {
        self.header.root_count
    }

    /// The generation this base was written as.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.header.generation
    }

    /// The OS cursor stored with this base.
    #[must_use]
    pub fn cursor(&self) -> u64 {
        self.header.cursor
    }

    /// The settings fingerprint this base was built with.
    #[must_use]
    pub fn settings_hash(&self) -> u64 {
        self.header.settings_hash
    }

    /// True when the scan stopped at the entry cap.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.header.flags & FLAG_TRUNCATED != 0
    }

    /// Size of the mapped file in bytes.
    #[must_use]
    pub fn file_len(&self) -> usize {
        self.map.len()
    }

    /// Bytes of the name arena.
    #[must_use]
    pub fn names_bytes(&self) -> &[u8] {
        self.section(self.header.names_off, self.header.names_len)
    }

    /// Bytes of the path table.
    #[must_use]
    pub fn table_bytes(&self) -> usize {
        SLOT_LEN * self.header.table_slots as usize
    }

    /// Every record; empty when the section cannot be cast (never for a file `open` accepted).
    #[must_use]
    pub fn records(&self) -> &[Record] {
        bytemuck::try_cast_slice(self.section(self.header.records_off, self.header.records_len()))
            .unwrap_or(&[])
    }

    fn table(&self) -> &[u32] {
        bytemuck::try_cast_slice(self.section(self.header.table_off, self.header.table_len()))
            .unwrap_or(&[])
    }

    /// Record `id`, if there is one.
    #[must_use]
    pub fn record(&self, id: u32) -> Option<Record> {
        self.records().get(id as usize).copied()
    }

    /// The original name of `id`; `""` when `id` or its range is out of bounds.
    #[must_use]
    pub fn name(&self, id: u32) -> &str {
        self.record(id)
            .map_or("", |r| name_in(self.names_bytes(), &r))
    }

    /// The folded copy of `id`, when it has one.
    #[must_use]
    pub fn folded(&self, id: u32) -> Option<&str> {
        let r = self.record(id)?;
        folded_in(self.names_bytes(), &r)
    }

    /// The parent of `id`; [`NO_PARENT`] for a root or an unknown id.
    #[must_use]
    pub fn parent(&self, id: u32) -> u32 {
        self.record(id).map_or(NO_PARENT, |r| r.parent)
    }

    /// The flags of `id`; 0 for an unknown id.
    #[must_use]
    pub fn flags(&self, id: u32) -> u16 {
        self.record(id).map_or(0, |r| r.flags)
    }

    /// Modification timestamp of `id` in signed Unix nanoseconds; 0 when unknown.
    #[must_use]
    pub fn mtime(&self, id: u32) -> i64 {
        self.mtimes
            .as_ref()
            .map_or(0, |map| crate::mtime::get(map, id))
    }

    /// Logical byte size of `id`; 0 when unknown or for folders.
    #[must_use]
    pub fn size(&self, id: u32) -> u64 {
        self.sizes
            .as_ref()
            .map_or(0, |map| crate::size::get(map, id))
    }

    /// The id of `name` under `parent` in the path table. Probing stops at an empty slot or after
    /// `table_slots` probes; names are compared by their original bytes.
    #[must_use]
    pub fn lookup(&self, parent: u32, name: &str) -> Option<u32> {
        let table = self.table();
        let slots = table.len();
        if slots == 0 || !slots.is_power_of_two() {
            return None;
        }
        let mask = slots - 1;
        let mut at = bucket(place_hash(parent, name), mask);
        for _ in 0..slots {
            let id = table[at];
            if id == EMPTY_SLOT {
                return None;
            }
            if let Some(r) = self.record(id)
                && r.parent == parent
                && name_in(self.names_bytes(), &r) == name
            {
                return Some(id);
            }
            at = (at + 1) & mask;
        }
        None
    }
}

/// The original name of `r` in a pre-validated UTF-8 `arena`, `""` when out of bounds.
#[must_use]
pub fn name_in_str<'a>(arena: &'a str, r: &Record) -> &'a str {
    let start = r.name_off as usize;
    arena
        .get(start..start + usize::from(r.name_len))
        .unwrap_or("")
}

/// The original name of `r` in `arena`, `""` when out of bounds or off a char boundary.
#[must_use]
pub fn name_in<'a>(arena: &'a [u8], r: &Record) -> &'a str {
    let start = r.name_off as usize;
    arena
        .get(start..start + usize::from(r.name_len))
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("")
}

/// The folded copy of `r` in `arena`, when `r` has one and it is in bounds.
#[must_use]
pub fn folded_in<'a>(arena: &'a [u8], r: &Record) -> Option<&'a str> {
    let (start, end) = folded_range(arena, r)?;
    arena
        .get(start..end)
        .and_then(|b| std::str::from_utf8(b).ok())
}

/// The byte range of `r`'s folded copy in `arena`.
#[must_use]
pub fn folded_range(arena: &[u8], r: &Record) -> Option<(usize, usize)> {
    if r.flags & FOLDED == 0 {
        return None;
    }
    let at = r.name_off as usize + usize::from(r.name_len);
    let len = arena.get(at..at + 2)?;
    let len = decode_folded_len([len[0], len[1]])?;
    Some((at + 2, at + 2 + len))
}

fn check_sections(h: &Header, file_len: u64) -> Result<(), IndexError> {
    let sections = [
        (h.records_off, h.records_len()),
        (h.table_off, h.table_len()),
        (h.names_off, h.names_len),
    ];
    let mut end = HEADER_LEN as u64;
    for (off, len) in sections {
        if off % 8 != 0 || off < end {
            return Err(corrupt("section order"));
        }
        end = off
            .checked_add(len)
            .ok_or_else(|| corrupt("section size"))?;
        if end > file_len {
            return Err(corrupt("section bounds"));
        }
    }
    if h.table_slots == 0 || !h.table_slots.is_power_of_two() {
        return Err(corrupt("path table size"));
    }
    if u64::from(h.entry_count) > crate::build::MAX_ENTRIES as u64 {
        return Err(corrupt("entry count"));
    }
    Ok(())
}
