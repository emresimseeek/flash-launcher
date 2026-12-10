//! Format version 1 of `files.idx`.
//!
//! One file, native little-endian, every section 8-aligned:
//! - a 96-byte header;
//! - `entry_count` 12-byte [`Record`]s;
//! - the path table, `table_slots` `u32` entry ids at load factor ≤ 0.5 (`u32::MAX` empty);
//! - the name arena, UTF-8 back to back. A root's name is its absolute path; every other name is
//!   one path component. A FOLDED record's name is followed by its folded copy (see
//!   [`encode_folded_len`]).

use crate::error::IndexError;
use crate::hash::hash;
use crate::le::{u32_at, u64_at};

/// The first eight bytes of every index file.
pub const MAGIC: [u8; 8] = *b"FLASHIDX";
/// The only format this build reads; another one is deleted and rebuilt.
pub const FORMAT_VERSION: u32 = 1;
/// Bytes in the header.
pub const HEADER_LEN: usize = 96;
/// Bytes the header checksum covers: everything before the checksum field.
pub const CHECKSUMMED_LEN: usize = 88;
/// Byte size of one on-disk [`Record`].
pub const RECORD_LEN: usize = std::mem::size_of::<Record>();
/// Byte size of one path-table slot (`u32`).
pub const SLOT_LEN: usize = std::mem::size_of::<u32>();
/// Largest power-of-two slot count that fits in a `u32` (`2^31`).
pub const MAX_TABLE_SLOTS: u32 = 1 << 31;

const MAGIC_AT: usize = 0;
const VERSION_AT: usize = 8;
const HEADER_LEN_AT: usize = 12;
const GENERATION_AT: usize = 16;
const ENTRY_COUNT_AT: usize = 24;
const ROOT_COUNT_AT: usize = 28;
const TABLE_SLOTS_AT: usize = 32;
const FLAGS_AT: usize = 36;
const RECORDS_OFF_AT: usize = 40;
const TABLE_OFF_AT: usize = 48;
const NAMES_OFF_AT: usize = 56;
const NAMES_LEN_AT: usize = 64;
const SETTINGS_HASH_AT: usize = 72;
const CURSOR_AT: usize = 80;
const CHECKSUM_AT: usize = 88;

/// Header flag: the scan stopped at [`crate::MAX_ENTRIES`].
pub const FLAG_TRUNCATED: u32 = 1;

/// Record flag: a folder.
pub const DIR: u16 = 1;
/// Record flag: a macOS package such as `Deck.key`, listed as one leaf.
pub const PACKAGE: u16 = 2;
/// Record flag: a symbolic link, never followed.
pub const SYMLINK: u16 = 4;
/// Record flag: the name is followed by its folded copy.
pub const FOLDED: u16 = 8;
/// Record flag: a folder that directly contains a `.git` entry.
pub const GIT_REPO: u16 = 16;

/// `parent` of a root.
pub const NO_PARENT: u32 = u32::MAX;
/// An empty path-table slot.
pub const EMPTY_SLOT: u32 = u32::MAX;

/// One 12-byte entry: name offset and length in the arena, flags, parent id.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Record {
    /// Offset of the original name in the arena.
    pub name_off: u32,
    /// Length of the original name in bytes.
    pub name_len: u16,
    /// [`DIR`], [`PACKAGE`], [`SYMLINK`], [`FOLDED`].
    pub flags: u16,
    /// The parent's id, or [`NO_PARENT`] for a root.
    pub parent: u32,
}

const _: () = assert!(std::mem::size_of::<Record>() == 12);
const _: () = assert!(std::mem::align_of::<Record>() == 4);

// SAFETY: `Record` is `repr(C)` with only integer fields (u32, u16, u16, u32) that fill its 12
// bytes with no padding (the size assert above), so the all-zero pattern is a valid value.
unsafe impl bytemuck::Zeroable for Record {}
// SAFETY: as above: `repr(C)`, `Copy`, `'static`, integer fields only and no padding, so every
// bit pattern is a valid `Record` and every `Record` is fully initialised bytes.
unsafe impl bytemuck::Pod for Record {}

/// The parsed header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Header {
    /// +1 for every new base; the journal names the base it belongs to.
    pub generation: u64,
    /// Number of records.
    pub entry_count: u32,
    /// Roots come first; ids `0..root_count`.
    pub root_count: u32,
    /// Path-table slots, a power of two.
    pub table_slots: u32,
    /// [`FLAG_TRUNCATED`].
    pub flags: u32,
    /// Offset of the record section.
    pub records_off: u64,
    /// Offset of the path table.
    pub table_off: u64,
    /// Offset of the name arena.
    pub names_off: u64,
    /// Length of the name arena.
    pub names_len: u64,
    /// The fingerprint of the `[files]` settings the base was built with.
    pub settings_hash: u64,
    /// The opaque OS position of the last change in this base.
    pub cursor: u64,
}

impl Header {
    /// Byte length of the records section.
    #[must_use]
    pub fn records_len(&self) -> u64 {
        (RECORD_LEN as u64) * u64::from(self.entry_count)
    }

    /// Byte length of the path table section.
    #[must_use]
    pub fn table_len(&self) -> u64 {
        (SLOT_LEN as u64) * u64::from(self.table_slots)
    }

    /// The 96 header bytes, checksum included.
    #[must_use]
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0_u8; HEADER_LEN];
        out[MAGIC_AT..MAGIC_AT + 8].copy_from_slice(&MAGIC);
        out[VERSION_AT..VERSION_AT + 4].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        out[HEADER_LEN_AT..HEADER_LEN_AT + 4]
            .copy_from_slice(&u32::try_from(HEADER_LEN).unwrap_or(0).to_le_bytes());
        out[GENERATION_AT..GENERATION_AT + 8].copy_from_slice(&self.generation.to_le_bytes());
        out[ENTRY_COUNT_AT..ENTRY_COUNT_AT + 4].copy_from_slice(&self.entry_count.to_le_bytes());
        out[ROOT_COUNT_AT..ROOT_COUNT_AT + 4].copy_from_slice(&self.root_count.to_le_bytes());
        out[TABLE_SLOTS_AT..TABLE_SLOTS_AT + 4].copy_from_slice(&self.table_slots.to_le_bytes());
        out[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&self.flags.to_le_bytes());
        out[RECORDS_OFF_AT..RECORDS_OFF_AT + 8].copy_from_slice(&self.records_off.to_le_bytes());
        out[TABLE_OFF_AT..TABLE_OFF_AT + 8].copy_from_slice(&self.table_off.to_le_bytes());
        out[NAMES_OFF_AT..NAMES_OFF_AT + 8].copy_from_slice(&self.names_off.to_le_bytes());
        out[NAMES_LEN_AT..NAMES_LEN_AT + 8].copy_from_slice(&self.names_len.to_le_bytes());
        out[SETTINGS_HASH_AT..SETTINGS_HASH_AT + 8]
            .copy_from_slice(&self.settings_hash.to_le_bytes());
        out[CURSOR_AT..CURSOR_AT + 8].copy_from_slice(&self.cursor.to_le_bytes());
        let sum = hash(&out[..CHECKSUMMED_LEN]);
        out[CHECKSUM_AT..CHECKSUM_AT + 8].copy_from_slice(&sum.to_le_bytes());
        out
    }

    /// Reads a header: magic, then version ([`IndexError::Format`]), then length and checksum
    /// ([`IndexError::Corrupt`]). The sections are checked by [`crate::Base::open`].
    pub fn decode(bytes: &[u8]) -> Result<Header, IndexError> {
        if bytes.len() < HEADER_LEN {
            return Err(IndexError::Corrupt { context: "header" });
        }
        if bytes[MAGIC_AT..MAGIC_AT + 8] != MAGIC {
            return Err(IndexError::Corrupt { context: "magic" });
        }
        let version = u32_at(bytes, VERSION_AT).unwrap_or(0);
        if version != FORMAT_VERSION {
            return Err(IndexError::Format { found: version });
        }
        if u32_at(bytes, HEADER_LEN_AT).unwrap_or(0) as usize != HEADER_LEN {
            return Err(IndexError::Corrupt {
                context: "header length",
            });
        }
        if hash(&bytes[..CHECKSUMMED_LEN]) != u64_at(bytes, CHECKSUM_AT).unwrap_or(0) {
            return Err(IndexError::Corrupt {
                context: "header checksum",
            });
        }
        Ok(Header {
            generation: u64_at(bytes, GENERATION_AT).unwrap_or(0),
            entry_count: u32_at(bytes, ENTRY_COUNT_AT).unwrap_or(0),
            root_count: u32_at(bytes, ROOT_COUNT_AT).unwrap_or(0),
            table_slots: u32_at(bytes, TABLE_SLOTS_AT).unwrap_or(0),
            flags: u32_at(bytes, FLAGS_AT).unwrap_or(0),
            records_off: u64_at(bytes, RECORDS_OFF_AT).unwrap_or(0),
            table_off: u64_at(bytes, TABLE_OFF_AT).unwrap_or(0),
            names_off: u64_at(bytes, NAMES_OFF_AT).unwrap_or(0),
            names_len: u64_at(bytes, NAMES_LEN_AT).unwrap_or(0),
            settings_hash: u64_at(bytes, SETTINGS_HASH_AT).unwrap_or(0),
            cursor: u64_at(bytes, CURSOR_AT).unwrap_or(0),
        })
    }
}

/// Rounds up to the next multiple of 8.
#[must_use]
pub fn align8(n: u64) -> u64 {
    n.div_ceil(8) * 8
}

/// Path-table slots for `keys` table entries: a power of two with load factor at most 0.5.
#[must_use]
pub fn table_slots_for(keys: usize) -> u32 {
    let wanted = (keys.max(1) * 2).next_power_of_two();
    u32::try_from(wanted).unwrap_or(MAX_TABLE_SLOTS)
}

/// Longest folded copy a record can carry.
pub const MAX_FOLDED_LEN: usize = (1 << 14) - 1;

/// The two bytes before a folded copy: its length as two 7-bit groups, low first. Each byte stays
/// below 0x80, so the arena remains valid UTF-8 and opens with one `from_utf8` pass; a plain
/// `u16 LE` would put bytes of 0x80 and above there for copies of 128 bytes or more.
#[must_use]
pub fn encode_folded_len(len: usize) -> Option<[u8; 2]> {
    if len > MAX_FOLDED_LEN {
        return None;
    }
    let low = u8::try_from(len & 0x7f).ok()?;
    let high = u8::try_from(len >> 7).ok()?;
    Some([low, high])
}

/// The length [`encode_folded_len`] wrote, or `None` when a byte is out of range.
#[must_use]
pub fn decode_folded_len(bytes: [u8; 2]) -> Option<usize> {
    if bytes[0] >= 0x80 || bytes[1] >= 0x80 {
        return None;
    }
    Some(usize::from(bytes[0]) | (usize::from(bytes[1]) << 7))
}

/// True when `name` needs a folded copy: its fold differs from its ASCII lowercase. When it
/// does, `scratch` holds that fold on return; otherwise its content is unspecified. Pure ASCII
/// names are decided without folding, since the fold of ASCII text only lowercases, collapses
/// whitespace runs to one space and trims the ends.
#[must_use]
pub fn needs_folded(name: &str, scratch: &mut String) -> bool {
    if name.is_ascii() {
        let bytes = name.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if !char::from(b).is_whitespace() {
                continue;
            }
            let lone_space = b == b' '
                && i > 0
                && i + 1 < bytes.len()
                && !char::from(bytes[i - 1]).is_whitespace()
                && !char::from(bytes[i + 1]).is_whitespace();
            if !lone_space {
                // Callers store `scratch` as the copy, so it must never keep an earlier name's fold.
                scratch.clear();
                flash_search::fold_into(name, scratch);
                return true;
            }
        }
        return false;
    }
    scratch.clear();
    flash_search::fold_into(name, scratch);
    scratch.len() != name.len()
        || scratch
            .bytes()
            .zip(name.bytes())
            .any(|(f, n)| f != n.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{
        FOLDED, Header, MAX_FOLDED_LEN, Record, decode_folded_len, encode_folded_len, needs_folded,
    };
    use crate::error::IndexError;

    fn header() -> Header {
        Header {
            generation: 3,
            entry_count: 10,
            root_count: 1,
            table_slots: 32,
            flags: 0,
            records_off: 96,
            table_off: 216,
            names_off: 344,
            names_len: 40,
            settings_hash: 0xabc,
            cursor: 77,
        }
    }

    #[test]
    fn a_header_round_trips() {
        let h = header();
        assert_eq!(Header::decode(&h.encode()).unwrap(), h);
    }

    #[test]
    fn a_flipped_header_bit_is_corrupt() {
        let mut flipped = header().encode();
        flipped[20] ^= 1;
        assert!(matches!(
            Header::decode(&flipped),
            Err(IndexError::Corrupt { .. })
        ));
    }

    #[test]
    fn another_format_version_is_refused_naming_it() {
        let mut v0 = header().encode();
        v0[8] = 0;
        assert!(matches!(
            Header::decode(&v0),
            Err(IndexError::Format { found: 0 })
        ));
    }

    #[test]
    fn a_short_header_is_refused() {
        assert!(matches!(
            Header::decode(&header().encode()[..95]),
            Err(IndexError::Corrupt { .. })
        ));
    }

    #[test]
    fn folded_lengths_stay_ascii() {
        for len in [0, 1, 127, 128, 255, 300, MAX_FOLDED_LEN] {
            let b = encode_folded_len(len).unwrap();
            assert!(b.iter().all(|&x| x < 0x80));
            assert_eq!(decode_folded_len(b), Some(len));
        }
        assert_eq!(encode_folded_len(MAX_FOLDED_LEN + 1), None);
    }

    #[test]
    fn folded_exactly_for_names_the_fold_changes() {
        let mut s = String::new();
        for name in [
            "Çağrı.txt",
            "Café.md",
            "two  spaces.txt",
            " lead",
            "tab\tname",
            "trail ",
        ] {
            s.clear();
            s.push_str("stale");
            assert!(needs_folded(name, &mut s), "{name}");
            let mut want = String::new();
            flash_search::fold_into(name, &mut want);
            assert_eq!(s, want, "{name}");
        }
        for name in ["Budget-2026.xlsx", "README.md", "a b c", "x"] {
            assert!(!needs_folded(name, &mut s), "{name}");
        }
    }

    #[test]
    fn the_folded_flag_and_the_record_size_are_fixed() {
        assert_eq!(FOLDED, 8);
        assert_eq!(std::mem::size_of::<Record>(), 12);
    }
}
