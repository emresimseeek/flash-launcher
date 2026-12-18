use crate::agents::{
    AgentApprovalRow, AgentAutomationRow, AgentEventRow, AgentProjectRow, AgentRunRow,
    AgentThreadRow,
};
use crate::migrations;
use crate::open::{open, open_reader};
use crate::test_support::{DAY, temp_dir};
use crate::write::WriteOp;

fn sample_project(id: &str) -> AgentProjectRow {
    AgentProjectRow {
        id: id.to_owned(),
        name: "Flash Launcher".to_owned(),
        root_path: "/tmp/flash-launcher".to_owned(),
        default_branch: "main".to_owned(),
        worktree_mode: "isolated".to_owned(),
        approval_policy: "workspace_auto".to_owned(),
        default_driver: "native".to_owned(),
        default_model: "gpt-5".to_owned(),
        mcp_write_enabled: false,
        environment_id: "local".to_owned(),
        git_remote_norm: "github.com/emresimseeek/flash-launcher".to_owned(),
        remote_exposed: true,
        created_at: 1_000,
        updated_at: 1_000,
    }
}

fn sample_thread(id: &str, project_id: &str) -> AgentThreadRow {
    AgentThreadRow {
        id: id.to_owned(),
        project_id: project_id.to_owned(),
        parent_thread_id: None,
        environment_id: "local".to_owned(),
        remote_thread_id: None,
        remote_run_id: None,
        wake_parent: false,
        role: String::new(),
        title: "Build foundation crate".to_owned(),
        status: "running".to_owned(),
        driver: "claude_cli".to_owned(),
        model: "claude-sonnet".to_owned(),
        interaction_mode: "default".to_owned(),
        reasoning_effort: "medium".to_owned(),
        worktree_mode: "isolated".to_owned(),
        approval_policy: "workspace_auto".to_owned(),
        worktree_path: "/tmp/wt/t1".to_owned(),
        branch_name: "flash-agent/t1".to_owned(),
        base_commit: "deadbeef".to_owned(),
        driver_sessions_json: r#"{"claude_cli":"sess-a","codex_cli":"sess-b"}"#.to_owned(),
        linked_pr_url: None,
        pr_watch_enabled: false,
        pr_last_state_json: None,
        unread: true,
        pinned: false,
        archived: false,
        created_at: 2_000,
        updated_at: 2_500,
    }
}

fn sample_run(id: &str, thread_id: &str, status: &str, started_at: i64) -> AgentRunRow {
    AgentRunRow {
        id: id.to_owned(),
        thread_id: thread_id.to_owned(),
        driver: "claude_cli".to_owned(),
        model: "claude-sonnet".to_owned(),
        interaction_mode: "default".to_owned(),
        reasoning_effort: "medium".to_owned(),
        status: status.to_owned(),
        prompt: "Implement PR 1".to_owned(),
        error_message: String::new(),
        input_tokens: 1200,
        output_tokens: 450,
        started_at,
        finished_at: None,
    }
}

fn sample_event(run_id: &str, thread_id: &str, seq: i64, created_at: i64) -> AgentEventRow {
    AgentEventRow {
        id: 0,
        run_id: run_id.to_owned(),
        thread_id: thread_id.to_owned(),
        seq,
        kind: "text_delta".to_owned(),
        payload_json: format!(r#"{{"type":"text_delta","run_id":"{run_id}","seq":{seq}}}"#),
        created_at,
    }
}

fn sample_approval(id: &str, run_id: &str, thread_id: &str) -> AgentApprovalRow {
    AgentApprovalRow {
        id: id.to_owned(),
        run_id: run_id.to_owned(),
        thread_id: thread_id.to_owned(),
        call_id: "call-1".to_owned(),
        tool_name: "shell_exec".to_owned(),
        source: "builtin".to_owned(),
        risk: "shell_exec".to_owned(),
        summary: "Run cargo test".to_owned(),
        arguments_json: r#"{"cmd":"cargo test"}"#.to_owned(),
        can_allow_thread: true,
        decision: "pending".to_owned(),
        created_at: 3_100,
        resolved_at: None,
    }
}

fn sample_automation(
    id: &str,
    project_id: &str,
    enabled: bool,
    next_run_at: i64,
) -> AgentAutomationRow {
    AgentAutomationRow {
        id: id.to_owned(),
        project_id: project_id.to_owned(),
        name: "Daily triage".to_owned(),
        prompt: "Check failing CI".to_owned(),
        driver: "native".to_owned(),
        model: "gpt-5".to_owned(),
        approval_policy: "workspace_auto".to_owned(),
        schedule_kind: "daily".to_owned(),
        schedule_json: r#"{"kind":"daily","hour":9,"minute":0,"tz":"UTC"}"#.to_owned(),
        miss_policy: "run_once".to_owned(),
        enabled,
        next_run_at: Some(next_run_at),
        last_run_at: None,
        last_thread_id: String::new(),
        created_at: 1_000,
        updated_at: 1_000,
    }
}

#[test]
fn migration_step_31_creates_tables_indexes_and_defaults() {
    let dir = temp_dir("agents-migration-31");
    let opened = open(&dir, DAY).unwrap();

    let version: u32 = opened
        .writer
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 34);
    assert_eq!(migrations::known(), 34);

    opened
        .writer
        .conn
        .execute(
            "INSERT INTO agent_projects (id, name, root_path, created_at, updated_at)
             VALUES ('p-default', 'Default', '/tmp/default', 10, 10)",
            [],
        )
        .unwrap();
    let row = opened
        .writer
        .get_agent_project("p-default")
        .unwrap()
        .unwrap();
    assert_eq!(row.worktree_mode, "isolated");
    assert_eq!(row.approval_policy, "workspace_auto");
    assert_eq!(row.default_driver, "native");
    assert!(!row.mcp_write_enabled);

    let mut stmt = opened
        .writer
        .conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE 'idx_agent_%'")
        .unwrap();
    let mut indexes: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    indexes.sort();
    assert_eq!(
        indexes,
        vec![
            "idx_agent_approvals_pending",
            "idx_agent_approvals_run",
            "idx_agent_approvals_thread",
            "idx_agent_automations_due",
            "idx_agent_events_run",
            "idx_agent_events_thread",
            "idx_agent_remote_outbox_peer",
            "idx_agent_runs_thread",
            "idx_agent_threads_inbox",
            "idx_agent_threads_parent",
            "idx_agent_threads_pr_watch",
            "idx_agent_threads_project",
        ]
    );

    // Verify key queries use the Step 31 indexes rather than full table scans.
    let explain = |sql: &str| -> String {
        let mut s = opened
            .writer
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        s.query_map([], |row| row.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let inbox_plan = explain(
        "SELECT id FROM agent_threads WHERE archived = 0 ORDER BY pinned DESC, unread DESC, updated_at DESC",
    );
    assert!(
        inbox_plan.contains("idx_agent_threads_inbox"),
        "expected idx_agent_threads_inbox, got: {inbox_plan}"
    );
    let due_plan = explain(
        "SELECT id FROM agent_automations WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= 100 ORDER BY next_run_at ASC",
    );
    assert!(
        due_plan.contains("idx_agent_automations_due"),
        "expected idx_agent_automations_due, got: {due_plan}"
    );
    let events_thread_plan =
        explain("SELECT id FROM agent_events WHERE thread_id = 't1' AND created_at < 100");
    assert!(
        events_thread_plan.contains("idx_agent_events_thread"),
        "expected idx_agent_events_thread, got: {events_thread_plan}"
    );
}

#[test]
fn agent_rows_redact_sensitive_fields_in_debug() {
    let project = sample_project("p-secret");
    let mut thread = sample_thread("t-secret", "p-secret");
    thread.title = "PRIVATE_THREAD_TITLE".to_owned();
    thread.worktree_path = "/Users/private/wt-secret".to_owned();
    thread.driver_sessions_json = r#"{"claude_cli":"SECRET_SESSION_TOKEN"}"#.to_owned();
    let mut run = sample_run("r-secret", "t-secret", "failed", 10);
    run.prompt = "PRIVATE_USER_PROMPT".to_owned();
    run.error_message = "PRIVATE_STDERR_LINE".to_owned();
    let mut event = sample_event("r-secret", "t-secret", 1, 10);
    event.payload_json = r#"{"text":"PRIVATE_DELTA"}"#.to_owned();
    let mut approval = sample_approval("a-secret", "r-secret", "t-secret");
    approval.summary = "PRIVATE_SUMMARY".to_owned();
    approval.arguments_json = r#"{"secret":"PRIVATE_ARG"}"#.to_owned();
    let mut automation = sample_automation("au-secret", "p-secret", true, 10);
    automation.prompt = "PRIVATE_AUTOMATION_PROMPT".to_owned();

    let combined =
        format!("{project:?}\n{thread:?}\n{run:?}\n{event:?}\n{approval:?}\n{automation:?}");
    for forbidden in [
        "/tmp/flash-launcher",
        "PRIVATE_THREAD_TITLE",
        "wt-secret",
        "SECRET_SESSION_TOKEN",
        "PRIVATE_USER_PROMPT",
        "PRIVATE_STDERR_LINE",
        "PRIVATE_DELTA",
        "PRIVATE_SUMMARY",
        "PRIVATE_ARG",
        "PRIVATE_AUTOMATION_PROMPT",
    ] {
        assert!(
            !combined.contains(forbidden),
            "Debug leaked {forbidden:?} in:\n{combined}"
        );
    }
    assert!(combined.contains("***"));
}

#[test]
fn full_crud_driver_sessions_inbox_approvals_and_automations() {
    let dir = temp_dir("agents-crud");
    let mut opened = open(&dir, DAY).unwrap();
    let reader = open_reader(&dir).unwrap();

    let proj = sample_project("proj-1");
    let mut t_active = sample_thread("t-active", "proj-1");
    let mut t_pinned = sample_thread("t-pinned", "proj-1");
    t_pinned.pinned = true;
    t_pinned.unread = false;
    t_pinned.updated_at = 2_100;
    let mut t_archived = sample_thread("t-archived", "proj-1");
    t_archived.archived = true;
    t_archived.unread = false;
    t_archived.updated_at = 1_500;

    opened
        .writer
        .apply(&[
            WriteOp::AgentProjectPut(proj.clone()),
            WriteOp::AgentThreadPut(Box::new(t_active.clone())),
            WriteOp::AgentThreadPut(Box::new(t_pinned)),
            WriteOp::AgentThreadPut(Box::new(t_archived)),
            WriteOp::AgentRunPut(sample_run(
                "run-active",
                "t-active",
                "waiting_approval",
                3_000,
            )),
            WriteOp::AgentEventPut(sample_event("run-active", "t-active", 1, 500)),
            WriteOp::AgentApprovalPut(sample_approval("ap-1", "run-active", "t-active")),
            WriteOp::AgentAutomationPut(sample_automation("auto-due", "proj-1", true, 4_000)),
            WriteOp::AgentAutomationPut(sample_automation("auto-off", "proj-1", false, 1_000)),
        ])
        .unwrap();

    assert_eq!(reader.load_agent_projects().unwrap(), vec![proj.clone()]);
    assert_eq!(
        reader.get_agent_thread("t-active").unwrap(),
        Some(t_active.clone())
    );

    // Parent upserts must use ON CONFLICT DO UPDATE and never cascade-delete children.
    t_active.driver = "codex_cli".to_owned();
    t_active.driver_sessions_json = r#"{"claude_cli":"sess-a","codex_cli":"sess-b-2"}"#.to_owned();
    opened
        .writer
        .apply(&[
            WriteOp::AgentProjectPut(AgentProjectRow {
                mcp_write_enabled: true,
                updated_at: 9_000,
                ..proj
            }),
            WriteOp::AgentThreadPut(Box::new(t_active)),
        ])
        .unwrap();
    assert_eq!(reader.load_agent_runs("t-active").unwrap().len(), 1);
    assert_eq!(reader.load_agent_events("run-active").unwrap().len(), 1);
    assert_eq!(reader.load_pending_agent_approvals().unwrap().len(), 1);
    assert_eq!(
        reader
            .get_agent_thread("t-active")
            .unwrap()
            .unwrap()
            .driver_sessions_json,
        r#"{"claude_cli":"sess-a","codex_cli":"sess-b-2"}"#
    );

    // Inbox ordering: pinned first, then unread; archived excluded when include_archived == false.
    let inbox = reader.load_agent_inbox_threads(false).unwrap();
    let inbox_ids: Vec<&str> = inbox.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(inbox_ids, vec!["t-pinned", "t-active"]);
    assert_eq!(reader.load_agent_inbox_threads(true).unwrap().len(), 3);

    // Approval resolution removes it from pending list.
    opened
        .writer
        .apply(&[WriteOp::AgentApprovalResolve {
            id: "ap-1".to_owned(),
            decision: "allow_once".to_owned(),
            resolved_at: 3_500,
        }])
        .unwrap();
    assert_eq!(reader.load_pending_agent_approvals().unwrap().len(), 0);
    let thread_approvals = reader.load_agent_approvals_for_thread("t-active").unwrap();
    assert_eq!(thread_approvals[0].decision, "allow_once");
    assert_eq!(thread_approvals[0].resolved_at, Some(3_500));

    // Due automations query returns only enabled & next_run_at <= now_ms.
    assert_eq!(reader.load_due_agent_automations(3_999).unwrap().len(), 0);
    let due = reader.load_due_agent_automations(4_000).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id, "auto-due");
}

#[test]
fn archived_event_pruning_and_cascade_deletes() {
    let dir = temp_dir("agents-prune-cascade");
    let mut opened = open(&dir, DAY).unwrap();
    let reader = open_reader(&dir).unwrap();

    let proj = sample_project("proj-1");
    let t_active = sample_thread("t-active", "proj-1");
    let mut t_archived = sample_thread("t-archived", "proj-1");
    t_archived.archived = true;

    opened
        .writer
        .apply(&[
            WriteOp::AgentProjectPut(proj),
            WriteOp::AgentThreadPut(Box::new(t_active)),
            WriteOp::AgentThreadPut(Box::new(t_archived)),
            WriteOp::AgentRunPut(sample_run("run-active", "t-active", "running", 1_000)),
            WriteOp::AgentRunPut(sample_run("run-archived", "t-archived", "completed", 1_000)),
            WriteOp::AgentEventPut(sample_event("run-active", "t-active", 1, 500)),
            WriteOp::AgentEventPut(sample_event("run-archived", "t-archived", 1, 500)),
            WriteOp::AgentEventPut(sample_event("run-archived", "t-archived", 2, 5_000)),
            WriteOp::AgentApprovalPut(sample_approval("ap-1", "run-active", "t-active")),
            WriteOp::AgentAutomationPut(sample_automation("auto-1", "proj-1", true, 4_000)),
        ])
        .unwrap();

    // Retention pruning deletes only archived thread events strictly older than cutoff_ms.
    assert_eq!(opened.writer.prune_archived_agent_events(2_000).unwrap(), 1);
    assert_eq!(reader.load_agent_events("run-active").unwrap().len(), 1);
    let remaining_archived = reader.load_agent_events("run-archived").unwrap();
    assert_eq!(remaining_archived.len(), 1);
    assert_eq!(remaining_archived[0].seq, 2);

    // Cascade delete on project removes threads, runs, events, approvals, and automations.
    opened
        .writer
        .apply(&[WriteOp::AgentProjectDelete {
            id: "proj-1".to_owned(),
        }])
        .unwrap();
    assert_eq!(reader.load_agent_projects().unwrap().len(), 0);
    assert_eq!(reader.load_agent_inbox_threads(true).unwrap().len(), 0);
    assert_eq!(reader.load_agent_runs("t-active").unwrap().len(), 0);
    assert_eq!(reader.load_agent_events("run-active").unwrap().len(), 0);
    assert_eq!(
        reader
            .load_agent_approvals_for_thread("t-active")
            .unwrap()
            .len(),
        0
    );
    assert_eq!(reader.load_agent_automations().unwrap().len(), 0);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end Step 33 CRUD + cascade verification in one test"
)]
fn step_33_remote_environments_project_links_outbox_and_pending_ops_crud() {
    use crate::agents_remote::{
        AgentEnvironmentRow, AgentProjectLinkRow, AgentRemoteOutboxRow, AgentRemotePendingOpRow,
        AgentRemoteWriteOp,
    };

    let dir = temp_dir("agents-remote-crud");
    let mut opened = open(&dir, DAY).unwrap();
    let reader = open_reader(&dir).unwrap();

    let proj = sample_project("proj-local");
    let env = AgentEnvironmentRow {
        id: "env_win1".to_owned(),
        label: "Windows PC".to_owned(),
        os: "windows".to_owned(),
        transport: "tailscale_serve".to_owned(),
        endpoint_url: "https://emre-pc.tail99.ts.net:18443".to_owned(),
        fingerprint_hex: "aa".repeat(32),
        status: "online".to_owned(),
        last_seen_at: Some(5_000),
        last_event_seq: 0,
        remote_max_policy: "workspace_auto".to_owned(),
        auto_connect: true,
        share_local_sessions: true,
        created_at: 1_000,
        updated_at: 5_000,
    };
    opened
        .writer
        .apply(&[
            WriteOp::AgentProjectPut(proj),
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentPut(env)),
            WriteOp::AgentRemote(AgentRemoteWriteOp::ProjectLinkPut(AgentProjectLinkRow {
                local_project_id: "proj-local".to_owned(),
                environment_id: "env_win1".to_owned(),
                remote_project_id: "proj-remote-99".to_owned(),
                updated_at: 5_100,
            })),
            WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxInsert(AgentRemoteOutboxRow {
                seq: 1,
                target_peer_id: "env_win1".to_owned(),
                kind: "run_terminal".to_owned(),
                payload_json: r#"{"ok":true}"#.to_owned(),
                created_at: 5_200,
            })),
            WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxInsert(AgentRemoteOutboxRow {
                seq: 2,
                target_peer_id: "env_win1".to_owned(),
                kind: "child_completed".to_owned(),
                payload_json: r#"{"status":"completed"}"#.to_owned(),
                created_at: 5_300,
            })),
            WriteOp::AgentRemote(AgentRemoteWriteOp::PendingOpPut(AgentRemotePendingOpRow {
                id: "pop_1".to_owned(),
                environment_id: "env_win1".to_owned(),
                op_kind: "run_cancel".to_owned(),
                payload_json: r#"{"run_id":"r1"}"#.to_owned(),
                created_at: 5_400,
            })),
        ])
        .unwrap();

    assert_eq!(reader.load_agent_environments().unwrap().len(), 1);
    assert_eq!(reader.load_agent_project_links().unwrap().len(), 1);
    assert_eq!(reader.max_agent_remote_outbox_seq().unwrap(), 2);
    let after = reader
        .load_agent_remote_outbox_after("env_win1", 1, 100)
        .unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].seq, 2);
    assert_eq!(reader.load_agent_remote_pending_ops().unwrap().len(), 1);

    // Monotonic cursor advance never regresses.
    opened
        .writer
        .apply(&[
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentCursorAdvance {
                id: "env_win1".to_owned(),
                last_event_seq: 10,
                last_seen_at: 6_000,
            }),
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentCursorAdvance {
                id: "env_win1".to_owned(),
                last_event_seq: 3,
                last_seen_at: 6_100,
            }),
        ])
        .unwrap();
    assert_eq!(
        reader.load_agent_environments().unwrap()[0].last_event_seq,
        10
    );

    // Deleting environment cascades links and pending ops.
    opened
        .writer
        .apply(&[
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentDelete {
                id: "env_win1".to_owned(),
            }),
            WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxPrune {
                target_peer_id: Some("env_win1".to_owned()),
                cutoff_ms: 0,
            }),
        ])
        .unwrap();
    assert_eq!(reader.load_agent_environments().unwrap().len(), 0);
    assert_eq!(reader.load_agent_project_links().unwrap().len(), 0);
    assert_eq!(reader.load_agent_remote_pending_ops().unwrap().len(), 0);
    assert_eq!(
        reader
            .load_agent_remote_outbox_after("env_win1", 0, 100)
            .unwrap()
            .len(),
        0
    );
    // Outbox high-water mark stays monotonic via `sqlite_sequence` even after pruning all rows.
    assert!(reader.max_agent_remote_outbox_seq().unwrap() >= 2);
}
