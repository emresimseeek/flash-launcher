//! `files.journal`: the effects applied since the base, batch by batch.
//!
//! Header: `b"FLASHJNL"`, version `u32`, a reserved `u32`, the base generation `u64` and a
//! checksum `u64` of the 24 bytes before it. Then batches: `len u32` (bytes of ops), `cursor u64`,
//! `checksum u64` (of `len`, `cursor` and the ops) and the ops, little-endian, names as `u16 len`
//! plus bytes. Appends are not synced: losing the tail only means the app replays from an older
//! cursor, and every op path is idempotent.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::error::IndexError;
use crate::hash::{Hasher, hash};
use crate::le::{u16_at, u32_at, u64_at};
use crate::overlay::{Op, Overlay};

/// The journal's name inside the index folder.
pub const JOURNAL_FILE: &str = "files.journal";
const MAGIC: [u8; 8] = *b"FLASHJNL";
const VERSION: u32 = 1;
/// Byte length of the journal file header.
pub const HEADER_LEN: usize = 32;
/// Byte length of each journal batch header.
pub const BATCH_HEAD_LEN: usize = 20;

const TAG_ADD: u8 = 1;
const TAG_KILL: u8 = 2;
const TAG_REVIVE: u8 = 3;
const TAG_MOVE: u8 = 4;
const TAG_TOUCH: u8 = 5;
const TAG_SET_SIZE: u8 = 6;

/// Where the journal of `dir` lives.
#[must_use]
pub fn journal_path(dir: &Path) -> PathBuf {
    dir.join(JOURNAL_FILE)
}

/// An open journal, positioned for appends.
#[derive(Debug)]
pub struct Journal {
    file: File,
}

/// What replay found.
#[derive(Debug)]
pub struct Replayed {
    /// The overlay the good batches build on the base.
    pub overlay: Overlay,
    /// The cursor of the last good batch with one, if any.
    pub cursor: Option<u64>,
    /// The journal, truncated after the last good batch and open for appends.
    pub journal: Journal,
    /// Good batches read.
    pub batches: usize,
    /// True when a torn or bad tail was cut off.
    pub is_truncated: bool,
}

fn header(generation: u64) -> [u8; HEADER_LEN] {
    let mut h = [0_u8; HEADER_LEN];
    h[0..8].copy_from_slice(&MAGIC);
    h[8..12].copy_from_slice(&VERSION.to_le_bytes());
    h[16..24].copy_from_slice(&generation.to_le_bytes());
    let sum = hash(&h[..24]);
    h[24..32].copy_from_slice(&sum.to_le_bytes());
    h
}

impl Journal {
    /// A new, empty journal for the base of `generation`, replacing any old one.
    pub fn create(path: &Path, generation: u64) -> Result<Journal, IndexError> {
        let mut file = File::create(path).map_err(IndexError::io("writing the index journal"))?;
        file.write_all(&header(generation))
            .map_err(IndexError::io("writing the index journal"))?;
        Ok(Journal { file })
    }

    /// Appends one batch: the ops of one applied change batch and its cursor (0 = none).
    pub fn append(&mut self, cursor: u64, ops: &[Op]) -> Result<(), IndexError> {
        let mut body = Vec::new();
        for op in ops {
            encode(op, &mut body);
        }
        let len = u32::try_from(body.len()).map_err(|_| IndexError::TooLarge)?;
        let sum = batch_sum(len, cursor, &body);
        let mut out = Vec::with_capacity(BATCH_HEAD_LEN + body.len());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&cursor.to_le_bytes());
        out.extend_from_slice(&sum.to_le_bytes());
        out.extend_from_slice(&body);
        self.file
            .write_all(&out)
            .map_err(IndexError::io("writing the index journal"))
    }

    /// Reads the journal at `path` for a base of `generation` with `base_len` entries. A journal of
    /// another generation, or one whose header is bad, is replaced by an empty one. Reading stops
    /// at the first short or bad batch, and the file is cut there.
    pub fn replay(path: &Path, generation: u64, base_len: u32) -> Result<Replayed, IndexError> {
        let mut bytes = Vec::new();
        let opened = File::open(path);
        let fresh = |overlay| -> Result<Replayed, IndexError> {
            Ok(Replayed {
                overlay,
                cursor: None,
                journal: Journal::create(path, generation)?,
                batches: 0,
                is_truncated: false,
            })
        };
        match opened {
            Ok(mut f) => {
                f.read_to_end(&mut bytes)
                    .map_err(IndexError::io("reading the index journal"))?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return fresh(Overlay::new(base_len));
            }
            Err(source) => {
                return Err(IndexError::io("reading the index journal")(source));
            }
        }
        let Some((overlay, cursor, batches, good_len)) = replay_bytes(&bytes, generation, base_len)
        else {
            return fresh(Overlay::new(base_len));
        };
        let is_truncated = good_len < bytes.len();
        let file = OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(IndexError::io("writing the index journal"))?;
        if is_truncated {
            file.set_len(good_len as u64)
                .map_err(IndexError::io("writing the index journal"))?;
        }
        let mut file = OpenOptions::new()
            .append(true)
            .open(path)
            .map_err(IndexError::io("writing the index journal"))?;
        file.flush()
            .map_err(IndexError::io("writing the index journal"))?;
        Ok(Replayed {
            overlay,
            cursor,
            journal: Journal { file },
            batches,
            is_truncated,
        })
    }
}

/// Decodes a journal's bytes for a base of `generation` with `base_len` entries. Returns `None`
/// when the header is short or belongs to another generation; otherwise returns the rebuilt
/// overlay, the last non-zero cursor, the count of good batches and the byte offset after them.
pub(crate) fn replay_bytes(
    bytes: &[u8],
    generation: u64,
    base_len: u32,
) -> Option<(Overlay, Option<u64>, usize, usize)> {
    if bytes.len() < HEADER_LEN || bytes[..HEADER_LEN] != header(generation) {
        return None;
    }
    let mut overlay = Overlay::new(base_len);
    let mut cursor = None;
    let mut at = HEADER_LEN;
    let mut batches = 0;
    let mut ops = Vec::new();
    while at < bytes.len() {
        let Some((next, batch_cursor)) = read_batch(bytes, at, &mut ops) else {
            break;
        };
        for op in &ops {
            overlay.apply_op(op);
        }
        if batch_cursor != 0 {
            cursor = Some(batch_cursor);
        }
        batches += 1;
        at = next;
    }
    Some((overlay, cursor, batches, at))
}

fn batch_sum(len: u32, cursor: u64, body: &[u8]) -> u64 {
    Hasher::new()
        .write(&len.to_le_bytes())
        .write(&cursor.to_le_bytes())
        .write(body)
        .finish()
}

// One batch at `at`: its ops into `ops`, the offset after it and its cursor; `None` when short or
// bad.
fn read_batch(bytes: &[u8], at: usize, ops: &mut Vec<Op>) -> Option<(usize, u64)> {
    let len = u32_at(bytes, at)? as usize;
    let cursor = u64_at(bytes, at + 4)?;
    let sum = u64_at(bytes, at + 12)?;
    let body = bytes.get(at + BATCH_HEAD_LEN..at + BATCH_HEAD_LEN + len)?;
    if batch_sum(u32::try_from(len).ok()?, cursor, body) != sum {
        return None;
    }
    ops.clear();
    let mut p = 0;
    while p < body.len() {
        let (op, next) = decode(body, p)?;
        ops.push(op);
        p = next;
    }
    Some((at + BATCH_HEAD_LEN + len, cursor))
}

fn put_name(name: &str, out: &mut Vec<u8>) {
    let len = u16::try_from(name.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&name.as_bytes()[..usize::from(len)]);
}

fn encode(op: &Op, out: &mut Vec<u8>) {
    match op {
        Op::Add {
            parent,
            name,
            flags,
        } => {
            out.push(TAG_ADD);
            out.extend_from_slice(&parent.to_le_bytes());
            out.extend_from_slice(&flags.to_le_bytes());
            put_name(name, out);
        }
        Op::Kill { id } => {
            out.push(TAG_KILL);
            out.extend_from_slice(&id.to_le_bytes());
        }
        Op::Revive { id, flags } => {
            out.push(TAG_REVIVE);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&flags.to_le_bytes());
        }
        Op::Move { id, parent, name } => {
            out.push(TAG_MOVE);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&parent.to_le_bytes());
            put_name(name, out);
        }
        Op::Touch { id, mtime_ns } => {
            out.push(TAG_TOUCH);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&mtime_ns.to_le_bytes());
        }
        Op::SetSize { id, size_bytes } => {
            out.push(TAG_SET_SIZE);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&size_bytes.to_le_bytes());
        }
    }
}

fn get_name(b: &[u8], at: usize) -> Option<(String, usize)> {
    let len = usize::from(u16_at(b, at)?);
    let bytes = b.get(at + 2..at + 2 + len)?;
    Some((std::str::from_utf8(bytes).ok()?.to_owned(), at + 2 + len))
}

fn decode(b: &[u8], at: usize) -> Option<(Op, usize)> {
    let tag = *b.get(at)?;
    let at = at + 1;
    match tag {
        TAG_ADD => {
            let parent = u32_at(b, at)?;
            let flags = u16_at(b, at + 4)?;
            let (name, next) = get_name(b, at + 6)?;
            Some((
                Op::Add {
                    parent,
                    name,
                    flags,
                },
                next,
            ))
        }
        TAG_KILL => Some((Op::Kill { id: u32_at(b, at)? }, at + 4)),
        TAG_REVIVE => Some((
            Op::Revive {
                id: u32_at(b, at)?,
                flags: u16_at(b, at + 4)?,
            },
            at + 6,
        )),
        TAG_MOVE => {
            let id = u32_at(b, at)?;
            let parent = u32_at(b, at + 4)?;
            let (name, next) = get_name(b, at + 8)?;
            Some((Op::Move { id, parent, name }, next))
        }
        TAG_TOUCH => {
            let id = u32_at(b, at)?;
            let raw = u64_at(b, at + 4)?;
            Some((
                Op::Touch {
                    id,
                    mtime_ns: i64::from_le_bytes(raw.to_le_bytes()),
                },
                at + 12,
            ))
        }
        TAG_SET_SIZE => {
            let id = u32_at(b, at)?;
            let size_bytes = u64_at(b, at + 4)?;
            Some((Op::SetSize { id, size_bytes }, at + 12))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{HEADER_LEN, Journal, header, journal_path, replay_bytes};
    use crate::overlay::{Op, Overlay};

    fn dir(name: &str) -> std::path::PathBuf {
        flash_testkit::held("flash-index", name)
    }

    fn ops() -> Vec<Vec<Op>> {
        vec![
            vec![
                Op::Add {
                    parent: 0,
                    name: "Çağrı.txt".to_owned(),
                    flags: 0,
                },
                Op::Kill { id: 2 },
            ],
            vec![],
            vec![
                Op::Move {
                    id: 3,
                    parent: 10,
                    name: "b".to_owned(),
                },
                Op::Revive { id: 2, flags: 1 },
                Op::SetSize {
                    id: 10,
                    size_bytes: 123_456,
                },
            ],
        ]
    }

    #[test]
    fn replay_equals_live_application() {
        let d = dir("journal-replay");
        let path = journal_path(&d);
        let mut j = Journal::create(&path, 4).unwrap();
        let mut live = Overlay::new(10);
        for (i, batch) in ops().iter().enumerate() {
            j.append(if i == 1 { 0 } else { 70 + i as u64 }, batch)
                .unwrap();
            live = live.apply(batch);
        }
        drop(j);
        let r = Journal::replay(&path, 4, 10).unwrap();
        assert_eq!(r.batches, 3);
        assert!(!r.is_truncated);
        assert_eq!(r.cursor, Some(72));
        assert_eq!(
            format!("{:?}", r.overlay.place(10)),
            format!("{:?}", live.place(10))
        );
        assert_eq!(r.overlay.entries(), live.entries());
        assert_eq!(r.overlay.place(3), live.place(3));
        assert_eq!(r.overlay.size(10), Some(123_456));
    }

    #[test]
    fn a_torn_tail_is_cut_and_appends_continue() {
        let d = dir("journal-torn");
        let path = journal_path(&d);
        let mut j = Journal::create(&path, 1).unwrap();
        for (i, batch) in ops().iter().enumerate() {
            j.append(i as u64 + 1, batch).unwrap();
        }
        drop(j);
        let full = std::fs::metadata(&path).unwrap().len();
        let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(full - 3).unwrap();
        drop(f);
        let mut r = Journal::replay(&path, 1, 10).unwrap();
        assert_eq!(r.batches, 2);
        assert!(r.is_truncated);
        assert_eq!(r.cursor, Some(2));
        r.journal.append(9, &[Op::Kill { id: 1 }]).unwrap();
        drop(r);
        let again = Journal::replay(&path, 1, 10).unwrap();
        assert_eq!(again.batches, 3);
        assert_eq!(again.cursor, Some(9));
        assert!(again.overlay.is_dead(1));
    }

    #[test]
    fn another_generation_is_replaced() {
        let d = dir("journal-generation");
        let path = journal_path(&d);
        let mut j = Journal::create(&path, 1).unwrap();
        j.append(5, &[Op::Kill { id: 1 }]).unwrap();
        drop(j);
        let r = Journal::replay(&path, 2, 10).unwrap();
        assert_eq!(r.batches, 0);
        assert_eq!(r.cursor, None);
        assert!(!r.overlay.is_dead(1));
        drop(r);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 32);
    }

    #[test]
    fn replay_bytes_handles_empty_one_batch_and_torn_tail() {
        // Empty / bad header returns None.
        assert!(replay_bytes(&[], 1, 10).is_none());

        // Header only: 0 batches, cursor None, good_len == HEADER_LEN.
        let hdr = header(1);
        let (overlay, cursor, batches, good_len) = replay_bytes(&hdr, 1, 10).unwrap();
        assert_eq!((batches, cursor, good_len), (0, None, HEADER_LEN));
        assert!(!overlay.is_dead(3));

        // Write two batches to a scratch file to get valid encoded bytes, then test one batch and a torn tail.
        let d = dir("replay-bytes");
        let path = journal_path(&d);
        let mut j = Journal::create(&path, 1).unwrap();
        j.append(7, &[Op::Kill { id: 3 }]).unwrap();
        drop(j);
        let one = std::fs::read(&path).unwrap();
        let (overlay, cursor, batches, good_len) = replay_bytes(&one, 1, 10).unwrap();
        assert_eq!((batches, cursor, good_len), (1, Some(7), one.len()));
        assert!(overlay.is_dead(3));

        let mut torn = one.clone();
        torn.extend_from_slice(&[0xFF, 0x00, 0x01]);
        let (overlay, cursor, batches, good_len) = replay_bytes(&torn, 1, 10).unwrap();
        assert_eq!((batches, cursor, good_len), (1, Some(7), one.len()));
        assert!(overlay.is_dead(3));
    }
}
