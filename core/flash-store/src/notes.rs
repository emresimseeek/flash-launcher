//! Local Markdown notes (`flash_notes`, `flash_notes_fts`) and local tasks (`flash_tasks`).
//!
//! Nothing here logs note titles, note bodies, or task titles; counts only.

use rusqlite::{OptionalExtension, Row, Transaction};

use crate::error::StoreError;
use crate::open::{ReaderConn, text_of};

/// One stored Markdown note row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashNoteRow {
    /// 32-char lowercase hex 128-bit identifier (also the sync record id).
    pub id: String,
    /// Display title.
    pub title: String,
    /// Markdown body text.
    pub body: String,
    /// True when pinned to the top of the notes list.
    pub pinned: bool,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_at: i64,
    /// Soft-deletion tombstone timestamp in Unix milliseconds, or `None` when live.
    pub deleted_at: Option<i64>,
}

/// One stored local task row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashTaskRow {
    /// 32-char lowercase hex 128-bit identifier (also the sync record id).
    pub id: String,
    /// Task title.
    pub title: String,
    /// Optional free-form task notes.
    pub notes: String,
    /// Priority level (`0` = none, `1` = low, `2` = medium, `3` = high).
    pub priority: u32,
    /// Optional civil due date (`YYYY-MM-DD`), or empty when unscheduled.
    pub due_date: String,
    /// True when the task is completed.
    pub completed: bool,
    /// Completion timestamp in Unix milliseconds, or `None` when incomplete.
    pub completed_at: Option<i64>,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_at: i64,
    /// Soft-deletion tombstone timestamp in Unix milliseconds, or `None` when live.
    pub deleted_at: Option<i64>,
}

const UPSERT_NOTE: &str =
    "INSERT INTO flash_notes (id, title, body, pinned, created_at, updated_at, deleted_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
     ON CONFLICT (id) DO UPDATE SET
         title = excluded.title,
         body = excluded.body,
         pinned = excluded.pinned,
         created_at = excluded.created_at,
         updated_at = excluded.updated_at,
         deleted_at = excluded.deleted_at";

const SOFT_DELETE_NOTE: &str =
    "UPDATE flash_notes SET deleted_at = ?2, updated_at = ?3 WHERE id = ?1";

const UPSERT_TASK: &str = "INSERT INTO flash_tasks
     (id, title, notes, priority, due_date, completed, completed_at, created_at, updated_at, deleted_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
     ON CONFLICT (id) DO UPDATE SET
         title = excluded.title,
         notes = excluded.notes,
         priority = excluded.priority,
         due_date = excluded.due_date,
         completed = excluded.completed,
         completed_at = excluded.completed_at,
         created_at = excluded.created_at,
         updated_at = excluded.updated_at,
         deleted_at = excluded.deleted_at";

const SOFT_DELETE_TASK: &str =
    "UPDATE flash_tasks SET deleted_at = ?2, updated_at = ?3 WHERE id = ?1";

fn read_note_row(row: &Row<'_>) -> rusqlite::Result<FlashNoteRow> {
    let id = text_of(row.get_ref(0)?).unwrap_or_default();
    let title = text_of(row.get_ref(1)?).unwrap_or_default();
    let body = text_of(row.get_ref(2)?).unwrap_or_default();
    let pinned_raw: i64 = row.get(3)?;
    let created_at: i64 = row.get(4)?;
    let updated_at: i64 = row.get(5)?;
    let deleted_at: Option<i64> = row.get(6)?;
    Ok(FlashNoteRow {
        id,
        title,
        body,
        pinned: pinned_raw != 0,
        created_at,
        updated_at,
        deleted_at,
    })
}

fn read_task_row(row: &Row<'_>) -> rusqlite::Result<FlashTaskRow> {
    let id = text_of(row.get_ref(0)?).unwrap_or_default();
    let title = text_of(row.get_ref(1)?).unwrap_or_default();
    let notes = text_of(row.get_ref(2)?).unwrap_or_default();
    let priority_raw: i64 = row.get(3)?;
    let due_date = text_of(row.get_ref(4)?).unwrap_or_default();
    let completed_raw: i64 = row.get(5)?;
    let completed_at: Option<i64> = row.get(6)?;
    let created_at: i64 = row.get(7)?;
    let updated_at: i64 = row.get(8)?;
    let deleted_at: Option<i64> = row.get(9)?;
    Ok(FlashTaskRow {
        id,
        title,
        notes,
        priority: u32::try_from(priority_raw).unwrap_or(0),
        due_date,
        completed: completed_raw != 0,
        completed_at,
        created_at,
        updated_at,
        deleted_at,
    })
}

pub(crate) fn put_flash_note(
    tx: &Transaction<'_>,
    row: &FlashNoteRow,
) -> Result<(), rusqlite::Error> {
    let mut stmt = tx.prepare_cached(UPSERT_NOTE)?;
    stmt.execute((
        &row.id,
        &row.title,
        &row.body,
        i64::from(row.pinned),
        row.created_at,
        row.updated_at,
        row.deleted_at,
    ))?;
    Ok(())
}

pub(crate) fn soft_delete_flash_note(
    tx: &Transaction<'_>,
    id: &str,
    deleted_at: i64,
    updated_at: i64,
) -> Result<(), rusqlite::Error> {
    let mut stmt = tx.prepare_cached(SOFT_DELETE_NOTE)?;
    stmt.execute((id, deleted_at, updated_at))?;
    Ok(())
}

pub(crate) fn put_flash_task(
    tx: &Transaction<'_>,
    row: &FlashTaskRow,
) -> Result<(), rusqlite::Error> {
    let mut stmt = tx.prepare_cached(UPSERT_TASK)?;
    stmt.execute((
        &row.id,
        &row.title,
        &row.notes,
        i64::from(row.priority),
        &row.due_date,
        i64::from(row.completed),
        row.completed_at,
        row.created_at,
        row.updated_at,
        row.deleted_at,
    ))?;
    Ok(())
}

pub(crate) fn soft_delete_flash_task(
    tx: &Transaction<'_>,
    id: &str,
    deleted_at: i64,
    updated_at: i64,
) -> Result<(), rusqlite::Error> {
    let mut stmt = tx.prepare_cached(SOFT_DELETE_TASK)?;
    stmt.execute((id, deleted_at, updated_at))?;
    Ok(())
}

impl ReaderConn {
    /// Loads notes ordered by `pinned DESC, updated_at DESC, id ASC`.
    /// When `include_deleted` is false, soft-deleted tombstones are omitted.
    pub fn load_flash_notes(&self, include_deleted: bool) -> Result<Vec<FlashNoteRow>, StoreError> {
        let load = |e| StoreError::sqlite("reading notes", e);
        let sql = if include_deleted {
            "SELECT id, title, body, pinned, created_at, updated_at, deleted_at \
             FROM flash_notes ORDER BY pinned DESC, updated_at DESC, id ASC"
        } else {
            "SELECT id, title, body, pinned, created_at, updated_at, deleted_at \
             FROM flash_notes WHERE deleted_at IS NULL \
             ORDER BY pinned DESC, updated_at DESC, id ASC"
        };
        let mut stmt = self.db().prepare_cached(sql).map_err(load)?;
        let rows = stmt
            .query_map([], read_note_row)
            .map_err(load)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(load)?;
        Ok(rows)
    }

    /// Loads one note by id, including soft-deleted tombstones when `include_deleted` is true.
    pub fn load_flash_note(
        &self,
        id: &str,
        include_deleted: bool,
    ) -> Result<Option<FlashNoteRow>, StoreError> {
        let load = |e| StoreError::sqlite("reading note", e);
        let sql = if include_deleted {
            "SELECT id, title, body, pinned, created_at, updated_at, deleted_at \
             FROM flash_notes WHERE id = ?1"
        } else {
            "SELECT id, title, body, pinned, created_at, updated_at, deleted_at \
             FROM flash_notes WHERE id = ?1 AND deleted_at IS NULL"
        };
        let mut stmt = self.db().prepare_cached(sql).map_err(load)?;
        stmt.query_row([id], read_note_row).optional().map_err(load)
    }

    /// Searches live notes through `flash_notes_fts` using an FTS5 `MATCH` expression.
    /// Returns matching note ids ranked by FTS5 bm25 (pinned notes boosted first).
    pub fn search_flash_notes_fts(
        &self,
        fts_query: &str,
        limit: usize,
    ) -> Result<Vec<String>, StoreError> {
        if fts_query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let load = |e| StoreError::sqlite("searching notes", e);
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self
            .db()
            .prepare_cached(
                "SELECT n.id FROM flash_notes_fts \
                 JOIN flash_notes AS n ON n.rowid = flash_notes_fts.rowid \
                 WHERE flash_notes_fts MATCH ?1 AND n.deleted_at IS NULL \
                 ORDER BY n.pinned DESC, bm25(flash_notes_fts), n.updated_at DESC \
                 LIMIT ?2",
            )
            .map_err(load)?;
        let rows = stmt
            .query_map((fts_query, limit_i64), |row| {
                Ok(text_of(row.get_ref(0)?).unwrap_or_default())
            })
            .map_err(load)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(load)?;
        Ok(rows)
    }

    /// Loads tasks ordered by completion, due date, priority, and modification time.
    /// When `include_deleted` is false, soft-deleted tombstones are omitted.
    pub fn load_flash_tasks(&self, include_deleted: bool) -> Result<Vec<FlashTaskRow>, StoreError> {
        let load = |e| StoreError::sqlite("reading tasks", e);
        let sql = if include_deleted {
            "SELECT id, title, notes, priority, due_date, completed, completed_at, \
                    created_at, updated_at, deleted_at \
             FROM flash_tasks ORDER BY updated_at DESC, id ASC"
        } else {
            "SELECT id, title, notes, priority, due_date, completed, completed_at, \
                    created_at, updated_at, deleted_at \
             FROM flash_tasks WHERE deleted_at IS NULL \
             ORDER BY completed ASC, \
                      CASE WHEN due_date = '' THEN 1 ELSE 0 END ASC, \
                      due_date ASC, priority DESC, updated_at DESC, id ASC"
        };
        let mut stmt = self.db().prepare_cached(sql).map_err(load)?;
        let rows = stmt
            .query_map([], read_task_row)
            .map_err(load)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(load)?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite_migration::{M, Migrations};

    use super::{FlashNoteRow, FlashTaskRow};
    use crate::migrations::STEPS;
    use crate::open::{DB_FILE, open_reader, start};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn sample_note(id: &str, title: &str, body: &str, pinned: bool, ts: i64) -> FlashNoteRow {
        FlashNoteRow {
            id: id.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            pinned,
            created_at: ts,
            updated_at: ts,
            deleted_at: None,
        }
    }

    fn sample_task(
        id: &str,
        title: &str,
        priority: u32,
        due_date: &str,
        completed: bool,
        ts: i64,
    ) -> FlashTaskRow {
        FlashTaskRow {
            id: id.to_owned(),
            title: title.to_owned(),
            notes: String::new(),
            priority,
            due_date: due_date.to_owned(),
            completed,
            completed_at: completed.then_some(ts),
            created_at: ts,
            updated_at: ts,
            deleted_at: None,
        }
    }

    #[test]
    fn migrates_from_v23_to_v24_and_preserves_existing_data() {
        let dir = temp_dir("migrate-v23-v24");
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut conn = rusqlite::Connection::open(dir.join(DB_FILE)).unwrap();
            let v23 = Migrations::new(STEPS[..23].iter().map(|s| M::up(s.sql)).collect());
            v23.to_latest(&mut conn).unwrap();
            let ver: u32 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(ver, 23);
        }
        let mut started = start(&dir, DAY, 0.0, 300.0).unwrap();
        let ver: u32 = started
            .writer
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 27);
        started
            .writer
            .apply(&[WriteOp::FlashNotePut(sample_note(
                "0123456789abcdef0123456789abcdef",
                "Migrated Note",
                "Hello from v24",
                true,
                1000,
            ))])
            .unwrap();
        let reader = open_reader(&dir).unwrap();
        let notes = reader.load_flash_notes(false).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Migrated Note");
    }

    #[test]
    fn notes_crud_fts5_unicode_turkish_and_soft_delete() {
        let dir = temp_dir("notes-fts-crud");
        let mut started = start(&dir, DAY, 0.0, 300.0).unwrap();
        let n1 = sample_note(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "İstanbul Gezisi",
            "Boğaz turu ve güneşli akşam",
            false,
            1000,
        );
        let n2 = sample_note(
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "Café Résumé",
            "Pinned quick reference",
            true,
            500,
        );
        started
            .writer
            .apply(&[
                WriteOp::FlashNotePut(n1.clone()),
                WriteOp::FlashNotePut(n2.clone()),
            ])
            .unwrap();

        let reader = open_reader(&dir).unwrap();
        // Pinned notes come first regardless of older updated_at.
        let listed = reader.load_flash_notes(false).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, n2.id);
        assert_eq!(listed[1].id, n1.id);

        // Diacritics folded via unicode61 remove_diacritics 2.
        assert_eq!(
            reader.search_flash_notes_fts("bogaz*", 10).unwrap(),
            vec![n1.id.clone()]
        );
        assert_eq!(
            reader.search_flash_notes_fts("gunes*", 10).unwrap(),
            vec![n1.id.clone()]
        );
        assert_eq!(
            reader.search_flash_notes_fts("cafe*", 10).unwrap(),
            vec![n2.id.clone()]
        );
        assert_eq!(
            reader.search_flash_notes_fts("resume*", 10).unwrap(),
            vec![n2.id.clone()]
        );

        // Updating replaces old FTS tokens cleanly.
        let mut n1_updated = n1.clone();
        n1_updated.body = "Kapadokya balon uçuşu".to_owned();
        n1_updated.updated_at = 2000;
        started
            .writer
            .apply(&[WriteOp::FlashNotePut(n1_updated.clone())])
            .unwrap();
        assert_eq!(
            reader.search_flash_notes_fts("bogaz*", 10).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            reader.search_flash_notes_fts("kapadokya*", 10).unwrap(),
            vec![n1.id.clone()]
        );

        // Soft-delete removes from live lists and FTS5, but preserves tombstone when include_deleted=true.
        started
            .writer
            .apply(&[WriteOp::FlashNoteSoftDelete {
                id: n1.id.clone(),
                deleted_at: 3000,
                updated_at: 3000,
            }])
            .unwrap();
        assert_eq!(
            reader.search_flash_notes_fts("kapadokya*", 10).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(reader.load_flash_notes(false).unwrap().len(), 1);
        let all = reader.load_flash_notes(true).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            all.iter().find(|r| r.id == n1.id).unwrap().deleted_at,
            Some(3000)
        );

        // Restoring a soft-deleted note re-indexes it in FTS5.
        let mut restored = n1_updated;
        restored.deleted_at = None;
        restored.updated_at = 4000;
        started
            .writer
            .apply(&[WriteOp::FlashNotePut(restored)])
            .unwrap();
        assert_eq!(
            reader.search_flash_notes_fts("kapadokya*", 10).unwrap(),
            vec![n1.id.clone()]
        );
    }

    #[test]
    fn tasks_crud_ordering_and_soft_delete() {
        let dir = temp_dir("tasks-crud");
        let mut started = start(&dir, DAY, 0.0, 300.0).unwrap();
        let t_low = sample_task(
            "11111111111111111111111111111111",
            "Read book",
            1,
            "",
            false,
            1000,
        );
        let t_due = sample_task(
            "22222222222222222222222222222222",
            "Pay bills",
            2,
            "2026-12-06",
            false,
            900,
        );
        let t_done = sample_task(
            "33333333333333333333333333333333",
            "Ship build",
            3,
            "2026-12-05",
            true,
            1100,
        );
        started
            .writer
            .apply(&[
                WriteOp::FlashTaskPut(t_low.clone()),
                WriteOp::FlashTaskPut(t_due.clone()),
                WriteOp::FlashTaskPut(t_done.clone()),
            ])
            .unwrap();

        let reader = open_reader(&dir).unwrap();
        let listed = reader.load_flash_tasks(false).unwrap();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].id, t_due.id);
        assert_eq!(listed[1].id, t_low.id);
        assert_eq!(listed[2].id, t_done.id);

        started
            .writer
            .apply(&[WriteOp::FlashTaskSoftDelete {
                id: t_due.id.clone(),
                deleted_at: 2000,
                updated_at: 2000,
            }])
            .unwrap();
        assert_eq!(reader.load_flash_tasks(false).unwrap().len(), 2);
        assert_eq!(reader.load_flash_tasks(true).unwrap().len(), 3);
    }
}
