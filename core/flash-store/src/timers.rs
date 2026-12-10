//! The timer table, owned by the timers plugin. Nothing here logs a timer label; counts only.

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, text_of};

const UPSERT_TIMER: &str = "INSERT INTO timer (\
    id, kind, label, started_at, duration_ms, paused_at, paused_total_ms, \
    focus_ms, short_ms, long_ms, rounds\
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
ON CONFLICT (id) DO UPDATE SET \
    kind = excluded.kind, \
    label = excluded.label, \
    started_at = excluded.started_at, \
    duration_ms = excluded.duration_ms, \
    paused_at = excluded.paused_at, \
    paused_total_ms = excluded.paused_total_ms, \
    focus_ms = excluded.focus_ms, \
    short_ms = excluded.short_ms, \
    long_ms = excluded.long_ms, \
    rounds = excluded.rounds";

const DELETE_TIMER: &str = "DELETE FROM timer WHERE id = ?1";

/// One stored timer or pomodoro row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerRow {
    /// Positive timer id; never reused for a running timer.
    pub id: i64,
    /// Timer kind (1 = timer, 2 = pomodoro).
    pub kind: i64,
    /// Optional label; never logged.
    pub label: String,
    /// Unix ms when the timer or pomodoro started.
    pub started_at: i64,
    /// Timer duration in ms (0 for pomodoro).
    pub duration_ms: i64,
    /// Unix ms when paused, or 0 while running.
    pub paused_at: i64,
    /// Accumulated paused time in ms.
    pub paused_total_ms: i64,
    /// Pomodoro focus duration in ms.
    pub focus_ms: i64,
    /// Pomodoro short break duration in ms.
    pub short_ms: i64,
    /// Pomodoro long break duration in ms.
    pub long_ms: i64,
    /// Pomodoro focus rounds per cycle.
    pub rounds: i64,
}

pub(crate) fn put_timer(tx: &Transaction<'_>, row: &TimerRow) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_TIMER)?.execute((
        row.id,
        row.kind,
        &row.label,
        row.started_at,
        row.duration_ms,
        row.paused_at,
        row.paused_total_ms,
        row.focus_ms,
        row.short_ms,
        row.long_ms,
        row.rounds,
    ))?;
    Ok(())
}

pub(crate) fn delete_timer(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_TIMER)?.execute([id])?;
    Ok(())
}

impl ReaderConn {
    /// Every readable timer row by id, and the next id (`max(id) + 1`, at least 1).
    pub fn load_timers(&self) -> Result<(Vec<TimerRow>, i64), StoreError> {
        let load = |e| StoreError::sqlite("loading timers", e);
        let db = self.db();
        let mut stmt = db
            .prepare(
                "SELECT id, kind, label, started_at, duration_ms, paused_at, paused_total_ms, \
                 focus_ms, short_ms, long_ms, rounds FROM timer ORDER BY id",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut rows = Vec::new();
        let mut max_id = 0_i64;
        while let Some(row) = cursor.next().map_err(load)? {
            let id: i64 = row.get(0).map_err(load)?;
            max_id = max_id.max(id);
            let Some(label) = text_of(row.get_ref(2).map_err(load)?) else {
                continue;
            };
            rows.push(TimerRow {
                id,
                kind: row.get(1).map_err(load)?,
                label,
                started_at: row.get(3).map_err(load)?,
                duration_ms: row.get(4).map_err(load)?,
                paused_at: row.get(5).map_err(load)?,
                paused_total_ms: row.get(6).map_err(load)?,
                focus_ms: row.get(7).map_err(load)?,
                short_ms: row.get(8).map_err(load)?,
                long_ms: row.get(9).map_err(load)?,
                rounds: row.get(10).map_err(load)?,
            });
        }
        Ok((rows, max_id.saturating_add(1).max(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::TimerRow;
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn sample(id: i64, label: &str) -> TimerRow {
        TimerRow {
            id,
            kind: 1,
            label: label.to_owned(),
            started_at: 1_000,
            duration_ms: 600_000,
            paused_at: 0,
            paused_total_ms: 0,
            focus_ms: 0,
            short_ms: 0,
            long_ms: 0,
            rounds: 0,
        }
    }

    #[test]
    fn put_upserts_and_delete_removes_timers() {
        let dir = temp_dir("timer-upsert");
        let mut w = open(&dir, DAY).unwrap().writer;
        let first = sample(1, "tea");
        let second = sample(2, "coffee");
        w.apply(&[
            WriteOp::TimerPut(first.clone()),
            WriteOp::TimerPut(second.clone()),
        ])
        .unwrap();
        let mut updated = first;
        updated.paused_at = 5_000;
        w.apply(&[
            WriteOp::TimerPut(updated.clone()),
            WriteOp::TimerDelete { id: 2 },
        ])
        .unwrap();
        let (rows, next) = open_reader(&dir).unwrap().load_timers().unwrap();
        assert_eq!(rows, vec![updated]);
        assert_eq!(next, 2);
    }
}
