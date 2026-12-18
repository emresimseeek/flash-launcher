//! Built-in and dual-MCP agent tool registry, schema advertisements, policy/approval enforcement,
//! and bounded execution dispatch.

mod fs;
mod git;
mod search;
mod shell;
mod skills_tool;

use std::collections::HashMap;
use std::time::Instant;

use flash_ai::{AiToolCall, AiToolDefinition};
use serde_json::{Value, json};

use crate::model::{AgentEvent, ApprovalDecision, ApprovalRisk, RunStatus, ToolSource};
use crate::policy::{CommandGuard, PolicyDecision, evaluate_tool_policy};
use crate::runtime::{McpBridgeTool, ToolExecutionContext, ToolOutput, allocate_id};
use crate::truncate_utf8_bytes;

/// Maximum UTF-8 bytes returned by any tool execution to the LLM (64 KiB).
pub const MAX_TOOL_OUTPUT_BYTES: usize = 64 * 1024;

/// Registry advertising all built-in tools plus any ACL-permitted MCP bridge tools for one run.
pub struct ToolRegistry {
    definitions: Vec<AiToolDefinition>,
    mcp_by_wire_name: HashMap<String, McpBridgeTool>,
    host_by_name: HashMap<String, McpBridgeTool>,
}

impl ToolRegistry {
    /// Builds a registry containing all built-in workspace tools and any tools advertised by
    /// `mcp_bridge`.
    #[must_use]
    pub fn build(mcp_tools: Vec<McpBridgeTool>) -> Self {
        Self::build_with_host_tools(mcp_tools, Vec::new())
    }

    /// Builds a registry containing built-in tools, ACL-permitted MCP tools, and in-process
    /// Sparks host tools (`html_render`, `preview_*`).
    #[must_use]
    pub fn build_with_host_tools(
        mcp_tools: Vec<McpBridgeTool>,
        host_tools: Vec<McpBridgeTool>,
    ) -> Self {
        let mut definitions = builtin_tool_definitions();
        let mut host_by_name = HashMap::new();
        for tool in host_tools {
            if is_builtin_tool(&tool.wire_name) || host_by_name.contains_key(&tool.wire_name) {
                continue;
            }
            definitions.push(AiToolDefinition {
                name: tool.wire_name.clone(),
                description: tool.description.clone(),
                input_schema: tool.input_schema.clone(),
            });
            host_by_name.insert(tool.wire_name.clone(), tool);
        }
        let mut mcp_by_wire_name = HashMap::new();
        for tool in mcp_tools {
            if is_builtin_tool(&tool.wire_name)
                || host_by_name.contains_key(&tool.wire_name)
                || mcp_by_wire_name.contains_key(&tool.wire_name)
            {
                continue;
            }
            definitions.push(AiToolDefinition {
                name: tool.wire_name.clone(),
                description: tool.description.clone(),
                input_schema: tool.input_schema.clone(),
            });
            mcp_by_wire_name.insert(tool.wire_name.clone(), tool);
        }
        Self {
            definitions,
            mcp_by_wire_name,
            host_by_name,
        }
    }

    /// Returns all tool schemas advertised to the model.
    #[must_use]
    pub fn definitions(&self) -> &[AiToolDefinition] {
        &self.definitions
    }

    /// Validates, authorizes (policy + approval gate), executes, and caps the output of one
    /// [`AiToolCall`].
    pub fn execute(&self, ctx: &ToolExecutionContext<'_>, call: &AiToolCall) -> ToolOutput {
        let Some((source, risk)) = self.classify_call(call) else {
            return ToolOutput::err(format!(
                "unknown tool `{}`; choose only from advertised tools",
                call.name
            ));
        };

        let args: Value = match serde_json::from_str::<Value>(&call.arguments_json) {
            Ok(val) if val.is_object() => val,
            Ok(_) => {
                return ToolOutput::err(format!(
                    "tool `{}` arguments must be a JSON object",
                    call.name
                ));
            }
            Err(_) => {
                return ToolOutput::err(format!(
                    "tool `{}` arguments were not valid JSON",
                    call.name
                ));
            }
        };

        // Escalate `run_shell` to `Destructive` when `CommandGuard` flags the command, but never
        // downgrade below `ShellExec` because unconfined shells can read outside `PathConfine`.
        let effective_risk = if source == ToolSource::Builtin && call.name == "run_shell" {
            let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
            if CommandGuard::risk_for_command(cmd) == ApprovalRisk::Destructive {
                ApprovalRisk::Destructive
            } else {
                ApprovalRisk::ShellExec
            }
        } else {
            risk
        };

        let started_at = Instant::now();
        let summary = summarize_tool_call(&call.name, &args, source, effective_risk);
        ctx.sink.emit(AgentEvent::ToolCallStarted {
            run_id: ctx.run_id.to_owned(),
            call_id: call.id.clone(),
            tool_name: call.name.clone(),
            source,
            risk: effective_risk,
            summary: summary.clone(),
        });

        if let Some(denied) = authorize_tool_call(ctx, call, source, effective_risk, summary) {
            emit_tool_completed(ctx, call, &denied, started_at);
            return denied;
        }

        let mut output = self.dispatch_authorized(ctx, &call.name, &args, source, effective_risk);
        let (bounded, cut) = truncate_utf8_bytes(&output.content, MAX_TOOL_OUTPUT_BYTES);
        if cut {
            output.content = format!("{bounded}\n... (truncated to 64 KiB)");
        }
        emit_tool_completed(ctx, call, &output, started_at);
        output
    }

    fn classify_call(&self, call: &AiToolCall) -> Option<(ToolSource, ApprovalRisk)> {
        match call.name.as_str() {
            "read_file" | "list_dir" | "search_files" | "grep" | "git_status" | "git_diff"
            | "load_skill" => Some((ToolSource::Builtin, ApprovalRisk::Read)),
            "edit_file" | "write_file" | "save_project_memory" | "git_commit" => {
                Some((ToolSource::Builtin, ApprovalRisk::WorkspaceWrite))
            }
            "run_shell" => Some((ToolSource::Builtin, ApprovalRisk::ShellExec)),
            other => {
                if let Some(h) = self.host_by_name.get(other) {
                    let risk = if h.is_mutating {
                        ApprovalRisk::ExternalWrite
                    } else {
                        ApprovalRisk::Read
                    };
                    Some((ToolSource::Builtin, risk))
                } else {
                    self.mcp_by_wire_name.get(other).map(|m| {
                        let risk = if m.is_mutating {
                            ApprovalRisk::ExternalWrite
                        } else {
                            ApprovalRisk::Read
                        };
                        (ToolSource::Mcp, risk)
                    })
                }
            }
        }
    }

    fn dispatch_authorized(
        &self,
        ctx: &ToolExecutionContext<'_>,
        name: &str,
        args: &Value,
        source: ToolSource,
        risk: ApprovalRisk,
    ) -> ToolOutput {
        if source == ToolSource::Mcp {
            let Some(tool) = self.mcp_by_wire_name.get(name) else {
                return ToolOutput::err("MCP tool no longer registered".to_owned());
            };
            let Some(bridge) = ctx.mcp_bridge else {
                return ToolOutput::err("MCP bridge is unavailable".to_owned());
            };
            return match bridge.call_tool(&tool.server_id, &tool.tool_name, args, ctx.stop) {
                Ok(text) => ToolOutput::ok(text),
                Err(err) => ToolOutput::err(format!("MCP tool failed: {err}")),
            };
        }

        if let Some(tool) = self.host_by_name.get(name) {
            let Some(bridge) = ctx.host_bridge else {
                return ToolOutput::err("Sparks host tool bridge is unavailable".to_owned());
            };
            return match bridge.call_tool(&tool.server_id, &tool.tool_name, args, ctx.stop) {
                Ok(text) => ToolOutput::ok(text),
                Err(err) => ToolOutput::err(format!("host tool failed: {err}")),
            };
        }

        match name {
            "read_file" => fs::exec_read_file(ctx, args),
            "list_dir" => fs::exec_list_dir(ctx, args),
            "edit_file" => fs::exec_edit_file(ctx, args),
            "write_file" => fs::exec_write_file(ctx, args),
            "save_project_memory" => fs::exec_save_project_memory(ctx, args),
            "search_files" => search::exec_search_files(ctx, args),
            "grep" => search::exec_grep(ctx, args),
            "run_shell" => shell::exec_run_shell(ctx, args, risk),
            "git_status" => git::exec_git_status(ctx),
            "git_diff" => git::exec_git_diff(ctx, args),
            "git_commit" => git::exec_git_commit(ctx, args),
            "load_skill" => skills_tool::exec_load_skill(ctx, args),
            _ => ToolOutput::err(format!("unsupported built-in tool `{name}`")),
        }
    }
}

fn authorize_tool_call(
    ctx: &ToolExecutionContext<'_>,
    call: &AiToolCall,
    source: ToolSource,
    effective_risk: ApprovalRisk,
    summary: String,
) -> Option<ToolOutput> {
    match evaluate_tool_policy(ctx.policy, effective_risk, ctx.is_automation) {
        PolicyDecision::Allow => None,
        PolicyDecision::Deny { reason } => {
            Some(ToolOutput::err(format!("denied by policy: {reason}")))
        }
        PolicyDecision::RequireApproval { can_allow_thread } => {
            if ctx
                .approval_gate
                .is_allowed_for_thread(source, &call.name, effective_risk)
            {
                return None;
            }
            let approval_id = allocate_id("apr");
            ctx.approval_gate.register_pending(&approval_id);
            ctx.sink.emit(AgentEvent::StatusChanged {
                run_id: ctx.run_id.to_owned(),
                thread_id: ctx.thread_id.to_owned(),
                status: RunStatus::WaitingApproval,
                detail: None,
            });
            ctx.sink.emit(AgentEvent::ApprovalRequested {
                run_id: ctx.run_id.to_owned(),
                approval_id: approval_id.clone(),
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                source,
                risk: effective_risk,
                summary,
                can_allow_thread,
            });

            let decision = ctx.approval_gate.wait_for_decision(
                &approval_id,
                source,
                &call.name,
                effective_risk,
                ctx.stop,
            );
            ctx.sink.emit(AgentEvent::ApprovalResolved {
                run_id: ctx.run_id.to_owned(),
                approval_id,
                decision,
            });
            if decision != ApprovalDecision::Cancelled {
                ctx.sink.emit(AgentEvent::StatusChanged {
                    run_id: ctx.run_id.to_owned(),
                    thread_id: ctx.thread_id.to_owned(),
                    status: RunStatus::Running,
                    detail: None,
                });
            }
            if matches!(
                decision,
                ApprovalDecision::AllowOnce | ApprovalDecision::AllowThread
            ) {
                None
            } else {
                let msg = if decision == ApprovalDecision::Cancelled {
                    "tool execution cancelled while waiting for approval".to_owned()
                } else {
                    "tool execution denied by user".to_owned()
                };
                Some(ToolOutput::err(msg))
            }
        }
    }
}

fn emit_tool_completed(
    ctx: &ToolExecutionContext<'_>,
    call: &AiToolCall,
    output: &ToolOutput,
    started_at: Instant,
) {
    let (preview, cut) = truncate_utf8_bytes(&output.content, 512);
    let output_summary = if cut {
        format!("{preview}...")
    } else {
        preview.to_owned()
    };
    let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
    ctx.sink.emit(AgentEvent::ToolCallCompleted {
        run_id: ctx.run_id.to_owned(),
        call_id: call.id.clone(),
        tool_name: call.name.clone(),
        ok: !output.is_error,
        duration_ms,
        output_summary,
    });
}

fn summarize_tool_call(
    tool_name: &str,
    args: &Value,
    source: ToolSource,
    risk: ApprovalRisk,
) -> String {
    let hint = args
        .get("command")
        .or_else(|| args.get("path"))
        .or_else(|| args.get("pattern"))
        .or_else(|| args.get("query"))
        .or_else(|| args.get("id"))
        .and_then(Value::as_str)
        .map(|raw| {
            let single_line: String = raw
                .trim()
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let (head, cut) = truncate_utf8_bytes(&single_line, 120);
            if cut {
                format!("{head}...")
            } else {
                head.to_owned()
            }
        })
        .filter(|s| !s.is_empty());
    match hint {
        Some(detail) => format!("{tool_name}: {detail}"),
        None => format!("{tool_name} ({}, {})", source.as_str(), risk.as_str()),
    }
}

fn is_builtin_tool(name: &str) -> bool {
    matches!(
        name,
        "read_file"
            | "list_dir"
            | "edit_file"
            | "write_file"
            | "save_project_memory"
            | "search_files"
            | "grep"
            | "run_shell"
            | "git_status"
            | "git_diff"
            | "git_commit"
            | "load_skill"
    )
}

fn builtin_tool_definitions() -> Vec<AiToolDefinition> {
    let mut defs = fs_and_search_tool_definitions();
    defs.extend(shell_git_and_skill_tool_definitions());
    defs
}

fn fs_and_search_tool_definitions() -> Vec<AiToolDefinition> {
    vec![
        AiToolDefinition {
            name: "read_file".to_owned(),
            description: "Read a UTF-8 text file inside the workspace with line numbers."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative file path" },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "max_lines": { "type": "integer", "minimum": 1, "maximum": 1000 }
                },
                "required": ["path"]
            }),
        },
        AiToolDefinition {
            name: "list_dir".to_owned(),
            description: "List files and subdirectories inside a workspace directory.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative directory path (default '.')" },
                    "max_entries": { "type": "integer", "minimum": 1, "maximum": 500 }
                }
            }),
        },
        AiToolDefinition {
            name: "search_files".to_owned(),
            description: "Find workspace files whose path matches a substring or '*' wildcard."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "path": { "type": "string" },
                    "max_results": { "type": "integer", "minimum": 1, "maximum": 300 }
                },
                "required": ["query"]
            }),
        },
        AiToolDefinition {
            name: "grep".to_owned(),
            description: "Search for a literal text pattern across workspace text files."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string" },
                    "path": { "type": "string" },
                    "case_sensitive": { "type": "boolean" },
                    "max_matches": { "type": "integer", "minimum": 1, "maximum": 300 }
                },
                "required": ["pattern"]
            }),
        },
        AiToolDefinition {
            name: "edit_file".to_owned(),
            description: "Replace an exact text snippet inside an existing workspace file."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old_text": { "type": "string" },
                    "new_text": { "type": "string" },
                    "replace_all": { "type": "boolean" }
                },
                "required": ["path", "old_text", "new_text"]
            }),
        },
        AiToolDefinition {
            name: "write_file".to_owned(),
            description: "Create or overwrite a UTF-8 file inside the workspace.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
        },
    ]
}

fn shell_git_and_skill_tool_definitions() -> Vec<AiToolDefinition> {
    vec![
        AiToolDefinition {
            name: "save_project_memory".to_owned(),
            description:
                "Persist a concise durable fact or convention to this project's MEMORY.md."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "entry": { "type": "string" }
                },
                "required": ["entry"]
            }),
        },
        AiToolDefinition {
            name: "run_shell".to_owned(),
            description: "Execute a shell command inside the active workspace root.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 300 }
                },
                "required": ["command"]
            }),
        },
        AiToolDefinition {
            name: "git_status".to_owned(),
            description: "Inspect modified, added, deleted, and untracked files in the workspace."
                .to_owned(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        AiToolDefinition {
            name: "git_diff".to_owned(),
            description:
                "Show the unified diff for a specific file or summary across the workspace."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                }
            }),
        },
        AiToolDefinition {
            name: "git_commit".to_owned(),
            description: "Stage files and create a git commit (always runs repository hooks)."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" },
                    "paths": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["message"]
            }),
        },
        AiToolDefinition {
            name: "load_skill".to_owned(),
            description: "Load the full instructions for an available SKILL.md by id or name."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" }
                },
                "required": ["id"]
            }),
        },
    ]
}
