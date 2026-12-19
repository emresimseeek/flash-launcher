//! Tests for forward-compatibility checks, pre-migration backups, and safe downgrades.

use rusqlite::Connection;

use crate::downgrade::{V30_KNOWN_TABLES, backup_database, prepare_downgrade, schema_info};
use crate::error::StoreError;
use crate::migrations::{STEPS, known};
use crate::open::{DB_FILE, open};
use crate::test_support::{DAY, temp_dir};

const SPARKS_AGENT_TABLES_SQL: &str = "\
CREATE TABLE agent_projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_threads (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    parent_thread_id TEXT REFERENCES agent_threads(id) ON DELETE SET NULL,
    title TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_runs (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL REFERENCES agent_threads(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL REFERENCES agent_runs(id) ON DELETE CASCADE,
    thread_id TEXT NOT NULL REFERENCES agent_threads(id) ON DELETE CASCADE
) STRICT;
CREATE TABLE agent_approvals (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES agent_runs(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_automations (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_project_mcp_overrides (
    project_id TEXT NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    server_name TEXT NOT NULL,
    PRIMARY KEY (project_id, server_name)
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_project_mcp_trust (
    project_id TEXT NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    config_rel_path TEXT NOT NULL,
    PRIMARY KEY (project_id, config_rel_path)
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_environments (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_project_links (
    local_project_id TEXT NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES agent_environments(id) ON DELETE CASCADE,
    PRIMARY KEY (local_project_id, environment_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_remote_outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    target_peer_id TEXT NOT NULL
) STRICT;
CREATE TABLE agent_remote_pending_ops (
    id TEXT PRIMARY KEY,
    environment_id TEXT NOT NULL REFERENCES agent_environments(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
INSERT INTO agent_projects VALUES ('p1', 'demo');
INSERT INTO agent_threads VALUES ('t1', 'p1', NULL, 'first');
INSERT INTO agent_runs VALUES ('r1', 't1');";

fn seed_stable_rows(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO frecency VALUES ('apps:test', 1234.0);
         INSERT INTO quicklink (name, url_template) VALUES ('Docs', 'https://example.com/{query}');
         INSERT INTO snippet (name, keyword, text) VALUES ('Hi', ';hi', 'hello');",
    )
    .unwrap();
}

#[test]
fn v30_known_tables_matches_migrated_schema() {
    let dir = temp_dir("v30-known-tables");
    let opened = open(&dir, DAY).unwrap();
    assert_eq!(known(), 30);
    assert_eq!(schema_info().min_compatible_version, 30);
    let mut stmt = opened
        .writer
        .conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .filter(|n: &String| !n.starts_with("sqlite_"))
        .collect();
    for name in &names {
        assert!(
            V30_KNOWN_TABLES.contains(&name.as_str()),
            "missing table in V30_KNOWN_TABLES: {name}"
        );
    }
    for expected in V30_KNOWN_TABLES {
        assert!(
            names.iter().any(|n| n == expected),
            "stale table in V30_KNOWN_TABLES: {expected}"
        );
    }
}

#[test]
fn pre_migration_backup_is_created_and_pruned_to_two() {
    let dir = temp_dir("pre-migration-backup");
    {
        let conn = Connection::open(dir.join(DB_FILE)).unwrap();
        conn.execute_batch(STEPS[0].sql).unwrap();
        conn.execute_batch(
            "INSERT INTO frecency VALUES ('apps:a', 1.0);
             PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    let _opened = open(&dir, DAY).unwrap();
    let backups = dir.join("backups");
    assert!(backups.join("flash.db.v1").exists());

    let conn = Connection::open(dir.join(DB_FILE)).unwrap();
    backup_database(&conn, &dir, "flash.db.v2", "flash.db.v", 2).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    backup_database(&conn, &dir, "flash.db.v3", "flash.db.v", 2).unwrap();
    let count = std::fs::read_dir(&backups)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("flash.db.v"))
        .count();
    assert_eq!(count, 2);
}

#[test]
fn schema_meta_allows_forward_compat_and_blocks_breaking_future_versions() {
    let dir_ok = temp_dir("schema-meta-ok");
    {
        let opened = open(&dir_ok, DAY).unwrap();
        seed_stable_rows(&opened.writer.conn);
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE schema_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT, WITHOUT ROWID;
                 INSERT INTO schema_meta VALUES ('min_compatible_version', 30);
                 PRAGMA user_version = 35;",
            )
            .unwrap();
    }
    let reopened = open(&dir_ok, DAY).unwrap();
    let uv: u32 = reopened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 35);
    let count: i64 = reopened
        .writer
        .conn
        .query_row("SELECT count(*) FROM quicklink", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);

    let dir_bad = temp_dir("schema-meta-bad");
    {
        let opened = open(&dir_bad, DAY).unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE schema_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT, WITHOUT ROWID;
                 INSERT INTO schema_meta VALUES ('min_compatible_version', 35);
                 PRAGMA user_version = 35;",
            )
            .unwrap();
        opened
            .writer
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    let before = std::fs::read(dir_bad.join(DB_FILE)).unwrap();
    let wal_before = std::fs::read(dir_bad.join(format!("{DB_FILE}-wal"))).ok();
    match open(&dir_bad, DAY) {
        Err(StoreError::TooNew {
            found: 35,
            known: 30,
        }) => {}
        other => panic!("expected TooNew(35, 30), got {other:?}"),
    }
    assert_eq!(std::fs::read(dir_bad.join(DB_FILE)).unwrap(), before);
    assert_eq!(
        std::fs::read(dir_bad.join(format!("{DB_FILE}-wal")))
            .ok()
            .map_or(0, |b| b.len()),
        wal_before.map_or(0, |b| b.len())
    );
}

#[test]
fn sparks_nightly_v34_opens_compatibly_and_rejects_unknown_extra_tables() {
    let dir_ok = temp_dir("sparks-v34-compat");
    {
        let opened = open(&dir_ok, DAY).unwrap();
        seed_stable_rows(&opened.writer.conn);
        opened
            .writer
            .conn
            .execute_batch(SPARKS_AGENT_TABLES_SQL)
            .unwrap();
        opened
            .writer
            .conn
            .execute_batch("PRAGMA user_version = 34;")
            .unwrap();
    }
    let reopened = open(&dir_ok, DAY).unwrap();
    let uv: u32 = reopened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 34);

    let dir_unknown = temp_dir("sparks-v34-unknown");
    {
        let opened = open(&dir_unknown, DAY).unwrap();
        opened
            .writer
            .conn
            .execute_batch(SPARKS_AGENT_TABLES_SQL)
            .unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE mystery_table (id INTEGER PRIMARY KEY) STRICT;
                 PRAGMA user_version = 34;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    let before = std::fs::read(dir_unknown.join(DB_FILE)).unwrap();
    let wal_before = std::fs::read(dir_unknown.join(format!("{DB_FILE}-wal"))).ok();
    match open(&dir_unknown, DAY) {
        Err(StoreError::TooNew {
            found: 34,
            known: 30,
        }) => {}
        other => panic!("expected TooNew(34, 30), got {other:?}"),
    }
    assert_eq!(std::fs::read(dir_unknown.join(DB_FILE)).unwrap(), before);
    assert_eq!(
        std::fs::read(dir_unknown.join(format!("{DB_FILE}-wal")))
            .ok()
            .map_or(0, |b| b.len()),
        wal_before.map_or(0, |b| b.len())
    );
}

#[test]
fn prepare_downgrade_drops_sparks_tables_and_preserves_stable_rows() {
    let dir = temp_dir("downgrade-v35-to-v30");
    {
        let opened = open(&dir, DAY).unwrap();
        seed_stable_rows(&opened.writer.conn);
        opened
            .writer
            .conn
            .execute_batch(SPARKS_AGENT_TABLES_SQL)
            .unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE schema_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT, WITHOUT ROWID;
                 INSERT INTO schema_meta VALUES ('min_compatible_version', 30);
                 PRAGMA user_version = 35;",
            )
            .unwrap();
    }
    assert!(prepare_downgrade(&dir, 30).unwrap());
    assert!(dir.join("backups/flash.db.nightly-v35").exists());
    let reopened = open(&dir, DAY).unwrap();
    let uv: u32 = reopened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 30);
    let quicklinks: i64 = reopened
        .writer
        .conn
        .query_row("SELECT count(*) FROM quicklink", [], |r| r.get(0))
        .unwrap();
    let snippets: i64 = reopened
        .writer
        .conn
        .query_row("SELECT count(*) FROM snippet", [], |r| r.get(0))
        .unwrap();
    let frecency: i64 = reopened
        .writer
        .conn
        .query_row("SELECT count(*) FROM frecency", [], |r| r.get(0))
        .unwrap();
    let agents: i64 = reopened
        .writer
        .conn
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND (name LIKE 'agent_%' OR name = 'schema_meta')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!((quicklinks, snippets, frecency, agents), (1, 1, 1, 0));
}

#[test]
fn prepare_downgrade_falls_back_to_backup_or_returns_too_new() {
    let dir_fallback = temp_dir("downgrade-fallback");
    {
        let opened = open(&dir_fallback, DAY).unwrap();
        seed_stable_rows(&opened.writer.conn);
        backup_database(
            &opened.writer.conn,
            &dir_fallback,
            "flash.db.v30",
            "flash.db.v",
            2,
        )
        .unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE breaking_v40 (id INTEGER PRIMARY KEY) STRICT;
                 PRAGMA user_version = 40;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    assert!(prepare_downgrade(&dir_fallback, 30).unwrap());
    let reopened = open(&dir_fallback, DAY).unwrap();
    let uv: u32 = reopened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 30);

    let dir_none = temp_dir("downgrade-no-backup");
    {
        let opened = open(&dir_none, DAY).unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE breaking_v40 (id INTEGER PRIMARY KEY) STRICT;
                 PRAGMA user_version = 40;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    match prepare_downgrade(&dir_none, 30) {
        Err(StoreError::TooNew {
            found: 40,
            known: 30,
        }) => {}
        other => panic!("expected TooNew(40, 30), got {other:?}"),
    }
    assert!(!dir_none.join("backups/flash.db.nightly-v40").exists());
}

#[test]
fn prepare_downgrade_rejects_breaking_schema_meta_and_unknown_agent_tables() {
    let dir_meta = temp_dir("downgrade-breaking-meta");
    {
        let opened = open(&dir_meta, DAY).unwrap();
        opened
            .writer
            .conn
            .execute_batch(SPARKS_AGENT_TABLES_SQL)
            .unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE schema_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT, WITHOUT ROWID;
                 INSERT INTO schema_meta VALUES ('min_compatible_version', 35);
                 PRAGMA user_version = 35;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    match prepare_downgrade(&dir_meta, 30) {
        Err(StoreError::TooNew {
            found: 35,
            known: 30,
        }) => {}
        other => panic!("expected TooNew(35, 30), got {other:?}"),
    }
    assert!(!dir_meta.join("backups/flash.db.nightly-v35").exists());

    let dir_agent = temp_dir("downgrade-unknown-agent");
    {
        let opened = open(&dir_agent, DAY).unwrap();
        opened
            .writer
            .conn
            .execute_batch(SPARKS_AGENT_TABLES_SQL)
            .unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE agent_future_table (id INTEGER PRIMARY KEY) STRICT;
                 PRAGMA user_version = 34;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    match open(&dir_agent, DAY) {
        Err(StoreError::TooNew {
            found: 34,
            known: 30,
        }) => {}
        other => panic!("expected TooNew(34, 30) on open, got {other:?}"),
    }
    match prepare_downgrade(&dir_agent, 30) {
        Err(StoreError::TooNew {
            found: 34,
            known: 30,
        }) => {}
        other => panic!("expected TooNew(34, 30) on prepare_downgrade, got {other:?}"),
    }
    assert!(!dir_agent.join("backups/flash.db.nightly-v34").exists());
}
