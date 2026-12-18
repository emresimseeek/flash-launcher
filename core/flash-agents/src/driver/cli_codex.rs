//! External BYOS Codex CLI (`codex exec --json -` / `codex exec resume <id> --json -`) driver.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

use flash_ai::{AiProviderKind, resolve_cli_binary};
use flash_plugin_host::program::RunStop;
use serde_json::Value;

use crate::AgentError;
use crate::driver::cli_common::{
    CollectedCliState, DEFAULT_CLI_TIMEOUT, ExternalCliOutcome, ExternalCliRequest,
    finalize_cli_run, is_valid_cli_token, run_streaming_cli_with_env, sanitize_single_line,
    validate_cli_token,
};
use crate::model::{AgentEvent, ApprovalPolicy, ApprovalRisk, RunStatus, ToolSource};
use crate::policy::effective_policy;
use crate::runtime::AgentEventSink;
use crate::sparks_types::InteractionMode;

/// Process-scoped env var holding the loopback MCP gateway bearer token for Codex CLI (keeps token
/// out of CLI argv / process listings).
const CODEX_MCP_TOKEN_ENV: &str = "FLASH_MCP_GATEWAY_TOKEN";

/// BYOS driver invoking the user's installed `codex` CLI binary in structured JSONL mode.
pub struct CodexCliDriver;

#[derive(Default)]
pub(crate) struct CodexStreamState {
    pub(crate) thread_id: Option<String>,
    pub(crate) text: String,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) stream_error: Option<String>,
}

impl CodexCliDriver {
    /// Builds CLI argv for one Codex CLI turn (prompt is always sent over stdin via `-`).
    #[must_use]
    pub fn build_args(req: &ExternalCliRequest) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["exec".into()];
        let eff = if req.interaction_mode == InteractionMode::Plan {
            ApprovalPolicy::ReadOnly
        } else {
            effective_policy(req.policy, req.is_automation)
        };
        let sandbox = match eff {
            ApprovalPolicy::ReadOnly => "read-only",
            ApprovalPolicy::AskOnWrite | ApprovalPolicy::WorkspaceAuto => "workspace-write",
            ApprovalPolicy::FullAccess => "danger-full-access",
        };
        let resume = req
            .resume_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| is_valid_cli_token(s));

        if let Some(session_id) = resume {
            args.push("resume".into());
            args.push("-c".into());
            args.push(format!("sandbox_mode=\"{sandbox}\"").into());
            args.push("-c".into());
            args.push(
                format!(
                    "model_reasoning_effort=\"{}\"",
                    req.reasoning_effort.codex_value()
                )
                .into(),
            );
            append_codex_mcp_args(&mut args, &req.mcp_servers);
            args.push("--json".into());
            let model = req.model.trim();
            if !model.is_empty()
                && !model.eq_ignore_ascii_case("default")
                && is_valid_cli_token(model)
            {
                args.push(format!("--model={model}").into());
            }
            for extra in &req.extra_args {
                args.push(extra.into());
            }
            args.push("--".into());
            args.push(session_id.into());
            args.push("-".into());
        } else {
            args.push("--json".into());
            args.push("--cd".into());
            args.push(req.worktree_root.as_os_str().to_os_string());
            args.push("--sandbox".into());
            args.push(sandbox.into());
            args.push("-c".into());
            args.push(
                format!(
                    "model_reasoning_effort=\"{}\"",
                    req.reasoning_effort.codex_value()
                )
                .into(),
            );
            append_codex_mcp_args(&mut args, &req.mcp_servers);
            let model = req.model.trim();
            if !model.is_empty()
                && !model.eq_ignore_ascii_case("default")
                && is_valid_cli_token(model)
            {
                args.push(format!("--model={model}").into());
            }
            for extra in &req.extra_args {
                args.push(extra.into());
            }
            args.push("-".into());
        }
        args
    }

    /// Executes one turn against `codex` CLI, streaming unified [`AgentEvent`]s into `sink`.
    pub fn run(
        req: &ExternalCliRequest,
        stop: &RunStop,
        sink: &dyn AgentEventSink,
    ) -> Result<ExternalCliOutcome, AgentError> {
        let model = req.model.trim();
        if !model.is_empty() && !model.eq_ignore_ascii_case("default") {
            validate_cli_token("model", model)?;
        }
        if let Some(sid) = req
            .resume_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            validate_cli_token("resume_session_id", sid)?;
        }
        let bin: PathBuf = match &req.binary_override {
            Some(p) => p.clone(),
            None => resolve_cli_binary(AiProviderKind::CodexCli).ok_or_else(|| {
                AgentError::InvalidInput("codex CLI binary was not found in PATH".to_owned())
            })?,
        };
        let args = Self::build_args(req);

        let started_at = Instant::now();
        sink.emit(AgentEvent::StatusChanged {
            run_id: req.run_id.clone(),
            thread_id: req.thread_id.clone(),
            status: RunStatus::Running,
            detail: None,
        });

        let mut extra_env = Vec::new();
        if let Some(tok) = req
            .mcp_servers
            .iter()
            .find_map(|s| s.bearer_token.as_deref())
            .filter(|s| !s.is_empty())
        {
            extra_env.push((CODEX_MCP_TOKEN_ENV.to_owned(), tok.to_owned()));
        }

        let (_att_dir, prompt_text) =
            crate::driver::cli_common::prepare_cli_prompt_and_attachments(
                &req.prompt,
                &req.attachments,
            )?;
        let mut state = CodexStreamState::default();
        let report = run_streaming_cli_with_env(
            &bin,
            &args,
            &req.worktree_root,
            &extra_env,
            &prompt_text,
            req.timeout.unwrap_or(DEFAULT_CLI_TIMEOUT),
            stop,
            |line| {
                parse_codex_jsonl_line(line, &req.run_id, sink, &mut state);
                state.stream_error.is_none()
            },
        )?;

        Ok(finalize_cli_run(
            "codex CLI",
            req,
            stop,
            sink,
            started_at,
            report,
            CollectedCliState {
                text: state.text,
                session_id: state.thread_id,
                input_tokens: state.input_tokens,
                output_tokens: state.output_tokens,
                stream_error: state.stream_error,
            },
        ))
    }
}

fn append_codex_mcp_args(
    args: &mut Vec<OsString>,
    servers: &[crate::sparks_types::McpGatewayEndpoint],
) {
    for srv in servers {
        if !srv
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || srv.name.is_empty()
        {
            continue;
        }
        if srv.url.contains('"') || srv.url.contains('\n') || srv.url.contains('\r') {
            continue;
        }
        args.push("-c".into());
        args.push(format!("mcp_servers.{}.url=\"{}\"", srv.name, srv.url).into());
        if srv.bearer_token.as_deref().is_some_and(|t| !t.is_empty()) {
            args.push("-c".into());
            args.push(
                format!(
                    "mcp_servers.{}.bearer_token_env_var=\"{CODEX_MCP_TOKEN_ENV}\"",
                    srv.name
                )
                .into(),
            );
        }
    }
}

/// Parses one JSONL line emitted by `codex exec --json`.
pub(crate) fn parse_codex_jsonl_line(
    line: &str,
    run_id: &str,
    sink: &dyn AgentEventSink,
    state: &mut CodexStreamState,
) {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return;
    };
    match v.get("type").and_then(Value::as_str) {
        Some("thread.started") => {
            if let Some(tid) = v
                .get("thread_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| is_valid_cli_token(s))
            {
                state.thread_id = Some(tid.to_owned());
            }
        }
        Some("item.started") => {
            if let Some(item) = v.get("item") {
                handle_codex_item_started(item, run_id, sink);
            }
        }
        Some("item.completed") => {
            if let Some(item) = v.get("item") {
                handle_codex_item_completed(item, run_id, sink, state);
            }
        }
        Some("turn.completed") => {
            if let Some(usage) = v.get("usage") {
                let input_tokens = usage
                    .get("input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_read_tokens = usage
                    .get("cached_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output_tokens = usage
                    .get("output_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                state.input_tokens = state.input_tokens.saturating_add(input_tokens);
                state.output_tokens = state.output_tokens.saturating_add(output_tokens);
                if input_tokens > 0 || output_tokens > 0 {
                    sink.emit(AgentEvent::UsageReported {
                        run_id: run_id.to_owned(),
                        input_tokens,
                        output_tokens,
                        cache_read_tokens,
                        cache_write_tokens: 0,
                        estimated_cost_usd_micros: None,
                    });
                }
            }
        }
        Some("turn.failed" | "error") => {
            let msg = v
                .get("error")
                .and_then(|e| e.get("message").or(Some(e)))
                .or_else(|| v.get("message"))
                .and_then(Value::as_str)
                .map_or_else(
                    || "codex CLI turn failed".to_owned(),
                    |s| sanitize_single_line(s, 240),
                );
            state.stream_error = Some(msg);
        }
        _ => {}
    }
}

fn handle_codex_item_started(item: &Value, run_id: &str, sink: &dyn AgentEventSink) {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let call_id = item
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("codex_item")
        .to_owned();
    match item_type {
        "command_execution" => {
            let cmd = item
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("shell");
            sink.emit(AgentEvent::ToolCallStarted {
                run_id: run_id.to_owned(),
                call_id,
                tool_name: "command_execution".to_owned(),
                source: ToolSource::CliDriver,
                risk: ApprovalRisk::ShellExec,
                summary: sanitize_single_line(cmd, 120),
            });
        }
        "file_change" => {
            sink.emit(AgentEvent::ToolCallStarted {
                run_id: run_id.to_owned(),
                call_id,
                tool_name: "file_change".to_owned(),
                source: ToolSource::CliDriver,
                risk: ApprovalRisk::WorkspaceWrite,
                summary: "file_change".to_owned(),
            });
        }
        "mcp_tool_call" => {
            let name = item
                .get("tool")
                .and_then(Value::as_str)
                .unwrap_or("mcp_tool")
                .to_owned();
            sink.emit(AgentEvent::ToolCallStarted {
                run_id: run_id.to_owned(),
                call_id,
                tool_name: name.clone(),
                source: ToolSource::Mcp,
                risk: ApprovalRisk::ExternalWrite,
                summary: name,
            });
        }
        _ => {}
    }
}

fn handle_codex_item_completed(
    item: &Value,
    run_id: &str,
    sink: &dyn AgentEventSink,
    state: &mut CodexStreamState,
) {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let call_id = item
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("codex_item")
        .to_owned();
    match item_type {
        "agent_message" => {
            if let Some(text) = item.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                if !state.text.is_empty() {
                    state.text.push('\n');
                }
                state.text.push_str(text);
                sink.emit(AgentEvent::TextDelta {
                    run_id: run_id.to_owned(),
                    delta: text.to_owned(),
                });
            }
        }
        "reasoning" => {
            if let Some(text) = item.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                sink.emit(AgentEvent::ReasoningDelta {
                    run_id: run_id.to_owned(),
                    delta: text.to_owned(),
                });
            }
        }
        "command_execution" | "file_change" | "mcp_tool_call" => {
            let ok = item.get("status").and_then(Value::as_str) != Some("failed")
                && item.get("exit_code").and_then(Value::as_i64).unwrap_or(0) == 0;
            let preview = item
                .get("aggregated_output")
                .and_then(Value::as_str)
                .map_or_else(String::new, |s| sanitize_single_line(s, 200));
            sink.emit(AgentEvent::ToolCallCompleted {
                run_id: run_id.to_owned(),
                call_id,
                tool_name: item_type.to_owned(),
                ok,
                duration_ms: 0,
                output_summary: preview,
            });
        }
        _ => {}
    }
}
