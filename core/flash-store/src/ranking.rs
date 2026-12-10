//! The ranking tables: frecency and query picks, owned by the core's
//! ranking service. Stamps are computed in RAM; the database only ever stores absolute values.

use rusqlite::{Transaction, TransactionBehavior};
use tracing::warn;

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn, text_of};

/// Every ranking row, as loaded at start-up.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RankRows {
    /// `(item_key, stamp)`.
    pub frecency: Vec<(String, f64)>,
    /// `(query, item_key, stamp)`.
    pub picks: Vec<(String, String, f64)>,
    /// Rows of either table skipped because a text is not UTF-8; they stay on disk.
    pub unreadable: u64,
}

pub(crate) const UPSERT_FRECENCY: &str = "INSERT INTO frecency (item_key, stamp) VALUES (?1, ?2) \
     ON CONFLICT (item_key) DO UPDATE SET stamp = excluded.stamp";
pub(crate) const UPSERT_PICK: &str = "INSERT INTO query_picks (query, item_key, stamp) VALUES (?1, ?2, ?3) \
     ON CONFLICT (query, item_key) DO UPDATE SET stamp = excluded.stamp";
pub(crate) const DELETE_FRECENCY: &str = "DELETE FROM frecency WHERE item_key = ?1";
pub(crate) const DELETE_PICK: &str = "DELETE FROM query_picks WHERE query = ?1 AND item_key = ?2";

pub(crate) fn clear_ranking(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("DELETE FROM frecency; DELETE FROM query_picks;")
}

impl ReaderConn {
    /// Reads both tables. Rows with a non-finite stamp are skipped; only their count is logged
    /// (learned data never reaches the log). Rows whose key or query text is not UTF-8 are
    /// skipped too and counted in [`RankRows::unreadable`].
    pub fn load_ranking(&self) -> Result<RankRows, StoreError> {
        let load = |e| StoreError::sqlite("loading ranking rows", e);
        let mut rows = RankRows::default();
        let mut skipped = 0_u64;
        let mut stmt = self
            .db()
            .prepare("SELECT item_key, stamp FROM frecency")
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        while let Some(row) = cursor.next().map_err(load)? {
            let stamp: f64 = row.get(1).map_err(load)?;
            let Some(key) = text_of(row.get_ref(0).map_err(load)?) else {
                rows.unreadable += 1;
                continue;
            };
            if stamp.is_finite() {
                rows.frecency.push((key, stamp));
            } else {
                skipped += 1;
            }
        }
        let mut stmt = self
            .db()
            .prepare("SELECT query, item_key, stamp FROM query_picks")
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        while let Some(row) = cursor.next().map_err(load)? {
            let stamp: f64 = row.get(2).map_err(load)?;
            let (Some(query), Some(key)) = (
                text_of(row.get_ref(0).map_err(load)?),
                text_of(row.get_ref(1).map_err(load)?),
            ) else {
                rows.unreadable += 1;
                continue;
            };
            if stamp.is_finite() {
                rows.picks.push((query, key, stamp));
            } else {
                skipped += 1;
            }
        }
        if skipped > 0 {
            warn!(target: "flash::core", skipped, "ranking rows with a non-finite stamp ignored");
        }
        Ok(rows)
    }
}

impl WriterConn {
    /// Deletes rows older than `prune_after_days` at `now_days` from both tables, in one
    /// transaction; returns `(frecency rows, pick rows)` deleted.
    pub fn prune_ranking(
        &mut self,
        now_days: f64,
        prune_after_days: f64,
    ) -> Result<(u64, u64), StoreError> {
        let prune = |e| StoreError::sqlite("pruning ranking rows", e);
        let cutoff = now_days - prune_after_days;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(prune)?;
        let frecency = tx
            .execute("DELETE FROM frecency WHERE stamp < ?1", [cutoff])
            .map_err(prune)?;
        let picks = tx
            .execute("DELETE FROM query_picks WHERE stamp < ?1", [cutoff])
            .map_err(prune)?;
        tx.commit().map_err(prune)?;
        Ok((as_u64(frecency), as_u64(picks)))
    }
}

fn as_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::RankRows;
    use crate::open::{open, open_reader};
    use crate::test_support::{DAY, temp_dir};
    use crate::write::WriteOp;

    fn frecency(key: &str, stamp: f64) -> WriteOp {
        WriteOp::Frecency {
            item_key: key.to_owned(),
            stamp,
        }
    }

    fn pick(query: &str, key: &str, stamp: f64) -> WriteOp {
        WriteOp::Pick {
            query: query.to_owned(),
            item_key: key.to_owned(),
            stamp,
        }
    }

    fn sorted(mut rows: RankRows) -> RankRows {
        rows.frecency.sort_by(|a, b| a.0.cmp(&b.0));
        rows.picks.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        rows
    }

    #[test]
    fn apply_upserts_absolute_stamps() {
        let dir = temp_dir("upsert");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[
            frecency("apps:a", 1.0),
            pick("s", "apps:a", 2.0),
            frecency("apps:b", 3.0),
        ])
        .unwrap();
        w.apply(&[frecency("apps:a", 10.0), pick("s", "apps:a", 20.0)])
            .unwrap();
        let rows = sorted(open_reader(&dir).unwrap().load_ranking().unwrap());
        assert_eq!(
            rows,
            RankRows {
                frecency: vec![("apps:a".into(), 10.0), ("apps:b".into(), 3.0)],
                picks: vec![("s".into(), "apps:a".into(), 20.0)],
                unreadable: 0,
            }
        );
    }

    #[test]
    fn deletes_remove_exactly_the_named_rows() {
        let dir = temp_dir("deletes");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[
            frecency("files:/a", 1.0),
            frecency("files:/b", 2.0),
            pick("bud", "files:/a", 3.0),
            pick("bdgt", "files:/a", 4.0),
        ])
        .unwrap();
        w.apply(&[
            WriteOp::FrecencyDelete {
                item_key: "files:/a".to_owned(),
            },
            WriteOp::PickDelete {
                query: "bud".to_owned(),
                item_key: "files:/a".to_owned(),
            },
            WriteOp::FrecencyDelete {
                item_key: "files:/nothing".to_owned(),
            },
        ])
        .unwrap();
        let rows = sorted(open_reader(&dir).unwrap().load_ranking().unwrap());
        assert_eq!(
            rows,
            RankRows {
                frecency: vec![("files:/b".into(), 2.0)],
                picks: vec![("bdgt".into(), "files:/a".into(), 4.0)],
                unreadable: 0,
            }
        );
    }

    #[test]
    fn prune_deletes_only_rows_older_than_three_hundred_days() {
        let dir = temp_dir("prune");
        let mut w = open(&dir, DAY).unwrap().writer;
        let now = 20_000.0;
        w.apply(&[
            frecency("apps:old", now - 300.5),
            frecency("apps:edge", now - 300.0),
            frecency("apps:new", now - 1.0),
            pick("s", "apps:old", now - 301.0),
            pick("s", "apps:new", now),
            pick("x", "apps:old", now - 999.0),
        ])
        .unwrap();
        assert_eq!(w.prune_ranking(now, 300.0).unwrap(), (1, 2));
        assert_eq!(w.prune_ranking(now, 300.0).unwrap(), (0, 0));
        let rows = sorted(open_reader(&dir).unwrap().load_ranking().unwrap());
        let keys: Vec<&str> = rows.frecency.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(keys, ["apps:edge", "apps:new"]);
        assert_eq!(rows.picks, vec![("s".into(), "apps:new".into(), now)]);
    }

    #[test]
    fn load_skips_non_finite_stamps() {
        let dir = temp_dir("non-finite");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[frecency("apps:ok", 5.0), pick("q", "apps:ok", 6.0)])
            .unwrap();
        // SQLite stores NaN as NULL, which NOT NULL refuses, so only the infinities can reach disk.
        w.conn
            .execute_batch(
                "INSERT INTO frecency VALUES ('apps:inf', 9e999), ('apps:-inf', -9e999);
                 INSERT INTO query_picks VALUES ('q', 'apps:inf', 9e999);",
            )
            .unwrap();
        assert!(
            w.conn
                .execute("INSERT INTO frecency VALUES ('apps:nan', ?1)", [f64::NAN])
                .is_err()
        );
        let rows = open_reader(&dir).unwrap().load_ranking().unwrap();
        assert_eq!(rows.frecency, vec![("apps:ok".into(), 5.0)]);
        assert_eq!(rows.picks, vec![("q".into(), "apps:ok".into(), 6.0)]);
    }

    #[test]
    fn a_reader_sees_committed_rows_while_the_writer_holds_a_transaction() {
        let dir = temp_dir("wal-reader");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[frecency("apps:committed", 1.0)]).unwrap();
        let tx = w.conn.transaction().unwrap();
        tx.execute("INSERT INTO frecency VALUES ('apps:pending', 2.0)", [])
            .unwrap();
        let rows = open_reader(&dir).unwrap().load_ranking().unwrap();
        assert_eq!(rows.frecency, vec![("apps:committed".into(), 1.0)]);
        tx.commit().unwrap();
        let rows = sorted(open_reader(&dir).unwrap().load_ranking().unwrap());
        assert_eq!(rows.frecency.len(), 2);
    }
}
