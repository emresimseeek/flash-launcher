//! Stored shell command history: up to 100 most recent commands, newest first.

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, text_of};

/// Maximum number of recent shell commands retained on disk and in RAM.
pub const MAX_SHELL_HISTORY: usize = 100;

/// One stored shell command history entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellHistoryRow {
    /// Stable SQLite row id.
    pub id: i64,
    /// The command text as run.
    pub command: String,
    /// When it was last run, Unix ms.
    pub last_run_at: i64,
}

impl ReaderConn {
    /// Loads up to [`MAX_SHELL_HISTORY`] recent shell commands, newest first, skipping any row
    /// whose command text is not valid UTF-8.
    pub fn load_shell_history(&self) -> Result<(Vec<ShellHistoryRow>, u64), StoreError> {
        let map_err = |e| StoreError::sqlite("reading shell history", e);
        let mut stmt = self
            .db()
            .prepare(
                "SELECT id, command, last_run_at FROM shell_history
                 ORDER BY last_run_at DESC, id DESC
                 LIMIT ?1",
            )
            .map_err(map_err)?;
        let limit = i64::try_from(MAX_SHELL_HISTORY).unwrap_or(100);
        let mut rows = stmt.query([limit]).map_err(map_err)?;
        let mut out = Vec::new();
        let mut skipped = 0_u64;
        while let Some(row) = rows.next().map_err(map_err)? {
            let id: i64 = row.get(0).map_err(map_err)?;
            let Some(command) = text_of(row.get_ref(1).map_err(map_err)?) else {
                skipped += 1;
                continue;
            };
            let last_run_at: i64 = row.get(2).map_err(map_err)?;
            out.push(ShellHistoryRow {
                id,
                command,
                last_run_at,
            });
        }
        Ok((out, skipped))
    }
}

pub(crate) fn upsert_shell_history(
    tx: &Transaction<'_>,
    command: &str,
    last_run_at: i64,
) -> Result<(), rusqlite::Error> {
    tx.prepare_cached(
        "INSERT INTO shell_history (command, last_run_at) VALUES (?1, ?2)
         ON CONFLICT(command) DO UPDATE SET last_run_at = excluded.last_run_at",
    )?
    .execute((command, last_run_at))?;
    let limit = i64::try_from(MAX_SHELL_HISTORY).unwrap_or(100);
    tx.prepare_cached(
        "DELETE FROM shell_history WHERE id NOT IN (
            SELECT id FROM shell_history ORDER BY last_run_at DESC, id DESC LIMIT ?1
         )",
    )?
    .execute([limit])?;
    Ok(())
}

pub(crate) fn clear_shell_history(tx: &Transaction<'_>) -> Result<(), rusqlite::Error> {
    tx.prepare_cached("DELETE FROM shell_history")?
        .execute([])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MAX_SHELL_HISTORY, ShellHistoryRow};
    use crate::open::{open_reader, start};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    #[test]
    fn upsert_keeps_newest_100_and_clear_deletes_all() {
        let dir = temp_dir("shell_history_roundtrip");
        let mut started = start(&dir, DAY, 20_000.0, 90.0).unwrap();
        assert_eq!(started.shell_history, Vec::<ShellHistoryRow>::new());

        let mut batch = Vec::new();
        for i in 0..105_i64 {
            batch.push(WriteOp::ShellHistoryUpsert {
                command: format!("cmd-{i}"),
                last_run_at: 1_000 + i,
            });
        }
        started.writer.apply(&batch).unwrap();

        let reader = open_reader(&dir).unwrap();
        let (rows, skipped) = reader.load_shell_history().unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(rows.len(), MAX_SHELL_HISTORY);
        assert_eq!(rows[0].command, "cmd-104");
        assert_eq!(rows[99].command, "cmd-5");

        // Re-running an existing command moves it to the top without duplicating.
        started
            .writer
            .apply(&[WriteOp::ShellHistoryUpsert {
                command: "cmd-5".to_owned(),
                last_run_at: 9_999,
            }])
            .unwrap();
        let (rows2, _) = reader.load_shell_history().unwrap();
        assert_eq!(rows2.len(), MAX_SHELL_HISTORY);
        assert_eq!(
            rows2[0],
            ShellHistoryRow {
                id: rows[99].id,
                command: "cmd-5".to_owned(),
                last_run_at: 9_999,
            }
        );

        started.writer.apply(&[WriteOp::ShellHistoryClear]).unwrap();
        let (rows3, _) = reader.load_shell_history().unwrap();
        assert_eq!(rows3, Vec::<ShellHistoryRow>::new());
    }
}
