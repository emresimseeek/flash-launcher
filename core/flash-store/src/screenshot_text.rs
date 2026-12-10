//! Stored OCR text for screenshot files (`screenshot_text` and `screenshot_fts`).
//!
//! Nothing here logs file paths or recognized text; counts only.

use std::collections::{HashMap, HashSet};

use rusqlite::types::ValueRef;
use rusqlite::{OptionalExtension, TransactionBehavior};

use crate::clips::{IMAGE_TEXT_NOT_READ, IMAGE_TEXT_READ};
use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn, text_of};

const INSERT_FTS: &str = "INSERT INTO screenshot_fts (rowid, body) VALUES (?1, ?2)";
const DELETE_FTS: &str = "DELETE FROM screenshot_fts WHERE rowid = ?1";
const FTS_EACH: &str = "SELECT st.id, st.path FROM screenshot_fts \
    JOIN screenshot_text AS st ON st.id = screenshot_fts.rowid \
    WHERE screenshot_fts MATCH ?1 \
    ORDER BY screenshot_fts.rowid DESC";

/// Stored metadata for one screenshot path, read when the screenshots scope is fed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotTextMeta {
    /// File size in bytes when text was recognized.
    pub size_bytes: u64,
    /// File creation timestamp in Unix ms when text was recognized.
    pub created_ms: i64,
    /// Recognition state (`2` read, `3` not readable).
    pub state: u8,
    /// True when `state == 2` and recognized text is non-empty.
    pub has_text: bool,
}

impl ReaderConn {
    /// Loads stored OCR metadata for `paths` keyed by path string.
    pub fn screenshot_text_metas(
        &self,
        paths: &[&str],
    ) -> Result<HashMap<String, ScreenshotTextMeta>, StoreError> {
        if paths.is_empty() {
            return Ok(HashMap::new());
        }
        let load = |e| StoreError::sqlite("reading screenshot text metadata", e);
        let mut stmt = self
            .db()
            .prepare_cached(
                "SELECT size_bytes, created_ms, state, (state = 2 AND text != '') \
                 FROM screenshot_text WHERE path = ?1",
            )
            .map_err(load)?;
        let mut out = HashMap::with_capacity(paths.len());
        for &path in paths {
            let row = stmt
                .query_row([path], |r| {
                    let size_raw: i64 = r.get(0)?;
                    let created_ms: i64 = r.get(1)?;
                    let state_raw: i64 = r.get(2)?;
                    let has_text: bool = r.get(3)?;
                    Ok((
                        u64::try_from(size_raw).unwrap_or(0),
                        created_ms,
                        u8::try_from(state_raw).unwrap_or(0),
                        has_text,
                    ))
                })
                .optional()
                .map_err(load)?;
            if let Some((size_bytes, created_ms, state, has_text)) = row {
                out.insert(
                    path.to_owned(),
                    ScreenshotTextMeta {
                        size_bytes,
                        created_ms,
                        state,
                        has_text,
                    },
                );
            }
        }
        Ok(out)
    }

    /// Reads the stored recognized text for `path` when `state == 2` and text is non-empty.
    pub fn screenshot_text_by_path(&self, path: &str) -> Result<Option<String>, StoreError> {
        let load = |e| StoreError::sqlite("reading screenshot text", e);
        let mut stmt = self
            .db()
            .prepare_cached("SELECT state, text FROM screenshot_text WHERE path = ?1")
            .map_err(load)?;
        let row = stmt
            .query_row([path], |r| {
                let state: i64 = r.get(0)?;
                let text = text_of(r.get_ref(1)?).unwrap_or_default();
                Ok((state, text))
            })
            .optional()
            .map_err(load)?;
        Ok(row.and_then(|(state, text)| {
            (state == i64::from(IMAGE_TEXT_READ) && !text.is_empty()).then_some(text)
        }))
    }

    /// Streams FTS5 matches over `screenshot_fts`, calling `visit(id, path)` newest rowid first;
    /// stops when `visit` returns `false`.
    ///
    /// `fts_query` must come from the shared FTS query builder.
    pub fn screenshot_fts_each(
        &self,
        fts_query: &str,
        mut visit: impl FnMut(i64, &str) -> bool,
    ) -> Result<(), StoreError> {
        let load = |e| StoreError::sqlite("searching screenshot text", e);
        let mut stmt = self.db().prepare_cached(FTS_EACH).map_err(load)?;
        let mut cursor = stmt.query([fts_query]).map_err(load)?;
        while let Some(row) = cursor.next().map_err(load)? {
            let id: i64 = row.get(0).map_err(load)?;
            let path = match row.get_ref(1).map_err(load)? {
                ValueRef::Text(bytes) => std::str::from_utf8(bytes).unwrap_or(""),
                _ => "",
            };
            if !path.is_empty() && !visit(id, path) {
                break;
            }
        }
        Ok(())
    }
}

impl WriterConn {
    /// Stores OCR text and state (`2` read or `3` not readable) for one screenshot file and
    /// updates its `screenshot_fts` row in one transaction.
    pub fn save_screenshot_text(
        &mut self,
        path: &str,
        size_bytes: u64,
        created_ms: i64,
        state: u8,
        text: &str,
        fts_body: Option<&str>,
    ) -> Result<bool, StoreError> {
        let write = |e| StoreError::sqlite("saving screenshot text", e);
        let size_i64 = i64::try_from(size_bytes).unwrap_or(i64::MAX);
        let effective_state = if state == IMAGE_TEXT_READ {
            i64::from(IMAGE_TEXT_READ)
        } else {
            i64::from(IMAGE_TEXT_NOT_READ)
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let existing_id: Option<i64> = tx
            .prepare_cached("SELECT id FROM screenshot_text WHERE path = ?1")
            .map_err(write)?
            .query_row([path], |r| r.get(0))
            .optional()
            .map_err(write)?;
        let id = if let Some(id) = existing_id {
            tx.prepare_cached(
                "UPDATE screenshot_text SET size_bytes = ?2, created_ms = ?3, state = ?4, text = ?5 \
                 WHERE id = ?1",
            )
            .map_err(write)?
            .execute((id, size_i64, created_ms, effective_state, text))
            .map_err(write)?;
            tx.prepare_cached(DELETE_FTS)
                .and_then(|mut s| s.execute([id]))
                .map_err(write)?;
            id
        } else {
            tx.prepare_cached(
                "INSERT INTO screenshot_text (path, size_bytes, created_ms, state, text) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(write)?
            .execute((path, size_i64, created_ms, effective_state, text))
            .map_err(write)?;
            tx.last_insert_rowid()
        };
        if let Some(body) = fts_body.filter(|b| !b.is_empty()) {
            tx.prepare_cached(INSERT_FTS)
                .and_then(|mut s| s.execute((id, body)))
                .map_err(write)?;
        }
        tx.commit().map_err(write)?;
        Ok(!text.is_empty() && effective_state == i64::from(IMAGE_TEXT_READ))
    }

    /// Deletes stale screenshot rows (whose size or creation time changed) and prunes rows whose
    /// `created_ms >= min_created_ms` and whose path is absent from `keep_paths`, removing their
    /// FTS rows in the same transaction.
    pub fn sync_screenshot_texts(
        &mut self,
        stale_paths: &[String],
        min_created_ms: i64,
        keep_paths: &HashSet<String>,
    ) -> Result<u64, StoreError> {
        let write = |e| StoreError::sqlite("pruning screenshot text rows", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let mut to_delete: Vec<i64> = Vec::new();
        {
            let mut by_path = tx
                .prepare_cached("SELECT id FROM screenshot_text WHERE path = ?1")
                .map_err(write)?;
            for path in stale_paths {
                if let Some(id) = by_path
                    .query_row([path.as_str()], |r| r.get::<_, i64>(0))
                    .optional()
                    .map_err(write)?
                {
                    to_delete.push(id);
                }
            }
        }
        {
            let mut in_range = tx
                .prepare_cached("SELECT id, path FROM screenshot_text WHERE created_ms >= ?1")
                .map_err(write)?;
            let mut cursor = in_range.query([min_created_ms]).map_err(write)?;
            while let Some(row) = cursor.next().map_err(write)? {
                let id: i64 = row.get(0).map_err(write)?;
                let path = text_of(row.get_ref(1).map_err(write)?).unwrap_or_default();
                if !keep_paths.contains(&path) && !to_delete.contains(&id) {
                    to_delete.push(id);
                }
            }
        }
        let mut deleted = 0_u64;
        if !to_delete.is_empty() {
            let mut del_row = tx
                .prepare_cached("DELETE FROM screenshot_text WHERE id = ?1")
                .map_err(write)?;
            let mut del_fts = tx.prepare_cached(DELETE_FTS).map_err(write)?;
            for id in to_delete {
                deleted += u64::try_from(del_row.execute([id]).map_err(write)?).unwrap_or(0);
                del_fts.execute([id]).map_err(write)?;
            }
        }
        tx.commit().map_err(write)?;
        Ok(deleted)
    }

    /// Empties `screenshot_text` and wipes `screenshot_fts` with `delete-all` in one transaction.
    pub fn clear_all_screenshot_text(&mut self) -> Result<u64, StoreError> {
        let write = |e| StoreError::sqlite("clearing screenshot text rows", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let count = tx
            .execute("DELETE FROM screenshot_text", [])
            .map_err(write)?;
        tx.execute(
            "INSERT INTO screenshot_fts (screenshot_fts) VALUES ('delete-all')",
            [],
        )
        .map_err(write)?;
        tx.commit().map_err(write)?;
        Ok(u64::try_from(count).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::clips::{IMAGE_TEXT_NOT_READ, IMAGE_TEXT_READ};
    use crate::open::{open_reader, start};
    use crate::test_support::{DAY, temp_dir};

    #[test]
    fn save_search_prune_and_clear_screenshot_texts() {
        let dir = temp_dir("screenshot-text-roundtrip");
        let mut started = start(&dir, DAY, 20_000.0, 90.0).unwrap();
        let reader = open_reader(&dir).unwrap();

        assert!(
            started
                .writer
                .save_screenshot_text(
                    "/tmp/s1.png",
                    100,
                    1000,
                    IMAGE_TEXT_READ,
                    "Error 503",
                    Some("error 503"),
                )
                .unwrap()
        );
        assert!(
            !started
                .writer
                .save_screenshot_text("/tmp/s2.png", 200, 2000, IMAGE_TEXT_NOT_READ, "", None)
                .unwrap()
        );
        assert!(
            started
                .writer
                .save_screenshot_text(
                    "/tmp/old.png",
                    300,
                    500,
                    IMAGE_TEXT_READ,
                    "Older error",
                    Some("older error"),
                )
                .unwrap()
        );

        let metas = reader
            .screenshot_text_metas(&["/tmp/s1.png", "/tmp/s2.png", "/tmp/missing.png"])
            .unwrap();
        assert_eq!(metas.len(), 2);
        assert!(metas["/tmp/s1.png"].has_text);
        assert_eq!(metas["/tmp/s1.png"].state, IMAGE_TEXT_READ);
        assert!(!metas["/tmp/s2.png"].has_text);
        assert_eq!(metas["/tmp/s2.png"].state, IMAGE_TEXT_NOT_READ);

        assert_eq!(
            reader.screenshot_text_by_path("/tmp/s1.png").unwrap(),
            Some("Error 503".to_owned())
        );
        assert_eq!(reader.screenshot_text_by_path("/tmp/s2.png").unwrap(), None);

        let mut hits = Vec::new();
        reader
            .screenshot_fts_each("\"error\"*", |_, path| {
                hits.push(path.to_owned());
                true
            })
            .unwrap();
        assert_eq!(hits, vec!["/tmp/old.png", "/tmp/s1.png"]);

        // Prune with min_created_ms = 1000 keeping only /tmp/s2.png: /tmp/s1.png is pruned,
        // /tmp/old.png (created_ms 500 < 1000) stays.
        let keep = HashSet::from(["/tmp/s2.png".to_owned()]);
        let pruned = started
            .writer
            .sync_screenshot_texts(&[], 1000, &keep)
            .unwrap();
        assert_eq!(pruned, 1);
        assert_eq!(reader.screenshot_text_by_path("/tmp/s1.png").unwrap(), None);
        assert_eq!(
            reader.screenshot_text_by_path("/tmp/old.png").unwrap(),
            Some("Older error".to_owned())
        );

        // Clear-all removes everything and wipes FTS.
        let cleared = started.writer.clear_all_screenshot_text().unwrap();
        assert_eq!(cleared, 2);
        let mut after_clear = Vec::new();
        reader
            .screenshot_fts_each("\"error\"*", |_, path| {
                after_clear.push(path.to_owned());
                true
            })
            .unwrap();
        assert_eq!(after_clear.len(), 0);
    }
}
