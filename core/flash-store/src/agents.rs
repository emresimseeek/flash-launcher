//! Local SQLite persistence for Flash Agents (projects, threads, runs, event stream,
//! tool approvals, and scheduled automations).

use std::fmt;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn};
use crate::write::WriteOp;

macro_rules! redact_row_debug {
    ($name:ident { $($show:ident),* $(,)? ; $($hide:ident),* $(,)? }) => {
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut s = f.debug_struct(stringify!($name));
                $(s.field(stringify!($show), &self.$show);)*
                $(let _ = &self.$hide; s.field(stringify!($hide), &"***");)*
                s.finish()
            }
        }
    };
}

/// One persisted agent project workspace (`agent_projects`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentProjectRow {
    /// Stable project identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Absolute workspace root path.
    pub root_path: String,
    /// Default git branch name.
    pub default_branch: String,
    /// Default worktree mode (`"isolated"` or `"in_place"`).
    pub worktree_mode: String,
    /// Default approval policy (`"workspace_auto"`, `"ask_on_write"`, etc.).
    pub approval_policy: String,
    /// Default driver kind (`"native"`, `"claude_cli"`, etc.).
    pub default_driver: String,
    /// Default model identifier (empty for driver default).
    pub default_model: String,
    /// Opt-in flag enabling MCP write bridge for external CLI drivers.
    pub mcp_write_enabled: bool,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at: i64,
}

redact_row_debug!(AgentProjectRow {
    id, name, default_branch, worktree_mode, approval_policy, default_driver, default_model,
    mcp_write_enabled, created_at, updated_at ; root_path
});

/// One persisted agent conversation thread (`agent_threads`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentThreadRow {
    /// Stable thread identifier.
    pub id: String,
    /// Owning project identifier.
    pub project_id: String,
    /// Thread display title.
    pub title: String,
    /// Thread status (`"idle"`, `"running"`, `"waiting_approval"`, `"completed"`, `"failed"`).
    pub status: String,
    /// Active driver kind.
    pub driver: String,
    /// Active model identifier.
    pub model: String,
    /// Effective worktree mode.
    pub worktree_mode: String,
    /// Effective approval policy.
    pub approval_policy: String,
    /// Isolated worktree path (empty when in-place).
    pub worktree_path: String,
    /// Dedicated git branch name (empty when in-place).
    pub branch_name: String,
    /// Base commit SHA (empty if unknown).
    pub base_commit: String,
    /// JSON map of `{ driver_kind: session_id }` for mid-thread driver switching.
    pub driver_sessions_json: String,
    /// Whether the thread has unread results.
    pub unread: bool,
    /// Whether the thread is pinned to the top of the inbox.
    pub pinned: bool,
    /// Whether the thread is archived.
    pub archived: bool,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at: i64,
}

redact_row_debug!(AgentThreadRow {
    id, project_id, status, driver, model, worktree_mode, approval_policy, branch_name,
    base_commit, unread, pinned, archived, created_at, updated_at ;
    title, worktree_path, driver_sessions_json
});

/// One persisted execution run inside an agent thread (`agent_runs`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentRunRow {
    /// Stable run identifier.
    pub id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Driver used for this run.
    pub driver: String,
    /// Model used for this run.
    pub model: String,
    /// Lifecycle status.
    pub status: String,
    /// Triggering prompt text.
    pub prompt: String,
    /// Optional error detail (empty when none).
    pub error_message: String,
    /// Input token count.
    pub input_tokens: i64,
    /// Output token count.
    pub output_tokens: i64,
    /// Start timestamp (Unix ms).
    pub started_at: i64,
    /// Finish timestamp (Unix ms), if completed.
    pub finished_at: Option<i64>,
}

redact_row_debug!(AgentRunRow {
    id, thread_id, driver, model, status, input_tokens, output_tokens, started_at, finished_at ;
    prompt, error_message
});

/// One persisted event record inside an agent run (`agent_events`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentEventRow {
    /// Row identifier (`0` on insert to auto-assign via `AUTOINCREMENT`).
    pub id: i64,
    /// Owning run identifier.
    pub run_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Monotonic sequence number within the run.
    pub seq: i64,
    /// Event kind tag.
    pub kind: String,
    /// Serialized event payload JSON.
    pub payload_json: String,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
}

redact_row_debug!(AgentEventRow {
    id, run_id, thread_id, seq, kind, created_at ; payload_json
});

/// One persisted tool approval request (`agent_approvals`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentApprovalRow {
    /// Stable approval identifier.
    pub id: String,
    /// Owning run identifier.
    pub run_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Tool call identifier within the run.
    pub call_id: String,
    /// Requested tool name.
    pub tool_name: String,
    /// Tool origin (`"builtin"`, `"mcp"`, `"plugin"`, `"cli_driver"`).
    pub source: String,
    /// Risk tier (`"read"`, `"workspace_write"`, `"shell_exec"`, `"external_write"`, `"destructive"`).
    pub risk: String,
    /// Human-readable summary.
    pub summary: String,
    /// Serialized tool arguments JSON.
    pub arguments_json: String,
    /// Whether `allow_thread` is permitted (`false` for destructive calls).
    pub can_allow_thread: bool,
    /// Decision (`"pending"`, `"allow_once"`, `"allow_thread"`, `"deny"`, `"cancelled"`).
    pub decision: String,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
    /// Resolution timestamp (Unix ms), if resolved.
    pub resolved_at: Option<i64>,
}

redact_row_debug!(AgentApprovalRow {
    id, run_id, thread_id, call_id, tool_name, source, risk, can_allow_thread, decision,
    created_at, resolved_at ; summary, arguments_json
});

/// One persisted scheduled agent automation (`agent_automations`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentAutomationRow {
    /// Stable automation identifier.
    pub id: String,
    /// Owning project identifier.
    pub project_id: String,
    /// Display name.
    pub name: String,
    /// Prompt executed when due.
    pub prompt: String,
    /// Driver used when firing.
    pub driver: String,
    /// Model identifier.
    pub model: String,
    /// Approval policy (never `full_access`).
    pub approval_policy: String,
    /// Schedule discriminant (`"one_shot"`, `"interval"`, `"daily"`, `"cron"`).
    pub schedule_kind: String,
    /// Serialized schedule payload JSON.
    pub schedule_json: String,
    /// Missed-tick policy (`"skip"` or `"run_once"`).
    pub miss_policy: String,
    /// Whether the automation is enabled.
    pub enabled: bool,
    /// Next fire timestamp (Unix ms).
    pub next_run_at: Option<i64>,
    /// Last fire timestamp (Unix ms).
    pub last_run_at: Option<i64>,
    /// Most recent thread id spawned by this automation (empty if never run).
    pub last_thread_id: String,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at: i64,
}

redact_row_debug!(AgentAutomationRow {
    id, project_id, name, driver, model, approval_policy, schedule_kind, schedule_json,
    miss_policy, enabled, next_run_at, last_run_at, last_thread_id, created_at, updated_at ;
    prompt
});

impl WriterConn {
    /// Loads all registered agent projects ordered by most recently updated.
    pub fn load_agent_projects(&self) -> Result<Vec<AgentProjectRow>, StoreError> {
        load_agent_projects_conn(&self.conn)
    }

    /// Loads one agent project by identifier.
    pub fn get_agent_project(&self, id: &str) -> Result<Option<AgentProjectRow>, StoreError> {
        get_agent_project_conn(&self.conn, id)
    }

    /// Loads all threads belonging to `project_id`, newest first.
    pub fn load_agent_threads_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<AgentThreadRow>, StoreError> {
        load_agent_threads_for_project_conn(&self.conn, project_id)
    }

    /// Loads agent threads ordered for the inbox (pinned first, unread first, newest first).
    pub fn load_agent_inbox_threads(
        &self,
        include_archived: bool,
    ) -> Result<Vec<AgentThreadRow>, StoreError> {
        load_agent_inbox_threads_conn(&self.conn, include_archived)
    }

    /// Loads one agent thread by identifier.
    pub fn get_agent_thread(&self, id: &str) -> Result<Option<AgentThreadRow>, StoreError> {
        get_agent_thread_conn(&self.conn, id)
    }

    /// Loads runs for one thread ordered newest first.
    pub fn load_agent_runs(&self, thread_id: &str) -> Result<Vec<AgentRunRow>, StoreError> {
        load_agent_runs_conn(&self.conn, thread_id)
    }

    /// Loads events for one run ordered by sequence ascending.
    pub fn load_agent_events(&self, run_id: &str) -> Result<Vec<AgentEventRow>, StoreError> {
        load_agent_events_conn(&self.conn, run_id)
    }

    /// Loads all pending approvals ordered oldest first (FIFO).
    pub fn load_pending_agent_approvals(&self) -> Result<Vec<AgentApprovalRow>, StoreError> {
        load_pending_agent_approvals_conn(&self.conn)
    }

    /// Loads all approvals associated with one thread ordered oldest first.
    pub fn load_agent_approvals_for_thread(
        &self,
        thread_id: &str,
    ) -> Result<Vec<AgentApprovalRow>, StoreError> {
        load_agent_approvals_for_thread_conn(&self.conn, thread_id)
    }

    /// Loads all configured agent automations ordered by name.
    pub fn load_agent_automations(&self) -> Result<Vec<AgentAutomationRow>, StoreError> {
        load_agent_automations_conn(&self.conn)
    }

    /// Loads enabled agent automations due at or before `now_ms`.
    pub fn load_due_agent_automations(
        &self,
        now_ms: i64,
    ) -> Result<Vec<AgentAutomationRow>, StoreError> {
        load_due_agent_automations_conn(&self.conn, now_ms)
    }

    /// Deletes `agent_events` belonging to archived threads created strictly before `cutoff_ms`.
    ///
    /// Returns the number of pruned event rows.
    pub fn prune_archived_agent_events(&self, cutoff_ms: i64) -> Result<u64, StoreError> {
        let deleted = self
            .conn
            .execute(
                "DELETE FROM agent_events
                 WHERE created_at < ?1
                   AND thread_id IN (SELECT id FROM agent_threads WHERE archived = 1)",
                params![cutoff_ms],
            )
            .map_err(|e| StoreError::sqlite("pruning archived agent_events", e))?;
        Ok(u64::try_from(deleted).unwrap_or(0))
    }
}

impl ReaderConn {
    /// Loads all registered agent projects ordered by most recently updated.
    pub fn load_agent_projects(&self) -> Result<Vec<AgentProjectRow>, StoreError> {
        load_agent_projects_conn(self.db())
    }

    /// Loads one agent project by identifier.
    pub fn get_agent_project(&self, id: &str) -> Result<Option<AgentProjectRow>, StoreError> {
        get_agent_project_conn(self.db(), id)
    }

    /// Loads all threads belonging to `project_id`, newest first.
    pub fn load_agent_threads_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<AgentThreadRow>, StoreError> {
        load_agent_threads_for_project_conn(self.db(), project_id)
    }

    /// Loads agent threads ordered for the inbox (pinned first, unread first, newest first).
    pub fn load_agent_inbox_threads(
        &self,
        include_archived: bool,
    ) -> Result<Vec<AgentThreadRow>, StoreError> {
        load_agent_inbox_threads_conn(self.db(), include_archived)
    }

    /// Loads one agent thread by identifier.
    pub fn get_agent_thread(&self, id: &str) -> Result<Option<AgentThreadRow>, StoreError> {
        get_agent_thread_conn(self.db(), id)
    }

    /// Loads runs for one thread ordered newest first.
    pub fn load_agent_runs(&self, thread_id: &str) -> Result<Vec<AgentRunRow>, StoreError> {
        load_agent_runs_conn(self.db(), thread_id)
    }

    /// Loads events for one run ordered by sequence ascending.
    pub fn load_agent_events(&self, run_id: &str) -> Result<Vec<AgentEventRow>, StoreError> {
        load_agent_events_conn(self.db(), run_id)
    }

    /// Loads all pending approvals ordered oldest first (FIFO).
    pub fn load_pending_agent_approvals(&self) -> Result<Vec<AgentApprovalRow>, StoreError> {
        load_pending_agent_approvals_conn(self.db())
    }

    /// Loads all approvals associated with one thread ordered oldest first.
    pub fn load_agent_approvals_for_thread(
        &self,
        thread_id: &str,
    ) -> Result<Vec<AgentApprovalRow>, StoreError> {
        load_agent_approvals_for_thread_conn(self.db(), thread_id)
    }

    /// Loads all configured agent automations ordered by name.
    pub fn load_agent_automations(&self) -> Result<Vec<AgentAutomationRow>, StoreError> {
        load_agent_automations_conn(self.db())
    }

    /// Loads enabled agent automations due at or before `now_ms`.
    pub fn load_due_agent_automations(
        &self,
        now_ms: i64,
    ) -> Result<Vec<AgentAutomationRow>, StoreError> {
        load_due_agent_automations_conn(self.db(), now_ms)
    }
}

fn decode_project(row: &Row<'_>) -> rusqlite::Result<AgentProjectRow> {
    Ok(AgentProjectRow {
        id: row.get(0)?,
        name: row.get(1)?,
        root_path: row.get(2)?,
        default_branch: row.get(3)?,
        worktree_mode: row.get(4)?,
        approval_policy: row.get(5)?,
        default_driver: row.get(6)?,
        default_model: row.get(7)?,
        mcp_write_enabled: row.get::<_, i64>(8)? != 0,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn decode_thread(row: &Row<'_>) -> rusqlite::Result<AgentThreadRow> {
    Ok(AgentThreadRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        status: row.get(3)?,
        driver: row.get(4)?,
        model: row.get(5)?,
        worktree_mode: row.get(6)?,
        approval_policy: row.get(7)?,
        worktree_path: row.get(8)?,
        branch_name: row.get(9)?,
        base_commit: row.get(10)?,
        driver_sessions_json: row.get(11)?,
        unread: row.get::<_, i64>(12)? != 0,
        pinned: row.get::<_, i64>(13)? != 0,
        archived: row.get::<_, i64>(14)? != 0,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
    })
}

fn decode_run(row: &Row<'_>) -> rusqlite::Result<AgentRunRow> {
    Ok(AgentRunRow {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        driver: row.get(2)?,
        model: row.get(3)?,
        status: row.get(4)?,
        prompt: row.get(5)?,
        error_message: row.get(6)?,
        input_tokens: row.get(7)?,
        output_tokens: row.get(8)?,
        started_at: row.get(9)?,
        finished_at: row.get(10)?,
    })
}

fn decode_event(row: &Row<'_>) -> rusqlite::Result<AgentEventRow> {
    Ok(AgentEventRow {
        id: row.get(0)?,
        run_id: row.get(1)?,
        thread_id: row.get(2)?,
        seq: row.get(3)?,
        kind: row.get(4)?,
        payload_json: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn decode_approval(row: &Row<'_>) -> rusqlite::Result<AgentApprovalRow> {
    Ok(AgentApprovalRow {
        id: row.get(0)?,
        run_id: row.get(1)?,
        thread_id: row.get(2)?,
        call_id: row.get(3)?,
        tool_name: row.get(4)?,
        source: row.get(5)?,
        risk: row.get(6)?,
        summary: row.get(7)?,
        arguments_json: row.get(8)?,
        can_allow_thread: row.get::<_, i64>(9)? != 0,
        decision: row.get(10)?,
        created_at: row.get(11)?,
        resolved_at: row.get(12)?,
    })
}

fn decode_automation(row: &Row<'_>) -> rusqlite::Result<AgentAutomationRow> {
    Ok(AgentAutomationRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        prompt: row.get(3)?,
        driver: row.get(4)?,
        model: row.get(5)?,
        approval_policy: row.get(6)?,
        schedule_kind: row.get(7)?,
        schedule_json: row.get(8)?,
        miss_policy: row.get(9)?,
        enabled: row.get::<_, i64>(10)? != 0,
        next_run_at: row.get(11)?,
        last_run_at: row.get(12)?,
        last_thread_id: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

const SELECT_PROJECTS: &str = "SELECT id, name, root_path, default_branch, worktree_mode, \
     approval_policy, default_driver, default_model, mcp_write_enabled, created_at, updated_at \
     FROM agent_projects";

const SELECT_THREADS: &str = "SELECT id, project_id, title, status, driver, model, worktree_mode, \
     approval_policy, worktree_path, branch_name, base_commit, driver_sessions_json, unread, \
     pinned, archived, created_at, updated_at FROM agent_threads";

const SELECT_APPROVALS: &str = "SELECT id, run_id, thread_id, call_id, tool_name, source, risk, \
     summary, arguments_json, can_allow_thread, decision, created_at, resolved_at \
     FROM agent_approvals";

const SELECT_AUTOMATIONS: &str = "SELECT id, project_id, name, prompt, driver, model, \
     approval_policy, schedule_kind, schedule_json, miss_policy, enabled, next_run_at, \
     last_run_at, last_thread_id, created_at, updated_at FROM agent_automations";

fn load_agent_projects_conn(conn: &Connection) -> Result<Vec<AgentProjectRow>, StoreError> {
    let sql = format!("{SELECT_PROJECTS} ORDER BY updated_at DESC, id ASC");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing agent_projects query", e))?;
    let rows = stmt
        .query_map([], decode_project)
        .map_err(|e| StoreError::sqlite("reading agent_projects", e))?;
    collect_rows(rows, "decoding agent_projects row")
}

fn get_agent_project_conn(
    conn: &Connection,
    id: &str,
) -> Result<Option<AgentProjectRow>, StoreError> {
    let sql = format!("{SELECT_PROJECTS} WHERE id = ?1");
    conn.query_row(&sql, params![id], decode_project)
        .optional()
        .map_err(|e| StoreError::sqlite("reading agent_project", e))
}

fn load_agent_threads_for_project_conn(
    conn: &Connection,
    project_id: &str,
) -> Result<Vec<AgentThreadRow>, StoreError> {
    let sql = format!("{SELECT_THREADS} WHERE project_id = ?1 ORDER BY updated_at DESC, id ASC");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing agent_threads query", e))?;
    let rows = stmt
        .query_map(params![project_id], decode_thread)
        .map_err(|e| StoreError::sqlite("reading agent_threads", e))?;
    collect_rows(rows, "decoding agent_threads row")
}

fn load_agent_inbox_threads_conn(
    conn: &Connection,
    include_archived: bool,
) -> Result<Vec<AgentThreadRow>, StoreError> {
    let sql = if include_archived {
        format!(
            "{SELECT_THREADS} ORDER BY archived ASC, pinned DESC, unread DESC, updated_at DESC, id ASC"
        )
    } else {
        format!(
            "{SELECT_THREADS} WHERE archived = 0 ORDER BY pinned DESC, unread DESC, updated_at DESC, id ASC"
        )
    };
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing agent inbox query", e))?;
    let rows = stmt
        .query_map([], decode_thread)
        .map_err(|e| StoreError::sqlite("reading agent inbox threads", e))?;
    collect_rows(rows, "decoding agent inbox row")
}

fn get_agent_thread_conn(
    conn: &Connection,
    id: &str,
) -> Result<Option<AgentThreadRow>, StoreError> {
    let sql = format!("{SELECT_THREADS} WHERE id = ?1");
    conn.query_row(&sql, params![id], decode_thread)
        .optional()
        .map_err(|e| StoreError::sqlite("reading agent_thread", e))
}

fn load_agent_runs_conn(
    conn: &Connection,
    thread_id: &str,
) -> Result<Vec<AgentRunRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, thread_id, driver, model, status, prompt, error_message,
                    input_tokens, output_tokens, started_at, finished_at
             FROM agent_runs WHERE thread_id = ?1 ORDER BY started_at DESC, id ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_runs query", e))?;
    let rows = stmt
        .query_map(params![thread_id], decode_run)
        .map_err(|e| StoreError::sqlite("reading agent_runs", e))?;
    collect_rows(rows, "decoding agent_runs row")
}

fn load_agent_events_conn(
    conn: &Connection,
    run_id: &str,
) -> Result<Vec<AgentEventRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, run_id, thread_id, seq, kind, payload_json, created_at
             FROM agent_events WHERE run_id = ?1 ORDER BY seq ASC, id ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_events query", e))?;
    let rows = stmt
        .query_map(params![run_id], decode_event)
        .map_err(|e| StoreError::sqlite("reading agent_events", e))?;
    collect_rows(rows, "decoding agent_events row")
}

fn load_pending_agent_approvals_conn(
    conn: &Connection,
) -> Result<Vec<AgentApprovalRow>, StoreError> {
    let sql =
        format!("{SELECT_APPROVALS} WHERE decision = 'pending' ORDER BY created_at ASC, id ASC");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing pending agent_approvals query", e))?;
    let rows = stmt
        .query_map([], decode_approval)
        .map_err(|e| StoreError::sqlite("reading pending agent_approvals", e))?;
    collect_rows(rows, "decoding pending agent_approvals row")
}

fn load_agent_approvals_for_thread_conn(
    conn: &Connection,
    thread_id: &str,
) -> Result<Vec<AgentApprovalRow>, StoreError> {
    let sql = format!("{SELECT_APPROVALS} WHERE thread_id = ?1 ORDER BY created_at ASC, id ASC");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing thread agent_approvals query", e))?;
    let rows = stmt
        .query_map(params![thread_id], decode_approval)
        .map_err(|e| StoreError::sqlite("reading thread agent_approvals", e))?;
    collect_rows(rows, "decoding thread agent_approvals row")
}

fn load_agent_automations_conn(conn: &Connection) -> Result<Vec<AgentAutomationRow>, StoreError> {
    let sql = format!("{SELECT_AUTOMATIONS} ORDER BY name COLLATE NOCASE ASC, id ASC");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing agent_automations query", e))?;
    let rows = stmt
        .query_map([], decode_automation)
        .map_err(|e| StoreError::sqlite("reading agent_automations", e))?;
    collect_rows(rows, "decoding agent_automations row")
}

fn load_due_agent_automations_conn(
    conn: &Connection,
    now_ms: i64,
) -> Result<Vec<AgentAutomationRow>, StoreError> {
    let sql = format!(
        "{SELECT_AUTOMATIONS} WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= ?1 \
         ORDER BY next_run_at ASC, id ASC"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| StoreError::sqlite("preparing due agent_automations query", e))?;
    let rows = stmt
        .query_map(params![now_ms], decode_automation)
        .map_err(|e| StoreError::sqlite("reading due agent_automations", e))?;
    collect_rows(rows, "decoding due agent_automations row")
}

fn collect_rows<T>(
    rows: rusqlite::MappedRows<'_, impl FnMut(&Row<'_>) -> rusqlite::Result<T>>,
    context: &'static str,
) -> Result<Vec<T>, StoreError> {
    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| StoreError::sqlite(context, e))?);
    }
    Ok(out)
}

/// Applies any Flash Agents [`WriteOp`] inside the active writer transaction.
///
/// Upserts use `ON CONFLICT(id) DO UPDATE` rather than `INSERT OR REPLACE` so parent row
/// updates never trigger `ON DELETE CASCADE` on child tables.
pub(crate) fn apply_agent_op(tx: &Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let err = |e| StoreError::sqlite("writing agent rows", e);
    match op {
        WriteOp::AgentProjectPut(row) => put_agent_project(tx, row).map_err(err),
        WriteOp::AgentProjectDelete { id } => tx
            .execute("DELETE FROM agent_projects WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentThreadPut(row) => put_agent_thread(tx, row).map_err(err),
        WriteOp::AgentThreadDelete { id } => tx
            .execute("DELETE FROM agent_threads WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentRunPut(row) => put_agent_run(tx, row).map_err(err),
        WriteOp::AgentRunDelete { id } => tx
            .execute("DELETE FROM agent_runs WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentEventPut(row) => put_agent_event(tx, row).map_err(err),
        WriteOp::AgentEventsPruneArchived { cutoff_ms } => tx
            .execute(
                "DELETE FROM agent_events
                 WHERE created_at < ?1
                   AND thread_id IN (SELECT id FROM agent_threads WHERE archived = 1)",
                params![cutoff_ms],
            )
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentApprovalPut(row) => put_agent_approval(tx, row).map_err(err),
        WriteOp::AgentApprovalResolve {
            id,
            decision,
            resolved_at,
        } => tx
            .execute(
                "UPDATE agent_approvals SET decision = ?2, resolved_at = ?3 WHERE id = ?1",
                params![id, decision, resolved_at],
            )
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentAutomationPut(row) => put_agent_automation(tx, row).map_err(err),
        WriteOp::AgentAutomationDelete { id } => tx
            .execute("DELETE FROM agent_automations WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(err),
        _ => Ok(()),
    }
}

fn put_agent_project(tx: &Transaction<'_>, row: &AgentProjectRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_projects
         (id, name, root_path, default_branch, worktree_mode, approval_policy,
          default_driver, default_model, mcp_write_enabled, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             root_path = excluded.root_path,
             default_branch = excluded.default_branch,
             worktree_mode = excluded.worktree_mode,
             approval_policy = excluded.approval_policy,
             default_driver = excluded.default_driver,
             default_model = excluded.default_model,
             mcp_write_enabled = excluded.mcp_write_enabled,
             updated_at = excluded.updated_at",
        params![
            row.id,
            row.name,
            row.root_path,
            row.default_branch,
            row.worktree_mode,
            row.approval_policy,
            row.default_driver,
            row.default_model,
            i64::from(row.mcp_write_enabled),
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}

fn put_agent_thread(tx: &Transaction<'_>, row: &AgentThreadRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_threads
         (id, project_id, title, status, driver, model, worktree_mode, approval_policy,
          worktree_path, branch_name, base_commit, driver_sessions_json, unread, pinned,
          archived, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
         ON CONFLICT(id) DO UPDATE SET
             project_id = excluded.project_id,
             title = excluded.title,
             status = excluded.status,
             driver = excluded.driver,
             model = excluded.model,
             worktree_mode = excluded.worktree_mode,
             approval_policy = excluded.approval_policy,
             worktree_path = excluded.worktree_path,
             branch_name = excluded.branch_name,
             base_commit = excluded.base_commit,
             driver_sessions_json = excluded.driver_sessions_json,
             unread = excluded.unread,
             pinned = excluded.pinned,
             archived = excluded.archived,
             updated_at = excluded.updated_at",
        params![
            row.id,
            row.project_id,
            row.title,
            row.status,
            row.driver,
            row.model,
            row.worktree_mode,
            row.approval_policy,
            row.worktree_path,
            row.branch_name,
            row.base_commit,
            row.driver_sessions_json,
            i64::from(row.unread),
            i64::from(row.pinned),
            i64::from(row.archived),
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}

fn put_agent_run(tx: &Transaction<'_>, row: &AgentRunRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_runs
         (id, thread_id, driver, model, status, prompt, error_message,
          input_tokens, output_tokens, started_at, finished_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(id) DO UPDATE SET
             driver = excluded.driver,
             model = excluded.model,
             status = excluded.status,
             prompt = excluded.prompt,
             error_message = excluded.error_message,
             input_tokens = excluded.input_tokens,
             output_tokens = excluded.output_tokens,
             started_at = excluded.started_at,
             finished_at = excluded.finished_at",
        params![
            row.id,
            row.thread_id,
            row.driver,
            row.model,
            row.status,
            row.prompt,
            row.error_message,
            row.input_tokens,
            row.output_tokens,
            row.started_at,
            row.finished_at,
        ],
    )?;
    Ok(())
}

fn put_agent_event(tx: &Transaction<'_>, row: &AgentEventRow) -> rusqlite::Result<()> {
    if row.id == 0 {
        tx.execute(
            "INSERT INTO agent_events (run_id, thread_id, seq, kind, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                row.run_id,
                row.thread_id,
                row.seq,
                row.kind,
                row.payload_json,
                row.created_at,
            ],
        )?;
    } else {
        tx.execute(
            "INSERT INTO agent_events (id, run_id, thread_id, seq, kind, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                 seq = excluded.seq,
                 kind = excluded.kind,
                 payload_json = excluded.payload_json,
                 created_at = excluded.created_at",
            params![
                row.id,
                row.run_id,
                row.thread_id,
                row.seq,
                row.kind,
                row.payload_json,
                row.created_at,
            ],
        )?;
    }
    Ok(())
}

fn put_agent_approval(tx: &Transaction<'_>, row: &AgentApprovalRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_approvals
         (id, run_id, thread_id, call_id, tool_name, source, risk, summary,
          arguments_json, can_allow_thread, decision, created_at, resolved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET
             call_id = excluded.call_id,
             tool_name = excluded.tool_name,
             source = excluded.source,
             risk = excluded.risk,
             summary = excluded.summary,
             arguments_json = excluded.arguments_json,
             can_allow_thread = excluded.can_allow_thread,
             decision = excluded.decision,
             resolved_at = excluded.resolved_at",
        params![
            row.id,
            row.run_id,
            row.thread_id,
            row.call_id,
            row.tool_name,
            row.source,
            row.risk,
            row.summary,
            row.arguments_json,
            i64::from(row.can_allow_thread),
            row.decision,
            row.created_at,
            row.resolved_at,
        ],
    )?;
    Ok(())
}

fn put_agent_automation(tx: &Transaction<'_>, row: &AgentAutomationRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_automations
         (id, project_id, name, prompt, driver, model, approval_policy,
          schedule_kind, schedule_json, miss_policy, enabled, next_run_at,
          last_run_at, last_thread_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(id) DO UPDATE SET
             project_id = excluded.project_id,
             name = excluded.name,
             prompt = excluded.prompt,
             driver = excluded.driver,
             model = excluded.model,
             approval_policy = excluded.approval_policy,
             schedule_kind = excluded.schedule_kind,
             schedule_json = excluded.schedule_json,
             miss_policy = excluded.miss_policy,
             enabled = excluded.enabled,
             next_run_at = excluded.next_run_at,
             last_run_at = excluded.last_run_at,
             last_thread_id = excluded.last_thread_id,
             updated_at = excluded.updated_at",
        params![
            row.id,
            row.project_id,
            row.name,
            row.prompt,
            row.driver,
            row.model,
            row.approval_policy,
            row.schedule_kind,
            row.schedule_json,
            row.miss_policy,
            i64::from(row.enabled),
            row.next_run_at,
            row.last_run_at,
            row.last_thread_id,
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}
