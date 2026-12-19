//! Forward-compatibility checks, pre-migration backups, and atomic schema downgrades.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use tracing::warn;

use crate::error::StoreError;
use crate::migrations::{STEPS, known, min_compatible_version};
use crate::open::{BUSY_TIMEOUT, DB_FILE, SIDECARS};

/// Schema version bounds compiled into this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaInfo {
    /// Latest `user_version` this build knows and migrates to.
    pub known_version: u32,
    /// Lowest `user_version` compatible with databases written by this build.
    pub min_compatible_version: u32,
}

/// Returns the schema version bounds compiled into this build.
#[must_use]
pub fn schema_info() -> SchemaInfo {
    SchemaInfo {
        known_version: known(),
        min_compatible_version: min_compatible_version(),
    }
}

/// Every table (including FTS5 shadow tables) created by migrations `1..=30`.
pub(crate) const V30_KNOWN_TABLES: &[&str] = &[
    "frecency",
    "query_picks",
    "quicklink",
    "clip",
    "clip_fts",
    "clip_fts_data",
    "clip_fts_idx",
    "clip_fts_docsize",
    "clip_fts_config",
    "snippet",
    "quicklink_seed",
    "timer",
    "window_command",
    "window_layout",
    "window_layout_entry",
    "calc_history",
    "shell_history",
    "sync_state",
    "sync_known",
    "sync_pending",
    "sync_held",
    "sync_declined",
    "web_history",
    "screenshot_text",
    "screenshot_fts",
    "screenshot_fts_data",
    "screenshot_fts_idx",
    "screenshot_fts_docsize",
    "screenshot_fts_config",
    "calendar_account",
    "calendar_source",
    "calendar_event",
    "calendar_attendee",
    "flash_notes",
    "flash_notes_fts",
    "flash_notes_fts_data",
    "flash_notes_fts_idx",
    "flash_notes_fts_docsize",
    "flash_notes_fts_config",
    "flash_tasks",
    "plugin_command_meta",
    "focus_categories",
    "focus_session",
    "dictation_history",
    "ai_commands",
    "ai_chats",
    "ai_messages",
    "ai_memories",
    "ai_quick_history",
    "ai_model_cache",
];

/// Exact set of tables introduced by Sparks Nightly (v31–v34), matching
/// [`DROP_SPARKS_NIGHTLY_AND_META_SQL`].
const SPARKS_NIGHTLY_TABLES: &[&str] = &[
    "agent_projects",
    "agent_threads",
    "agent_runs",
    "agent_events",
    "agent_approvals",
    "agent_automations",
    "agent_project_mcp_overrides",
    "agent_project_mcp_trust",
    "agent_environments",
    "agent_project_links",
    "agent_remote_outbox",
    "agent_remote_pending_ops",
];

/// Drops known Sparks Nightly tables (v31–v34) and `schema_meta` in reverse FK order.
const DROP_SPARKS_NIGHTLY_AND_META_SQL: &str = "\
DROP TABLE IF EXISTS schema_meta;
DROP TABLE IF EXISTS agent_remote_pending_ops;
DROP TABLE IF EXISTS agent_remote_outbox;
DROP TABLE IF EXISTS agent_project_links;
DROP TABLE IF EXISTS agent_environments;
DROP TABLE IF EXISTS agent_project_mcp_trust;
DROP TABLE IF EXISTS agent_project_mcp_overrides;
DROP TABLE IF EXISTS agent_automations;
DROP TABLE IF EXISTS agent_approvals;
DROP TABLE IF EXISTS agent_events;
DROP TABLE IF EXISTS agent_runs;
DROP TABLE IF EXISTS agent_threads;
DROP TABLE IF EXISTS agent_projects;";

/// Reverts Step 35 (`schema_meta`).
pub(crate) const DOWN_STEP_35: &str = "DROP TABLE IF EXISTS schema_meta;";

/// Reverts Step 34 (`agent_environments.share_local_sessions`).
pub(crate) const DOWN_STEP_34: &str =
    "ALTER TABLE agent_environments DROP COLUMN share_local_sessions;";

/// Reverts Step 33 (remote environments, links, outbox, pending ops, and remote columns).
pub(crate) const DOWN_STEP_33: &str = "\
DROP TABLE IF EXISTS agent_remote_pending_ops;
DROP TABLE IF EXISTS agent_remote_outbox;
DROP TABLE IF EXISTS agent_project_links;
DROP TABLE IF EXISTS agent_environments;
ALTER TABLE agent_threads DROP COLUMN wake_parent;
ALTER TABLE agent_threads DROP COLUMN remote_run_id;
ALTER TABLE agent_threads DROP COLUMN remote_thread_id;
ALTER TABLE agent_projects DROP COLUMN remote_exposed;
ALTER TABLE agent_projects DROP COLUMN git_remote_norm;";

/// Reverts Step 32 by rebuilding `agent_threads` without the FK-constrained `parent_thread_id`
/// column and dropping the MCP override/trust tables and added columns.
pub(crate) const DOWN_STEP_32: &str = "\
DROP TABLE IF EXISTS agent_project_mcp_trust;
DROP TABLE IF EXISTS agent_project_mcp_overrides;
DROP INDEX IF EXISTS idx_agent_threads_parent;
DROP INDEX IF EXISTS idx_agent_threads_pr_watch;
ALTER TABLE agent_runs DROP COLUMN reasoning_effort;
ALTER TABLE agent_runs DROP COLUMN interaction_mode;
CREATE TABLE agent_threads_v31 (
    id                   TEXT    PRIMARY KEY,
    project_id           TEXT    NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    title                TEXT    NOT NULL,
    status               TEXT    NOT NULL DEFAULT 'idle',
    driver               TEXT    NOT NULL DEFAULT 'native',
    model                TEXT    NOT NULL DEFAULT '',
    worktree_mode        TEXT    NOT NULL DEFAULT 'isolated',
    approval_policy      TEXT    NOT NULL DEFAULT 'workspace_auto',
    worktree_path        TEXT    NOT NULL DEFAULT '',
    branch_name          TEXT    NOT NULL DEFAULT '',
    base_commit          TEXT    NOT NULL DEFAULT '',
    driver_sessions_json TEXT    NOT NULL DEFAULT '{}',
    unread               INTEGER NOT NULL DEFAULT 0,
    pinned               INTEGER NOT NULL DEFAULT 0,
    archived             INTEGER NOT NULL DEFAULT 0,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
INSERT INTO agent_threads_v31 (
    id, project_id, title, status, driver, model, worktree_mode, approval_policy,
    worktree_path, branch_name, base_commit, driver_sessions_json,
    unread, pinned, archived, created_at, updated_at
)
SELECT
    id, project_id, title, status, driver, model, worktree_mode, approval_policy,
    worktree_path, branch_name, base_commit, driver_sessions_json,
    unread, pinned, archived, created_at, updated_at
FROM agent_threads;
DROP TABLE agent_threads;
ALTER TABLE agent_threads_v31 RENAME TO agent_threads;
CREATE INDEX idx_agent_threads_project ON agent_threads(project_id, updated_at DESC);
CREATE INDEX idx_agent_threads_inbox ON agent_threads(archived, pinned DESC, unread DESC, updated_at DESC);
ALTER TABLE agent_projects DROP COLUMN environment_id;";

/// Reverts Step 31 (base Flash Agents tables).
pub(crate) const DOWN_STEP_31: &str = "\
DROP TABLE IF EXISTS agent_automations;
DROP TABLE IF EXISTS agent_approvals;
DROP TABLE IF EXISTS agent_events;
DROP TABLE IF EXISTS agent_runs;
DROP TABLE IF EXISTS agent_threads;
DROP TABLE IF EXISTS agent_projects;";

const BACKUPS_DIR: &str = "backups";
pub(crate) const MAX_BACKUP_KEEP: usize = 2;
pub(crate) const MIGRATION_BACKUP_PREFIX: &str = "flash.db.v";
const NIGHTLY_BACKUP_PREFIX: &str = "flash.db.nightly-v";

/// Returns `true` iff `agent_projects` exists and every non-`sqlite_%` table is in
/// [`V30_KNOWN_TABLES`], [`SPARKS_NIGHTLY_TABLES`], or is `"schema_meta"` when allowed.
pub(crate) fn is_known_additive_sparks_nightly(
    conn: &Connection,
    allow_schema_meta: bool,
) -> Result<bool, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")?;
    let mut rows = stmt.query([])?;
    let mut saw_agent_projects = false;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        if name.starts_with("sqlite_") {
            continue;
        }
        if name == "agent_projects" {
            saw_agent_projects = true;
            continue;
        }
        if SPARKS_NIGHTLY_TABLES.contains(&name.as_str())
            || (allow_schema_meta && name == "schema_meta")
        {
            continue;
        }
        if !V30_KNOWN_TABLES.contains(&name.as_str()) {
            return Ok(false);
        }
    }
    Ok(saw_agent_projects)
}

/// Parsed `schema_meta.min_compatible_version` state.
enum SchemaMetaCompat {
    Absent,
    Value(u32),
    MissingOrInvalid,
}

/// Reads `schema_meta.min_compatible_version` when `schema_meta` exists.
fn read_min_compatible_version(conn: &Connection) -> Result<SchemaMetaCompat, rusqlite::Error> {
    if !has_table(conn, "schema_meta")? {
        return Ok(SchemaMetaCompat::Absent);
    }
    let mut stmt =
        conn.prepare("SELECT value FROM schema_meta WHERE key = 'min_compatible_version'")?;
    let mut rows = stmt.query([])?;
    if let Some(row) = rows.next()? {
        let value: i64 = row.get(0)?;
        return Ok(u32::try_from(value)
            .map_or(SchemaMetaCompat::MissingOrInvalid, SchemaMetaCompat::Value));
    }
    Ok(SchemaMetaCompat::MissingOrInvalid)
}

/// Strictly read-only forward-compatibility check for databases where `found > known()`.
///
/// Must never execute any write or pragma that modifies the database header so rejected
/// databases stay byte-for-byte untouched.
pub(crate) fn is_forward_compatible(
    conn: &Connection,
    found: u32,
) -> Result<bool, rusqlite::Error> {
    match read_min_compatible_version(conn)? {
        SchemaMetaCompat::Value(min_compat) => return Ok(min_compat <= known()),
        SchemaMetaCompat::MissingOrInvalid => return Ok(false),
        SchemaMetaCompat::Absent => {}
    }
    if known() == 30 && (31..=34).contains(&found) {
        return is_known_additive_sparks_nightly(conn, false);
    }
    Ok(false)
}

/// Updates `schema_meta` when present after a forward migration completes.
pub(crate) fn write_schema_meta_if_present(conn: &Connection) -> Result<(), rusqlite::Error> {
    if !has_table(conn, "schema_meta")? {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO schema_meta (key, value) VALUES ('min_compatible_version', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [i64::from(min_compatible_version())],
    )?;
    conn.execute(
        "INSERT INTO schema_meta (key, value) VALUES ('last_writer_version', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [i64::from(known())],
    )?;
    Ok(())
}

/// Writes an atomic `VACUUM INTO` snapshot into `<db_dir>/backups/<filename>` and prunes older
/// files matching `prune_prefix` beyond `max_keep`.
pub(crate) fn backup_database(
    conn: &Connection,
    db_dir: &Path,
    filename: &str,
    prune_prefix: &str,
    max_keep: usize,
) -> Result<(), StoreError> {
    let backups = db_dir.join(BACKUPS_DIR);
    std::fs::create_dir_all(&backups).map_err(|source| StoreError::Io {
        context: "creating the database backup folder",
        source,
    })?;
    set_dir_owner_only(&backups)?;
    let tmp = backups.join(format!("{filename}.tmp-{}", std::process::id()));
    let final_path = backups.join(filename);
    if tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
    }
    let tmp_str = tmp.to_str().ok_or_else(|| StoreError::Io {
        context: "preparing database backup path",
        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "non-utf8 backup path"),
    })?;
    if let Err(source) = conn.execute("VACUUM INTO ?1", [tmp_str]) {
        let _ = std::fs::remove_file(&tmp);
        return Err(StoreError::sqlite("backing up flash.db", source));
    }
    if let Err(err) = set_file_owner_only(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(source) = std::fs::rename(&tmp, &final_path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(StoreError::Io {
            context: "finalizing database backup",
            source,
        });
    }
    prune_backups(&backups, prune_prefix, max_keep);
    Ok(())
}

/// Prepares `flash.db` inside `db_dir` for an older build targeting `target_version`.
///
/// Returns `Ok(true)` when a backup was created and the database was downgraded (or restored from
/// a verified pre-migration backup), or `Ok(false)` when no database exists or `user_version` is
/// already `<= target_version`.
pub fn prepare_downgrade(db_dir: &Path, target_version: u32) -> Result<bool, StoreError> {
    let db_path = db_dir.join(DB_FILE);
    if !db_path.exists() {
        return Ok(false);
    }
    let mut conn =
        Connection::open(&db_path).map_err(|e| StoreError::sqlite("opening flash.db", e))?;
    conn.busy_timeout(BUSY_TIMEOUT)
        .map_err(|e| StoreError::sqlite("setting busy_timeout", e))?;
    let found: u32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| StoreError::sqlite("reading user_version", e))?;
    if found <= target_version {
        return Ok(false);
    }

    let can_use_down_sql = found <= known()
        && usize::try_from(target_version).is_ok_and(|t| {
            usize::try_from(found)
                .is_ok_and(|f| STEPS[t..f].iter().all(|step| step.down_sql.is_some()))
        });
    let meta_allows_target = match read_min_compatible_version(&conn)
        .map_err(|e| StoreError::sqlite("reading schema_meta for downgrade", e))?
    {
        SchemaMetaCompat::Absent => true,
        SchemaMetaCompat::Value(min_compat) => min_compat <= target_version,
        SchemaMetaCompat::MissingOrInvalid => false,
    };
    let can_drop_sparks = !can_use_down_sql
        && known() == 30
        && target_version == 30
        && (31..=35).contains(&found)
        && (found != 35 || meta_allows_target)
        && is_known_additive_sparks_nightly(&conn, found == 35)
            .map_err(|e| StoreError::sqlite("checking schema for downgrade", e))?;
    let can_restore_backup =
        !can_use_down_sql && !can_drop_sparks && has_verified_backup(db_dir, target_version);

    if !can_use_down_sql && !can_drop_sparks && !can_restore_backup {
        return Err(StoreError::TooNew {
            found,
            known: target_version,
        });
    }

    backup_database(
        &conn,
        db_dir,
        &format!("{NIGHTLY_BACKUP_PREFIX}{found}"),
        NIGHTLY_BACKUP_PREFIX,
        MAX_BACKUP_KEEP,
    )?;

    if can_use_down_sql || can_drop_sparks {
        apply_sql_downgrade(&mut conn, found, target_version, can_use_down_sql)?;
        return Ok(true);
    }

    drop(conn);
    if restore_verified_backup(db_dir, &db_path, target_version)? {
        return Ok(true);
    }
    Err(StoreError::TooNew {
        found,
        known: target_version,
    })
}

fn apply_sql_downgrade(
    conn: &mut Connection,
    found: u32,
    target_version: u32,
    use_down_sql: bool,
) -> Result<(), StoreError> {
    conn.pragma_update(None, "foreign_keys", "OFF")
        .map_err(|e| StoreError::sqlite("disabling foreign_keys for downgrade", e))?;
    let tx_result: Result<(), StoreError> = (|| {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| StoreError::sqlite("starting downgrade transaction", e))?;
        if use_down_sql {
            let start = usize::try_from(target_version).unwrap_or(0);
            let end = usize::try_from(found).unwrap_or(0);
            for step in STEPS[start..end].iter().rev() {
                if let Some(sql) = step.down_sql {
                    tx.execute_batch(sql)
                        .map_err(|e| StoreError::sqlite("downgrading flash.db", e))?;
                }
            }
        } else {
            tx.execute_batch(DROP_SPARKS_NIGHTLY_AND_META_SQL)
                .map_err(|e| StoreError::sqlite("downgrading flash.db", e))?;
            let leftovers: bool = tx
                .prepare(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND (name LIKE 'agent_%' OR name = 'schema_meta'))",
                )
                .and_then(|mut stmt| stmt.query_row([], |r| r.get(0)))
                .map_err(|e| StoreError::sqlite("verifying dropped tables", e))?;
            if leftovers {
                return Err(StoreError::Corrupt);
            }
        }
        tx.pragma_update(None, "user_version", target_version)
            .map_err(|e| StoreError::sqlite("updating user_version for downgrade", e))?;
        let fk_violation: bool = tx
            .prepare("PRAGMA foreign_key_check")
            .and_then(|mut stmt| stmt.exists([]))
            .map_err(|e| StoreError::sqlite("checking foreign keys during downgrade", e))?;
        if fk_violation {
            return Err(StoreError::Corrupt);
        }
        tx.commit()
            .map_err(|e| StoreError::sqlite("committing downgraded flash.db", e))
    })();
    let fk_restore = conn.pragma_update(None, "foreign_keys", "ON");
    tx_result?;
    fk_restore.map_err(|e| StoreError::sqlite("re-enabling foreign_keys", e))?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|e| StoreError::sqlite("checkpointing downgraded flash.db", e))?;
    Ok(())
}

fn has_verified_backup(db_dir: &Path, target_version: u32) -> bool {
    let backup = db_dir
        .join(BACKUPS_DIR)
        .join(format!("{MIGRATION_BACKUP_PREFIX}{target_version}"));
    if !backup.exists() {
        return false;
    }
    let Ok(conn) = Connection::open_with_flags(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return false;
    };
    let version: Result<u32, _> = conn.pragma_query_value(None, "user_version", |r| r.get(0));
    let quick: Result<String, _> = conn.pragma_query_value(None, "quick_check", |r| r.get(0));
    matches!(version, Ok(v) if v == target_version)
        && matches!(quick, Ok(q) if q.eq_ignore_ascii_case("ok"))
}

fn restore_verified_backup(
    db_dir: &Path,
    db_path: &Path,
    target_version: u32,
) -> Result<bool, StoreError> {
    if !has_verified_backup(db_dir, target_version) {
        return Ok(false);
    }
    let backup = db_dir
        .join(BACKUPS_DIR)
        .join(format!("{MIGRATION_BACKUP_PREFIX}{target_version}"));
    let restore_tmp = db_dir.join(format!("{DB_FILE}.restore-tmp-{}", std::process::id()));
    std::fs::copy(&backup, &restore_tmp).map_err(|source| StoreError::Io {
        context: "restoring backup flash.db",
        source,
    })?;
    if let Err(err) = set_file_owner_only(&restore_tmp) {
        let _ = std::fs::remove_file(&restore_tmp);
        return Err(err);
    }
    for suffix in SIDECARS {
        let sidecar_path = sidecar_path(db_path, suffix);
        if let Err(source) = std::fs::remove_file(&sidecar_path)
            && source.kind() != std::io::ErrorKind::NotFound
        {
            let _ = std::fs::remove_file(&restore_tmp);
            return Err(StoreError::Io {
                context: "removing stale database sidecar",
                source,
            });
        }
    }
    if let Err(source) = std::fs::rename(&restore_tmp, db_path) {
        let _ = std::fs::remove_file(&restore_tmp);
        return Err(StoreError::Io {
            context: "swapping restored flash.db",
            source,
        });
    }
    Ok(true)
}

fn sidecar_path(base: &Path, suffix: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn has_table(conn: &Connection, table: &str) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )
}

fn prune_backups(dir: &Path, prefix: &str, max_keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut matched: Vec<(SystemTime, String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if !name.starts_with(prefix) || name.contains(".tmp-") {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        matched.push((modified, name.to_owned(), entry.path()));
    }
    matched.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut failed = 0_u32;
    for (_, _, path) in matched.into_iter().skip(max_keep) {
        if std::fs::remove_file(path).is_err() {
            failed += 1;
        }
    }
    if failed > 0 {
        warn!(target: "flash::core", failed, "older database backups could not be deleted");
    }
}

#[cfg(unix)]
fn set_dir_owner_only(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).map_err(|source| {
        StoreError::Io {
            context: "setting backup folder permissions",
            source,
        }
    })
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "unix implementation returns io errors"
)]
fn set_dir_owner_only(_path: &Path) -> Result<(), StoreError> {
    Ok(())
}

#[cfg(unix)]
fn set_file_owner_only(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|source| {
        StoreError::Io {
            context: "setting backup file permissions",
            source,
        }
    })
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "unix implementation returns io errors"
)]
fn set_file_owner_only(_path: &Path) -> Result<(), StoreError> {
    Ok(())
}
