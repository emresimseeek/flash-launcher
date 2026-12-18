//! Read/write summary helpers exposed to the local `/s/flash` MCP server.

use std::sync::Arc;

use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::AgentsService;
use super::ops::StartRunOptions;

impl AgentsService {
    /// Lists summary records for `/s/flash` MCP `flash_agents_projects_list`.
    #[must_use]
    pub(crate) fn mcp_projects_summary(&self, limit: usize) -> Vec<JsonValue> {
        lock(&self.inner)
            .projects
            .iter()
            .take(limit)
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "default_branch": p.default_branch,
                    "worktree_mode": p.worktree_mode,
                    "default_driver": p.default_driver,
                    "git_remote_norm": p.git_remote_norm,
                    "remote_exposed": p.remote_exposed,
                    "updated_at_ms": p.updated_at_ms,
                })
            })
            .collect()
    }

    /// Lists thread summaries for `/s/flash` MCP `flash_agents_threads_list`.
    #[must_use]
    pub(crate) fn mcp_threads_summary(
        &self,
        project_id: Option<&str>,
        limit: usize,
    ) -> Vec<JsonValue> {
        let g = lock(&self.inner);
        g.threads
            .iter()
            .filter(|t| !t.archived && project_id.is_none_or(|p| t.project_id == p))
            .take(limit)
            .map(|t| {
                json!({
                    "id": t.id,
                    "project_id": t.project_id,
                    "environment_id": t.environment_id,
                    "title": t.title,
                    "status": t.status,
                    "driver": t.driver,
                    "unread": t.unread,
                    "pinned": t.pinned,
                    "updated_at_ms": t.updated_at_ms,
                })
            })
            .collect()
    }

    /// Returns one thread's concise summary for `/s/flash` MCP `flash_agents_thread_summary`.
    pub(crate) fn mcp_thread_summary(&self, thread_id: &str) -> Result<JsonValue, Error> {
        let g = lock(&self.inner);
        let thread = g
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .ok_or(Error::NotFound {
                what: "agent thread",
            })?;
        let latest_run = g
            .runs
            .iter()
            .filter(|r| r.thread_id == thread_id)
            .max_by_key(|r| r.started_at_ms);
        let latest_reply = latest_run
            .and_then(|r| g.live_text.get(&r.id))
            .map_or_default(|s| s.chars().take(1200).collect::<String>());
        Ok(json!({
            "id": thread.id,
            "project_id": thread.project_id,
            "environment_id": thread.environment_id,
            "title": thread.title,
            "status": thread.status,
            "driver": thread.driver,
            "model": thread.model,
            "unread": thread.unread,
            "latest_run_status": latest_run.map(|r| r.status),
            "latest_reply_excerpt": latest_reply,
        }))
    }

    /// Starts a new thread & run from `/s/flash` MCP `flash_agents_thread_start` (write-gated).
    pub(crate) fn mcp_start_thread(
        self: &Arc<Self>,
        project_id: &str,
        prompt: &str,
    ) -> Result<JsonValue, Error> {
        self.ensure_run_capacity()?;
        let created_raw = self.op_thread_create(&json!({ "project_id": project_id }))?;
        let created: JsonValue = serde_json::from_str(&created_raw).unwrap_or_default();
        let thread_id = created
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
            .ok_or(Error::Internal {
                message: "creating agent thread".to_owned(),
            })?;
        let run = match self.start_run_internal(thread_id, prompt, StartRunOptions::default()) {
            Ok(r) => r,
            Err(err) => {
                let _ = self.op_thread_delete(&json!({ "thread_id": thread_id, "force": true }));
                return Err(err);
            }
        };
        Ok(json!({
            "thread_id": thread_id,
            "run_id": run.id,
            "status": run.status,
        }))
    }

    /// Spawns a child subagent thread via `/s/flash` MCP `flash_agents_delegate_task`.
    ///
    /// Strips any caller-supplied `approval_policy` and forces non-escalating delegation so an
    /// external agent cannot self-escalate to `FullAccess` over MCP.
    pub(crate) fn mcp_delegate_task(
        self: &Arc<Self>,
        args: &JsonValue,
    ) -> Result<JsonValue, Error> {
        let mut sanitized = args.clone();
        if let Some(obj) = sanitized.as_object_mut() {
            obj.remove("approval_policy");
            obj.insert("_from_mcp".to_owned(), JsonValue::Bool(true));
        }
        let raw = self.op_thread_delegate(&sanitized)?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing delegate_task response".to_owned(),
        })
    }

    /// Lists direct children of a thread via `/s/flash` MCP `flash_agents_child_list`.
    pub(crate) fn mcp_child_list(&self, parent_thread_id: &str) -> Result<JsonValue, Error> {
        let raw = self.op_thread_children(&json!({ "parent_thread_id": parent_thread_id }))?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing child_list response".to_owned(),
        })
    }

    /// Cancels a child thread tree via `/s/flash` MCP `flash_agents_child_cancel`.
    pub(crate) fn mcp_child_cancel(&self, child_thread_id: &str) -> Result<JsonValue, Error> {
        let raw = self.op_child_cancel(&json!({ "child_thread_id": child_thread_id }))?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing child_cancel response".to_owned(),
        })
    }

    /// Lists paired remote environments via `/s/flash` MCP `flash_agents_environments_list`.
    #[must_use]
    pub(crate) fn mcp_environments_list(&self) -> Vec<JsonValue> {
        lock(&self.inner)
            .environments
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "label": e.label,
                    "os": e.os,
                    "transport": e.transport,
                    "status": e.status,
                    "remote_max_policy": e.remote_max_policy,
                    "last_seen_at_ms": e.last_seen_at_ms,
                })
            })
            .collect()
    }

    /// Queries capabilities of `"local"` or a paired remote environment via `/s/flash` MCP.
    pub(crate) fn mcp_env_capabilities(&self, environment_id: &str) -> Result<JsonValue, Error> {
        let raw = self.op_env_capabilities(&json!({ "environment_id": environment_id }))?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing env_capabilities response".to_owned(),
        })
    }

    /// Lists exposed remote projects on a paired environment via `/s/flash` MCP.
    pub(crate) fn mcp_env_projects(&self, environment_id: &str) -> Result<JsonValue, Error> {
        let raw = self.op_env_projects_list(&json!({ "environment_id": environment_id }))?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing env_projects_list response".to_owned(),
        })
    }

    /// Hands off a thread to another paired machine via `/s/flash` MCP `flash_agents_thread_handoff`.
    pub(crate) fn mcp_thread_handoff(
        self: &Arc<Self>,
        args: &JsonValue,
    ) -> Result<JsonValue, Error> {
        let mut sanitized = args.clone();
        if let Some(obj) = sanitized.as_object_mut() {
            // MCP callers must never escalate remote approval policy to FullAccess.
            obj.remove("approval_policy");
            obj.insert("_from_mcp".to_owned(), json!(true));
        }
        let raw = self.op_thread_handoff(&sanitized)?;
        serde_json::from_str(&raw).map_err(|_| Error::Internal {
            message: "parsing thread_handoff response".to_owned(),
        })
    }
}
