//! Local SQLite persistence for Flash Sparks project-scoped MCP server overrides
//! (`agent_project_mcp_overrides`) and SHA-256 repository `.mcp.json` trust approvals
//! (`agent_project_mcp_trust`).

use rusqlite::{Connection, Transaction, params};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn};
use crate::write::WriteOp;

/// One persisted per-project MCP server enable/disable override (`agent_project_mcp_overrides`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProjectMcpOverrideRow {
    /// Owning project identifier.
    pub project_id: String,
    /// MCP server name.
    pub server_name: String,
    /// Whether this server is enabled for the project.
    pub enabled: bool,
    /// Update timestamp (Unix ms).
    pub updated_at: i64,
}

/// One persisted SHA-256 trust approval for a repo `.mcp.json` (`agent_project_mcp_trust`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProjectMcpTrustRow {
    /// Owning project identifier.
    pub project_id: String,
    /// Project-relative manifest path (`".mcp.json"`).
    pub config_rel_path: String,
    /// Lowercase hex SHA-256 digest of the approved `.mcp.json` contents.
    pub sha256_hex: String,
    /// Approval timestamp (Unix ms).
    pub approved_at: i64,
}

impl ReaderConn {
    /// Loads all per-project MCP server enable/disable overrides.
    pub fn load_agent_project_mcp_overrides(
        &self,
    ) -> Result<Vec<AgentProjectMcpOverrideRow>, StoreError> {
        load_overrides_conn(&self.conn)
    }

    /// Loads all recorded repo `.mcp.json` SHA-256 trust approvals.
    pub fn load_agent_project_mcp_trusts(
        &self,
    ) -> Result<Vec<AgentProjectMcpTrustRow>, StoreError> {
        load_trusts_conn(&self.conn)
    }
}

impl WriterConn {
    /// Loads all per-project MCP server enable/disable overrides.
    pub fn load_agent_project_mcp_overrides(
        &self,
    ) -> Result<Vec<AgentProjectMcpOverrideRow>, StoreError> {
        load_overrides_conn(&self.conn)
    }

    /// Loads all recorded repo `.mcp.json` SHA-256 trust approvals.
    pub fn load_agent_project_mcp_trusts(
        &self,
    ) -> Result<Vec<AgentProjectMcpTrustRow>, StoreError> {
        load_trusts_conn(&self.conn)
    }
}

fn load_overrides_conn(conn: &Connection) -> Result<Vec<AgentProjectMcpOverrideRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT project_id, server_name, enabled, updated_at
             FROM agent_project_mcp_overrides
             ORDER BY project_id ASC, server_name ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_project_mcp_overrides query", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AgentProjectMcpOverrideRow {
                project_id: row.get(0)?,
                server_name: row.get(1)?,
                enabled: row.get::<_, i64>(2)? != 0,
                updated_at: row.get(3)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading agent_project_mcp_overrides", e))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(
            row.map_err(|e| StoreError::sqlite("decoding agent_project_mcp_overrides row", e))?,
        );
    }
    Ok(out)
}

fn load_trusts_conn(conn: &Connection) -> Result<Vec<AgentProjectMcpTrustRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT project_id, config_rel_path, sha256_hex, approved_at
             FROM agent_project_mcp_trust
             ORDER BY project_id ASC, config_rel_path ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_project_mcp_trust query", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AgentProjectMcpTrustRow {
                project_id: row.get(0)?,
                config_rel_path: row.get(1)?,
                sha256_hex: row.get(2)?,
                approved_at: row.get(3)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading agent_project_mcp_trust", e))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| StoreError::sqlite("decoding agent_project_mcp_trust row", e))?);
    }
    Ok(out)
}

/// Applies per-project MCP override and trust write ops inside the active writer transaction.
pub(crate) fn apply_agent_mcp_op(tx: &Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let err = |e| StoreError::sqlite("writing agent MCP scope rows", e);
    match op {
        WriteOp::AgentProjectMcpOverridePut(row) => tx
            .execute(
                "INSERT INTO agent_project_mcp_overrides
                 (project_id, server_name, enabled, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(project_id, server_name) DO UPDATE SET
                     enabled = excluded.enabled,
                     updated_at = excluded.updated_at",
                params![
                    row.project_id,
                    row.server_name,
                    i64::from(row.enabled),
                    row.updated_at,
                ],
            )
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentProjectMcpOverrideDelete {
            project_id,
            server_name,
        } => tx
            .execute(
                "DELETE FROM agent_project_mcp_overrides WHERE project_id = ?1 AND server_name = ?2",
                params![project_id, server_name],
            )
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentProjectMcpTrustPut(row) => tx
            .execute(
                "INSERT INTO agent_project_mcp_trust
                 (project_id, config_rel_path, sha256_hex, approved_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(project_id, config_rel_path) DO UPDATE SET
                     sha256_hex = excluded.sha256_hex,
                     approved_at = excluded.approved_at",
                params![
                    row.project_id,
                    row.config_rel_path,
                    row.sha256_hex,
                    row.approved_at,
                ],
            )
            .map(|_| ())
            .map_err(err),
        WriteOp::AgentProjectMcpTrustDelete {
            project_id,
            config_rel_path,
        } => tx
            .execute(
                "DELETE FROM agent_project_mcp_trust WHERE project_id = ?1 AND config_rel_path = ?2",
                params![project_id, config_rel_path],
            )
            .map(|_| ())
            .map_err(err),
        _ => Ok(()),
    }
}
