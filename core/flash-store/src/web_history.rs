//! Web panel history storage, owned by the web history plugin.
//!
//! Each entry is keyed by its normalized address (`url UNIQUE`), with `AUTOINCREMENT` ids that
//! are never reused after deletion. Nothing here logs addresses or page titles; counts only.

use rusqlite::{Transaction, TransactionBehavior};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn, text_of};

/// One web history row loaded from disk, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebHistoryRow {
    /// Never reused, even after deletion (`AUTOINCREMENT`).
    pub id: i64,
    /// Normalized `PANEL` address.
    pub url: String,
    /// Last non-empty page title (may be empty).
    pub title: String,
    /// First visit timestamp, Unix ms.
    pub first_ms: i64,
    /// Most recent visit timestamp, Unix ms.
    pub last_ms: i64,
    /// Total visit count (title-only updates do not increment it).
    pub visits: i64,
}

/// One web history visit queued for the writer thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebHistoryVisit {
    /// Normalized `PANEL` address.
    pub url: String,
    /// Page title (already cut on a char boundary; may be empty).
    pub title: String,
    /// Visit timestamp from the core clock, Unix ms.
    pub at_ms: i64,
    /// When true, updates only the title of an existing row without incrementing `visits`.
    pub title_only: bool,
    /// Maximum entries kept in the table after a new visit.
    pub max_entries: usize,
    /// Minimum `last_ms` kept when pruning by age (`at_ms - max_age_ms`).
    pub min_last_ms: i64,
}

const UPSERT_WEB_VISIT: &str = "INSERT INTO web_history (url, title, first_ms, last_ms, visits) \
     VALUES (?1, ?2, ?3, ?3, 1) \
     ON CONFLICT(url) DO UPDATE SET \
         title = CASE WHEN excluded.title != '' THEN excluded.title ELSE web_history.title END, \
         last_ms = excluded.last_ms, \
         visits = web_history.visits + 1";

const UPDATE_WEB_TITLE: &str = "UPDATE web_history SET title = ?2 WHERE url = ?1 AND ?2 != ''";

const PRUNE_WEB_AGE: &str = "DELETE FROM web_history WHERE last_ms < ?1";

const PRUNE_WEB_CAP: &str = "DELETE FROM web_history WHERE id NOT IN ( \
     SELECT id FROM web_history ORDER BY last_ms DESC, visits DESC, id DESC LIMIT ?1 \
 )";

const SELECT_WEB_HISTORY: &str = "SELECT id, url, title, first_ms, last_ms, visits \
     FROM web_history WHERE last_ms >= ?1 ORDER BY last_ms DESC, visits DESC, id DESC LIMIT ?2";

const DELETE_WEB_HISTORY: &str = "DELETE FROM web_history WHERE id = ?1";
const CLEAR_WEB_HISTORY: &str = "DELETE FROM web_history";

/// Applies one visit or title-only update and prunes rows past `max_entries`.
pub(crate) fn put_web_visit(tx: &Transaction<'_>, visit: &WebHistoryVisit) -> rusqlite::Result<()> {
    if visit.title_only {
        if !visit.title.is_empty() {
            tx.prepare_cached(UPDATE_WEB_TITLE)?
                .execute((visit.url.as_str(), visit.title.as_str()))?;
        }
        return Ok(());
    }
    tx.prepare_cached(UPSERT_WEB_VISIT)?.execute((
        visit.url.as_str(),
        visit.title.as_str(),
        visit.at_ms,
    ))?;
    let limit = i64::try_from(visit.max_entries).unwrap_or(i64::MAX);
    tx.prepare_cached(PRUNE_WEB_CAP)?.execute([limit])?;
    Ok(())
}

/// Prunes rows older than `min_last_ms` and past `max_entries`.
pub(crate) fn prune_web_history(
    tx: &Transaction<'_>,
    min_last_ms: i64,
    max_entries: usize,
) -> rusqlite::Result<u64> {
    let by_age = tx.prepare_cached(PRUNE_WEB_AGE)?.execute([min_last_ms])?;
    let limit = i64::try_from(max_entries).unwrap_or(i64::MAX);
    let by_cap = tx.prepare_cached(PRUNE_WEB_CAP)?.execute([limit])?;
    Ok(u64::try_from(by_age + by_cap).unwrap_or(u64::MAX))
}

impl WriterConn {
    /// Deletes the web history row with `id` in one transaction. Returns `true` when a row was
    /// removed.
    pub fn delete_web_history(&mut self, id: i64) -> Result<bool, StoreError> {
        let map_err = |e| StoreError::sqlite("deleting web history entry", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_err)?;
        let changed = tx
            .prepare_cached(DELETE_WEB_HISTORY)
            .and_then(|mut s| s.execute([id]))
            .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(changed > 0)
    }

    /// Deletes every web history row in one transaction and returns how many rows went.
    pub fn clear_web_history(&mut self) -> Result<u64, StoreError> {
        let map_err = |e| StoreError::sqlite("clearing web history", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_err)?;
        let removed = tx
            .prepare_cached(CLEAR_WEB_HISTORY)
            .and_then(|mut s| s.execute([]))
            .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(u64::try_from(removed).unwrap_or(u64::MAX))
    }

    /// Runs the startup age-and-cap pruning sweep in one transaction, returning removed count.
    pub fn prune_web_history(
        &mut self,
        min_last_ms: i64,
        max_entries: usize,
    ) -> Result<u64, StoreError> {
        let map_err = |e| StoreError::sqlite("pruning web history", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_err)?;
        let removed = prune_web_history(&tx, min_last_ms, max_entries).map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(removed)
    }
}

impl ReaderConn {
    /// Loads up to `limit` newest web history rows whose `last_ms >= min_last_ms`. Unreadable
    /// rows (non-UTF-8 text) are skipped and counted, never deleted.
    pub fn load_web_history(
        &self,
        min_last_ms: i64,
        limit: usize,
    ) -> Result<(Vec<WebHistoryRow>, u64), StoreError> {
        let map_err = |e| StoreError::sqlite("loading web history", e);
        let conn = self.db();
        let mut stmt = conn.prepare_cached(SELECT_WEB_HISTORY).map_err(map_err)?;
        let cap = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut rows_out = Vec::new();
        let mut skipped = 0_u64;
        let mut query = stmt.query((min_last_ms, cap)).map_err(map_err)?;
        while let Some(row) = query.next().map_err(map_err)? {
            let (Some(url), Some(title)) = (
                text_of(row.get_ref(1).map_err(map_err)?),
                text_of(row.get_ref(2).map_err(map_err)?),
            ) else {
                skipped += 1;
                continue;
            };
            rows_out.push(WebHistoryRow {
                id: row.get(0).map_err(map_err)?,
                url,
                title,
                first_ms: row.get(3).map_err(map_err)?,
                last_ms: row.get(4).map_err(map_err)?,
                visits: row.get(5).map_err(map_err)?,
            });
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

    fn visit(url: &str, title: &str, at_ms: i64, title_only: bool) -> WriteOp {
        WriteOp::WebHistoryVisit(WebHistoryVisit {
            url: url.to_owned(),
            title: title.to_owned(),
            at_ms,
            title_only,
            max_entries: 10,
            min_last_ms: 0,
        })
    }

    #[test]
    fn upsert_title_only_delete_clear_and_prune() {
        let dir = temp_dir("web-hist");
        let mut w = open(&dir, DAY).unwrap().writer;
        w.apply(&[
            visit("https://a.example/", "Page A", 1_000, false),
            visit("https://b.example/", "", 2_000, false),
            visit("https://b.example/", "Page B", 2_500, true),
            visit("https://a.example/", "", 3_000, false),
        ])
        .unwrap();

        let (rows, skipped) = open_reader(&dir).unwrap().load_web_history(0, 100).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].url, "https://a.example/");
        assert_eq!(rows[0].title, "Page A");
        assert_eq!(rows[0].visits, 2);
        assert_eq!(rows[0].first_ms, 1_000);
        assert_eq!(rows[0].last_ms, 3_000);
        assert_eq!(rows[1].url, "https://b.example/");
        assert_eq!(rows[1].title, "Page B");
        assert_eq!(rows[1].visits, 1);

        let a_id = rows[0].id;
        assert!(w.delete_web_history(a_id).unwrap());
        assert!(!w.delete_web_history(a_id).unwrap());

        let pruned = w.prune_web_history(2_500, 10).unwrap();
        assert_eq!(pruned, 1);

        w.apply(&[visit("https://c.example/", "C", 5_000, false)])
            .unwrap();
        let (rows, _) = open_reader(&dir).unwrap().load_web_history(0, 100).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].id > a_id, "AUTOINCREMENT id must not be reused");
        assert_eq!(w.clear_web_history().unwrap(), 1);
        assert_eq!(w.clear_web_history().unwrap(), 0);
    }
}
