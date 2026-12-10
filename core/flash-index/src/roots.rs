//! `files.roots`: each root's state, its volume's anchor and when it was first found unreachable,
//! kept beside `files.idx` so a format change of the index never touches it and a restart keeps
//! the hidden roots hidden without a probe.
//!
//! Little-endian: magic `FLRT`, version `u32` = 1, count `u32` (at most 64), then per root: state
//! `u8`, three zero bytes, path length `u32`, anchor length `u32`, `since` `u64` (whole seconds
//! since `UNIX_EPOCH`), then the path and anchor bytes (UTF-8). A file that does not parse whole
//! is ignored whole: parsing never panics and never allocates past the bytes it was given.

use std::path::{Path, PathBuf};

use crate::error::IndexError;
use crate::le::{Reader, to_u32};

/// The roots file in the index folder.
pub const ROOTS_FILE: &str = "files.roots";
/// Where a new roots file is written before it replaces the old one.
pub const ROOTS_TEMP: &str = "files.roots.tmp";
/// The only version this build reads.
pub const ROOTS_VERSION: u32 = 1;
/// Most roots the index can track: the hidden-root mask has one bit per root.
pub const MAX_ROOTS: usize = 64;
const _: () = assert!(MAX_ROOTS == u64::BITS as usize);
/// Longest path or anchor a record holds, in bytes. An expanded `~` root can pass the settings'
/// 4096-byte cap; a longer one is left out, so one long root never voids the others.
pub const MAX_ROOT_TEXT_BYTES: usize = 65_536;

const MAGIC: [u8; 4] = *b"FLRT";
const HEADER_LEN: usize = 12;
const RECORD_HEAD_LEN: usize = 20;

/// The roots file of the index folder `dir`.
#[must_use]
pub fn roots_path(dir: &Path) -> PathBuf {
    dir.join(ROOTS_FILE)
}

/// The temporary roots file of the index folder `dir`.
#[must_use]
pub fn roots_temp_path(dir: &Path) -> PathBuf {
    dir.join(ROOTS_TEMP)
}

/// A root's state. The numbers are the bridge's `FlashIndexRootState`; only `Read`,
/// `Unreachable`, `Missing` and `Expired` are ever stored.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RootState {
    /// No scan or root rescan has looked at it yet.
    #[default]
    Unread = 0,
    /// The last look read it.
    Read = 1,
    /// Its volume is absent: its entries are kept and hidden.
    Unreachable = 2,
    /// Nothing is there on a mounted volume.
    Missing = 3,
    /// At or below a blocked path.
    Blocked = 4,
    /// Unreachable for 30 days: its entries were dropped.
    Expired = 5,
}

impl RootState {
    /// The state with this number, when it is one that is stored.
    #[must_use]
    pub fn stored(value: u8) -> Option<RootState> {
        match value {
            1 => Some(RootState::Read),
            2 => Some(RootState::Unreachable),
            3 => Some(RootState::Missing),
            5 => Some(RootState::Expired),
            _ => None,
        }
    }

    /// True while the volume cannot be reached: the entries are hidden and changes skipped.
    #[must_use]
    pub fn is_unreachable(self) -> bool {
        matches!(self, RootState::Unreachable | RootState::Expired)
    }
}

/// One root's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootRecord {
    /// The root as the core spells it.
    pub path: String,
    /// The top of its volume after its last walk; empty when not known.
    pub anchor: String,
    /// Its state.
    pub state: RootState,
    /// When a look first found it unreachable, in whole seconds since `UNIX_EPOCH`; 0 otherwise.
    pub since: u64,
}

/// The file bytes for `records`. A record whose path or anchor is over [`MAX_ROOT_TEXT_BYTES`], or whose
/// state is never stored, is left out, as is every record past [`MAX_ROOTS`].
#[must_use]
pub fn encode(records: &[RootRecord]) -> Vec<u8> {
    let kept: Vec<&RootRecord> = records
        .iter()
        .filter(|r| {
            r.path.len() <= MAX_ROOT_TEXT_BYTES
                && r.anchor.len() <= MAX_ROOT_TEXT_BYTES
                && RootState::stored(r.state as u8).is_some()
        })
        .take(MAX_ROOTS)
        .collect();
    let mut out = Vec::with_capacity(
        HEADER_LEN
            + kept
                .iter()
                .map(|r| RECORD_HEAD_LEN + r.path.len() + r.anchor.len())
                .sum::<usize>(),
    );
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&ROOTS_VERSION.to_le_bytes());
    out.extend_from_slice(&to_u32(kept.len()).to_le_bytes());
    for r in kept {
        out.push(r.state as u8);
        out.extend_from_slice(&[0, 0, 0]);
        out.extend_from_slice(&to_u32(r.path.len()).to_le_bytes());
        out.extend_from_slice(&to_u32(r.anchor.len()).to_le_bytes());
        out.extend_from_slice(&r.since.to_le_bytes());
        out.extend_from_slice(r.path.as_bytes());
        out.extend_from_slice(r.anchor.as_bytes());
    }
    out
}

fn read_text(r: &mut Reader<'_>, len: u32) -> Option<String> {
    let len = len as usize;
    if len > MAX_ROOT_TEXT_BYTES {
        return None;
    }
    std::str::from_utf8(r.take(len)?).ok().map(str::to_owned)
}

/// The records of a roots file, or `None` when the bytes are not exactly one valid file.
#[must_use]
pub fn decode(bytes: &[u8]) -> Option<Vec<RootRecord>> {
    let mut r = Reader::new(bytes);
    if r.take(4)? != MAGIC || r.u32()? != ROOTS_VERSION {
        return None;
    }
    let count = r.u32()? as usize;
    if count > MAX_ROOTS {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let head = r.take(4)?;
        let state = RootState::stored(head[0])?;
        if head[1..] != [0, 0, 0] {
            return None;
        }
        let path_len = r.u32()?;
        let anchor_len = r.u32()?;
        let since = r.u64()?;
        let path = read_text(&mut r, path_len)?;
        let anchor = read_text(&mut r, anchor_len)?;
        out.push(RootRecord {
            path,
            anchor,
            state,
            since,
        });
    }
    r.is_empty().then_some(out)
}

/// The records of the roots file in `dir`; `None` when it is missing, unreadable or damaged.
#[must_use]
pub fn read(dir: &Path) -> Option<Vec<RootRecord>> {
    decode(&std::fs::read(roots_path(dir)).ok()?)
}

/// Writes `records` to the roots file in `dir`: a temporary file first, then a rename, so a crash
/// leaves the old file or the new one. No `sync_all` is run: the roots file is a cache that a
/// damaged read treats as empty and the next root look rewrites, so syncing on every state change
/// would only add disk latency.
pub fn write(dir: &Path, records: &[RootRecord]) -> Result<(), IndexError> {
    let temp = roots_temp_path(dir);
    std::fs::write(&temp, encode(records)).map_err(IndexError::io("writing the roots file"))?;
    std::fs::rename(&temp, roots_path(dir)).map_err(IndexError::io("replacing the roots file"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(path: &str, anchor: &str, state: RootState, since: u64) -> RootRecord {
        RootRecord {
            path: path.to_owned(),
            anchor: anchor.to_owned(),
            state,
            since,
        }
    }

    fn sample() -> Vec<RootRecord> {
        vec![
            rec("/Users/me", "/", RootState::Read, 0),
            rec(
                "/Volumes/Stick/Docs",
                "/Volumes/Stick",
                RootState::Unreachable,
                17,
            ),
            rec("/gone", "", RootState::Missing, 0),
            rec("/Volumes/Old", "/Volumes/Old", RootState::Expired, u64::MAX),
        ]
    }

    #[test]
    fn records_round_trip() {
        let records = sample();
        assert_eq!(decode(&encode(&records)), Some(records));
        assert_eq!(decode(&encode(&[])), Some(Vec::new()));
    }

    #[test]
    fn a_damaged_file_reads_as_none() {
        let bytes = encode(&sample());
        for cut in 0..bytes.len() {
            assert_eq!(decode(&bytes[..cut]), None, "cut at {cut}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(decode(&long), None, "trailing bytes");
        let mut version = bytes.clone();
        version[4] = 2;
        assert_eq!(decode(&version), None, "another version");
        let mut magic = bytes.clone();
        magic[0] = b'X';
        assert_eq!(decode(&magic), None);
        let mut state = bytes.clone();
        state[HEADER_LEN] = 4;
        assert_eq!(decode(&state), None, "a state that is never stored");
        let mut pad = bytes.clone();
        pad[HEADER_LEN + 1] = 1;
        assert_eq!(decode(&pad), None);
        let mut count = bytes.clone();
        count[8..12].copy_from_slice(&65_u32.to_le_bytes());
        assert_eq!(decode(&count), None, "over the count cap");
        // A length past the bytes left is refused before anything is allocated for it.
        let mut huge = bytes.clone();
        huge[HEADER_LEN + 4..HEADER_LEN + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&huge), None);
        let mut utf8 = encode(&[rec("/a", "", RootState::Read, 0)]);
        let at = HEADER_LEN + RECORD_HEAD_LEN;
        utf8[at + 1] = 0xFF;
        assert_eq!(decode(&utf8), None, "not UTF-8");
        // Garbage of every small size.
        for n in 0..64_u8 {
            let junk: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37).wrapping_add(n)).collect();
            assert_eq!(decode(&junk), None);
        }
    }

    #[test]
    fn a_record_over_the_string_cap_is_left_out() {
        let long = format!("/{}", "a".repeat(MAX_ROOT_TEXT_BYTES));
        let records = vec![
            rec("/one", "/", RootState::Read, 0),
            rec(&long, "/", RootState::Unreachable, 5),
            rec("/two", &long, RootState::Unreachable, 6),
            rec("/three", "/", RootState::Missing, 0),
        ];
        let back = decode(&encode(&records)).unwrap();
        assert_eq!(back, vec![records[0].clone(), records[3].clone()]);
    }

    #[test]
    fn the_file_is_replaced_through_a_temporary_one() {
        let dir = flash_testkit::Scratch::new("flash-index-roots", "write");
        assert_eq!(read(dir.path()), None);
        write(dir.path(), &sample()).unwrap();
        assert_eq!(read(dir.path()), Some(sample()));
        assert!(!roots_temp_path(dir.path()).exists());
        std::fs::write(roots_path(dir.path()), b"FLRT").unwrap();
        assert_eq!(read(dir.path()), None);
    }
}
