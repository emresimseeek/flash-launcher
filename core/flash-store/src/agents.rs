//! Local SQLite persistence for Flash Agents (projects, threads, runs, event stream,
//! tool approvals, and scheduled automations).

use std::fmt;

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn};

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
    /// Target environment identifier (`"local"` default).
    pub environment_id: String,
    /// Normalized `origin` git remote URL (credentials stripped).
    pub git_remote_norm: String,
    /// Whether paired remote peers may discover and run tasks in this project.
    pub remote_exposed: bool,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at: i64,
}

redact_row_debug!(AgentProjectRow {
    id, name, default_branch, worktree_mode, approval_policy, default_driver, default_model,
    mcp_write_enabled, environment_id, git_remote_norm, remote_exposed, created_at, updated_at ;
    root_path
});

/// One persisted agent conversation thread (`agent_threads`).
#[expect(
    clippy::struct_excessive_bools,
    reason = "SQLite table row mirror with independent boolean flags"
)]
#[derive(Clone, PartialEq, Eq)]
pub struct AgentThreadRow {
    /// Stable thread identifier.
    pub id: String,
    /// Owning project identifier.
    pub project_id: String,
    /// Optional parent thread identifier when delegated.
    pub parent_thread_id: Option<String>,
    /// Target environment identifier (`"local"` default).
    pub environment_id: String,
    /// Remote host thread identifier when `environment_id != "local"`.
    pub remote_thread_id: Option<String>,
    /// Latest remote host run identifier when `environment_id != "local"`.
    pub remote_run_id: Option<String>,
    /// Whether terminal child completion automatically wakes an idle parent thread.
    pub wake_parent: bool,
    /// Optional role label for child threads.
    pub role: String,
    /// Thread display title.
    pub title: String,
    /// Thread status (`"idle"`, `"running"`, `"waiting_approval"`, `"completed"`, `"failed"`).
    pub status: String,
    /// Active driver kind.
    pub driver: String,
    /// Active model identifier.
    pub model: String,
    /// Interaction mode (`"default"` or `"plan"`).
    pub interaction_mode: String,
    /// Reasoning effort (`"low"`, `"medium"`, `"high"`, `"xhigh"`).
    pub reasoning_effort: String,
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
    /// Optional linked pull request URL.
    pub linked_pr_url: Option<String>,
    /// Whether PR CI/review watching is active.
    pub pr_watch_enabled: bool,
    /// Cached JSON of the last PR status poll.
    pub pr_last_state_json: Option<String>,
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
    id, project_id, parent_thread_id, environment_id, role, status, driver, model,
    interaction_mode, reasoning_effort, worktree_mode, approval_policy, branch_name,
    base_commit, pr_watch_enabled, unread, pinned, archived, created_at, updated_at ;
    title, worktree_path, driver_sessions_json, linked_pr_url, pr_last_state_json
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
    /// Effective interaction mode (`"default"` or `"plan"`).
    pub interaction_mode: String,
    /// Effective reasoning effort (`"low"`, `"medium"`, `"high"`, `"xhigh"`).
    pub reasoning_effort: String,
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
    id, thread_id, driver, model, interaction_mode, reasoning_effort, status, input_tokens,
    output_tokens, started_at, finished_at ; prompt, error_message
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
        environment_id: row.get(9)?,
        git_remote_norm: row.get(10)?,
        remote_exposed: row.get::<_, i64>(11)? != 0,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

fn decode_thread(row: &Row<'_>) -> rusqlite::Result<AgentThreadRow> {
    Ok(AgentThreadRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        parent_thread_id: row.get(2)?,
        environment_id: row.get(3)?,
        remote_thread_id: row.get(4)?,
        remote_run_id: row.get(5)?,
        wake_parent: row.get::<_, i64>(6)? != 0,
        role: row.get(7)?,
        title: row.get(8)?,
        status: row.get(9)?,
        driver: row.get(10)?,
        model: row.get(11)?,
        interaction_mode: row.get(12)?,
        reasoning_effort: row.get(13)?,
        worktree_mode: row.get(14)?,
        approval_policy: row.get(15)?,
        worktree_path: row.get(16)?,
        branch_name: row.get(17)?,
        base_commit: row.get(18)?,
        driver_sessions_json: row.get(19)?,
        linked_pr_url: row.get(20)?,
        pr_watch_enabled: row.get::<_, i64>(21)? != 0,
        pr_last_state_json: row.get(22)?,
        unread: row.get::<_, i64>(23)? != 0,
        pinned: row.get::<_, i64>(24)? != 0,
        archived: row.get::<_, i64>(25)? != 0,
        created_at: row.get(26)?,
        updated_at: row.get(27)?,
    })
}

fn decode_run(row: &Row<'_>) -> rusqlite::Result<AgentRunRow> {
    Ok(AgentRunRow {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        driver: row.get(2)?,
        model: row.get(3)?,
        interaction_mode: row.get(4)?,
        reasoning_effort: row.get(5)?,
        status: row.get(6)?,
        prompt: row.get(7)?,
        error_message: row.get(8)?,
        input_tokens: row.get(9)?,
        output_tokens: row.get(10)?,
        started_at: row.get(11)?,
        finished_at: row.get(12)?,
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
     approval_policy, default_driver, default_model, mcp_write_enabled, environment_id, \
     git_remote_norm, remote_exposed, created_at, updated_at FROM agent_projects";

const SELECT_THREADS: &str = "SELECT id, project_id, parent_thread_id, environment_id, \
     remote_thread_id, remote_run_id, wake_parent, role, title, status, driver, model, \
     interaction_mode, reasoning_effort, worktree_mode, approval_policy, worktree_path, \
     branch_name, base_commit, driver_sessions_json, linked_pr_url, pr_watch_enabled, \
     pr_last_state_json, unread, pinned, archived, created_at, updated_at FROM agent_threads";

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
            "SELECT id, thread_id, driver, model, interaction_mode, reasoning_effort, status,
                    prompt, error_message, input_tokens, output_tokens, started_at, finished_at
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
