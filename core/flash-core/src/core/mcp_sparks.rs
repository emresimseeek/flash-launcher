//! Flash Sparks MCP tool catalog and dispatch extracted from `mcp_local.rs`.

use flash_mcp::McpError;
use flash_mcp::acl::McpToolDescriptor;
use serde_json::{Value, json};

use crate::agents::AgentsService;
use crate::core::mcp_local::{core_err, ok_json, read_limit, require_str, tool_def};

/// Returns all `flash_agents_*` MCP tool descriptors visible under `allow_write`.
#[expect(
    clippy::too_many_lines,
    reason = "declarative catalog of Flash Sparks local MCP tools"
)]
pub(super) fn list_agents_tools(allow_write: bool) -> Vec<McpToolDescriptor> {
    let mut tools = vec![
        tool_def(
            "flash_agents_projects_list",
            "List registered Flash Agents project workspaces (metadata only).",
            json!({
                "type": "object",
                "properties": { "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }
            }),
            false,
        ),
        tool_def(
            "flash_agents_threads_list",
            "List active Flash Agents threads, optionally filtered by project_id.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                }
            }),
            false,
        ),
        tool_def(
            "flash_agents_inbox_status",
            "Read Flash Agents live inbox and ambient presence counts (active runs, pending approvals, unread threads).",
            json!({ "type": "object", "properties": {} }),
            false,
        ),
        tool_def(
            "flash_agents_thread_summary",
            "Read the status and latest reply excerpt of one Flash Agents thread by thread_id.",
            json!({
                "type": "object",
                "properties": { "thread_id": { "type": "string" } },
                "required": ["thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_child_list",
            "List direct delegated child threads under a parent Flash Sparks thread.",
            json!({
                "type": "object",
                "properties": { "parent_thread_id": { "type": "string" } },
                "required": ["parent_thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_environments_list",
            "List paired Flash Sparks remote environments (metadata, OS, transport, online status, and policy ceiling).",
            json!({ "type": "object", "properties": {} }),
            false,
        ),
        tool_def(
            "flash_agents_env_capabilities",
            "Inspect available drivers, models, and Host policy ceiling on a paired remote environment.",
            json!({
                "type": "object",
                "properties": { "environment_id": { "type": "string" } },
                "required": ["environment_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_env_projects",
            "List remotely exposed projects on a paired environment (no host filesystem paths).",
            json!({
                "type": "object",
                "properties": { "environment_id": { "type": "string" } },
                "required": ["environment_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_pr_status",
            "Fetch live GitHub pull request checks, mergeability, and review status for a thread.",
            json!({
                "type": "object",
                "properties": { "thread_id": { "type": "string" } },
                "required": ["thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_pr_ci_logs",
            "Read bounded failed GitHub Actions CI logs (up to 64 KiB) for a thread's linked PR.",
            json!({
                "type": "object",
                "properties": {
                    "thread_id": { "type": "string" },
                    "run_id": { "type": "string" }
                },
                "required": ["thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_html_render",
            "Render a sandboxed HTML, SVG, or Markdown artifact preview card inside a Flash Sparks thread.",
            json!({
                "type": "object",
                "properties": {
                    "thread_id": { "type": "string" },
                    "title": { "type": "string" },
                    "html": { "type": "string" },
                    "kind": { "type": "string", "enum": ["html", "svg", "markdown"] }
                },
                "required": ["thread_id", "html"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_preview_status",
            "Check whether the shared browser preview panel is attached and open for a thread.",
            json!({
                "type": "object",
                "properties": { "thread_id": { "type": "string" } },
                "required": ["thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_preview_open",
            "Open the shared browser preview panel (optionally navigating to an http/https URL).",
            json!({
                "type": "object",
                "properties": {
                    "thread_id": { "type": "string" },
                    "url": { "type": "string" }
                },
                "required": ["thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_preview_snapshot",
            "Capture a structured accessibility snapshot with redacted password inputs from the browser preview.",
            json!({
                "type": "object",
                "properties": { "thread_id": { "type": "string" } },
                "required": ["thread_id"]
            }),
            false,
        ),
        tool_def(
            "flash_agents_preview_screenshot",
            "Capture a bounded PNG screenshot of the shared browser preview panel.",
            json!({
                "type": "object",
                "properties": { "thread_id": { "type": "string" } },
                "required": ["thread_id"]
            }),
            false,
        ),
    ];

    if allow_write {
        tools.extend([
            tool_def(
                "flash_agents_thread_start",
                "Create a new Flash Agents thread in a registered project and start a run.",
                json!({
                    "type": "object",
                    "properties": {
                        "project_id": { "type": "string" },
                        "prompt": { "type": "string" }
                    },
                    "required": ["project_id", "prompt"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_delegate_task",
                "Spawn a delegated child subagent thread locally or on a paired remote environment.",
                json!({
                    "type": "object",
                    "properties": {
                        "parent_thread_id": { "type": "string" },
                        "prompt": { "type": "string" },
                        "role": { "type": "string" },
                        "environment_id": { "type": "string" },
                        "remote_project_id": { "type": "string" },
                        "wake_parent": { "type": "boolean" },
                        "driver": { "type": "string" },
                        "model": { "type": "string" },
                        "isolation": { "type": "string", "enum": ["shared", "worktree"] },
                        "interaction_mode": { "type": "string", "enum": ["default", "plan"] },
                        "reasoning_effort": { "type": "string", "enum": ["low", "medium", "high", "xhigh"] }
                    },
                    "required": ["parent_thread_id", "prompt"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_thread_handoff",
                "Hand off an active thread to a paired remote environment with summary context and optional uncommitted diff.",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "target_environment_id": { "type": "string" },
                        "remote_project_id": { "type": "string" },
                        "include_patch": { "type": "boolean" },
                        "prompt": { "type": "string" }
                    },
                    "required": ["thread_id", "target_environment_id"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_child_cancel",
                "Cancel a delegated child thread and its active descendants.",
                json!({
                    "type": "object",
                    "properties": { "child_thread_id": { "type": "string" } },
                    "required": ["child_thread_id"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_pr_watch",
                "Enable or disable background CI/review watching on a thread's linked pull request.",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "enabled": { "type": "boolean" }
                    },
                    "required": ["thread_id", "enabled"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_pr_ci_rerun",
                "Re-run failed or full GitHub Actions CI checks for a thread's linked pull request.",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "run_id": { "type": "string" },
                        "failed_only": { "type": "boolean" }
                    },
                    "required": ["thread_id"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_pr_merge",
                "Merge a thread's linked GitHub pull request (squash, merge, or rebase; supports expected_head_sha guard).",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "method": { "type": "string", "enum": ["squash", "merge", "rebase"] },
                        "expected_head_sha": { "type": "string" }
                    },
                    "required": ["thread_id"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_preview_click",
                "Click an interactive element ref (`eN`) in the shared browser preview.",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "ref_id": { "type": "string" }
                    },
                    "required": ["thread_id", "ref_id"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_preview_type",
                "Type text into an input element ref (`eN`) in the shared browser preview.",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "ref_id": { "type": "string" },
                        "text": { "type": "string" },
                        "submit": { "type": "boolean" }
                    },
                    "required": ["thread_id", "ref_id", "text"]
                }),
                true,
            ),
            tool_def(
                "flash_agents_preview_close",
                "Close the shared browser preview panel for a thread.",
                json!({
                    "type": "object",
                    "properties": { "thread_id": { "type": "string" } },
                    "required": ["thread_id"]
                }),
                true,
            ),
        ]);
    }
    tools
}

/// Dispatches one `flash_agents_*` MCP tool invocation against `agents`.
#[expect(
    clippy::too_many_lines,
    reason = "declarative dispatch table for all flash_agents_* local MCP tools"
)]
pub(super) fn call_agents_tool(
    agents: &std::sync::Arc<AgentsService>,
    write_enabled: bool,
    name: &str,
    args: &Value,
) -> Result<Value, McpError> {
    let need_write = |tool: &str| -> Result<(), McpError> {
        if !write_enabled {
            return Err(McpError::Security(format!(
                "tool '{tool}' requires mcp.local_server_write_enabled = true"
            )));
        }
        Ok(())
    };
    let forward_cmd = |op: &str, extra_write: bool| -> Result<Value, McpError> {
        if extra_write {
            need_write(name)?;
        }
        let mut body = args.clone();
        if let Some(obj) = body.as_object_mut() {
            obj.insert("op".to_owned(), json!(op));
        } else {
            body = json!({ "op": op });
        }
        let raw = agents
            .handle_command_json(&body.to_string())
            .map_err(|e| core_err(&e))?;
        let parsed: Value = serde_json::from_str(&raw)
            .map_err(|e| McpError::Internal(format!("parse agents reply: {e}")))?;
        ok_json(&parsed)
    };
    let forward_preview = |action: &str, extra_write: bool| -> Result<Value, McpError> {
        if extra_write {
            need_write(name)?;
        }
        let mut body = args.clone();
        if let Some(obj) = body.as_object_mut() {
            obj.insert("op".to_owned(), json!("preview_command"));
            obj.insert("action".to_owned(), json!(action));
        } else {
            body = json!({ "op": "preview_command", "action": action });
        }
        let raw = agents
            .handle_command_json(&body.to_string())
            .map_err(|e| core_err(&e))?;
        let parsed: Value = serde_json::from_str(&raw)
            .map_err(|e| McpError::Internal(format!("parse preview reply: {e}")))?;
        ok_json(&parsed)
    };

    match name {
        "flash_agents_projects_list" => {
            let limit = read_limit(args, 20);
            ok_json(&json!({ "projects": agents.mcp_projects_summary(limit) }))
        }
        "flash_agents_threads_list" => {
            let limit = read_limit(args, 20);
            let project_id = args
                .get("project_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            ok_json(&json!({ "threads": agents.mcp_threads_summary(project_id, limit) }))
        }
        "flash_agents_inbox_status" => ok_json(&json!({ "presence": agents.presence_summary() })),
        "flash_agents_thread_summary" => {
            let thread_id = require_str(args, "thread_id")?;
            ok_json(
                &agents
                    .mcp_thread_summary(thread_id)
                    .map_err(|e| core_err(&e))?,
            )
        }
        "flash_agents_thread_start" => {
            need_write(name)?;
            let project_id = require_str(args, "project_id")?;
            let prompt = require_str(args, "prompt")?;
            ok_json(
                &agents
                    .mcp_start_thread(project_id, prompt)
                    .map_err(|e| core_err(&e))?,
            )
        }
        "flash_agents_delegate_task" => {
            need_write(name)?;
            ok_json(&agents.mcp_delegate_task(args).map_err(|e| core_err(&e))?)
        }
        "flash_agents_child_list" => {
            let parent_thread_id = require_str(args, "parent_thread_id")?;
            ok_json(
                &agents
                    .mcp_child_list(parent_thread_id)
                    .map_err(|e| core_err(&e))?,
            )
        }
        "flash_agents_child_cancel" => {
            need_write(name)?;
            let child_thread_id = require_str(args, "child_thread_id")?;
            ok_json(
                &agents
                    .mcp_child_cancel(child_thread_id)
                    .map_err(|e| core_err(&e))?,
            )
        }
        "flash_agents_environments_list" => {
            ok_json(&json!({ "environments": agents.mcp_environments_list() }))
        }
        "flash_agents_env_capabilities" => {
            let env_id = require_str(args, "environment_id")?;
            ok_json(
                &agents
                    .mcp_env_capabilities(env_id)
                    .map_err(|e| core_err(&e))?,
            )
        }
        "flash_agents_env_projects" => {
            let env_id = require_str(args, "environment_id")?;
            ok_json(&agents.mcp_env_projects(env_id).map_err(|e| core_err(&e))?)
        }
        "flash_agents_thread_handoff" => {
            need_write(name)?;
            ok_json(&agents.mcp_thread_handoff(args).map_err(|e| core_err(&e))?)
        }
        "flash_agents_pr_status" => forward_cmd("pr_status", false),
        "flash_agents_pr_ci_logs" => forward_cmd("pr_ci_logs", false),
        "flash_agents_pr_watch" => forward_cmd("thread_watch_pr", true),
        "flash_agents_pr_ci_rerun" => forward_cmd("pr_ci_rerun", true),
        "flash_agents_pr_merge" => forward_cmd("pr_merge", true),
        "flash_agents_html_render" => forward_cmd("html_render", false),
        "flash_agents_preview_status" => forward_preview("status", false),
        "flash_agents_preview_open" => forward_preview("open", false),
        "flash_agents_preview_snapshot" => forward_preview("snapshot", false),
        "flash_agents_preview_screenshot" => forward_preview("screenshot", false),
        "flash_agents_preview_click" => forward_preview("click", true),
        "flash_agents_preview_type" => forward_preview("type", true),
        "flash_agents_preview_close" => forward_preview("close", true),
        _ => Err(McpError::NotFound(name.to_owned())),
    }
}
