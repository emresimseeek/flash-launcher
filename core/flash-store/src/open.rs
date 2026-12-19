//! Opening `flash.db`: pragmas, migrations, corruption and
//! newer-version handling.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags, Row};
use tracing::warn;

use crate::clips::{ClipRow, START_CLIPS};
use crate::downgrade::{
    MAX_BACKUP_KEEP, MIGRATION_BACKUP_PREFIX, backup_database, is_forward_compatible,
    write_schema_meta_if_present,
};
use crate::error::{StoreError, is_corrupt};
use crate::migrations::{known, migrations};
use crate::plugin_meta::PluginCommandMetaRow;
use crate::quicklinks::QuicklinkRow;
use crate::ranking::RankRows;
use crate::shell_history::ShellHistoryRow;
use crate::snippets::SnippetRow;
use crate::timers::TimerRow;
use crate::windows::{WindowCommandRow, WindowLayoutRow};

/// SQLite WAL-mode sidecar suffixes moved and cleaned up alongside the main database file.
pub(crate) const SIDECARS: [&str; 2] = ["-wal", "-shm"];

/// The database file name inside the data folder.
pub const DB_FILE: &str = "flash.db";

// Long enough to ride out a checkpoint or a second process; short enough that start-up and the
// writer report trouble instead of hanging.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_millis(2000);

/// A calendar date in UTC, passed in by the core so this crate never reads a clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CivilDate {
    /// Year, for example 2026.
    pub year: i32,
    /// Month, 1-12.
    pub month: u32,
    /// Day of the month, 1-31.
    pub day: u32,
}

/// The read-write connection; owned by the single writer thread once the core runs.
#[derive(Debug)]
pub struct WriterConn {
    pub(crate) conn: Connection,
}

/// A read-only connection for start-up loads.
#[derive(Debug)]
pub struct ReaderConn {
    pub(crate) conn: Connection,
    // Set by the first unreadable row met at run time (FTS, clip_get): one warn per core for its
    // lifetime, never an event, because the start-up notice already told the app.
    unreadable_warned: Arc<AtomicBool>,
}

thread_local! {
    static READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many reads the readers ran on this thread. A path that must touch no disk (the empty
/// window, built on the app's thread) is checked by reading this before and after it; a
/// thread-local count costs one increment per read and needs no lock.
#[must_use]
pub fn reads_on_this_thread() -> u64 {
    READS.with(std::cell::Cell::get)
}

impl ReaderConn {
    /// The connection for one read, counted.
    pub(crate) fn db(&self) -> &Connection {
        READS.with(|reads| reads.set(reads.get() + 1));
        &self.conn
    }

    /// Makes this reader share the run-time warn flag of `other`, so the core's readers together
    /// warn once.
    #[must_use]
    pub fn sharing_warnings_with(mut self, other: &ReaderConn) -> ReaderConn {
        self.unreadable_warned = Arc::clone(&other.unreadable_warned);
        self
    }

    pub(crate) fn note_unreadable(&self) {
        if !self.unreadable_warned.swap(true, Ordering::Relaxed) {
            warn!(target: "flash::core", table = "clips", "an unreadable clipboard row was skipped");
        }
    }
}

/// The result of [`open`].
#[derive(Debug)]
pub struct Opened {
    /// The migrated writer connection.
    pub writer: WriterConn,
    /// Where a corrupt file was moved, when this start found one.
    pub moved_aside: Option<PathBuf>,
}

enum Failure {
    Corrupt,
    Other(StoreError),
}

fn step(context: &'static str, err: rusqlite::Error) -> Failure {
    if is_corrupt(&err) {
        Failure::Corrupt
    } else {
        Failure::Other(StoreError::sqlite(context, err))
    }
}

/// The result of [`start`]: the core's whole start-up read of flash.db.
#[derive(Debug)]
pub struct Started {
    /// The migrated, pruned writer connection.
    pub writer: WriterConn,
    /// Where a corrupt file was moved, when this start found one.
    pub moved_aside: Option<PathBuf>,
    /// Every ranking row left after the prune.
    pub rows: RankRows,
    /// `(frecency rows, pick rows)` the prune deleted.
    pub pruned: (u64, u64),
    /// Every quicklink by id.
    pub quicklinks: Vec<QuicklinkRow>,
    /// The id the next new quicklink gets; ids are never reused.
    pub next_quicklink_id: i64,
    /// The quicklink seed sets already added once.
    pub quicklink_seeds: Vec<String>,
    /// Every snippet by id.
    pub snippets: Vec<SnippetRow>,
    /// The id the next new snippet gets; ids are never reused.
    pub next_snippet_id: i64,
    /// The newest clips by last use, at most [`START_CLIPS`], for the RAM mirror.
    pub clips: Vec<ClipRow>,
    /// Every stored timer and pomodoro by id.
    pub timers: Vec<TimerRow>,
    /// The id the next new timer gets.
    pub next_timer_id: i64,
    /// Every custom window command by id.
    pub window_commands: Vec<WindowCommandRow>,
    /// The id the next new custom window command gets; ids are never reused.
    pub next_window_command_id: i64,
    /// Every window layout by id.
    pub window_layouts: Vec<WindowLayoutRow>,
    /// The id the next new window layout gets; ids are never reused.
    pub next_window_layout_id: i64,
    /// Recent shell commands, newest first, at most 100.
    pub shell_history: Vec<ShellHistoryRow>,
    /// Persisted live plugin command subtitle overrides (`plugin_command_meta`).
    pub plugin_command_meta: Vec<PluginCommandMetaRow>,
    /// Rows the loads skipped because a text is not UTF-8; they stay on disk.
    pub skipped: SkippedRows,
}

/// Unreadable rows the start-up loads skipped, per table. Counts only: no ids,
/// hashes or text ever leave the store for a log or an event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkippedRows {
    /// Snippet rows.
    pub snippets: u64,
    /// Quicklink rows.
    pub quicklinks: u64,
    /// Clipboard rows among the newest [`START_CLIPS`].
    pub clips: u64,
    /// Frecency and query-pick rows.
    pub ranking: u64,
    /// Custom window command rows.
    pub window_commands: u64,
    /// Window layout and layout entry rows.
    pub window_layouts: u64,
    /// Shell history rows.
    pub shell_history: u64,
}

impl SkippedRows {
    /// Whether any row was skipped.
    #[must_use]
    pub fn any(&self) -> bool {
        self.snippets
            + self.quicklinks
            + self.clips
            + self.ranking
            + self.window_commands
            + self.window_layouts
            + self.shell_history
            > 0
    }
}

/// Opens (creating if needed) `flash.db` in `db_dir`, applies the pragmas and migrates it.
///
/// A file SQLite reports as corrupt or not a database is moved to
/// `flash.db.corrupt-YYYY-MM-DD[-N]` (with its `-wal`/`-shm`) and a fresh file is opened once; a
/// second failure is [`StoreError::Corrupt`]. A file from a newer build is
/// [`StoreError::TooNew`] and is not written to.
pub fn open(db_dir: &Path, today: CivilDate) -> Result<Opened, StoreError> {
    let (writer, moved_aside, ()) = open_then(db_dir, today, |writer| Ok((writer, ())))?;
    Ok(Opened {
        writer,
        moved_aside,
    })
}

/// [`open`], then the start-up prune at `now_days` and the ranking, quicklink, snippet and recent-clip
/// loads on the same connection, with the same corruption handling around every step.
///
/// Damage in a table page leaves the schema page readable, so it first shows up in the prune or
/// a load; moving the file aside only for damage found while opening would leave such a file
/// in place and fail every later start.
pub fn start(
    db_dir: &Path,
    today: CivilDate,
    now_days: f64,
    prune_after_days: f64,
) -> Result<Started, StoreError> {
    let (writer, moved_aside, loaded) = open_then(db_dir, today, |mut writer| {
        let pruned = writer.prune_ranking(now_days, prune_after_days)?;
        // Reuse the open writer connection for the startup table reads instead of opening and
        // closing a throwaway read-only connection on the same thread.
        let reader = ReaderConn {
            conn: writer.conn,
            unreadable_warned: Arc::new(AtomicBool::new(false)),
        };
        let rows = reader.load_ranking()?;
        let quicklinks = reader.load_quicklinks()?;
        let seeds = reader.load_quicklink_seeds()?;
        let snippets = reader.load_snippets()?;
        let clips = reader.load_recent_clips(START_CLIPS)?;
        let timers = reader.load_timers()?;
        let window_commands = reader.load_window_commands()?;
        let window_layouts = reader.load_window_layouts()?;
        let shell_history = reader.load_shell_history()?;
        let plugin_command_meta = reader.load_plugin_command_meta()?;
        let writer = WriterConn { conn: reader.conn };
        Ok((
            writer,
            (
                pruned,
                rows,
                (quicklinks, seeds),
                snippets,
                clips,
                (
                    timers,
                    window_commands,
                    window_layouts,
                    shell_history,
                    plugin_command_meta,
                ),
            ),
        ))
    })?;
    let (
        pruned,
        rows,
        ((quicklinks, next_quicklink_id, skipped_quicklinks), quicklink_seeds),
        (snippets, next_snippet_id, skipped_snippets),
        (clips, skipped_clips),
        (
            (timers, next_timer_id),
            (window_commands, next_window_command_id, skipped_window_commands),
            (window_layouts, next_window_layout_id, skipped_window_layouts),
            (shell_history, skipped_shell_history),
            plugin_command_meta,
        ),
    ) = loaded;
    let skipped = SkippedRows {
        snippets: skipped_snippets,
        quicklinks: skipped_quicklinks,
        clips: skipped_clips,
        ranking: rows.unreadable,
        window_commands: skipped_window_commands,
        window_layouts: skipped_window_layouts,
        shell_history: skipped_shell_history,
    };
    Ok(Started {
        writer,
        moved_aside,
        rows,
        pruned,
        quicklinks,
        next_quicklink_id,
        quicklink_seeds,
        snippets,
        next_snippet_id,
        clips,
        timers,
        next_timer_id,
        window_commands,
        next_window_command_id,
        window_layouts,
        next_window_layout_id,
        shell_history,
        plugin_command_meta,
        skipped,
    })
}

fn open_then<T>(
    db_dir: &Path,
    today: CivilDate,
    then: impl Fn(WriterConn) -> Result<(WriterConn, T), StoreError>,
) -> Result<(WriterConn, Option<PathBuf>, T), StoreError> {
    let path = db_dir.join(DB_FILE);
    let attempt = || -> Result<(WriterConn, T), Failure> {
        let writer = try_open(&path)?;
        let (writer, value) = then(writer).map_err(|err| match err {
            StoreError::Corrupt => Failure::Corrupt,
            other => Failure::Other(other),
        })?;
        // Only now is the file known to be sound; until here a failed step closes the connection
        // with the -wal kept.
        writer
            .conn
            .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)
            .map_err(|e| step("configuring the connection", e))?;
        Ok((writer, value))
    };
    match attempt() {
        Ok((writer, value)) => Ok((writer, None, value)),
        Err(Failure::Other(err)) => Err(err),
        Err(Failure::Corrupt) => {
            let moved = move_aside(db_dir, today)?;
            match attempt() {
                Ok((writer, value)) => Ok((writer, Some(moved), value)),
                Err(Failure::Corrupt) => Err(StoreError::Corrupt),
                Err(Failure::Other(err)) => Err(err),
            }
        }
    }
}

// Leaves SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE on; `open_then` clears it once every step succeeded.
fn try_open(path: &Path) -> Result<WriterConn, Failure> {
    let mut conn = Connection::open(path).map_err(|e| step("opening flash.db", e))?;
    // A failed open closes this connection, and SQLite deletes the WAL of the last connection on
    // close after checkpointing it. Kept off until the file proved sound, so a corrupt file is
    // moved aside together with the -wal that may hold its newest pages.
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .map_err(|e| step("configuring the connection", e))?;
    conn.busy_timeout(BUSY_TIMEOUT)
        .map_err(|e| step("setting busy_timeout", e))?;
    // Read before any pragma that writes: `journal_mode = WAL` rewrites the header, and a file
    // from a newer build must stay byte for byte as it was.
    let found: u32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| step("reading user_version", e))?;
    let forward_compat = if found > known() {
        let compat = is_forward_compatible(&conn, found)
            .map_err(|e| step("checking schema compatibility", e))?;
        if !compat {
            return Err(Failure::Other(StoreError::TooNew {
                found,
                known: known(),
            }));
        }
        true
    } else {
        false
    };
    let mode: String = conn
        .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))
        .map_err(|e| step("setting journal_mode", e))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(Failure::Other(StoreError::Sqlite {
            context: "setting journal_mode",
            source: generic(format!("journal_mode stayed {mode}")),
        }));
    }
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|e| step("setting synchronous", e))?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| step("setting foreign_keys", e))?;
    if !forward_compat {
        if found > 0
            && found < known()
            && let Some(db_dir) = path.parent()
        {
            backup_database(
                &conn,
                db_dir,
                &format!("{MIGRATION_BACKUP_PREFIX}{found}"),
                MIGRATION_BACKUP_PREFIX,
                MAX_BACKUP_KEEP,
            )
            .map_err(Failure::Other)?;
        }
        migrations().to_latest(&mut conn).map_err(|e| match e {
            rusqlite_migration::Error::RusqliteError { err, .. } => step("migrating flash.db", err),
            other => Failure::Other(StoreError::Sqlite {
                context: "migrating flash.db",
                source: generic(other.to_string()),
            }),
        })?;
        if found < known() {
            write_schema_meta_if_present(&conn).map_err(|e| step("updating schema_meta", e))?;
        }
    }
    // Opening is lazy; this makes SQLite read the schema pages, so damage shows up now and not in
    // the first write minutes later.
    conn.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
        row.get::<_, i64>(0)
    })
    .map_err(|e| step("reading the schema", e))?;
    Ok(WriterConn { conn })
}

// A plain SQLITE_ERROR with a message, for failures that do not come from SQLite itself.
fn generic(message: String) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
        Some(message),
    )
}

fn sidecar(base: &Path, suffix: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn move_aside(db_dir: &Path, today: CivilDate) -> Result<PathBuf, StoreError> {
    let stem = format!(
        "{DB_FILE}.corrupt-{:04}-{:02}-{:02}",
        today.year, today.month, today.day
    );
    let mut target = db_dir.join(&stem);
    let mut n = 2_u32;
    while target.exists() {
        target = db_dir.join(format!("{stem}-{n}"));
        n += 1;
    }
    let db = db_dir.join(DB_FILE);
    std::fs::rename(&db, &target).map_err(|source| StoreError::Io {
        context: "moving a corrupt flash.db aside",
        source,
    })?;
    for suffix in SIDECARS {
        let from = sidecar(&db, suffix);
        if from.exists() {
            std::fs::rename(&from, sidecar(&target, suffix)).map_err(|source| StoreError::Io {
                context: "moving a corrupt flash.db aside",
                source,
            })?;
        }
    }
    drop_older_copies(db_dir, &target);
    Ok(target)
}

/// Deletes every `flash.db.corrupt-*` entry in `db_dir` except `kept` and its sidecars:
/// only the newest damaged copy is worth keeping. It runs after the new
/// copy was moved aside, so a crash in between leaves two copies, never none. A failed delete is
/// logged as a count and is never fatal; nothing outside `db_dir` is touched.
fn drop_older_copies(db_dir: &Path, kept: &Path) {
    let Some(kept) = kept.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let mut keep = Vec::with_capacity(1 + SIDECARS.len());
    keep.push(kept.to_owned());
    for suffix in SIDECARS {
        keep.push(format!("{kept}{suffix}"));
    }
    let prefix = format!("{DB_FILE}.corrupt-");
    let Ok(entries) = std::fs::read_dir(db_dir) else {
        return;
    };
    let mut failed = 0_u32;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(&prefix) || keep.iter().any(|k| k == name) {
            continue;
        }
        if std::fs::remove_file(entry.path()).is_err() {
            failed += 1;
        }
    }
    if failed > 0 {
        warn!(target: "flash::core", failed, "older damaged database copies could not be deleted");
    }
}

/// A TEXT value as a `String`; `None` for invalid UTF-8 or another SQLite type, which a STRICT
/// table can still hold after damage or a hand edit.
pub(crate) fn text_of(value: rusqlite::types::ValueRef<'_>) -> Option<String> {
    match value {
        rusqlite::types::ValueRef::Text(bytes) => {
            std::str::from_utf8(bytes).ok().map(str::to_owned)
        }
        _ => None,
    }
}

pub(crate) fn load_rows<T>(
    conn: &Connection,
    context: &'static str,
    sql: &str,
    table: &str,
    mut map_row: impl FnMut(&Row<'_>) -> rusqlite::Result<Option<T>>,
) -> Result<(Vec<T>, i64, u64), StoreError> {
    let load = |e| StoreError::sqlite(context, e);
    let mut stmt = conn.prepare(sql).map_err(load)?;
    let mut cursor = stmt.query([]).map_err(load)?;
    let mut rows = Vec::new();
    let mut unreadable = 0_u64;
    while let Some(row) = cursor.next().map_err(load)? {
        // A text that is not UTF-8 skips the row, never the start.
        match map_row(row).map_err(load)? {
            Some(item) => rows.push(item),
            None => unreadable += 1,
        }
    }
    Ok((rows, next_id(conn, table).map_err(load)?, unreadable))
}

/// The next id of an AUTOINCREMENT `table`, from SQL rather than from the loaded rows, so a
/// skipped row with the top id is never reused. `table` is a fixed name, never input.
pub(crate) fn next_id(conn: &Connection, table: &str) -> rusqlite::Result<i64> {
    // sqlite_sequence only exists once a row was ever inserted into an AUTOINCREMENT table.
    let seq: i64 = conn.query_row(
        &format!("SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name = '{table}'), 0)"),
        [],
        |row| row.get(0),
    )?;
    let max_id: i64 = conn.query_row(
        &format!("SELECT coalesce(max(id), 0) FROM {table}"),
        [],
        |row| row.get(0),
    )?;
    Ok(seq.max(max_id).saturating_add(1).max(1))
}

/// Opens `flash.db` in `db_dir` read-only.
pub fn open_reader(db_dir: &Path) -> Result<ReaderConn, StoreError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(db_dir.join(DB_FILE), flags)
        .map_err(|e| StoreError::sqlite("opening the reader", e))?;
    conn.busy_timeout(BUSY_TIMEOUT)
        .map_err(|e| StoreError::sqlite("setting busy_timeout", e))?;
    Ok(ReaderConn {
        conn,
        unreadable_warned: Arc::new(AtomicBool::new(false)),
    })
}

/// A read-only connection slot that opens `flash.db` on first use rather than at start-up, and
/// drops any open connection on [`LazyReader::close`].
#[derive(Debug, Default)]
pub struct LazyReader {
    db_dir: Option<PathBuf>,
    conn: Option<ReaderConn>,
}

impl LazyReader {
    /// Creates an unopened reader slot pointing at `db_dir`.
    #[must_use]
    pub fn new(db_dir: PathBuf) -> Self {
        Self {
            db_dir: Some(db_dir),
            conn: None,
        }
    }

    /// Returns the open reader, opening `flash.db` on the first call.
    ///
    /// Returns `Ok(None)` when the slot has no directory (not attached or already closed).
    pub fn get_or_open(&mut self) -> Result<Option<&ReaderConn>, StoreError> {
        if self.conn.is_none() {
            let Some(dir) = self.db_dir.as_deref() else {
                return Ok(None);
            };
            self.conn = Some(open_reader(dir)?);
        }
        Ok(self.conn.as_ref())
    }

    /// Drops any open connection and prevents future opens (used during shutdown before WAL
    /// checkpointing).
    pub fn close(&mut self) {
        self.conn = None;
        self.db_dir = None;
    }

    /// Whether a SQLite connection is currently open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.conn.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{DB_FILE, open, open_reader, start};
    use crate::error::StoreError;
    use crate::migrations::STEPS;
    use crate::ranking::RankRows;
    use crate::test_support::{DAY, damage_pages, temp_dir};
    use crate::write::WriteOp;

    fn pragma<T: rusqlite::types::FromSql>(conn: &rusqlite::Connection, name: &str) -> T {
        conn.pragma_query_value(None, name, |row| row.get(0))
            .unwrap()
    }

    /// Every table of a migrated database as `sqlite_schema` lists them, the FTS5 shadow tables
    /// included.
    const ALL_TABLES: [&str; 64] = [
        "agent_approvals",
        "agent_automations",
        "agent_environments",
        "agent_events",
        "agent_project_links",
        "agent_project_mcp_overrides",
        "agent_project_mcp_trust",
        "agent_projects",
        "agent_remote_outbox",
        "agent_remote_pending_ops",
        "agent_runs",
        "agent_threads",
        "ai_chats",
        "ai_commands",
        "ai_memories",
        "ai_messages",
        "ai_model_cache",
        "ai_quick_history",
        "calc_history",
        "calendar_account",
        "calendar_attendee",
        "calendar_event",
        "calendar_source",
        "clip",
        "clip_fts",
        "clip_fts_config",
        "clip_fts_data",
        "clip_fts_docsize",
        "clip_fts_idx",
        "dictation_history",
        "flash_notes",
        "flash_notes_fts",
        "flash_notes_fts_config",
        "flash_notes_fts_data",
        "flash_notes_fts_docsize",
        "flash_notes_fts_idx",
        "flash_tasks",
        "focus_categories",
        "focus_session",
        "frecency",
        "plugin_command_meta",
        "query_picks",
        "quicklink",
        "quicklink_seed",
        "schema_meta",
        "screenshot_fts",
        "screenshot_fts_config",
        "screenshot_fts_data",
        "screenshot_fts_docsize",
        "screenshot_fts_idx",
        "screenshot_text",
        "shell_history",
        "snippet",
        "sqlite_sequence",
        "sync_declined",
        "sync_held",
        "sync_known",
        "sync_pending",
        "sync_state",
        "timer",
        "web_history",
        "window_command",
        "window_layout",
        "window_layout_entry",
    ];

    fn tables(conn: &rusqlite::Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn fresh_database_is_migrated_with_the_pragmas() {
        let dir = temp_dir("fresh");
        let opened = open(&dir, DAY).unwrap();
        assert!(opened.moved_aside.is_none());
        let conn = &opened.writer.conn;
        assert_eq!(
            pragma::<u32>(conn, "user_version"),
            u32::try_from(STEPS.len()).unwrap()
        );
        assert_eq!(tables(conn), ALL_TABLES);
        assert_eq!(pragma::<String>(conn, "journal_mode"), "wal");
        assert_eq!(pragma::<i64>(conn, "synchronous"), 1);
        assert_eq!(pragma::<i64>(conn, "busy_timeout"), 2000);
        assert_eq!(pragma::<i64>(conn, "foreign_keys"), 1);
        let reader = open_reader(&dir).unwrap();
        assert_eq!(pragma::<i64>(&reader.conn, "busy_timeout"), 2000);
        drop(opened);
        // A second start runs no step again.
        let again = open(&dir, DAY).unwrap();
        assert!(again.moved_aside.is_none());
        assert_eq!(pragma::<u32>(&again.writer.conn, "user_version"), 35);
    }

    fn write_garbage(dir: &Path) {
        std::fs::write(dir.join(DB_FILE), vec![0x5a_u8; 8192]).unwrap();
        std::fs::write(dir.join(format!("{DB_FILE}-wal")), b"not a wal file").unwrap();
    }

    #[test]
    fn corrupt_file_is_moved_aside_with_its_wal_and_a_fresh_one_opens() {
        let dir = temp_dir("corrupt");
        write_garbage(&dir);
        let opened = open(&dir, DAY).unwrap();
        let moved = opened.moved_aside.clone().unwrap();
        assert_eq!(
            moved.file_name().unwrap().to_str().unwrap(),
            "flash.db.corrupt-2026-11-25"
        );
        assert_eq!(std::fs::read(&moved).unwrap(), vec![0x5a_u8; 8192]);
        assert_eq!(
            std::fs::read(dir.join("flash.db.corrupt-2026-11-25-wal")).unwrap(),
            b"not a wal file"
        );
        assert_eq!(tables(&opened.writer.conn), ALL_TABLES);
        drop(opened);

        write_garbage(&dir);
        let second = open(&dir, DAY).unwrap();
        assert_eq!(
            second
                .moved_aside
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            "flash.db.corrupt-2026-11-25-2"
        );
        assert!(dir.join("flash.db.corrupt-2026-11-25-2-wal").exists());
        // Only the newest copy stays.
        assert!(!dir.join("flash.db.corrupt-2026-11-25").exists());
        assert!(!dir.join("flash.db.corrupt-2026-11-25-wal").exists());
    }

    #[test]
    fn a_new_damaged_copy_replaces_every_older_one() {
        let dir = temp_dir("corrupt-older");
        std::fs::write(dir.join("flash.db.corrupt-2026-11-01"), b"old").unwrap();
        std::fs::write(dir.join("flash.db.corrupt-2026-11-01-wal"), b"old wal").unwrap();
        std::fs::write(dir.join("notes.txt"), b"mine").unwrap();
        write_garbage(&dir);
        let opened = open(&dir, DAY).unwrap();
        assert!(opened.moved_aside.is_some());
        drop(opened);
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            // SQLite's own -shm of the failed open moves along with the copy when it exists.
            .filter(|n| n.contains("corrupt") && !n.ends_with("-shm"))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "flash.db.corrupt-2026-11-25",
                "flash.db.corrupt-2026-11-25-wal"
            ]
        );
        assert_eq!(std::fs::read(dir.join("notes.txt")).unwrap(), b"mine");
    }

    // Damages table pages while the schema page stays sound, so only reading the rows finds it.
    fn damage_table_pages(dir: &Path) {
        {
            let mut w = open(dir, DAY).unwrap().writer;
            let batch: Vec<WriteOp> = (0..20_000)
                .map(|i| WriteOp::Frecency {
                    item_key: format!("apps:item{i}"),
                    stamp: 20_000.0,
                })
                .collect();
            w.apply(&batch).unwrap();
        }
        damage_pages(dir, 10..20);
    }

    #[test]
    fn damage_found_while_pruning_or_loading_is_moved_aside_too() {
        let dir = temp_dir("corrupt-table");
        damage_table_pages(&dir);
        let damaged = std::fs::read(dir.join(DB_FILE)).unwrap();
        // The schema page is sound, so opening alone does not notice.
        let opened = open(&dir, DAY).unwrap();
        assert!(opened.moved_aside.is_none());
        drop(opened);

        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        let moved = started.moved_aside.clone().unwrap();
        assert_eq!(
            moved.file_name().unwrap().to_str().unwrap(),
            "flash.db.corrupt-2026-11-25"
        );
        assert_eq!(std::fs::read(&moved).unwrap().len(), damaged.len());
        assert_eq!(started.rows, RankRows::default());
        assert_eq!(started.pruned, (0, 0));
        assert_eq!(tables(&started.writer.conn), ALL_TABLES);
        drop(started);
        // The fresh file is sound: the next start moves nothing.
        assert!(
            start(&dir, DAY, 20_001.0, 300.0)
                .unwrap()
                .moved_aside
                .is_none()
        );
    }

    #[test]
    fn start_prunes_then_loads() {
        let dir = temp_dir("start-load");
        {
            let mut w = open(&dir, DAY).unwrap().writer;
            w.apply(&[
                WriteOp::Frecency {
                    item_key: "apps:old".into(),
                    stamp: 1.0,
                },
                WriteOp::Frecency {
                    item_key: "apps:new".into(),
                    stamp: 20_000.0,
                },
            ])
            .unwrap();
        }
        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        assert!(started.moved_aside.is_none());
        assert_eq!(started.pruned, (1, 0));
        assert_eq!(started.rows.frecency, vec![("apps:new".into(), 20_000.0)]);
    }

    #[test]
    fn newer_database_is_refused_and_left_untouched() {
        let dir = temp_dir("too-new");
        {
            let conn = rusqlite::Connection::open(dir.join(DB_FILE)).unwrap();
            conn.execute_batch("CREATE TABLE future (x); PRAGMA user_version = 999;")
                .unwrap();
        }
        let before = std::fs::read(dir.join(DB_FILE)).unwrap();
        match open(&dir, DAY) {
            Err(StoreError::TooNew { found, known }) => assert_eq!((found, known), (999, 35)),
            other => panic!("expected TooNew, got {other:?}"),
        }
        assert_eq!(std::fs::read(dir.join(DB_FILE)).unwrap(), before);
        assert!(!dir.join(format!("{DB_FILE}-wal")).exists());
    }

    #[test]
    fn a_version_one_database_migrates_to_the_latest_and_keeps_its_rows() {
        let dir = temp_dir("from-v1");
        {
            let conn = rusqlite::Connection::open(dir.join(DB_FILE)).unwrap();
            conn.execute_batch(STEPS[0].sql).unwrap();
            conn.execute_batch(
                "INSERT INTO frecency VALUES ('apps:a', 20000.0);
                 INSERT INTO query_picks VALUES ('a', 'apps:a', 20000.0);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        assert!(started.moved_aside.is_none());
        assert_eq!(pragma::<u32>(&started.writer.conn, "user_version"), 35);
        assert_eq!(started.rows.frecency, vec![("apps:a".into(), 20_000.0)]);
        assert_eq!(started.rows.picks.len(), 1);
        assert_eq!(started.quicklinks.len(), 0);
        assert_eq!(started.next_quicklink_id, 1);
    }

    /// A store in `dir` holding quicklinks 1 to 20 000, large enough to fill many pages.
    fn many_quicklinks(dir: &Path) {
        let mut w = open(dir, DAY).unwrap().writer;
        let batch: Vec<WriteOp> = (1..=20_000)
            .map(|id| WriteOp::QuicklinkPut {
                id,
                name: format!("link {id}"),
                url_template: format!("https://example.com/{id}?q={{query}}"),
                open_with: String::new(),
                tags: String::new(),
                sync_id: None,
                opens_in: 0,
                prefer_existing_tab: false,
            })
            .collect();
        w.apply(&batch).unwrap();
    }

    #[test]
    fn start_loads_the_quicklinks() {
        let dir = temp_dir("load-quicklinks");
        many_quicklinks(&dir);
        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        assert_eq!(started.quicklinks.len(), 20_000);
        assert_eq!(started.next_quicklink_id, 20_001);
    }

    #[test]
    fn damage_in_the_quicklinks_takes_the_move_aside_path() {
        let dir = temp_dir("corrupt-quicklinks");
        many_quicklinks(&dir);
        damage_pages(&dir, 20..40);
        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        assert!(started.moved_aside.is_some());
        assert_eq!(started.quicklinks.len(), 0);
        assert_eq!(started.next_quicklink_id, 1);
    }

    /// A store in `dir` holding snippets 1 to 20 000, large enough to fill many pages.
    fn many_snippets(dir: &Path) {
        let mut w = open(dir, DAY).unwrap().writer;
        let batch: Vec<WriteOp> = (1..=20_000)
            .map(|id| WriteOp::SnippetPut {
                id,
                name: format!("snippet {id}"),
                keyword: format!(";s{id}x"),
                text: format!("Text of snippet {id}, long enough to fill a few pages."),
                tags: String::new(),
                sync_id: None,
            })
            .collect();
        w.apply(&batch).unwrap();
    }

    #[test]
    fn start_loads_the_snippets() {
        let dir = temp_dir("load-snippets");
        many_snippets(&dir);
        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        assert_eq!(started.snippets.len(), 20_000);
        assert_eq!(started.next_snippet_id, 20_001);
    }

    #[test]
    fn damage_in_the_snippets_takes_the_move_aside_path() {
        let dir = temp_dir("corrupt-snippets");
        many_snippets(&dir);
        damage_pages(&dir, 20..40);
        let started = start(&dir, DAY, 20_001.0, 300.0).unwrap();
        assert!(started.moved_aside.is_some());
        assert_eq!(started.snippets.len(), 0);
        assert_eq!(started.next_snippet_id, 1);
    }

    #[test]
    fn lazy_reader_opens_only_on_first_use_and_closes_cleanly() {
        let dir = temp_dir("lazy-reader");
        let _opened = open(&dir, DAY).unwrap();
        let mut lazy = super::LazyReader::new(dir);
        assert!(!lazy.is_open());
        assert!(lazy.get_or_open().unwrap().is_some());
        assert!(lazy.is_open());
        lazy.close();
        assert!(!lazy.is_open());
        assert!(lazy.get_or_open().unwrap().is_none());
        assert!(!lazy.is_open());
    }

    #[test]
    fn open_reader_handles_hash_in_filesystem_path() {
        let dir = temp_dir("reader-uri-chars").join("db#1");
        std::fs::create_dir_all(&dir).unwrap();
        let _opened = open(&dir, DAY).unwrap();
        let reader = open_reader(&dir).unwrap();
        assert_eq!(pragma::<i64>(&reader.conn, "busy_timeout"), 2000);
    }
}
