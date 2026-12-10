//! Calculator history storage, owned by the calculator plugin.
//!
//! Each entry is keyed by the blake3 hash of its trimmed expression, so repeating an expression
//! updates its answer and moves it to the top. Nothing here logs expressions, answers or hashes.

use rusqlite::types::ValueRef;
use rusqlite::{Transaction, TransactionBehavior};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn, text_of};

/// One calculator history row loaded from disk, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcHistoryRow {
    /// Blake3 hash of the trimmed expression.
    pub hash: [u8; 32],
    /// The trimmed expression as typed.
    pub expression: String,
    /// The copy form of the answer.
    pub answer: String,
    /// Last use time, Unix ms.
    pub used_at: i64,
}

/// One calculator history upsert queued for the writer thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcHistoryPut {
    /// Blake3 hash of the trimmed expression.
    pub hash: [u8; 32],
    /// The trimmed expression as typed.
    pub expression: String,
    /// The copy form of the answer.
    pub answer: String,
    /// Use time, Unix ms.
    pub used_at: i64,
    /// Maximum entries kept in the table after this upsert.
    pub max_entries: usize,
}

const UPSERT_CALC_HISTORY: &str = "INSERT INTO calc_history (hash, expression, answer, used_at) \
     VALUES (?1, ?2, ?3, ?4) \
     ON CONFLICT(hash) DO UPDATE SET \
         expression = excluded.expression, \
         answer = excluded.answer, \
         used_at = excluded.used_at";

const PRUNE_CALC_HISTORY: &str = "DELETE FROM calc_history WHERE id NOT IN ( \
     SELECT id FROM calc_history ORDER BY used_at DESC, id DESC LIMIT ?1 \
 )";

const SELECT_CALC_HISTORY: &str = "SELECT hash, expression, answer, used_at \
     FROM calc_history ORDER BY used_at DESC, id DESC LIMIT ?1";

const DELETE_CALC_HISTORY: &str = "DELETE FROM calc_history WHERE hash = ?1";
const CLEAR_CALC_HISTORY: &str = "DELETE FROM calc_history";

/// Upserts one calculator history entry and prunes older rows past `put.max_entries`.
pub(crate) fn put_calc_history(tx: &Transaction<'_>, put: &CalcHistoryPut) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_CALC_HISTORY)?.execute((
        put.hash.as_slice(),
        put.expression.as_str(),
        put.answer.as_str(),
        put.used_at,
    ))?;
    let limit = i64::try_from(put.max_entries).unwrap_or(i64::MAX);
    tx.prepare_cached(PRUNE_CALC_HISTORY)?.execute([limit])?;
    Ok(())
}

impl WriterConn {
    /// Deletes the calculator history row with `hash` in one transaction. Returns `true` when a
    /// row was removed.
    pub fn delete_calc_history(&mut self, hash: &[u8; 32]) -> Result<bool, StoreError> {
        let map_err = |e| StoreError::sqlite("deleting calculator history entry", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_err)?;
        let changed = tx
            .prepare_cached(DELETE_CALC_HISTORY)
            .and_then(|mut s| s.execute([hash.as_slice()]))
            .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(changed > 0)
    }

    /// Deletes every calculator history row in one transaction and returns how many rows went.
    pub fn clear_calc_history(&mut self) -> Result<u64, StoreError> {
        let map_err = |e| StoreError::sqlite("clearing calculator history", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_err)?;
        let removed = tx
            .prepare_cached(CLEAR_CALC_HISTORY)
            .and_then(|mut s| s.execute([]))
            .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(u64::try_from(removed).unwrap_or(u64::MAX))
    }
}

impl ReaderConn {
    /// Loads up to `limit` newest calculator history rows. Unreadable rows (wrong hash length or
    /// non-UTF-8 text) are skipped and counted, never deleted.
    pub fn load_calc_history(
        &self,
        limit: usize,
    ) -> Result<(Vec<CalcHistoryRow>, u64), StoreError> {
        let map_err = |e| StoreError::sqlite("loading calculator history", e);
        let conn = self.db();
        let mut stmt = conn.prepare_cached(SELECT_CALC_HISTORY).map_err(map_err)?;
        let cap = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut rows_out = Vec::new();
        let mut skipped = 0_u64;
        let mut query = stmt.query([cap]).map_err(map_err)?;
        while let Some(row) = query.next().map_err(map_err)? {
            let hash: Option<[u8; 32]> = match row.get_ref(0).map_err(map_err)? {
                ValueRef::Blob(bytes) => bytes.try_into().ok(),
                _ => None,
            };
            let expr = text_of(row.get_ref(1).map_err(map_err)?);
            let answer = text_of(row.get_ref(2).map_err(map_err)?);
            let used_at: i64 = row.get(3).map_err(map_err)?;
            match (hash, expr, answer) {
                (Some(hash), Some(expression), Some(answer)) => {
                    rows_out.push(CalcHistoryRow {
                        hash,
                        expression,
                        answer,
                        used_at,
                    });
                }
                _ => {
                    skipped += 1;
                }
            }
        }
        Ok((rows_out, skipped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn sample(tag: u8, expr: &str, answer: &str, used_at: i64, max_entries: usize) -> WriteOp {
        WriteOp::CalcHistoryPut(CalcHistoryPut {
            hash: [tag; 32],
            expression: expr.to_owned(),
            answer: answer.to_owned(),
            used_at,
            max_entries,
        })
    }

    #[test]
    fn upsert_prune_delete_and_clear_round_trip() {
        let dir = temp_dir("calc_history_round_trip");
        let mut writer = open(&dir, DAY).unwrap().writer;
        let reader = open_reader(&dir).unwrap();

        writer
            .apply(&[
                sample(1, "1+1", "2", 100, 3),
                sample(2, "2+2", "4", 200, 3),
                sample(3, "3+3", "6", 300, 3),
                sample(4, "4+4", "8", 400, 3),
            ])
            .unwrap();
        let (rows, skipped) = reader.load_calc_history(10).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].expression, "4+4");
        assert_eq!(rows[1].expression, "3+3");
        assert_eq!(rows[2].expression, "2+2");

        // Repeat hash updates answer and moves to top.
        writer.apply(&[sample(2, "2+2", "4.0", 500, 3)]).unwrap();
        let (rows, _) = reader.load_calc_history(10).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].expression, "2+2");
        assert_eq!(rows[0].answer, "4.0");
        assert_eq!(rows[0].used_at, 500);

        // Delete one.
        assert!(writer.delete_calc_history(&[3; 32]).unwrap());
        assert!(!writer.delete_calc_history(&[3; 32]).unwrap());
        let (rows, _) = reader.load_calc_history(10).unwrap();
        assert_eq!(rows.len(), 2);

        // Clear all.
        assert_eq!(writer.clear_calc_history().unwrap(), 2);
        assert_eq!(writer.clear_calc_history().unwrap(), 0);
        let (rows, _) = reader.load_calc_history(10).unwrap();
        assert_eq!(rows.len(), 0);
    }
}
