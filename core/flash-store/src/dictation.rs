//! SQLite storage for local offline Dictation history.
//!
//! Spoken text is stored strictly on-device and never written to logs.

use rusqlite::{Connection, params};

use crate::error::StoreError;
use crate::open::ReaderConn;

/// Maximum retained dictation history rows (newest first).
pub const MAX_DICTATION_HISTORY: i64 = 500;

/// One persisted dictation transcript entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictationHistoryRow {
    /// Stable entry identifier.
    pub id: String,
    /// Formatted spoken text inserted or saved.
    pub text: String,
    /// Target application identifier when dictated (empty for note or unknown).
    pub app_id: String,
    /// Auto-styling profile applied (`"formal"`, `"casual"`, `"code"`, `"raw"`).
    pub style: String,
    /// Recording duration in milliseconds.
    pub duration_ms: i64,
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
}

impl ReaderConn {
    /// Loads recent dictation history entries, newest first, bounded by `limit`.
    pub fn load_dictation_history(
        &self,
        limit: i64,
    ) -> Result<Vec<DictationHistoryRow>, StoreError> {
        load_dictation_history_conn(&self.conn, limit)
    }
}

pub(crate) fn load_dictation_history_conn(
    conn: &Connection,
    limit: i64,
) -> Result<Vec<DictationHistoryRow>, StoreError> {
    let clamped = limit.clamp(1, MAX_DICTATION_HISTORY);
    let mut stmt = conn
        .prepare(
            "SELECT id, text, app_id, style, duration_ms, created_at \
             FROM dictation_history ORDER BY created_at DESC LIMIT ?1",
        )
        .map_err(|e| StoreError::sqlite("preparing dictation_history query", e))?;
    let rows = stmt
        .query_map(params![clamped], |r| {
            Ok(DictationHistoryRow {
                id: r.get(0)?,
                text: r.get(1)?,
                app_id: r.get(2)?,
                style: r.get(3)?,
                duration_ms: r.get(4)?,
                created_at: r.get(5)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading dictation_history", e))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| StoreError::sqlite("decoding dictation_history row", e))?);
    }
    Ok(out)
}

pub(crate) fn put_dictation_history(
    tx: &rusqlite::Transaction<'_>,
    row: &DictationHistoryRow,
) -> Result<(), rusqlite::Error> {
    tx.execute(
        "INSERT OR REPLACE INTO dictation_history \
         (id, text, app_id, style, duration_ms, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            row.id,
            row.text,
            row.app_id,
            row.style,
            row.duration_ms,
            row.created_at,
        ],
    )?;
    // Cap history size so disk use stays bounded automatically.
    tx.execute(
        "DELETE FROM dictation_history WHERE id NOT IN \
         (SELECT id FROM dictation_history ORDER BY created_at DESC LIMIT ?1)",
        params![MAX_DICTATION_HISTORY],
    )?;
    Ok(())
}

pub(crate) fn delete_dictation_history(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
) -> Result<(), rusqlite::Error> {
    tx.execute("DELETE FROM dictation_history WHERE id = ?1", params![id])?;
    Ok(())
}

pub(crate) fn clear_dictation_history(
    tx: &rusqlite::Transaction<'_>,
) -> Result<(), rusqlite::Error> {
    tx.execute("DELETE FROM dictation_history", [])?;
    Ok(())
}
