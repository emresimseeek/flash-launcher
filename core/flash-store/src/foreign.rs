//! Read-only readers for other applications' SQLite databases (VS Code family and Zed).
//!
//! Every open uses `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_URI | SQLITE_OPEN_NO_MUTEX`, runs no
//! pragmas, executes only `SELECT`, and closes before returning.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use thiserror::Error;

/// Failure reading a foreign application's SQLite database.
#[derive(Debug, Error)]
pub enum ForeignDbError {
    /// The database file could not be opened or queried.
    #[error("foreign sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The database schema does not match the expected table or columns.
    #[error("foreign sqlite schema mismatch")]
    UnknownSchema,
    /// A value or database file exceeded the caller's byte limit.
    #[error("foreign sqlite value exceeds limit")]
    TooLarge,
    /// The value failed caller validation (for example, a torn read).
    #[error("foreign sqlite value failed validation")]
    InvalidValue,
    /// The database file was missing or unreadable before copying.
    #[error("foreign sqlite file missing or unreadable")]
    MissingOrUnreadable,
    /// Copying the database or its sidecar file into the private folder failed.
    #[error("foreign sqlite copy failed")]
    CopyFailed,
}

/// Result of reading a foreign SQLite database through a private temporary copy.
#[derive(Debug)]
pub struct PrivateCopyRead<T> {
    /// Value returned by the caller's query closure.
    pub value: T,
    /// Wall time spent copying the database and any WAL/journal sidecar, in milliseconds.
    pub copy_ms: u64,
    /// Wall time spent opening the copy and running the query, in milliseconds.
    pub read_ms: u64,
}

/// One row from Zed's `workspaces` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZedWorkspaceRow {
    /// Newline-separated workspace folder paths.
    pub paths: String,
    /// Optional comma-separated ordering indices.
    pub paths_order: Option<String>,
    /// Optional timestamp text used for ordering.
    pub timestamp: Option<String>,
}

/// Percent-encodes `path` into a `file:` SQLite URI with `query` (e.g. `immutable=1` or
/// `mode=ro`).
fn sqlite_file_uri(path: &Path, query: &str) -> String {
    let raw = path.to_string_lossy();
    let mut uri = String::with_capacity(raw.len() + query.len() + 16);
    uri.push_str("file:");
    let normalized: String = if cfg!(windows) {
        raw.replace('\\', "/")
    } else {
        raw.into_owned()
    };
    if !normalized.starts_with('/') {
        uri.push('/');
    }
    for byte in normalized.as_bytes() {
        match *byte {
            b'%' | b'?' | b'#' => {
                let _ = write!(uri, "%{byte:02X}");
            }
            0x20..=0x7E => uri.push(char::from(*byte)),
            _ => {
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    uri.push('?');
    uri.push_str(query);
    uri
}

fn open_foreign(path: &Path, query: &str) -> Result<Connection, rusqlite::Error> {
    let uri = sqlite_file_uri(path, query);
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(uri, flags)
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(path.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}

fn query_vscode_item(
    path: &Path,
    max_bytes: usize,
    validate: &dyn Fn(&[u8]) -> bool,
) -> Result<Option<Vec<u8>>, ForeignDbError> {
    let conn = open_foreign(path, "immutable=1")?;
    let mut stmt = conn.prepare(
        "SELECT key, value FROM ItemTable \
         WHERE key IN ('history.recentlyOpenedPathsList', 'recently.opened')",
    )?;
    let mut primary: Option<Vec<u8>> = None;
    let mut secondary: Option<Vec<u8>> = None;

    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let (ValueRef::Blob(bytes) | ValueRef::Text(bytes)) = row.get_ref(1)? else {
            continue;
        };
        if bytes.len() > max_bytes {
            return Err(ForeignDbError::TooLarge);
        }
        if key == "history.recentlyOpenedPathsList" {
            primary = Some(bytes.to_vec());
        } else if key == "recently.opened" {
            secondary = Some(bytes.to_vec());
        }
    }

    let Some(chosen) = primary.or(secondary) else {
        return Ok(None);
    };
    if !validate(&chosen) {
        return Err(ForeignDbError::InvalidValue);
    }
    Ok(Some(chosen))
}

/// Reads the recently-opened paths JSON from a VS Code-family `state.vscdb`.
///
/// Opens with `immutable=1` so Flash never takes a lock that could disturb a running editor's
/// rollback-journal write. On a read or validation failure, retries once, then falls back to
/// `<db_path>.backup`.
pub fn read_vscode_recent_json(
    db_path: &Path,
    max_bytes: usize,
    validate: impl Fn(&[u8]) -> bool,
) -> Result<Option<Vec<u8>>, ForeignDbError> {
    match query_vscode_item(db_path, max_bytes, &validate) {
        Ok(val) => return Ok(val),
        Err(ForeignDbError::TooLarge) => return Err(ForeignDbError::TooLarge),
        Err(_) => {}
    }
    match query_vscode_item(db_path, max_bytes, &validate) {
        Ok(val) => Ok(val),
        Err(ForeignDbError::TooLarge) => Err(ForeignDbError::TooLarge),
        Err(first_err) => {
            let backup = append_suffix(db_path, ".backup");
            if fs::symlink_metadata(&backup).is_ok() {
                return query_vscode_item(&backup, max_bytes, &validate);
            }
            Err(first_err)
        }
    }
}

fn is_busy(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

fn is_retryable_copy_error(err: &ForeignDbError) -> bool {
    match err {
        ForeignDbError::CopyFailed => true,
        ForeignDbError::Sqlite(sqlite_err) => matches!(
            sqlite_err.sqlite_error_code(),
            Some(
                ErrorCode::DatabaseBusy
                    | ErrorCode::DatabaseLocked
                    | ErrorCode::DatabaseCorrupt
                    | ErrorCode::NotADatabase
            )
        ),
        ForeignDbError::UnknownSchema
        | ForeignDbError::TooLarge
        | ForeignDbError::InvalidValue
        | ForeignDbError::MissingOrUnreadable => false,
    }
}

static COPY_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

struct PrivateCopyDir {
    path: PathBuf,
}

impl Drop for PrivateCopyDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn create_private_copy_dir(cache_root: &Path) -> Result<PrivateCopyDir, ForeignDbError> {
    fs::create_dir_all(cache_root).map_err(|_| ForeignDbError::CopyFailed)?;
    let pid = std::process::id();
    for _ in 0..16 {
        let seq = COPY_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = cache_root.join(format!("{pid}-{seq}"));
        let created = create_owner_only_dir(&dir);
        match created {
            Ok(()) => return Ok(PrivateCopyDir { path: dir }),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(ForeignDbError::CopyFailed),
        }
    }
    Err(ForeignDbError::CopyFailed)
}

#[cfg(unix)]
fn create_owner_only_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    fs::DirBuilder::new().mode(0o700).create(dir)
}

#[cfg(not(unix))]
fn create_owner_only_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir(dir)
}

fn copy_sidecar_if_present(src: &Path, dst: &Path) -> Result<(), ForeignDbError> {
    if fs::symlink_metadata(src).is_err() {
        return Ok(());
    }
    match fs::copy(src, dst) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ForeignDbError::CopyFailed),
    }
}

fn read_private_copy_once<T, F>(
    db_path: &Path,
    cache_root: &Path,
    query: &F,
) -> Result<PrivateCopyRead<T>, ForeignDbError>
where
    F: Fn(&Connection) -> Result<T, ForeignDbError>,
{
    let temp_dir = create_private_copy_dir(cache_root)?;
    let copy_db = temp_dir.path.join("db.sqlite");

    let copy_start = Instant::now();
    fs::copy(db_path, &copy_db).map_err(|_| ForeignDbError::CopyFailed)?;
    copy_sidecar_if_present(
        &append_suffix(db_path, "-wal"),
        &append_suffix(&copy_db, "-wal"),
    )?;
    copy_sidecar_if_present(
        &append_suffix(db_path, "-journal"),
        &append_suffix(&copy_db, "-journal"),
    )?;
    let copy_ms = u64::try_from(copy_start.elapsed().as_millis()).unwrap_or(u64::MAX);

    let read_start = Instant::now();
    let uri = sqlite_file_uri(&copy_db, "mode=rw");
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(uri, flags)?;
    let value = query(&conn)?;
    // Close the SQLite handle before removing the private directory (required on Windows).
    drop(conn);
    let read_ms = u64::try_from(read_start.elapsed().as_millis()).unwrap_or(u64::MAX);
    drop(temp_dir);

    Ok(PrivateCopyRead {
        value,
        copy_ms,
        read_ms,
    })
}

/// Reads a foreign SQLite database through a private temporary copy under `cache_root`.
///
/// Copies the database and any `-wal` or `-journal` sidecar into a fresh owner-only folder,
/// opens the copy read-write so SQLite can recover a hot journal or rebuild a `-shm` index on
/// Flash's own copy without touching the source folder, runs `query`, closes the connection,
/// and deletes the folder immediately. Retries once on copy failure, `SQLITE_BUSY`, or
/// `SQLITE_CORRUPT`.
pub fn read_private_copy<T, F>(
    db_path: &Path,
    cache_root: &Path,
    max_bytes: u64,
    query: F,
) -> Result<PrivateCopyRead<T>, ForeignDbError>
where
    F: Fn(&Connection) -> Result<T, ForeignDbError>,
{
    let meta = fs::symlink_metadata(db_path).map_err(|_| ForeignDbError::MissingOrUnreadable)?;
    if !meta.is_file() {
        return Err(ForeignDbError::MissingOrUnreadable);
    }
    if meta.len() > max_bytes {
        return Err(ForeignDbError::TooLarge);
    }

    match read_private_copy_once(db_path, cache_root, &query) {
        Ok(res) => Ok(res),
        Err(err) if is_retryable_copy_error(&err) => {
            read_private_copy_once(db_path, cache_root, &query)
        }
        Err(err) => Err(err),
    }
}

/// Removes any leftover temporary database copy folders under `cache_root` left by a prior crash.
pub fn sweep_private_copies(cache_root: &Path) {
    let Ok(entries) = fs::read_dir(cache_root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

fn query_zed_workspaces_once(
    db_path: &Path,
    query_mode: &str,
    limit: usize,
) -> Result<Vec<ZedWorkspaceRow>, ForeignDbError> {
    let conn = open_foreign(db_path, query_mode)?;
    let mut stmt = conn
        .prepare(
            "SELECT paths, paths_order, timestamp FROM workspaces \
             WHERE paths IS NOT NULL AND paths != '' AND remote_connection_id IS NULL \
             ORDER BY timestamp DESC LIMIT ?1",
        )
        .map_err(|err| {
            if is_busy(&err) {
                ForeignDbError::Sqlite(err)
            } else {
                ForeignDbError::UnknownSchema
            }
        })?;
    let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut rows = stmt.query([limit_i64])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let paths: String = row.get(0)?;
        let paths_order: Option<String> = row.get(1)?;
        let timestamp = match row.get_ref(2)? {
            ValueRef::Text(b) => Some(String::from_utf8_lossy(b).into_owned()),
            ValueRef::Integer(n) => Some(n.to_string()),
            ValueRef::Real(f) => Some(f.to_string()),
            ValueRef::Null | ValueRef::Blob(_) => None,
        };
        out.push(ZedWorkspaceRow {
            paths,
            paths_order,
            timestamp,
        });
    }
    Ok(out)
}

/// Reads recent local workspaces from Zed's WAL `db.sqlite`.
///
/// Opens with `mode=ro` only when both `-wal` and `-shm` already exist (so SQLite never creates
/// new files in Zed's directory); otherwise opens with `immutable=1`. Retries once on
/// `SQLITE_BUSY`.
pub fn read_zed_workspaces(
    db_path: &Path,
    limit: usize,
) -> Result<Vec<ZedWorkspaceRow>, ForeignDbError> {
    let wal_exists = fs::symlink_metadata(append_suffix(db_path, "-wal")).is_ok();
    let shm_exists = fs::symlink_metadata(append_suffix(db_path, "-shm")).is_ok();
    let mode = if wal_exists && shm_exists {
        "mode=ro"
    } else {
        "immutable=1"
    };

    match query_zed_workspaces_once(db_path, mode, limit) {
        Ok(rows) => Ok(rows),
        Err(ForeignDbError::Sqlite(err)) if is_busy(&err) => {
            query_zed_workspaces_once(db_path, mode, limit)
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use rusqlite::Connection;

    use super::{ForeignDbError, read_vscode_recent_json, read_zed_workspaces};

    fn create_vscode_db(path: &Path, key: &str, value: &str) {
        let conn = Connection::open(path).unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ItemTable (key, value) VALUES (?1, ?2)",
            [key, value],
        )
        .unwrap();
    }

    fn create_zed_db(path: &Path, wal: bool) -> Connection {
        let conn = Connection::open(path).unwrap();
        if wal {
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        }
        conn.execute(
            "CREATE TABLE workspaces (\
                workspace_id INTEGER PRIMARY KEY, \
                paths TEXT, \
                paths_order TEXT, \
                timestamp TEXT, \
                remote_connection_id INTEGER\
            )",
            [],
        )
        .unwrap();
        conn
    }

    fn dir_names(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn an_immutable_read_never_blocks_a_writer() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_immutable_writer");
        let db = dir.path().join("state.vscdb");
        let old_json = r#"{"entries":[{"folderUri":"file:///tmp/old"}]}"#;
        let new_json = r#"{"entries":[{"folderUri":"file:///tmp/new"}]}"#;
        create_vscode_db(&db, "history.recentlyOpenedPathsList", old_json);

        let mut writer = Connection::open(&db).unwrap();
        let tx = writer.transaction().unwrap();
        tx.execute(
            "INSERT INTO ItemTable (key, value) VALUES ('history.recentlyOpenedPathsList', ?1)",
            [new_json],
        )
        .unwrap();

        let got = read_vscode_recent_json(&db, 4 * 1024 * 1024, |b| b.starts_with(b"{"));
        // The writer's COMMIT must succeed without SQLITE_BUSY.
        tx.commit().unwrap();

        if let Ok(Some(bytes)) = got {
            assert_eq!(bytes, old_json.as_bytes());
        }
    }

    #[test]
    fn a_torn_value_is_read_again_then_from_the_backup() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_torn_backup");
        let db = dir.path().join("state.vscdb");
        let backup = dir.path().join("state.vscdb.backup");
        create_vscode_db(&db, "history.recentlyOpenedPathsList", "not-valid-json");
        let backup_json = r#"{"entries":[{"folderUri":"file:///tmp/backup"}]}"#;
        create_vscode_db(&backup, "history.recentlyOpenedPathsList", backup_json);

        let got = read_vscode_recent_json(&db, 4 * 1024 * 1024, |b| b.starts_with(b"{")).unwrap();
        assert_eq!(got.as_deref(), Some(backup_json.as_bytes()));

        // When the backup is also invalid, the read returns an error (skipped by caller).
        create_vscode_db(&backup, "history.recentlyOpenedPathsList", "also-broken");
        let err = read_vscode_recent_json(&db, 4 * 1024 * 1024, |b| b.starts_with(b"{"));
        assert!(matches!(err, Err(ForeignDbError::InvalidValue)));
    }

    #[test]
    fn a_wal_read_sees_the_committed_list() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_wal_committed");
        let db = dir.path().join("db.sqlite");
        let conn = create_zed_db(&db, true);
        conn.execute(
            "INSERT INTO workspaces (paths, paths_order, timestamp, remote_connection_id) \
             VALUES ('/tmp/alpha', '0', '2026-12-01 10:00:00', NULL)",
            [],
        )
        .unwrap();
        // Keep `conn` open so `-wal` and `-shm` stay present.
        assert!(dir.path().join("db.sqlite-wal").exists());
        assert!(dir.path().join("db.sqlite-shm").exists());

        let before = dir_names(dir.path());
        let rows = read_zed_workspaces(&db, 500).unwrap();
        let after = dir_names(dir.path());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].paths, "/tmp/alpha");
        assert_eq!(before, after);
        drop(conn);
    }

    #[test]
    fn a_wal_database_without_shm_or_wal_is_read_immutable() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_wal_missing_sidecars");
        let db = dir.path().join("db.sqlite");
        {
            let conn = create_zed_db(&db, true);
            conn.execute(
                "INSERT INTO workspaces (paths, paths_order, timestamp, remote_connection_id) \
                 VALUES ('/tmp/beta', '0', '2026-12-01 10:00:00', NULL)",
                [],
            )
            .unwrap();
        }
        // Clean close checkpoints and removes `-wal` and `-shm`.
        assert!(!dir.path().join("db.sqlite-wal").exists());
        assert!(!dir.path().join("db.sqlite-shm").exists());

        let before = dir_names(dir.path());
        let rows = read_zed_workspaces(&db, 500).unwrap();
        let after = dir_names(dir.path());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].paths, "/tmp/beta");
        assert_eq!(before, after);
    }

    #[test]
    fn a_wal_read_adds_no_file_to_the_folder() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_wal_no_new_files");
        let db = dir.path().join("db.sqlite");
        {
            let conn = create_zed_db(&db, true);
            conn.execute(
                "INSERT INTO workspaces (paths, paths_order, timestamp, remote_connection_id) \
                 VALUES ('/tmp/gamma', '0', '2026-12-01 10:00:00', NULL)",
                [],
            )
            .unwrap();
        }
        // Leave only a stray `-wal` without `-shm`.
        fs::write(dir.path().join("db.sqlite-wal"), b"").unwrap();
        let before = dir_names(dir.path());
        let rows = read_zed_workspaces(&db, 500).unwrap();
        let after = dir_names(dir.path());
        assert_eq!(rows.len(), 1);
        assert_eq!(before, after);
    }

    #[test]
    fn a_uri_path_with_reserved_characters_opens() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_uri_reserved");
        let sub = dir.path().join("dir#with%chars");
        fs::create_dir_all(&sub).unwrap();
        let name = if cfg!(windows) {
            "state%20#1.vscdb"
        } else {
            "state?a#b%c.vscdb"
        };
        let db = sub.join(name);
        let json = r#"{"entries":[{"folderUri":"file:///tmp/special"}]}"#;
        create_vscode_db(&db, "history.recentlyOpenedPathsList", json);

        let got = read_vscode_recent_json(&db, 4 * 1024 * 1024, |b| b.starts_with(b"{")).unwrap();
        assert_eq!(got.as_deref(), Some(json.as_bytes()));
    }

    fn create_items_db(path: &Path, wal: bool) -> Connection {
        let conn = Connection::open(path).unwrap();
        if wal {
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        }
        conn.execute(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, val TEXT NOT NULL)",
            [],
        )
        .unwrap();
        conn
    }

    fn read_item_vals(conn: &Connection) -> Result<Vec<String>, ForeignDbError> {
        let mut stmt = conn.prepare("SELECT val FROM items ORDER BY id")?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(row.get(0)?);
        }
        Ok(out)
    }

    #[test]
    fn a_locked_database_is_read_through_a_copy() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_exclusive");
        let db = dir.path().join("History");
        let cache = dir.path().join("cache");
        let mut writer = create_items_db(&db, false);
        writer
            .execute("INSERT INTO items (id, val) VALUES (1, 'committed')", [])
            .unwrap();
        writer
            .pragma_update(None, "locking_mode", "EXCLUSIVE")
            .unwrap();
        let tx = writer.transaction().unwrap();
        tx.execute("INSERT INTO items (id, val) VALUES (2, 'uncommitted')", [])
            .unwrap();

        let res = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, read_item_vals).unwrap();
        assert_eq!(res.value, vec!["committed".to_owned()]);
        // The exclusive writer's commit must succeed undisturbed.
        tx.commit().unwrap();
    }

    #[test]
    fn a_wal_database_copy_sees_uncheckpointed_rows() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_wal");
        let db = dir.path().join("places.sqlite");
        let cache = dir.path().join("cache");
        let writer = create_items_db(&db, true);
        writer
            .execute("INSERT INTO items (id, val) VALUES (1, 'in-wal')", [])
            .unwrap();
        assert!(dir.path().join("places.sqlite-wal").exists());

        let res = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, read_item_vals).unwrap();
        assert_eq!(res.value, vec!["in-wal".to_owned()]);
        drop(writer);
    }

    #[test]
    fn a_hot_journal_copy_rolls_back_to_the_old_rows() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_hot_journal");
        let db = dir.path().join("History");
        let cache = dir.path().join("cache");
        let mut writer = create_items_db(&db, false);
        writer
            .execute("INSERT INTO items (id, val) VALUES (1, 'before')", [])
            .unwrap();
        let tx = writer.transaction().unwrap();
        tx.execute("INSERT INTO items (id, val) VALUES (2, 'in-flight')", [])
            .unwrap();

        // Reading the copy while the rollback journal is live must roll back to 'before'.
        let res = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, read_item_vals).unwrap();
        assert_eq!(res.value, vec!["before".to_owned()]);
        tx.commit().unwrap();
    }

    #[test]
    fn the_copy_folder_is_gone_after_the_read() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_cleanup");
        let db = dir.path().join("History");
        let cache = dir.path().join("cache");
        let conn = create_items_db(&db, false);
        conn.execute("INSERT INTO items (id, val) VALUES (1, 'one')", [])
            .unwrap();
        drop(conn);

        let _ = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, read_item_vals).unwrap();
        assert!(dir_names(&cache).is_empty());

        // Also deleted when the query fails.
        let err = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, |_| {
            Err::<(), _>(ForeignDbError::UnknownSchema)
        });
        assert!(matches!(err, Err(ForeignDbError::UnknownSchema)));
        assert!(dir_names(&cache).is_empty());
    }

    #[test]
    fn the_start_sweep_removes_left_copies() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_sweep");
        let cache = dir.path().join("cache");
        let leftover_dir = cache.join("999-1");
        fs::create_dir_all(&leftover_dir).unwrap();
        fs::write(leftover_dir.join("db.sqlite"), b"stale").unwrap();
        fs::write(cache.join("stray"), b"stale").unwrap();

        super::sweep_private_copies(&cache);
        assert!(dir_names(&cache).is_empty());
    }

    #[test]
    fn a_copy_over_the_cap_is_skipped() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_cap");
        let db = dir.path().join("History");
        let cache = dir.path().join("cache");
        let conn = create_items_db(&db, false);
        drop(conn);

        let err = super::read_private_copy(&db, &cache, 64, read_item_vals);
        assert!(matches!(err, Err(ForeignDbError::TooLarge)));
        assert!(!cache.exists());
    }

    #[test]
    fn a_failed_copy_is_retried_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_retry");
        let db = dir.path().join("History");
        let cache = dir.path().join("cache");
        let conn = create_items_db(&db, false);
        conn.execute("INSERT INTO items (id, val) VALUES (1, 'ok')", [])
            .unwrap();
        drop(conn);

        let attempts = AtomicUsize::new(0);
        let res = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, |c| {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(ForeignDbError::Sqlite(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                    None,
                )));
            }
            read_item_vals(c)
        })
        .unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(res.value, vec!["ok".to_owned()]);
        assert!(dir_names(&cache).is_empty());
    }

    #[test]
    fn the_source_folder_gains_no_file() {
        let dir = flash_testkit::Scratch::new("flash-store", "foreign_copy_source_untouched");
        let src_dir = dir.path().join("profile");
        fs::create_dir_all(&src_dir).unwrap();
        let db = src_dir.join("places.sqlite");
        let cache = dir.path().join("cache");
        let conn = create_items_db(&db, true);
        conn.execute("INSERT INTO items (id, val) VALUES (1, 'row')", [])
            .unwrap();

        let before = dir_names(&src_dir);
        let res = super::read_private_copy(&db, &cache, 16 * 1024 * 1024, read_item_vals).unwrap();
        let after = dir_names(&src_dir);
        assert_eq!(res.value, vec!["row".to_owned()]);
        assert_eq!(before, after);
        drop(conn);
    }
}
