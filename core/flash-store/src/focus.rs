//! SQLite storage for Flash Focus categories and active/paused session state.

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::StoreError;
use crate::open::ReaderConn;

/// One persisted Focus category (blocklist or allowlist with optional tool pairings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusCategoryRow {
    /// Stable category identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `0` = block listed apps/URLs, `1` = allow only listed apps/URLs.
    pub mode: i64,
    /// JSON array of app identifiers (bundle IDs on macOS, exe/AUMIDs on Windows).
    pub apps_json: String,
    /// JSON array of domain/URL patterns (reserved for browser bridge integration).
    pub urls_json: String,
    /// Whether starting this category activates Focus Dimmer.
    pub pair_dimmer: bool,
    /// Whether starting this category starts Ambient Noise.
    pub pair_ambient: bool,
    /// Whether starting this category starts a paired Pomodoro session.
    pub pair_pomodoro: bool,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_at: i64,
}

/// Singleton persisted Focus session row (absent when Focus is idle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusSessionRow {
    /// `1` = active, `2` = paused, `3` = snoozed.
    pub state: i64,
    /// Active category identifier (or `"custom"`).
    pub category_id: String,
    /// Display name of the active category.
    pub category_name: String,
    /// `0` = block, `1` = allow.
    pub mode: i64,
    /// Session start time in Unix milliseconds.
    pub started_at: i64,
    /// Scheduled end time in Unix milliseconds.
    pub ends_at: i64,
    /// Timestamp when paused in Unix milliseconds (`0` when not paused).
    pub paused_at: i64,
    /// Timestamp when snooze expires in Unix milliseconds (`0` when not snoozed).
    pub snooze_until: i64,
    /// Snooze policy code (`0`=none, `1`=1m, `2`=3m, `3`=5m, `4`=10m).
    pub snooze_policy: i64,
    /// JSON array of target app identifiers.
    pub apps_json: String,
    /// JSON array of target URL patterns.
    pub urls_json: String,
    /// JSON array of apps terminated during the session to restore on completion.
    pub restore_apps_json: String,
    /// Whether Focus Dimmer was paired for this session.
    pub pair_dimmer: bool,
    /// Whether Ambient Noise was paired for this session.
    pub pair_ambient: bool,
    /// Whether Pomodoro was paired for this session.
    pub pair_pomodoro: bool,
}

impl ReaderConn {
    /// Loads all saved Focus categories ordered by name.
    pub fn load_focus_categories(&self) -> Result<Vec<FocusCategoryRow>, StoreError> {
        load_focus_categories_conn(&self.conn)
    }

    /// Loads the active/paused/snoozed Focus session if one exists.
    pub fn load_focus_session(&self) -> Result<Option<FocusSessionRow>, StoreError> {
        load_focus_session_conn(&self.conn)
    }
}

pub(crate) fn load_focus_categories_conn(
    conn: &Connection,
) -> Result<Vec<FocusCategoryRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, mode, apps_json, urls_json, pair_dimmer, pair_ambient, \
             pair_pomodoro, updated_at FROM focus_categories ORDER BY name COLLATE NOCASE ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing focus_categories query", e))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(FocusCategoryRow {
                id: r.get(0)?,
                name: r.get(1)?,
                mode: r.get(2)?,
                apps_json: r.get(3)?,
                urls_json: r.get(4)?,
                pair_dimmer: r.get::<_, i64>(5)? != 0,
                pair_ambient: r.get::<_, i64>(6)? != 0,
                pair_pomodoro: r.get::<_, i64>(7)? != 0,
                updated_at: r.get(8)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading focus_categories", e))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| StoreError::sqlite("decoding focus_categories row", e))?);
    }
    Ok(out)
}

pub(crate) fn load_focus_session_conn(
    conn: &Connection,
) -> Result<Option<FocusSessionRow>, StoreError> {
    conn.query_row(
        "SELECT state, category_id, category_name, mode, started_at, ends_at, paused_at, \
         snooze_until, snooze_policy, apps_json, urls_json, restore_apps_json, \
         pair_dimmer, pair_ambient, pair_pomodoro FROM focus_session WHERE singleton = 1",
        [],
        |r| {
            Ok(FocusSessionRow {
                state: r.get(0)?,
                category_id: r.get(1)?,
                category_name: r.get(2)?,
                mode: r.get(3)?,
                started_at: r.get(4)?,
                ends_at: r.get(5)?,
                paused_at: r.get(6)?,
                snooze_until: r.get(7)?,
                snooze_policy: r.get(8)?,
                apps_json: r.get(9)?,
                urls_json: r.get(10)?,
                restore_apps_json: r.get(11)?,
                pair_dimmer: r.get::<_, i64>(12)? != 0,
                pair_ambient: r.get::<_, i64>(13)? != 0,
                pair_pomodoro: r.get::<_, i64>(14)? != 0,
            })
        },
    )
    .optional()
    .map_err(|e| StoreError::sqlite("reading focus_session", e))
}

pub(crate) fn put_focus_category(
    tx: &rusqlite::Transaction<'_>,
    row: &FocusCategoryRow,
) -> Result<(), rusqlite::Error> {
    tx.execute(
        "INSERT OR REPLACE INTO focus_categories \
         (id, name, mode, apps_json, urls_json, pair_dimmer, pair_ambient, pair_pomodoro, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            row.id,
            row.name,
            row.mode,
            row.apps_json,
            row.urls_json,
            i64::from(row.pair_dimmer),
            i64::from(row.pair_ambient),
            i64::from(row.pair_pomodoro),
            row.updated_at,
        ],
    )?;
    Ok(())
}

pub(crate) fn delete_focus_category(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
) -> Result<(), rusqlite::Error> {
    tx.execute("DELETE FROM focus_categories WHERE id = ?1", params![id])?;
    Ok(())
}

pub(crate) fn put_focus_session(
    tx: &rusqlite::Transaction<'_>,
    row: &FocusSessionRow,
) -> Result<(), rusqlite::Error> {
    tx.execute(
        "INSERT OR REPLACE INTO focus_session \
         (singleton, state, category_id, category_name, mode, started_at, ends_at, paused_at, \
          snooze_until, snooze_policy, apps_json, urls_json, restore_apps_json, \
          pair_dimmer, pair_ambient, pair_pomodoro) \
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            row.state,
            row.category_id,
            row.category_name,
            row.mode,
            row.started_at,
            row.ends_at,
            row.paused_at,
            row.snooze_until,
            row.snooze_policy,
            row.apps_json,
            row.urls_json,
            row.restore_apps_json,
            i64::from(row.pair_dimmer),
            i64::from(row.pair_ambient),
            i64::from(row.pair_pomodoro),
        ],
    )?;
    Ok(())
}

pub(crate) fn clear_focus_session(tx: &rusqlite::Transaction<'_>) -> Result<(), rusqlite::Error> {
    tx.execute("DELETE FROM focus_session WHERE singleton = 1", [])?;
    Ok(())
}
