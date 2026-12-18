//! Write transaction handlers for Flash Agents tables (`agent_projects`, `agent_threads`,
//! `agent_runs`, `agent_events`, `agent_approvals`, `agent_automations`, and MCP scope tables).

use rusqlite::{Transaction, params};

use crate::agents::{
    AgentApprovalRow, AgentAutomationRow, AgentEventRow, AgentProjectRow, AgentRunRow,
    AgentThreadRow,
};
use crate::agents_mcp::apply_agent_mcp_op;
use crate::agents_remote::apply_agent_remote_op;
use crate::error::StoreError;
use crate::write::WriteOp;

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
        WriteOp::AgentProjectMcpOverridePut(_)
        | WriteOp::AgentProjectMcpOverrideDelete { .. }
        | WriteOp::AgentProjectMcpTrustPut(_)
        | WriteOp::AgentProjectMcpTrustDelete { .. } => apply_agent_mcp_op(tx, op),
        WriteOp::AgentRemote(remote_op) => apply_agent_remote_op(tx, remote_op),
        _ => Ok(()),
    }
}

fn put_agent_project(tx: &Transaction<'_>, row: &AgentProjectRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_projects
         (id, name, root_path, default_branch, worktree_mode, approval_policy,
          default_driver, default_model, mcp_write_enabled, environment_id,
          git_remote_norm, remote_exposed, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             root_path = excluded.root_path,
             default_branch = excluded.default_branch,
             worktree_mode = excluded.worktree_mode,
             approval_policy = excluded.approval_policy,
             default_driver = excluded.default_driver,
             default_model = excluded.default_model,
             mcp_write_enabled = excluded.mcp_write_enabled,
             environment_id = excluded.environment_id,
             git_remote_norm = excluded.git_remote_norm,
             remote_exposed = excluded.remote_exposed,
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
            row.environment_id,
            row.git_remote_norm,
            i64::from(row.remote_exposed),
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}

fn put_agent_thread(tx: &Transaction<'_>, row: &AgentThreadRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_threads
         (id, project_id, parent_thread_id, environment_id, remote_thread_id, remote_run_id,
          wake_parent, role, title, status, driver, model, interaction_mode, reasoning_effort,
          worktree_mode, approval_policy, worktree_path, branch_name, base_commit,
          driver_sessions_json, linked_pr_url, pr_watch_enabled, pr_last_state_json,
          unread, pinned, archived, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28)
         ON CONFLICT(id) DO UPDATE SET
             project_id = excluded.project_id,
             parent_thread_id = excluded.parent_thread_id,
             environment_id = excluded.environment_id,
             remote_thread_id = excluded.remote_thread_id,
             remote_run_id = excluded.remote_run_id,
             wake_parent = excluded.wake_parent,
             role = excluded.role,
             title = excluded.title,
             status = excluded.status,
             driver = excluded.driver,
             model = excluded.model,
             interaction_mode = excluded.interaction_mode,
             reasoning_effort = excluded.reasoning_effort,
             worktree_mode = excluded.worktree_mode,
             approval_policy = excluded.approval_policy,
             worktree_path = excluded.worktree_path,
             branch_name = excluded.branch_name,
             base_commit = excluded.base_commit,
             driver_sessions_json = excluded.driver_sessions_json,
             linked_pr_url = excluded.linked_pr_url,
             pr_watch_enabled = excluded.pr_watch_enabled,
             pr_last_state_json = excluded.pr_last_state_json,
             unread = excluded.unread,
             pinned = excluded.pinned,
             archived = excluded.archived,
             updated_at = excluded.updated_at",
        params![
            row.id,
            row.project_id,
            row.parent_thread_id,
            row.environment_id,
            row.remote_thread_id,
            row.remote_run_id,
            i64::from(row.wake_parent),
            row.role,
            row.title,
            row.status,
            row.driver,
            row.model,
            row.interaction_mode,
            row.reasoning_effort,
            row.worktree_mode,
            row.approval_policy,
            row.worktree_path,
            row.branch_name,
            row.base_commit,
            row.driver_sessions_json,
            row.linked_pr_url,
            i64::from(row.pr_watch_enabled),
            row.pr_last_state_json,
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
         (id, thread_id, driver, model, interaction_mode, reasoning_effort, status, prompt,
          error_message, input_tokens, output_tokens, started_at, finished_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET
             driver = excluded.driver,
             model = excluded.model,
             interaction_mode = excluded.interaction_mode,
             reasoning_effort = excluded.reasoning_effort,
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
            row.interaction_mode,
            row.reasoning_effort,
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
