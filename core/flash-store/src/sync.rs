//! Sync engine metadata tables (`sync_state`, `sync_known`, `sync_pending`, `sync_held`,
//! `sync_declined`). Nothing here logs item keys, values, digests, or account references.

use rusqlite::Transaction;

use crate::error::StoreError;
use crate::open::{ReaderConn, text_of};

/// Persisted cursor and generation state for the active synced account (single row `id = 1`).
#[derive(Clone, PartialEq, Eq)]
pub struct SyncStateRow {
    /// Canonical API origin URL this state belongs to.
    pub api_origin: String,
    /// Stable opaque account reference from `GET /v1/sync`.
    pub account_ref: String,
    /// Active sync generation counter.
    pub generation: u32,
    /// Highest server revision applied on this device.
    pub cursor: i64,
    /// Item-kind format version this device last synced with.
    pub format: u32,
    /// Whether the first-sync merge of this generation has completed.
    pub is_merged: bool,
    /// Unix seconds of the last successful pull.
    pub last_pull_at: i64,
    /// Unix seconds of the last completed sync cycle.
    pub last_synced_at: i64,
}

impl std::fmt::Debug for SyncStateRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncStateRow")
            .field("api_origin", &self.api_origin)
            .field("generation", &self.generation)
            .field("cursor", &self.cursor)
            .field("format", &self.format)
            .field("is_merged", &self.is_merged)
            .field("last_pull_at", &self.last_pull_at)
            .field("last_synced_at", &self.last_synced_at)
            .finish_non_exhaustive()
    }
}

/// Last server-agreed state for one portable item key.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKnownRow {
    /// Portable item key (`setting/<os>/...`, `snippet/<id>`, etc.).
    pub item_key: String,
    /// Server revision of the last agreed version.
    pub revision: i64,
    /// 32-byte BLAKE3 digest of the canonical value bytes (all zero for a tombstone).
    pub digest: [u8; 32],
    /// Stored size in bytes (key + value, or 0 for a tombstone).
    pub size_bytes: u64,
    /// Preserved unknown JSON members from newer builds (canonical JSON object text or `{}`).
    pub extra: String,
}

impl std::fmt::Debug for SyncKnownRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncKnownRow")
            .field("revision", &self.revision)
            .field("size_bytes", &self.size_bytes)
            .finish_non_exhaustive()
    }
}

/// One local change queued for upload, with the Unix-second clock reading of the edit.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncPendingRow {
    /// Portable item key.
    pub item_key: String,
    /// Core clock reading when the edit happened (0 for a device-made default).
    pub changed_at: i64,
}

impl std::fmt::Debug for SyncPendingRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncPendingRow")
            .field("changed_at", &self.changed_at)
            .finish_non_exhaustive()
    }
}

/// One remote item that arrived from the server but could not be applied yet.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncHeldRow {
    /// Portable item key.
    pub item_key: String,
    /// Server revision of the held item.
    pub revision: i64,
    /// Server effective change time in Unix seconds.
    pub changed_at: i64,
    /// Whether the held item is a tombstone.
    pub deleted: bool,
    /// Raw JSON value text (empty when `deleted`).
    pub value: String,
    /// Reason code (`HeldReason as u32`).
    pub reason: u32,
}

impl std::fmt::Debug for SyncHeldRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncHeldRow")
            .field("revision", &self.revision)
            .field("changed_at", &self.changed_at)
            .field("deleted", &self.deleted)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

/// One remote plugin or native-feature offer that this device explicitly declined.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncDeclinedRow {
    /// Portable item key (`plugin/<id>` or `setting/<os>/<section>.<key>`).
    pub item_key: String,
    /// Server revision at which the offer was declined.
    pub revision: i64,
}

impl std::fmt::Debug for SyncDeclinedRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncDeclinedRow")
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

const UPSERT_SYNC_STATE: &str = "INSERT INTO sync_state \
    (id, api_origin, account_ref, generation, cursor, format, is_merged, last_pull_at, last_synced_at) \
    VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
    ON CONFLICT (id) DO UPDATE SET \
        api_origin = excluded.api_origin, \
        account_ref = excluded.account_ref, \
        generation = excluded.generation, \
        cursor = excluded.cursor, \
        format = excluded.format, \
        is_merged = excluded.is_merged, \
        last_pull_at = excluded.last_pull_at, \
        last_synced_at = excluded.last_synced_at";

const UPSERT_SYNC_KNOWN: &str = "INSERT INTO sync_known \
    (item_key, revision, digest, size_bytes, extra) \
    VALUES (?1, ?2, ?3, ?4, ?5) \
    ON CONFLICT (item_key) DO UPDATE SET \
        revision = excluded.revision, \
        digest = excluded.digest, \
        size_bytes = excluded.size_bytes, \
        extra = excluded.extra";

const DELETE_SYNC_KNOWN: &str = "DELETE FROM sync_known WHERE item_key = ?1";

const UPSERT_SYNC_PENDING: &str = "INSERT INTO sync_pending (item_key, changed_at) \
    VALUES (?1, ?2) \
    ON CONFLICT (item_key) DO UPDATE SET changed_at = excluded.changed_at";

const DELETE_SYNC_PENDING: &str = "DELETE FROM sync_pending WHERE item_key = ?1";
const DELETE_SYNC_PENDING_IF_TIME: &str =
    "DELETE FROM sync_pending WHERE item_key = ?1 AND changed_at = ?2";

const UPSERT_SYNC_HELD: &str = "INSERT INTO sync_held \
    (item_key, revision, changed_at, deleted, value, reason) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
    ON CONFLICT (item_key) DO UPDATE SET \
        revision = excluded.revision, \
        changed_at = excluded.changed_at, \
        deleted = excluded.deleted, \
        value = excluded.value, \
        reason = excluded.reason";

const DELETE_SYNC_HELD: &str = "DELETE FROM sync_held WHERE item_key = ?1";

const UPSERT_SYNC_DECLINED: &str = "INSERT INTO sync_declined (item_key, revision) \
    VALUES (?1, ?2) \
    ON CONFLICT (item_key) DO UPDATE SET revision = excluded.revision";

const DELETE_SYNC_DECLINED: &str = "DELETE FROM sync_declined WHERE item_key = ?1";

pub(crate) fn put_sync_state(tx: &Transaction<'_>, row: &SyncStateRow) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_SYNC_STATE)?.execute((
        &row.api_origin,
        &row.account_ref,
        i64::from(row.generation),
        row.cursor,
        i64::from(row.format),
        i64::from(row.is_merged),
        row.last_pull_at,
        row.last_synced_at,
    ))?;
    Ok(())
}

pub(crate) fn put_sync_known(tx: &Transaction<'_>, row: &SyncKnownRow) -> rusqlite::Result<()> {
    let size = i64::try_from(row.size_bytes).unwrap_or(i64::MAX);
    tx.prepare_cached(UPSERT_SYNC_KNOWN)?.execute((
        &row.item_key,
        row.revision,
        row.digest.as_slice(),
        size,
        &row.extra,
    ))?;
    Ok(())
}

pub(crate) fn delete_sync_known(tx: &Transaction<'_>, item_key: &str) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_SYNC_KNOWN)?.execute([item_key])?;
    Ok(())
}

pub(crate) fn put_sync_pending(
    tx: &Transaction<'_>,
    item_key: &str,
    changed_at: i64,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_SYNC_PENDING)?
        .execute((item_key, changed_at))?;
    Ok(())
}

pub(crate) fn delete_sync_pending(
    tx: &Transaction<'_>,
    item_key: &str,
    expected_changed_at: Option<i64>,
) -> rusqlite::Result<()> {
    if let Some(ts) = expected_changed_at {
        tx.prepare_cached(DELETE_SYNC_PENDING_IF_TIME)?
            .execute((item_key, ts))?;
    } else {
        tx.prepare_cached(DELETE_SYNC_PENDING)?
            .execute([item_key])?;
    }
    Ok(())
}

pub(crate) fn put_sync_held(tx: &Transaction<'_>, row: &SyncHeldRow) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_SYNC_HELD)?.execute((
        &row.item_key,
        row.revision,
        row.changed_at,
        i64::from(row.deleted),
        &row.value,
        i64::from(row.reason),
    ))?;
    Ok(())
}

pub(crate) fn delete_sync_held(tx: &Transaction<'_>, item_key: &str) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_SYNC_HELD)?.execute([item_key])?;
    Ok(())
}

pub(crate) fn put_sync_declined(
    tx: &Transaction<'_>,
    item_key: &str,
    revision: i64,
) -> rusqlite::Result<()> {
    tx.prepare_cached(UPSERT_SYNC_DECLINED)?
        .execute((item_key, revision))?;
    Ok(())
}

pub(crate) fn delete_sync_declined(tx: &Transaction<'_>, item_key: &str) -> rusqlite::Result<()> {
    tx.prepare_cached(DELETE_SYNC_DECLINED)?
        .execute([item_key])?;
    Ok(())
}

pub(crate) fn clear_all_sync_tables(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM sync_state", [])?;
    tx.execute("DELETE FROM sync_known", [])?;
    tx.execute("DELETE FROM sync_pending", [])?;
    tx.execute("DELETE FROM sync_held", [])?;
    tx.execute("DELETE FROM sync_declined", [])?;
    Ok(())
}

impl ReaderConn {
    /// Loads the single `sync_state` row if present.
    pub fn load_sync_state(&self) -> Result<Option<SyncStateRow>, StoreError> {
        let load = |e| StoreError::sqlite("loading sync_state", e);
        let mut stmt = self
            .db()
            .prepare(
                "SELECT api_origin, account_ref, generation, cursor, format, is_merged, \
                 last_pull_at, last_synced_at FROM sync_state WHERE id = 1",
            )
            .map_err(load)?;
        let mut rows = stmt.query([]).map_err(load)?;
        let Some(row) = rows.next().map_err(load)? else {
            return Ok(None);
        };
        let (Some(api_origin), Some(account_ref)) = (
            text_of(row.get_ref(0).map_err(load)?),
            text_of(row.get_ref(1).map_err(load)?),
        ) else {
            return Ok(None);
        };
        let generation: i64 = row.get(2).map_err(load)?;
        let format: i64 = row.get(4).map_err(load)?;
        let is_merged: i64 = row.get(5).map_err(load)?;
        Ok(Some(SyncStateRow {
            api_origin,
            account_ref,
            generation: u32::try_from(generation).unwrap_or(0),
            cursor: row.get(3).map_err(load)?,
            format: u32::try_from(format).unwrap_or(0),
            is_merged: is_merged != 0,
            last_pull_at: row.get(6).map_err(load)?,
            last_synced_at: row.get(7).map_err(load)?,
        }))
    }

    /// Loads every `sync_known` row ordered by item key.
    pub fn load_sync_known(&self) -> Result<Vec<SyncKnownRow>, StoreError> {
        let load = |e| StoreError::sqlite("loading sync_known", e);
        let mut stmt = self
            .db()
            .prepare(
                "SELECT item_key, revision, digest, size_bytes, extra \
                 FROM sync_known ORDER BY item_key",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut out = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            let (Some(item_key), Some(extra)) = (
                text_of(row.get_ref(0).map_err(load)?),
                text_of(row.get_ref(4).map_err(load)?),
            ) else {
                continue;
            };
            let blob: Vec<u8> = row.get(2).map_err(load)?;
            let Ok(digest) = <[u8; 32]>::try_from(blob.as_slice()) else {
                continue;
            };
            let size: i64 = row.get(3).map_err(load)?;
            out.push(SyncKnownRow {
                item_key,
                revision: row.get(1).map_err(load)?,
                digest,
                size_bytes: u64::try_from(size).unwrap_or(0),
                extra,
            });
        }
        Ok(out)
    }

    /// Loads every `sync_pending` mark, oldest `changed_at` first.
    pub fn load_sync_pending(&self) -> Result<Vec<SyncPendingRow>, StoreError> {
        let load = |e| StoreError::sqlite("loading sync_pending", e);
        let mut stmt = self
            .db()
            .prepare(
                "SELECT item_key, changed_at FROM sync_pending ORDER BY changed_at ASC, item_key ASC",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut out = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            let Some(item_key) = text_of(row.get_ref(0).map_err(load)?) else {
                continue;
            };
            out.push(SyncPendingRow {
                item_key,
                changed_at: row.get(1).map_err(load)?,
            });
        }
        Ok(out)
    }

    /// Loads every `sync_held` row ordered by revision.
    pub fn load_sync_held(&self) -> Result<Vec<SyncHeldRow>, StoreError> {
        let load = |e| StoreError::sqlite("loading sync_held", e);
        let mut stmt = self
            .db()
            .prepare(
                "SELECT item_key, revision, changed_at, deleted, value, reason \
                 FROM sync_held ORDER BY revision ASC, item_key ASC",
            )
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut out = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            let (Some(item_key), Some(value)) = (
                text_of(row.get_ref(0).map_err(load)?),
                text_of(row.get_ref(4).map_err(load)?),
            ) else {
                continue;
            };
            let deleted: i64 = row.get(3).map_err(load)?;
            let reason: i64 = row.get(5).map_err(load)?;
            out.push(SyncHeldRow {
                item_key,
                revision: row.get(1).map_err(load)?,
                changed_at: row.get(2).map_err(load)?,
                deleted: deleted != 0,
                value,
                reason: u32::try_from(reason).unwrap_or(0),
            });
        }
        Ok(out)
    }

    /// Loads every `sync_declined` row ordered by item key.
    pub fn load_sync_declined(&self) -> Result<Vec<SyncDeclinedRow>, StoreError> {
        let load = |e| StoreError::sqlite("loading sync_declined", e);
        let mut stmt = self
            .db()
            .prepare("SELECT item_key, revision FROM sync_declined ORDER BY item_key ASC")
            .map_err(load)?;
        let mut cursor = stmt.query([]).map_err(load)?;
        let mut out = Vec::new();
        while let Some(row) = cursor.next().map_err(load)? {
            let Some(item_key) = text_of(row.get_ref(0).map_err(load)?) else {
                continue;
            };
            out.push(SyncDeclinedRow {
                item_key,
                revision: row.get(1).map_err(load)?,
            });
        }
        Ok(out)
    }
}
