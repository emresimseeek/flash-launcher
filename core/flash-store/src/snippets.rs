//! The snippet table, owned by the snippets plugin. Nothing here logs a
//! name, keyword or text; counts only.

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, load_rows, text_of};

const UPSERT_SNIPPET: &str = "INSERT INTO snippet (id, name, keyword, text, tags, sync_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
     ON CONFLICT (id) DO UPDATE SET name = excluded.name, keyword = excluded.keyword, \
     text = excluded.text, tags = excluded.tags, sync_id = COALESCE(excluded.sync_id, snippet.sync_id)";
const SET_SNIPPET_SYNC_ID: &str = "UPDATE snippet SET sync_id = ?2 WHERE id = ?1";
const DELETE_SNIPPET: &str = "DELETE FROM snippet WHERE id = ?1";

pub(crate) fn put_snippet(
    tx: &Transaction<'_>,
    id: i64,
    name: &str,
    keyword: &str,
    text: &str,
    tags: &str,
    sync_id: Option<&str>,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_SNIPPET)?
        .execute((id, name, keyword, text, tags, sync_id))?;
    Ok(())
}

pub(crate) fn set_snippet_sync_id(
    tx: &Transaction<'_>,
    id: i64,
    sync_id: &str,
) -> rusqlite::Result<()> {
    tx.prepare_cached(SET_SNIPPET_SYNC_ID)?
        .execute((id, sync_id))?;
    Ok(())
}

pub(crate) fn delete_snippet(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_SNIPPET)?.execute([id])?;
    Ok(())
}

/// One stored snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetRow {
    /// Never reused, even after the row is deleted (AUTOINCREMENT).
    pub id: i64,
    /// What the user calls it; the root row's title.
    pub name: String,
    /// The typed trigger, matched exactly and case-sensitively.
    pub keyword: String,
    /// What the keyword expands to; plain text.
    pub text: String,
    /// LF-joined tags; empty when none.
    pub tags: String,
    /// Portable 128-bit lowercase hex sync record id when assigned.
    pub sync_id: Option<String>,
}

impl ReaderConn {
    /// Every readable snippet by id, the next id (`max(sqlite_sequence.seq, max(id)) + 1` over every
    /// row, readable or not, at least 1: the quicklink rule) and how many rows were skipped
    /// because a text is not UTF-8.
    pub fn load_snippets(&self) -> Result<(Vec<SnippetRow>, i64, u64), StoreError> {
        load_rows(
            self.db(),
            "loading snippets",
            "SELECT id, name, keyword, text, tags, sync_id FROM snippet ORDER BY id",
            "snippet",
            |row| {
                let (Some(name), Some(keyword), Some(text), Some(tags)) = (
                    text_of(row.get_ref(1)?),
                    text_of(row.get_ref(2)?),
                    text_of(row.get_ref(3)?),
                    text_of(row.get_ref(4)?),
                ) else {
                    return Ok(None);
                };
                let sync_id = match row.get_ref(5)? {
                    rusqlite::types::ValueRef::Null => None,
                    other => Some(match text_of(other) {
                        Some(s) => s,
                        None => return Ok(None),
                    }),
                };
                Ok(Some(SnippetRow {
                    id: row.get(0)?,
                    name,
                    keyword,
                    text,
                    tags,
                    sync_id,
                }))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SnippetRow;
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn put(id: i64, keyword: &str, text: &str) -> WriteOp {
        WriteOp::SnippetPut {
            id,
            name: format!("snippet {id}"),
            keyword: keyword.to_owned(),
            text: text.to_owned(),
            tags: String::new(),
            sync_id: None,
        }
    }

    #[test]
    fn a_fresh_database_has_no_snippets_and_starts_at_one() {
        let dir = temp_dir("sn-fresh");
        let _w = open(&dir, DAY).unwrap().writer;
        let (rows, next, _) = open_reader(&dir).unwrap().load_snippets().unwrap();
        assert_eq!(rows.len(), 0);
        assert_eq!(next, 1);
    }

    #[test]
    fn put_upserts_and_delete_deletes() {
        let dir = temp_dir("sn-upsert");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[put(1, "@@mail", "someone@example.com"), put(2, ";çay", "x")])
            .unwrap();
        let turkish = "Günaydın,\nçay hazır.\r\n\tİyi çalışmalar";
        w.apply(&[put(1, ";imza", turkish), WriteOp::SnippetDelete { id: 2 }])
            .unwrap();
        let (rows, next, _) = open_reader(&dir).unwrap().load_snippets().unwrap();
        assert_eq!(
            rows,
            vec![SnippetRow {
                id: 1,
                name: "snippet 1".into(),
                keyword: ";imza".into(),
                text: turkish.into(),
                tags: String::new(),
                sync_id: None,
            }]
        );
        assert_eq!(next, 3, "the deleted id 2 is remembered");
    }

    #[test]
    fn the_next_id_survives_deleting_the_highest_row() {
        let dir = temp_dir("sn-seq");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[put(1, ";a", "a"), put(2, ";b", "b"), put(7, ";c", "c")])
            .unwrap();
        w.apply(&[WriteOp::SnippetDelete { id: 7 }]).unwrap();
        let (rows, next, _) = open_reader(&dir).unwrap().load_snippets().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(next, 8);
    }
}
