//! Tests for forward-compatibility checks, pre-migration backups, and reversible downgrades.

use rusqlite::Connection;

use crate::downgrade::{V30_KNOWN_TABLES, backup_database, prepare_downgrade, schema_info};
use crate::error::StoreError;
use crate::migrations::{STEPS, known, min_compatible_version};
use crate::open::{DB_FILE, open};
use crate::test_support::{DAY, temp_dir};

fn seed_stable_rows(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO frecency VALUES ('apps:test', 1234.0);
         INSERT INTO quicklink (name, url_template) VALUES ('Docs', 'https://example.com/{query}');
         INSERT INTO snippet (name, keyword, text) VALUES ('Hi', ';hi', 'hello');
         INSERT INTO clip (kind, text, hash, formats, source_app, copied_at, last_used_at)
             VALUES (0, 'copied text', zeroblob(32), 1, 'Notes', 1000, 1000);",
    )
    .unwrap();
}

fn seed_all_sparks_rows(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO agent_projects (
             id, name, root_path, environment_id, git_remote_norm, remote_exposed,
             created_at, updated_at
         ) VALUES ('p1', 'demo', '/repo', 'local', 'example.com/org/repo', 1, 10, 10);
         INSERT INTO agent_threads (
             id, project_id, parent_thread_id, title, environment_id, role,
             interaction_mode, reasoning_effort, linked_pr_url, pr_watch_enabled,
             remote_thread_id, remote_run_id, wake_parent, created_at, updated_at
         ) VALUES
             ('t1', 'p1', NULL, 'parent', 'local', 'lead', 'default', 'high', 'https://example.com/pr/1', 1, NULL, NULL, 0, 10, 10),
             ('t2', 'p1', 't1', 'child', 'local', 'worker', 'plan', 'medium', NULL, 0, 'rt1', 'rr1', 1, 11, 11);
         INSERT INTO agent_runs (
             id, thread_id, driver, interaction_mode, reasoning_effort, started_at
         ) VALUES ('r1', 't1', 'native', 'default', 'high', 10);
         INSERT INTO agent_events (run_id, thread_id, seq, kind, payload_json, created_at)
             VALUES ('r1', 't1', 1, 'text', '{}', 10);
         INSERT INTO agent_approvals (
             id, run_id, thread_id, call_id, tool_name, risk, created_at
         ) VALUES ('a1', 'r1', 't1', 'c1', 'shell', 'low', 10);
         INSERT INTO agent_automations (
             id, project_id, name, prompt, schedule_kind, schedule_json, created_at, updated_at
         ) VALUES ('auto1', 'p1', 'daily', 'hi', 'daily', '{}', 10, 10);
         INSERT INTO agent_project_mcp_overrides (project_id, server_name, enabled, updated_at)
             VALUES ('p1', 'srv', 1, 10);
         INSERT INTO agent_project_mcp_trust (project_id, config_rel_path, sha256_hex, approved_at)
             VALUES ('p1', '.mcp.json', 'abc', 10);
         INSERT INTO agent_environments (
             id, label, endpoint_url, fingerprint_hex, share_local_sessions, created_at, updated_at
         ) VALUES ('e1', 'win', 'https://win.local', 'deadbeef', 1, 10, 10);
         INSERT INTO agent_project_links (
             local_project_id, environment_id, remote_project_id, updated_at
         ) VALUES ('p1', 'e1', 'rp1', 10);
         INSERT INTO agent_remote_outbox (target_peer_id, kind, payload_json, created_at)
             VALUES ('e1', 'thread_upserted', '{}', 10);
         INSERT INTO agent_remote_pending_ops (id, environment_id, op_kind, payload_json, created_at)
             VALUES ('op1', 'e1', 'ping', '{}', 10);",
    )
    .unwrap();
}

fn assert_integrity(conn: &Connection) {
    let fk_violation: bool = conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap();
    assert!(!fk_violation, "foreign_key_check failed");
    let quick: String = conn
        .pragma_query_value(None, "quick_check", |r| r.get(0))
        .unwrap();
    assert!(quick.eq_ignore_ascii_case("ok"), "quick_check={quick}");
}

fn assert_stable_rows_intact(conn: &Connection) {
    let quicklinks: i64 = conn
        .query_row("SELECT count(*) FROM quicklink", [], |r| r.get(0))
        .unwrap();
    let snippets: i64 = conn
        .query_row("SELECT count(*) FROM snippet", [], |r| r.get(0))
        .unwrap();
    let clips: i64 = conn
        .query_row("SELECT count(*) FROM clip", [], |r| r.get(0))
        .unwrap();
    let frecency: i64 = conn
        .query_row("SELECT count(*) FROM frecency", [], |r| r.get(0))
        .unwrap();
    assert_eq!((quicklinks, snippets, clips, frecency), (1, 1, 1, 1));
}

fn create_v30_db(dir: &std::path::Path) {
    let conn = Connection::open(dir.join(DB_FILE)).unwrap();
    for step in &STEPS[..30] {
        conn.execute_batch(step.sql).unwrap();
    }
    seed_stable_rows(&conn);
    conn.pragma_update(None, "user_version", 30_u32).unwrap();
}

fn assert_no_agent_or_meta_tables(conn: &Connection) {
    let count: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND (name LIKE 'agent_%' OR name = 'schema_meta')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn schema_info_and_fresh_schema_meta_match_v35() {
    let dir = temp_dir("schema-info-v35");
    let opened = open(&dir, DAY).unwrap();
    assert_eq!(known(), 35);
    assert_eq!(min_compatible_version(), 30);
    assert_eq!(schema_info().known_version, 35);
    assert_eq!(schema_info().min_compatible_version, 30);

    let min_compat: i64 = opened
        .writer
        .conn
        .query_row(
            "SELECT value FROM schema_meta WHERE key = 'min_compatible_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let last_writer: i64 = opened
        .writer
        .conn
        .query_row(
            "SELECT value FROM schema_meta WHERE key = 'last_writer_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!((min_compat, last_writer), (30, 35));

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
    for expected in V30_KNOWN_TABLES {
        assert!(
            names.iter().any(|n| n == expected),
            "missing V30 table after v35 migration: {expected}"
        );
    }
}

#[test]
fn pre_migration_backup_is_created_and_pruned_to_two() {
    let dir = temp_dir("pre-migration-backup");
    create_v30_db(&dir);

    let opened = open(&dir, DAY).unwrap();
    let backups = dir.join("backups");
    assert!(backups.join("flash.db.v30").exists());
    let min_compat: i64 = opened
        .writer
        .conn
        .query_row(
            "SELECT value FROM schema_meta WHERE key = 'min_compatible_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(min_compat, 30);
    assert_stable_rows_intact(&opened.writer.conn);
    drop(opened);

    let conn = Connection::open(dir.join(DB_FILE)).unwrap();
    backup_database(&conn, &dir, "flash.db.v31", "flash.db.v", 2).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    backup_database(&conn, &dir, "flash.db.v32", "flash.db.v", 2).unwrap();
    let count = std::fs::read_dir(&backups)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("flash.db.v"))
        .count();
    assert_eq!(count, 2);
}

#[test]
fn schema_meta_allows_forward_compat_and_blocks_breaking_future_versions() {
    for compat in [30_i64, 35_i64] {
        let dir_ok = temp_dir(&format!("schema-meta-ok-{compat}"));
        {
            let opened = open(&dir_ok, DAY).unwrap();
            seed_stable_rows(&opened.writer.conn);
            opened
                .writer
                .conn
                .execute(
                    "UPDATE schema_meta SET value = ?1 WHERE key = 'min_compatible_version'",
                    [compat],
                )
                .unwrap();
            opened
                .writer
                .conn
                .pragma_update(None, "user_version", 36_u32)
                .unwrap();
        }
        let reopened = open(&dir_ok, DAY).unwrap();
        let uv: u32 = reopened
            .writer
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(uv, 36);
        assert_stable_rows_intact(&reopened.writer.conn);
    }

    for (label, sql) in [
        ("missing-meta", "DROP TABLE schema_meta;"),
        (
            "breaking-meta",
            "UPDATE schema_meta SET value = 36 WHERE key = 'min_compatible_version';",
        ),
    ] {
        let dir_bad = temp_dir(&format!("schema-meta-{label}"));
        {
            let opened = open(&dir_bad, DAY).unwrap();
            opened.writer.conn.execute_batch(sql).unwrap();
            opened
                .writer
                .conn
                .pragma_update(None, "user_version", 36_u32)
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
                found: 36,
                known: 35,
            }) => {}
            other => panic!("{label}: expected TooNew(36, 35), got {other:?}"),
        }
        assert_eq!(std::fs::read(dir_bad.join(DB_FILE)).unwrap(), before);
        assert_eq!(
            std::fs::read(dir_bad.join(format!("{DB_FILE}-wal")))
                .ok()
                .map_or(0, |b| b.len()),
            wal_before.map_or(0, |b| b.len())
        );
    }
}

#[test]
fn step_by_step_downgrade_35_to_30_preserves_integrity_and_stable_rows() {
    let dir = temp_dir("downgrade-stepwise-35-30");
    {
        let opened = open(&dir, DAY).unwrap();
        seed_stable_rows(&opened.writer.conn);
        seed_all_sparks_rows(&opened.writer.conn);
        assert_integrity(&opened.writer.conn);
    }

    for target in [34_u32, 33, 32, 31, 30] {
        assert!(prepare_downgrade(&dir, target).unwrap());
        let conn = Connection::open(dir.join(DB_FILE)).unwrap();
        let uv: u32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(uv, target);
        assert_integrity(&conn);
        assert_stable_rows_intact(&conn);

        if target == 31 {
            let thread_count: i64 = conn
                .query_row("SELECT count(*) FROM agent_threads", [], |r| r.get(0))
                .unwrap();
            assert_eq!(thread_count, 2);
            let mut stmt = conn.prepare("PRAGMA table_info(agent_threads)").unwrap();
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get(1))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert_eq!(
                cols,
                vec![
                    "id",
                    "project_id",
                    "title",
                    "status",
                    "driver",
                    "model",
                    "worktree_mode",
                    "approval_policy",
                    "worktree_path",
                    "branch_name",
                    "base_commit",
                    "driver_sessions_json",
                    "unread",
                    "pinned",
                    "archived",
                    "created_at",
                    "updated_at",
                ]
            );
            let mut idx_stmt = conn
                .prepare("SELECT name FROM sqlite_schema WHERE type = 'index' AND tbl_name = 'agent_threads'")
                .unwrap();
            let indexes: Vec<String> = idx_stmt
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert!(indexes.iter().any(|i| i == "idx_agent_threads_project"));
            assert!(indexes.iter().any(|i| i == "idx_agent_threads_inbox"));
        }

        if target == 30 {
            assert_no_agent_or_meta_tables(&conn);
        }
    }

    let reopened = open(&dir, DAY).unwrap();
    let uv: u32 = reopened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 35);
    assert_integrity(&reopened.writer.conn);
    assert_stable_rows_intact(&reopened.writer.conn);
}

#[test]
fn direct_downgrade_35_to_30_creates_backup_and_preserves_stable_rows() {
    let dir = temp_dir("downgrade-direct-35-30");
    {
        let opened = open(&dir, DAY).unwrap();
        seed_stable_rows(&opened.writer.conn);
        seed_all_sparks_rows(&opened.writer.conn);
    }
    assert!(prepare_downgrade(&dir, 30).unwrap());
    assert!(dir.join("backups/flash.db.nightly-v35").exists());
    let conn = Connection::open(dir.join(DB_FILE)).unwrap();
    let uv: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 30);
    assert_integrity(&conn);
    assert_stable_rows_intact(&conn);
    assert_no_agent_or_meta_tables(&conn);
    drop(conn);

    // Calling again at the target version is a no-op.
    assert!(!prepare_downgrade(&dir, 30).unwrap());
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
            "flash.db.v35",
            "flash.db.v",
            2,
        )
        .unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE breaking_v36 (id INTEGER PRIMARY KEY) STRICT;
                 PRAGMA user_version = 36;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    assert!(prepare_downgrade(&dir_fallback, 35).unwrap());
    let reopened = open(&dir_fallback, DAY).unwrap();
    let uv: u32 = reopened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 35);
    assert_stable_rows_intact(&reopened.writer.conn);

    let dir_none = temp_dir("downgrade-no-backup");
    {
        let opened = open(&dir_none, DAY).unwrap();
        opened
            .writer
            .conn
            .execute_batch(
                "CREATE TABLE breaking_v36 (id INTEGER PRIMARY KEY) STRICT;
                 PRAGMA user_version = 36;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
    }
    match prepare_downgrade(&dir_none, 35) {
        Err(StoreError::TooNew {
            found: 36,
            known: 35,
        }) => {}
        other => panic!("expected TooNew(36, 35), got {other:?}"),
    }
    assert!(!dir_none.join("backups/flash.db.nightly-v36").exists());
}
