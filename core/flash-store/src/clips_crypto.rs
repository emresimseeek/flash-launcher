//! Clipboard at-rest encryption migration, FTS scrub/rebuild, and tag persistence helpers.
//!
//! Kept separate from `clips.rs` so both modules stay compact and focused. Nothing here logs
//! clip text, titles, tags, or source apps.

use rusqlite::TransactionBehavior;

use crate::error::StoreError;
use crate::open::{WriterConn, text_of};

/// Raw stored columns of one clip row, used during in-place encryption/decryption migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipStoredRow {
    /// Internal SQLite row id (also the `clip_fts` rowid).
    pub id: i64,
    /// 1 text, 2 image, 3 files.
    pub kind: u8,
    /// Blake3 content hash.
    pub hash: [u8; 32],
    /// Format bits (`1` html, `2` rtf).
    pub formats: u8,
    /// Stored `text` column (plaintext or ciphertext).
    pub text: String,
    /// Stored `source_app` column (plaintext or ciphertext).
    pub source_app: String,
    /// Stored `title` column (plaintext or ciphertext).
    pub title: String,
    /// Stored `image_text` column (plaintext or ciphertext).
    pub image_text: String,
    /// Image text OCR state (`0..=3`).
    pub image_text_state: u8,
    /// Stored `tags` column (LF-joined plaintext tags or ciphertext).
    pub tags: String,
}

/// Rewritten columns for one clip row during in-place encryption/decryption migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRewrittenRow {
    /// Internal SQLite row id.
    pub id: i64,
    /// New `text` column value.
    pub text: String,
    /// New `source_app` column value.
    pub source_app: String,
    /// New `title` column value.
    pub title: String,
    /// New `image_text` column value.
    pub image_text: String,
    /// New `tags` column value.
    pub tags: String,
    /// Optional folded FTS body to re-insert (`None` when migrating to encrypted at rest).
    pub fts_body: Option<String>,
}

const DELETE_ALL_FTS: &str = "INSERT INTO clip_fts (clip_fts) VALUES ('delete-all')";
const INSERT_FTS: &str = "INSERT INTO clip_fts (rowid, body) VALUES (?1, ?2)";

impl WriterConn {
    /// Loads every clip row's text and metadata columns for an encryption or decryption migration.
    pub fn load_all_clips_for_migration(&self) -> Result<Vec<ClipStoredRow>, StoreError> {
        let load = |e| StoreError::sqlite("loading clipboard rows for migration", e);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, hash, formats, text, source_app, title, image_text, \
                 image_text_state, tags FROM clip ORDER BY id ASC",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut out = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            let rusqlite::types::ValueRef::Blob(hash_blob) = row.get_ref(2).map_err(load)? else {
                continue;
            };
            let Ok(hash) = <[u8; 32]>::try_from(hash_blob) else {
                continue;
            };
            let kind = u8::try_from(row.get::<_, i64>(1).map_err(load)?).unwrap_or(1);
            let formats = u8::try_from(row.get::<_, i64>(3).map_err(load)?).unwrap_or(0);
            let text = text_of(row.get_ref(4).map_err(load)?).unwrap_or_default();
            let source_app = text_of(row.get_ref(5).map_err(load)?).unwrap_or_default();
            let title = text_of(row.get_ref(6).map_err(load)?).unwrap_or_default();
            let image_text = text_of(row.get_ref(7).map_err(load)?).unwrap_or_default();
            let image_text_state = u8::try_from(row.get::<_, i64>(8).map_err(load)?).unwrap_or(0);
            let tags = text_of(row.get_ref(9).map_err(load)?).unwrap_or_default();
            out.push(ClipStoredRow {
                id: row.get(0).map_err(load)?,
                kind,
                hash,
                formats,
                text,
                source_app,
                title,
                image_text,
                image_text_state,
                tags,
            });
        }
        Ok(out)
    }

    /// Rewrites all clip columns and replaces `clip_fts` atomically inside one transaction.
    ///
    /// When `scrub_pages` is true (migrating to encrypted at rest), runs `VACUUM` and truncates
    /// the WAL afterwards so no freed SQLite pages or WAL frames retain old plaintext bytes.
    pub fn apply_clip_migration(
        &mut self,
        rows: &[ClipRewrittenRow],
        scrub_pages: bool,
    ) -> Result<(), StoreError> {
        let write = |e| StoreError::sqlite("migrating clipboard encryption", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        {
            let mut update = tx
                .prepare_cached(
                    "UPDATE clip SET text = ?2, source_app = ?3, title = ?4, \
                     image_text = ?5, tags = ?6 WHERE id = ?1",
                )
                .map_err(write)?;
            for row in rows {
                update
                    .execute((
                        row.id,
                        &row.text,
                        &row.source_app,
                        &row.title,
                        &row.image_text,
                        &row.tags,
                    ))
                    .map_err(write)?;
            }
        }
        tx.execute(DELETE_ALL_FTS, []).map_err(write)?;
        {
            let mut ins_fts = tx.prepare_cached(INSERT_FTS).map_err(write)?;
            for row in rows {
                if let Some(body) = &row.fts_body
                    && !body.is_empty()
                {
                    ins_fts.execute((row.id, body)).map_err(write)?;
                }
            }
        }
        tx.commit().map_err(write)?;
        if scrub_pages {
            // Rebuild the database file so freed pages and old FTS segments cannot retain plaintext.
            self.conn.execute_batch("VACUUM;").map_err(write)?;
            let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        Ok(())
    }
}
