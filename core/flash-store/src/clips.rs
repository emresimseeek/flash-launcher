//! The clipboard tables, owned by the clipboard plugin.
//!
//! `clip` stores each item's text once; `clip_fts` is a contentless FTS5 index fed the folded
//! text by the core, which this crate cannot fold itself. Nothing here logs clip text, hashes or
//! source apps; counts only.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use tracing::warn;

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn, text_of};

/// Characters of text a mirror candidate carries.
pub const CLIP_HEAD_CHARS: i64 = 4096;
/// Clips `start` loads for the RAM mirror, newest first.
pub const START_CLIPS: usize = 2000;
/// Image clip OCR state: text recognition not requested.
pub const IMAGE_TEXT_NOT_WANTED: u8 = 0;
/// Image clip OCR state: queued for background text recognition.
pub const IMAGE_TEXT_WANTED: u8 = 1;
/// Image clip OCR state: recognized (text may be empty).
pub const IMAGE_TEXT_READ: u8 = 2;
/// Image clip OCR state: could not be read or opened.
pub const IMAGE_TEXT_NOT_READ: u8 = 3;

/// Outcome of [`WriterConn::set_clip_image_text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipImageTextSaved {
    /// No row matched (`hash` deleted or no longer in state `1` wanted).
    Ignored,
    /// Stored state and text on disk; `has_text` is true when state is `2` and text is non-empty.
    Saved {
        /// Whether non-empty recognized text was stored.
        has_text: bool,
    },
}

/// One mirror candidate, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRow {
    /// The internal row id, also the FTS rowid.
    pub id: i64,
    /// 1 text, 2 image, 3 files.
    pub kind: u8,
    /// The blake3 identity.
    pub hash: [u8; 32],
    /// Bit 0 html, bit 1 rtf.
    pub formats: u8,
    /// The stable id of the app it was copied from; empty when unknown.
    pub source_app: String,
    /// First seen, Unix ms.
    pub copied_at: i64,
    /// Last copied or pasted, Unix ms.
    pub last_used_at: i64,
    /// The first 4096 characters of the text.
    pub text_head: String,
    /// True when `text_head` is the whole text.
    pub head_is_whole: bool,
    /// Newlines in the whole text of a files clip (its path count minus one); 0 for other kinds.
    pub line_breaks: u32,
    /// An image clip's pixel width from its PNG header; 0 for older rows and other kinds.
    pub width: u32,
    /// An image clip's pixel height; 0 like `width`.
    pub height: u32,
    /// True when the user pinned this clip to the top of clipboard history.
    pub pinned: bool,
    /// Optional user-assigned title; empty when untitled.
    pub title: String,
    /// Byte length of the full `text` column; 0 for images.
    pub text_bytes: u32,
    /// True when this image clip has stored non-empty recognized text (`image_text_state = 2`).
    pub has_image_text: bool,
    /// LF-joined tags on this clip (or encrypted envelope when at-rest encryption is enabled).
    pub tags: String,
}

/// One clip with its whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipFull {
    /// The internal row id.
    pub id: i64,
    /// 1 text, 2 image, 3 files.
    pub kind: u8,
    /// The blake3 identity.
    pub hash: [u8; 32],
    /// Bit 0 html, bit 1 rtf.
    pub formats: u8,
    /// The stable id of the app it was copied from; empty when unknown.
    pub source_app: String,
    /// First seen, Unix ms.
    pub copied_at: i64,
    /// Last copied or pasted, Unix ms.
    pub last_used_at: i64,
    /// Plain text; for files the paths joined by `\n`; empty for images.
    pub text: String,
}

/// What a removal deleted, so the core can delete the clip's side files after the commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemovedClip {
    /// The blake3 identity, which names the side files.
    pub hash: [u8; 32],
    /// 1 text, 2 image, 3 files.
    pub kind: u8,
    /// Bit 0 html, bit 1 rtf.
    pub formats: u8,
}

/// One capture as the writer stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipPut {
    /// The blake3 identity.
    pub hash: [u8; 32],
    /// 1 text, 2 image, 3 files.
    pub kind: u8,
    /// Plain text; for files the paths joined by `\n`; empty for images.
    pub text: String,
    /// The folded whole text for the FTS index; `None` for images.
    pub fts_body: Option<String>,
    /// Bit 0 html, bit 1 rtf.
    pub formats: u8,
    /// The stable id of the app it was copied from; empty when unknown.
    pub source_app: String,
    /// When it was copied, Unix ms.
    pub at_ms: i64,
    /// An image's pixel width from its PNG header; 0 for other kinds or an unreadable header.
    pub width: u32,
    /// An image's pixel height; 0 like `width`.
    pub height: u32,
    /// True when Text in Images is enabled for this image clip (`image_text_state = 1`).
    pub image_text_wanted: bool,
    /// LF-joined tags on this clip (or encrypted envelope when at-rest encryption is enabled).
    pub tags: String,
}

/// Which clips `clear_clips` removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipClear {
    /// Every clip, including pinned clips.
    All,
    /// Clips last used before this Unix ms, including pinned clips.
    LastUsedBefore(i64),
    /// Every clip that is not pinned.
    Unpinned,
    /// Unpinned clips last used before this Unix ms.
    UnpinnedLastUsedBefore(i64),
}

/// Outcome of `WriterConn::set_clip_pinned`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetClipPinned {
    /// The clip's pin state changed and is on disk.
    Updated,
    /// The clip already had that pin state; nothing changed.
    Unchanged,
    /// No clip with that hash exists.
    NotFound,
    /// Pinning would exceed the maximum pinned-clip cap.
    CapReached,
}

const INSERT_CLIP: &str = "INSERT INTO clip (kind, text, hash, formats, source_app, copied_at, last_used_at, \
     width, height, image_text_state, tags) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10) ON CONFLICT (hash) DO NOTHING";
const TOUCH_CLIP: &str = "UPDATE clip SET last_used_at = max(last_used_at, ?2) WHERE hash = ?1";
const MARK_IMAGE_TEXT_WANTED: &str = "UPDATE clip SET image_text_state = 1 \
     WHERE hash = ?1 AND kind = 2 AND image_text_state = 0";
// The same hash means the same kind and the same side-file paths, which capture rewrote before
// the row, so only the row's texts and formats are replaced.
const HEAL_CLIP: &str = "UPDATE clip SET text = ?2, source_app = ?3, formats = ?4, \
     last_used_at = max(last_used_at, ?5), image_text_state = ?6, image_text = '', tags = ?7 WHERE hash = ?1";
const INSERT_FTS: &str = "INSERT INTO clip_fts (rowid, body) VALUES (?1, ?2)";
const DELETE_FTS: &str = "DELETE FROM clip_fts WHERE rowid = ?1";
// The last column is the whole text when the head is not all of it: a clip whose bad bytes lie
// past the head is skipped at load like any unreadable row, or it would be listed but never read
// in full, and a repeat copy would only touch it instead of healing it.
fn select_rows(tail: &str) -> String {
    format!(
        "SELECT id, kind, hash, formats, source_app, copied_at, last_used_at, \
         CASE WHEN text LIKE 'flash:enc:v1:%' THEN text ELSE substr(text, 1, {CLIP_HEAD_CHARS}) END, \
         length(text) <= {CLIP_HEAD_CHARS}, \
         CASE WHEN kind = {KIND_FILES} THEN length(text) - length(replace(text, char(10), '')) ELSE 0 END, \
         CASE WHEN length(text) > {CLIP_HEAD_CHARS} THEN text END, width, height, pinned, title, \
         octet_length(text), (image_text_state = {IMAGE_TEXT_READ} AND image_text != ''), tags \
         FROM clip {tail}"
    )
}
const FTS_EACH: &str = "SELECT c.id, c.last_used_at, c.hash FROM clip_fts \
     JOIN clip AS c ON c.id = clip_fts.rowid \
     WHERE clip_fts MATCH ?1 AND (?2 = 0 OR ((1 << (c.kind - 1)) & ?2) != 0) \
     ORDER BY clip_fts.rowid DESC";

/// Plain text clip kind.
#[expect(
    dead_code,
    reason = "defined beside KIND_IMAGE and KIND_FILES for the kind table"
)]
const KIND_TEXT: u8 = 1;
/// Image clip kind.
const KIND_IMAGE: u8 = 2;
/// File-list clip kind; its newline count gives the extra-file count in the title.
const KIND_FILES: u8 = 3;

/// A row the schema allows but this build cannot read (a hash of another length, an unknown
/// kind); skipped and counted, never fatal.
fn hash_of(value: ValueRef<'_>) -> Option<[u8; 32]> {
    match value {
        ValueRef::Blob(bytes) => bytes.try_into().ok(),
        _ => None,
    }
}

fn to_u8(value: i64) -> Option<u8> {
    u8::try_from(value).ok()
}

type ClipIdentity = (u8, [u8; 32], u8, String);

/// Shared identity columns `(kind, hash, formats, source_app)` for clip row readers.
fn clip_identity(row: &Row<'_>) -> rusqlite::Result<Read<ClipIdentity>> {
    let (Some(kind), Some(hash), Some(formats)) = (
        to_u8(row.get(1)?),
        hash_of(row.get_ref(2)?),
        to_u8(row.get(3)?),
    ) else {
        return Ok(Read::Unknown);
    };
    let Some(source_app) = text_of(row.get_ref(4)?) else {
        return Ok(Read::Unreadable);
    };
    Ok(Read::Row((kind, hash, formats, source_app)))
}

/// One clip row as read.
enum Read<T> {
    Row(T),
    /// A row from another build (an unknown kind, a hash of another length): skipped silently.
    Unknown,
    /// A text or source app that is not UTF-8: skipped, counted and reported.
    Unreadable,
}

impl<T> Read<T> {
    fn into_row(self, reader: &ReaderConn) -> Option<T> {
        match self {
            Read::Row(row) => Some(row),
            Read::Unknown => None,
            Read::Unreadable => {
                reader.note_unreadable();
                None
            }
        }
    }
}

/// Reads one `select_rows` row.
fn clip_row(row: &Row<'_>) -> rusqlite::Result<Read<ClipRow>> {
    let (kind, hash, formats, source_app) = match clip_identity(row)? {
        Read::Row(id) => id,
        Read::Unknown => return Ok(Read::Unknown),
        Read::Unreadable => return Ok(Read::Unreadable),
    };
    let Some(text_head) = text_of(row.get_ref(7)?) else {
        return Ok(Read::Unreadable);
    };
    if let ValueRef::Text(whole) = row.get_ref(10)?
        && std::str::from_utf8(whole).is_err()
    {
        return Ok(Read::Unreadable);
    }
    let Some(title) = text_of(row.get_ref(14)?) else {
        return Ok(Read::Unreadable);
    };
    let Some(tags) = text_of(row.get_ref(17)?) else {
        return Ok(Read::Unreadable);
    };
    Ok(Read::Row(ClipRow {
        id: row.get(0)?,
        kind,
        hash,
        formats,
        source_app,
        copied_at: row.get(5)?,
        last_used_at: row.get(6)?,
        text_head,
        head_is_whole: row.get(8)?,
        line_breaks: u32::try_from(row.get::<_, i64>(9)?).unwrap_or(u32::MAX),
        width: u32::try_from(row.get::<_, i64>(11)?).unwrap_or(0),
        height: u32::try_from(row.get::<_, i64>(12)?).unwrap_or(0),
        pinned: row.get::<_, i64>(13)? != 0,
        title,
        text_bytes: u32::try_from(row.get::<_, i64>(15)?).unwrap_or(u32::MAX),
        has_image_text: row.get::<_, i64>(16)? != 0,
        tags,
    }))
}

fn skipped(count: u64) {
    if count > 0 {
        warn!(target: "flash::core", skipped = count, "unreadable clipboard rows ignored");
    }
}

impl ReaderConn {
    /// The newest `limit` clips by last use (`clip_recent`), each with its first 4096
    /// characters of text, and how many of them were skipped because a text is not UTF-8.
    pub fn load_recent_clips(&self, limit: usize) -> Result<(Vec<ClipRow>, u64), StoreError> {
        let load = |e| StoreError::sqlite("loading clipboard rows", e);
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self
            .db()
            .prepare_cached(&select_rows("ORDER BY last_used_at DESC, id DESC LIMIT ?1"))
            .map_err(load)?;
        let mut cursor = stmt.query([limit]).map_err(load)?;
        let mut rows = Vec::new();
        let mut bad = 0_u64;
        let mut unreadable = 0_u64;
        while let Some(row) = cursor.next().map_err(load)? {
            match clip_row(row).map_err(load)? {
                Read::Row(clip) => rows.push(clip),
                Read::Unknown => bad += 1,
                Read::Unreadable => unreadable += 1,
            }
        }
        drop(cursor);
        drop(stmt);
        // Load any pinned clips older than the newest `limit` so they never drop out of the mirror.
        let mut pin_stmt = self
            .db()
            .prepare_cached(&select_rows(
                "WHERE pinned != 0 ORDER BY last_used_at DESC, id DESC",
            ))
            .map_err(load)?;
        let mut pin_cursor = pin_stmt.query([]).map_err(load)?;
        while let Some(row) = pin_cursor.next().map_err(load)? {
            match clip_row(row).map_err(load)? {
                Read::Row(clip) => {
                    if !rows.iter().any(|existing| existing.id == clip.id) {
                        rows.push(clip);
                    }
                }
                Read::Unknown => bad += 1,
                Read::Unreadable => unreadable += 1,
            }
        }
        skipped(bad);
        Ok((rows, unreadable))
    }

    /// The largest `last_used_at` of any clip, unreadable rows included; `None` when there is no
    /// clip. The core seeds its use stamps past it, so a new stamp is never shared.
    pub fn newest_clip_use(&self) -> Result<Option<i64>, StoreError> {
        let load = |e| StoreError::sqlite("reading the newest clipboard use", e);
        self.db()
            .prepare_cached("SELECT max(last_used_at) FROM clip")
            .map_err(load)?
            .query_row([], |row| row.get(0))
            .map_err(load)
    }

    /// The clip with this hash and its whole text.
    pub fn clip_by_hash(&self, hash: &[u8; 32]) -> Result<Option<ClipFull>, StoreError> {
        let load = |e| StoreError::sqlite("reading a clipboard row", e);
        let mut stmt = self
            .db()
            .prepare_cached(
                "SELECT id, kind, hash, formats, source_app, copied_at, last_used_at, text \
                 FROM clip WHERE hash = ?1",
            )
            .map_err(load)?;
        let full = stmt
            .query_row([&hash[..]], |row| {
                let (kind, hash, formats, source_app) = match clip_identity(row)? {
                    Read::Row(id) => id,
                    Read::Unknown => return Ok(Read::Unknown),
                    Read::Unreadable => return Ok(Read::Unreadable),
                };
                let Some(text) = text_of(row.get_ref(7)?) else {
                    return Ok(Read::Unreadable);
                };
                Ok(Read::Row(ClipFull {
                    id: row.get(0)?,
                    kind,
                    hash,
                    formats,
                    source_app,
                    copied_at: row.get(5)?,
                    last_used_at: row.get(6)?,
                    text,
                }))
            })
            .optional()
            .map_err(load)?;
        Ok(full.and_then(|r| r.into_row(self)))
    }

    /// The clip with this hash as a mirror candidate.
    pub fn clip_head_by_hash(&self, hash: &[u8; 32]) -> Result<Option<ClipRow>, StoreError> {
        let load = |e| StoreError::sqlite("reading a clipboard row", e);
        let mut stmt = self
            .db()
            .prepare_cached(&select_rows("WHERE hash = ?1"))
            .map_err(load)?;
        let row = stmt
            .query_row([&hash[..]], clip_row)
            .optional()
            .map_err(load)?;
        Ok(row.and_then(|r| r.into_row(self)))
    }

    /// The clip with this row id as a mirror candidate (disk rows of the FTS phase).
    pub fn clip_row_by_id(&self, id: i64) -> Result<Option<ClipRow>, StoreError> {
        let load = |e| StoreError::sqlite("reading a clipboard row", e);
        let mut stmt = self
            .db()
            .prepare_cached(&select_rows("WHERE id = ?1"))
            .map_err(load)?;
        let row = stmt.query_row([id], clip_row).optional().map_err(load)?;
        Ok(row.and_then(|r| r.into_row(self)))
    }

    /// `(kind, formats)` of the clip with this hash, for the orphan sweep.
    pub fn clip_hash_formats(&self, hash: &[u8; 32]) -> Result<Option<(u8, u8)>, StoreError> {
        hash_formats(self.db(), hash)
    }

    /// Reads the stored recognized text of an image clip when `image_text_state == 2` and non-empty.
    pub fn clip_image_text(&self, hash: &[u8; 32]) -> Result<Option<String>, StoreError> {
        let load = |e| StoreError::sqlite("reading clip image text", e);
        let mut stmt = self
            .db()
            .prepare_cached("SELECT kind, image_text_state, image_text FROM clip WHERE hash = ?1")
            .map_err(load)?;
        let row = stmt
            .query_row([&hash[..]], |r| {
                let kind: i64 = r.get(0)?;
                let state: i64 = r.get(1)?;
                let text = text_of(r.get_ref(2)?).unwrap_or_default();
                Ok((kind, state, text))
            })
            .optional()
            .map_err(load)?;
        Ok(row.and_then(|(kind, state, text)| {
            (kind == i64::from(KIND_IMAGE)
                && state == i64::from(IMAGE_TEXT_READ)
                && !text.is_empty())
            .then_some(text)
        }))
    }

    /// Returns hashes of image clips still waiting for OCR (`image_text_state = 1`), newest first.
    pub fn wanted_image_clips(&self) -> Result<Vec<[u8; 32]>, StoreError> {
        let load = |e| StoreError::sqlite("loading wanted image clips", e);
        let mut stmt = self
            .db()
            .prepare_cached(
                "SELECT hash FROM clip WHERE kind = 2 AND image_text_state = 1 \
                 ORDER BY last_used_at DESC, id DESC",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut out = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            if let Some(hash) = hash_of(row.get_ref(0).map_err(load)?) {
                out.push(hash);
            }
        }
        Ok(out)
    }

    /// Runs one prepared, cached `MATCH` over the FTS table and hands every match to `visit` as
    /// `(id, last_used_at, hash)`, newest id first; `visit` returns false to stop. The
    /// plan streams (no temp b-tree), so stopping early really saves the rest of the work, and
    /// the hash is borrowed from SQLite, so a row costs no allocation.
    ///
    /// `fts_query` must come from the clipboard query builder, which quotes every atom.
    pub fn clip_fts_each(
        &self,
        fts_query: &str,
        clip_kinds: u32,
        mut visit: impl FnMut(i64, i64, &[u8]) -> bool,
    ) -> Result<(), StoreError> {
        let load = |e| StoreError::sqlite("searching clipboard history", e);
        let mut stmt = self.db().prepare_cached(FTS_EACH).map_err(load)?;
        let mut cursor = stmt
            .query((fts_query, i64::from(clip_kinds)))
            .map_err(load)?;
        while let Some(row) = cursor.next().map_err(load)? {
            let id: i64 = row.get(0).map_err(load)?;
            let last_used_at: i64 = row.get(1).map_err(load)?;
            let hash = match row.get_ref(2).map_err(load)? {
                ValueRef::Blob(bytes) => bytes,
                _ => &[],
            };
            if !visit(id, last_used_at, hash) {
                break;
            }
        }
        Ok(())
    }

    /// The query plan of `clip_fts_each`, one detail line per step, for the streaming test.
    #[cfg(test)]
    pub(crate) fn clip_fts_plan(
        &self,
        fts_query: &str,
        clip_kinds: u32,
    ) -> Result<Vec<String>, StoreError> {
        let load = |e| StoreError::sqlite("explaining a clipboard search", e);
        let mut stmt = self
            .db()
            .prepare(&format!("EXPLAIN QUERY PLAN {FTS_EACH}"))
            .map_err(load)?;
        let lines = stmt
            .query_map((fts_query, i64::from(clip_kinds)), |row| {
                row.get::<_, String>(3)
            })
            .map_err(load)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(load)?;
        Ok(lines)
    }
}

/// One `ClipPut` inside an open transaction: insert, or only raise `last_used_at` for a repeat,
/// and index a new text. Returns `true` when this write left an image clip newly wanted (`state = 1`).
pub(crate) fn put_clip(tx: &Transaction<'_>, put: &ClipPut) -> rusqlite::Result<bool> {
    let want_state = if put.kind == KIND_IMAGE && put.image_text_wanted {
        i64::from(IMAGE_TEXT_WANTED)
    } else {
        i64::from(IMAGE_TEXT_NOT_WANTED)
    };
    let inserted = tx.prepare_cached(INSERT_CLIP)?.execute((
        i64::from(put.kind),
        &put.text,
        &put.hash[..],
        i64::from(put.formats),
        &put.source_app,
        put.at_ms,
        i64::from(put.width),
        i64::from(put.height),
        want_state,
        &put.tags,
    ))?;
    if inserted == 0 {
        if let Some(id) = unreadable_row(tx, &put.hash)? {
            // The stored row cannot be read, so the fresh capture replaces it: otherwise the
            // repeat would only touch a row no start-up can load.
            tx.prepare_cached(HEAL_CLIP)?.execute((
                &put.hash[..],
                &put.text,
                &put.source_app,
                i64::from(put.formats),
                put.at_ms,
                want_state,
                &put.tags,
            ))?;
            tx.prepare_cached(DELETE_FTS)?.execute([id])?;
            if let Some(body) = &put.fts_body {
                tx.prepare_cached(INSERT_FTS)?.execute((id, body))?;
            }
            return Ok(want_state == i64::from(IMAGE_TEXT_WANTED));
        }
        // A repeat keeps its text, formats, source app and copied_at as first seen.
        tx.prepare_cached(TOUCH_CLIP)?
            .execute((&put.hash[..], put.at_ms))?;
        if want_state == i64::from(IMAGE_TEXT_WANTED) {
            let promoted = tx
                .prepare_cached(MARK_IMAGE_TEXT_WANTED)?
                .execute([&put.hash[..]])?;
            return Ok(promoted > 0);
        }
        return Ok(false);
    } else if let Some(body) = &put.fts_body {
        tx.prepare_cached(INSERT_FTS)?
            .execute((tx.last_insert_rowid(), body))?;
    }
    Ok(want_state == i64::from(IMAGE_TEXT_WANTED))
}

/// The id of the clip with this hash when its text or source app is not readable UTF-8 text.
/// Only a repeat copy pays this one lookup, never the key path.
fn unreadable_row(tx: &Transaction<'_>, hash: &[u8; 32]) -> rusqlite::Result<Option<i64>> {
    let mut stmt = tx.prepare_cached("SELECT id, text, source_app FROM clip WHERE hash = ?1")?;
    let row = stmt
        .query_row([&hash[..]], |row| {
            let readable = text_of(row.get_ref(1)?).is_some() && text_of(row.get_ref(2)?).is_some();
            Ok((row.get::<_, i64>(0)?, readable))
        })
        .optional()?;
    Ok(row.and_then(|(id, readable)| (!readable).then_some(id)))
}

/// Raises `last_used_at` of one clip; a missing row is a no-op.
pub(crate) fn touch_clip(
    tx: &Transaction<'_>,
    hash: &[u8; 32],
    at_ms: i64,
) -> rusqlite::Result<()> {
    tx.prepare_cached(TOUCH_CLIP)?.execute((&hash[..], at_ms))?;
    Ok(())
}

fn removed_row(row: &Row<'_>) -> rusqlite::Result<(i64, Option<RemovedClip>)> {
    let id: i64 = row.get(0)?;
    let clip = match (
        hash_of(row.get_ref(1)?),
        to_u8(row.get(2)?),
        to_u8(row.get(3)?),
    ) {
        (Some(hash), Some(kind), Some(formats)) => Some(RemovedClip {
            hash,
            kind,
            formats,
        }),
        _ => None,
    };
    Ok((id, clip))
}

fn hash_formats(conn: &Connection, hash: &[u8; 32]) -> Result<Option<(u8, u8)>, StoreError> {
    let load = |e| StoreError::sqlite("reading a clipboard row", e);
    let mut stmt = conn
        .prepare_cached("SELECT kind, formats FROM clip WHERE hash = ?1")
        .map_err(load)?;
    let row = stmt
        .query_row([&hash[..]], |row| {
            Ok(to_u8(row.get(0)?).zip(to_u8(row.get(1)?)))
        })
        .optional()
        .map_err(load)?;
    Ok(row.flatten())
}

impl WriterConn {
    /// `(kind, formats)` of the clip with this hash; the writer's own sweep asks it.
    pub fn clip_hash_formats(&self, hash: &[u8; 32]) -> Result<Option<(u8, u8)>, StoreError> {
        hash_formats(&self.conn, hash)
    }

    /// Applies many captures in one transaction (bench and test seeding).
    pub fn put_clips(&mut self, puts: &[ClipPut]) -> Result<(), StoreError> {
        let write = |e| StoreError::sqlite("writing clipboard rows", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        for put in puts {
            put_clip(&tx, put).map_err(write)?;
        }
        tx.commit().map_err(write)
    }

    /// Deletes the clip with this hash and its FTS row in one transaction; returns what was
    /// removed, `None` when no row has the hash.
    pub fn remove_clip(&mut self, hash: &[u8; 32]) -> Result<Option<RemovedClip>, StoreError> {
        let write = |e| StoreError::sqlite("removing a clipboard row", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let removed = tx
            .prepare_cached("DELETE FROM clip WHERE hash = ?1 RETURNING id, hash, kind, formats")
            .map_err(write)?
            .query_row([&hash[..]], removed_row)
            .optional()
            .map_err(write)?;
        let mut out = None;
        if let Some((id, clip)) = removed {
            // Delete from FTS unconditionally: a titled image clip also carries an FTS row, and
            // contentless_delete = 1 makes deleting an absent rowid a safe no-op.
            tx.prepare_cached(DELETE_FTS)
                .and_then(|mut s| s.execute([id]))
                .map_err(write)?;
            out = clip;
        }
        tx.commit().map_err(write)?;
        Ok(out)
    }

    /// Sets or clears the `title` of one clip and updates its FTS row in one transaction.
    /// Returns `true` when the clip existed, `false` when no row has `hash`.
    pub fn set_clip_title(
        &mut self,
        hash: &[u8; 32],
        title: &str,
        make_fts_body: impl FnOnce(&str, &str, &str, u8) -> Option<String>,
    ) -> Result<bool, StoreError> {
        let write = |e| StoreError::sqlite("updating clipboard title", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let existing: Option<(i64, i64, String, String)> = tx
            .prepare_cached(
                "SELECT id, kind, text, CASE WHEN image_text_state = 2 THEN image_text ELSE '' END \
                 FROM clip WHERE hash = ?1",
            )
            .map_err(write)?
            .query_row([&hash[..]], |row| {
                let text = text_of(row.get_ref(2)?).unwrap_or_default();
                let image_text = text_of(row.get_ref(3)?).unwrap_or_default();
                Ok((row.get(0)?, row.get(1)?, text, image_text))
            })
            .optional()
            .map_err(write)?;
        let Some((id, kind_raw, text, image_text)) = existing else {
            return Ok(false);
        };
        tx.prepare_cached("UPDATE clip SET title = ?2 WHERE id = ?1")
            .map_err(write)?
            .execute((id, title))
            .map_err(write)?;
        tx.prepare_cached(DELETE_FTS)
            .and_then(|mut s| s.execute([id]))
            .map_err(write)?;
        let kind = to_u8(kind_raw).unwrap_or(0);
        if let Some(body) = make_fts_body(title, &text, &image_text, kind) {
            tx.prepare_cached(INSERT_FTS)
                .and_then(|mut s| s.execute((id, body)))
                .map_err(write)?;
        }
        tx.commit().map_err(write)?;
        Ok(true)
    }

    /// Stores OCR text and state (`2` read or `3` not readable) for an image clip still in state
    /// `1` (wanted) and updates its `clip_fts` row in one transaction.
    pub fn set_clip_image_text(
        &mut self,
        hash: &[u8; 32],
        state: u8,
        text: &str,
        make_fts_body: impl FnOnce(&str, &str) -> Option<String>,
    ) -> Result<ClipImageTextSaved, StoreError> {
        let write = |e| StoreError::sqlite("saving clip image text", e);
        let effective_state = if state == IMAGE_TEXT_READ {
            IMAGE_TEXT_READ
        } else {
            IMAGE_TEXT_NOT_READ
        };
        let stored_text = if effective_state == IMAGE_TEXT_READ {
            text
        } else {
            ""
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let existing: Option<(i64, String)> = tx
            .prepare_cached(
                "SELECT id, title FROM clip WHERE hash = ?1 AND kind = 2 AND image_text_state = 1",
            )
            .map_err(write)?
            .query_row([&hash[..]], |row| {
                let title = text_of(row.get_ref(1)?).unwrap_or_default();
                Ok((row.get(0)?, title))
            })
            .optional()
            .map_err(write)?;
        let Some((id, title)) = existing else {
            return Ok(ClipImageTextSaved::Ignored);
        };
        tx.prepare_cached("UPDATE clip SET image_text_state = ?2, image_text = ?3 WHERE id = ?1")
            .map_err(write)?
            .execute((id, i64::from(effective_state), stored_text))
            .map_err(write)?;
        tx.prepare_cached(DELETE_FTS)
            .and_then(|mut s| s.execute([id]))
            .map_err(write)?;
        if let Some(body) = make_fts_body(&title, stored_text) {
            tx.prepare_cached(INSERT_FTS)
                .and_then(|mut s| s.execute((id, body)))
                .map_err(write)?;
        }
        tx.commit().map_err(write)?;
        Ok(ClipImageTextSaved::Saved {
            has_text: effective_state == IMAGE_TEXT_READ && !stored_text.is_empty(),
        })
    }

    /// Resets every image clip back to `image_text_state = 0` with empty `image_text` and removes
    /// their image-text FTS rows (keeping any user-assigned title indexed).
    pub fn clear_all_clip_image_text(
        &mut self,
        make_title_fts: impl Fn(&str) -> Option<String>,
    ) -> Result<u64, StoreError> {
        let write = |e| StoreError::sqlite("clearing clip image text", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let mut rows: Vec<(i64, String)> = Vec::new();
        {
            let mut stmt = tx
                .prepare_cached(
                    "SELECT id, title FROM clip \
                     WHERE kind = 2 AND (image_text_state != 0 OR image_text != '')",
                )
                .map_err(write)?;
            let mut cursor = stmt.query([]).map_err(write)?;
            while let Some(row) = cursor.next().map_err(write)? {
                let id: i64 = row.get(0).map_err(write)?;
                let title = text_of(row.get_ref(1).map_err(write)?).unwrap_or_default();
                rows.push((id, title));
            }
        }
        let count = u64::try_from(rows.len()).unwrap_or(u64::MAX);
        if !rows.is_empty() {
            let mut reset = tx
                .prepare_cached(
                    "UPDATE clip SET image_text_state = 0, image_text = '' WHERE id = ?1",
                )
                .map_err(write)?;
            let mut del_fts = tx.prepare_cached(DELETE_FTS).map_err(write)?;
            let mut ins_fts = tx.prepare_cached(INSERT_FTS).map_err(write)?;
            for (id, title) in rows {
                reset.execute([id]).map_err(write)?;
                del_fts.execute([id]).map_err(write)?;
                if let Some(body) = make_title_fts(&title) {
                    ins_fts.execute((id, body)).map_err(write)?;
                }
            }
        }
        tx.commit().map_err(write)?;
        Ok(count)
    }

    /// Deletes every unpinned clip last used at or after `since_ms` and their FTS rows in one
    /// transaction; returns what was removed.
    pub fn delete_recent_clips(&mut self, since_ms: i64) -> Result<Vec<RemovedClip>, StoreError> {
        let write = |e| StoreError::sqlite("deleting recent clipboard rows", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let mut removed = Vec::new();
        delete_matching_clips(
            &tx,
            "DELETE FROM clip WHERE pinned = 0 AND last_used_at >= ?1 RETURNING id, hash, kind, formats",
            [since_ms],
            &mut removed,
        )
        .map_err(write)?;
        tx.commit().map_err(write)?;
        Ok(removed)
    }

    /// Sets or clears the `pinned` flag of one clip in one transaction, enforcing `max_pinned`.
    pub fn set_clip_pinned(
        &mut self,
        hash: &[u8; 32],
        pinned: bool,
        max_pinned: usize,
    ) -> Result<SetClipPinned, StoreError> {
        let write = |e| StoreError::sqlite("updating clipboard pin state", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let current: Option<i64> = tx
            .prepare_cached("SELECT pinned FROM clip WHERE hash = ?1")
            .map_err(write)?
            .query_row([&hash[..]], |row| row.get(0))
            .optional()
            .map_err(write)?;
        let Some(current) = current else {
            return Ok(SetClipPinned::NotFound);
        };
        if (current != 0) == pinned {
            return Ok(SetClipPinned::Unchanged);
        }
        if pinned {
            let count: i64 = tx
                .prepare_cached("SELECT count(*) FROM clip WHERE pinned != 0")
                .map_err(write)?
                .query_row([], |row| row.get(0))
                .map_err(write)?;
            if usize::try_from(count).unwrap_or(usize::MAX) >= max_pinned {
                return Ok(SetClipPinned::CapReached);
            }
        }
        tx.prepare_cached("UPDATE clip SET pinned = ?2 WHERE hash = ?1")
            .map_err(write)?
            .execute((&hash[..], i64::from(pinned)))
            .map_err(write)?;
        tx.commit().map_err(write)?;
        Ok(SetClipPinned::Updated)
    }

    /// Deletes every clip `mode` names and their FTS rows in one transaction; returns what was
    /// removed.
    pub fn clear_clips(&mut self, mode: ClipClear) -> Result<Vec<RemovedClip>, StoreError> {
        let write = |e| StoreError::sqlite("clearing clipboard rows", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let mut removed = Vec::new();
        match mode {
            ClipClear::All => {
                for (_, clip) in delete_returning(
                    &tx,
                    "DELETE FROM clip RETURNING id, hash, kind, formats",
                    [],
                )
                .map_err(write)?
                {
                    removed.extend(clip);
                }
                tx.execute("INSERT INTO clip_fts (clip_fts) VALUES ('delete-all')", [])
                    .map_err(write)?;
            }
            ClipClear::LastUsedBefore(ms) => {
                delete_matching_clips(
                    &tx,
                    "DELETE FROM clip WHERE last_used_at < ?1 RETURNING id, hash, kind, formats",
                    [ms],
                    &mut removed,
                )
                .map_err(write)?;
            }
            ClipClear::Unpinned => {
                delete_matching_clips(
                    &tx,
                    "DELETE FROM clip WHERE pinned = 0 RETURNING id, hash, kind, formats",
                    [],
                    &mut removed,
                )
                .map_err(write)?;
            }
            ClipClear::UnpinnedLastUsedBefore(ms) => {
                delete_matching_clips(
                    &tx,
                    "DELETE FROM clip WHERE pinned = 0 AND last_used_at < ?1 RETURNING id, hash, kind, formats",
                    [ms],
                    &mut removed,
                )
                .map_err(write)?;
            }
        }
        tx.commit().map_err(write)?;
        Ok(removed)
    }
}

// Deletes matching FTS rows; a titled image clip may also carry an FTS row, and
// `contentless_delete = 1` makes deleting an absent rowid a no-op.

/// Runs a `DELETE ... RETURNING id, hash, kind, formats` statement, deletes the matching FTS rows,
/// and appends every readable `RemovedClip` to `removed`.
fn delete_matching_clips<P: rusqlite::Params>(
    tx: &rusqlite::Transaction<'_>,
    sql: &str,
    params: P,
    removed: &mut Vec<RemovedClip>,
) -> rusqlite::Result<()> {
    let mut ids = Vec::new();
    for (id, clip) in delete_returning(tx, sql, params)? {
        ids.push(id);
        removed.extend(clip);
    }
    let mut delete = tx.prepare_cached(DELETE_FTS)?;
    for id in ids {
        delete.execute([id])?;
    }
    Ok(())
}

/// Runs a `DELETE ... RETURNING id, hash, kind, formats` statement and drains every row so the
/// statement always finishes before commit.
fn delete_returning<P: rusqlite::Params>(
    tx: &rusqlite::Transaction<'_>,
    sql: &str,
    params: P,
) -> rusqlite::Result<Vec<(i64, Option<RemovedClip>)>> {
    let mut stmt = tx.prepare(sql)?;
    let mut cursor = stmt.query(params)?;
    let mut out = Vec::new();
    while let Some(row) = cursor.next()? {
        out.push(removed_row(row)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
