//! The quicklink table, owned by the quicklinks plugin. Nothing here
//! logs a name or URL; counts only.

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, load_rows, text_of};

const UPSERT_QUICKLINK: &str = "INSERT INTO quicklink (id, name, url_template, open_with, tags, sync_id, opens_in, prefer_existing_tab) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
     ON CONFLICT (id) DO UPDATE SET name = excluded.name, url_template = excluded.url_template, \
     open_with = excluded.open_with, tags = excluded.tags, \
     sync_id = COALESCE(excluded.sync_id, quicklink.sync_id), \
     opens_in = excluded.opens_in, \
     prefer_existing_tab = excluded.prefer_existing_tab";
const SET_QUICKLINK_SYNC_ID: &str = "UPDATE quicklink SET sync_id = ?2 WHERE id = ?1";
const DELETE_QUICKLINK: &str = "DELETE FROM quicklink WHERE id = ?1";
const MARK_QUICKLINK_SEED: &str = "INSERT OR IGNORE INTO quicklink_seed (name) VALUES (?1)";

#[expect(
    clippy::too_many_arguments,
    reason = "matches quicklink table columns in one SQL upsert"
)]
pub(crate) fn put_quicklink(
    tx: &Transaction<'_>,
    id: i64,
    name: &str,
    url_template: &str,
    open_with: &str,
    tags: &str,
    sync_id: Option<&str>,
    opens_in: u32,
    prefer_existing_tab: bool,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_QUICKLINK)?.execute((
        id,
        name,
        url_template,
        open_with,
        tags,
        sync_id,
        opens_in,
        i64::from(prefer_existing_tab),
    ))?;
    Ok(())
}

pub(crate) fn set_quicklink_sync_id(
    tx: &Transaction<'_>,
    id: i64,
    sync_id: &str,
) -> rusqlite::Result<()> {
    tx.prepare_cached(SET_QUICKLINK_SYNC_ID)?
        .execute((id, sync_id))?;
    Ok(())
}

pub(crate) fn delete_quicklink(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_QUICKLINK)?.execute([id])?;
    Ok(())
}

pub(crate) fn mark_quicklink_seed(tx: &Transaction<'_>, name: &str) -> rusqlite::Result<()> {
    tx.prepare_cached(MARK_QUICKLINK_SEED)?.execute([name])?;
    Ok(())
}

/// One stored quicklink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuicklinkRow {
    /// Never reused, even after the row is deleted (AUTOINCREMENT).
    pub id: i64,
    /// What the user calls it.
    pub name: String,
    /// The URL or path template.
    pub url_template: String,
    /// Stable id of the app to open the link with; empty for default.
    pub open_with: String,
    /// LF-joined tags; empty when none.
    pub tags: String,
    /// Portable 128-bit lowercase hex sync record id when assigned.
    pub sync_id: Option<String>,
    /// Where a web quicklink opens (`0` = default browser, `1` = Flash web panel).
    pub opens_in: u32,
    /// When true, opening this URL quicklink focuses an existing matching browser tab if possible.
    pub prefer_existing_tab: bool,
}

impl ReaderConn {
    /// The seed sets already added once (`quicklink_seed` names).
    pub fn load_quicklink_seeds(&self) -> Result<Vec<String>, StoreError> {
        let load = |e| StoreError::sqlite("loading quicklinks", e);
        let mut stmt = self
            .db()
            .prepare("SELECT name FROM quicklink_seed ORDER BY name")
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut names = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            // A name that is not UTF-8 names no seed set this build knows.
            if let Some(name) = text_of(row.get_ref(0).map_err(load)?) {
                names.push(name);
            }
        }
        Ok(names)
    }

    /// Every readable quicklink by id, the next id (`max(sqlite_sequence.seq, max(id)) + 1` over
    /// every row, readable or not, at least 1) and how many rows were skipped because a text is not
    /// UTF-8.
    pub fn load_quicklinks(&self) -> Result<(Vec<QuicklinkRow>, i64, u64), StoreError> {
        load_rows(
            self.db(),
            "loading quicklinks",
            "SELECT id, name, url_template, open_with, tags, sync_id, opens_in, prefer_existing_tab FROM quicklink ORDER BY id",
            "quicklink",
            |row| {
                let (Some(name), Some(url_template), Some(open_with), Some(tags)) = (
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
                Ok(Some(QuicklinkRow {
                    id: row.get(0)?,
                    name,
                    url_template,
                    open_with,
                    tags,
                    sync_id,
                    opens_in: row.get::<_, i64>(6)?.try_into().unwrap_or(0),
                    prefer_existing_tab: row.get::<_, i64>(7)? != 0,
                }))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::QuicklinkRow;
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn put(id: i64, name: &str) -> WriteOp {
        WriteOp::QuicklinkPut {
            id,
            name: name.to_owned(),
            url_template: format!("https://example.com/{name}?q={{query}}"),
            open_with: String::new(),
            tags: String::new(),
            sync_id: None,
            opens_in: 0,
            prefer_existing_tab: false,
        }
    }

    #[test]
    fn a_fresh_database_has_no_quicklinks_and_starts_at_one() {
        let dir = temp_dir("ql-fresh");
        let _w = open(&dir, DAY).unwrap().writer;
        let (rows, next, _) = open_reader(&dir).unwrap().load_quicklinks().unwrap();
        assert_eq!(rows.len(), 0);
        assert_eq!(next, 1);
    }

    #[test]
    fn put_upserts_and_delete_deletes() {
        let dir = temp_dir("ql-upsert");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[put(1, "gh"), put(2, "wiki")]).unwrap();
        w.apply(&[put(1, "github"), WriteOp::QuicklinkDelete { id: 2 }])
            .unwrap();
        let (rows, next, _) = open_reader(&dir).unwrap().load_quicklinks().unwrap();
        assert_eq!(
            rows,
            vec![QuicklinkRow {
                id: 1,
                name: "github".into(),
                url_template: "https://example.com/github?q={query}".into(),
                open_with: String::new(),
                tags: String::new(),
                sync_id: None,
                opens_in: 0,
                prefer_existing_tab: false,
            }]
        );
        assert_eq!(next, 3, "the deleted id 2 is remembered");
    }

    #[test]
    fn the_next_id_survives_deleting_the_highest_row() {
        let dir = temp_dir("ql-seq");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[put(1, "a"), put(2, "b"), put(7, "c")]).unwrap();
        w.apply(&[WriteOp::QuicklinkDelete { id: 7 }]).unwrap();
        let (rows, next, _) = open_reader(&dir).unwrap().load_quicklinks().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(next, 8);
    }
}
