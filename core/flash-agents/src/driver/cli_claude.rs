//! External BYOS Claude CLI (`claude -p --output-format stream-json`) execution driver.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

use flash_ai::{AiProviderKind, resolve_cli_binary};
use flash_plugin_host::program::RunStop;
use serde_json::Value;

use crate::AgentError;
use crate::driver::cli_common::{
    CollectedCliState, DEFAULT_CLI_TIMEOUT, ExternalCliOutcome, ExternalCliRequest,
    TempMcpConfigFile, build_claude_mcp_json, finalize_cli_run, is_valid_cli_token,
    run_streaming_cli, sanitize_single_line, validate_cli_token,
};
use crate::model::{AgentEvent, ApprovalPolicy, ApprovalRisk, RunStatus, ToolSource};
use crate::policy::effective_policy;
use crate::runtime::AgentEventSink;
use crate::sparks_types::InteractionMode;

/// BYOS driver invoking the user's installed `claude` CLI binary in structured `stream-json` mode.
pub struct ClaudeCliDriver;

#[derive(Default)]
pub(crate) struct ClaudeStreamState {
    pub(crate) session_id: Option<String>,
    pub(crate) text: String,
    pub(crate) saw_stream_delta: bool,
    pub(crate) seen_tool_calls: HashSet<String>,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) stream_error: Option<String>,
}

impl ClaudeCliDriver {
    /// Builds CLI argv for one Claude CLI run (prompt is always sent over stdin, never argv).
    #[must_use]
    pub fn build_args(
        req: &ExternalCliRequest,
        mcp_config_path: Option<&std::path::Path>,
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "-p".into(),
            "--output-format".into(),
            "stream-json".into(),
            "--verbose".into(),
            "--include-partial-messages".into(),
        ];

        let eff = if req.interaction_mode == InteractionMode::Plan {
            ApprovalPolicy::ReadOnly
        } else {
            effective_policy(req.policy, req.is_automation)
        };
        let perm_mode = match eff {
            ApprovalPolicy::ReadOnly => "plan",
            ApprovalPolicy::AskOnWrite => "default",
            ApprovalPolicy::WorkspaceAuto => "acceptEdits",
            ApprovalPolicy::FullAccess => "bypassPermissions",
        };
        args.push("--permission-mode".into());
        args.push(perm_mode.into());
        args.push("--effort".into());
        args.push(req.reasoning_effort.claude_flag().into());

        let model = req.model.trim();
        if !model.is_empty() && !model.eq_ignore_ascii_case("default") && is_valid_cli_token(model)
        {
            args.push(format!("--model={model}").into());
        }
        if let Some(session_id) = req
            .resume_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| is_valid_cli_token(s))
        {
            args.push(format!("--resume={session_id}").into());
        }
        if let Some(mcp_path) = mcp_config_path {
            args.push("--mcp-config".into());
            args.push(mcp_path.as_os_str().to_os_string());
        }
        for extra in &req.extra_args {
            args.push(extra.into());
        }
        args
    }

    /// Executes one turn against `claude` CLI, streaming unified [`AgentEvent`]s into `sink`.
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
            None => resolve_cli_binary(AiProviderKind::ClaudeCli).ok_or_else(|| {
                AgentError::InvalidInput("claude CLI binary was not found in PATH".to_owned())
            })?,
        };
        let generated_mcp = if req.mcp_config_json.is_some() {
            None
        } else {
            build_claude_mcp_json(&req.mcp_servers)
        };
        let mcp_file = req
            .mcp_config_json
            .as_deref()
            .or(generated_mcp.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(TempMcpConfigFile::create)
            .transpose()?;
        let args = Self::build_args(req, mcp_file.as_ref().map(TempMcpConfigFile::path));

        let started_at = Instant::now();
        sink.emit(AgentEvent::StatusChanged {
            run_id: req.run_id.clone(),
            thread_id: req.thread_id.clone(),
            status: RunStatus::Running,
            detail: None,
        });

        let (_att_dir, prompt_text) =
            crate::driver::cli_common::prepare_cli_prompt_and_attachments(
                &req.prompt,
                &req.attachments,
            )?;
        let mut state = ClaudeStreamState::default();
        let report = run_streaming_cli(
            &bin,
            &args,
            &req.worktree_root,
            &prompt_text,
            req.timeout.unwrap_or(DEFAULT_CLI_TIMEOUT),
            stop,
            |line| {
                parse_claude_stream_line(line, &req.run_id, sink, &mut state);
                state.stream_error.is_none()
            },
        )?;

        Ok(finalize_cli_run(
            "claude CLI",
            req,
            stop,
            sink,
            started_at,
            report,
            CollectedCliState {
                text: state.text,
                session_id: state.session_id,
                input_tokens: state.input_tokens,
                output_tokens: state.output_tokens,
                stream_error: state.stream_error,
            },
        ))
    }
}

/// Parses one NDJSON line emitted by `claude -p --output-format stream-json`.
pub(crate) fn parse_claude_stream_line(
    line: &str,
    run_id: &str,
    sink: &dyn AgentEventSink,
    state: &mut ClaudeStreamState,
) {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return;
    };
    if let Some(sid) = v
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_cli_token(s))
    {
        state.session_id = Some(sid.to_owned());
    }

    match v.get("type").and_then(Value::as_str) {
        Some("stream_event") => {
            if let Some(ev) = v.get("event") {
                handle_claude_stream_event(ev, run_id, sink, state);
            }
        }
        Some("assistant") => {
            if let Some(content) = v
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_array)
            {
                for block in content {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") if !state.saw_stream_delta => {
                            if let Some(text) = block.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                state.text.push_str(text);
                                sink.emit(AgentEvent::TextDelta {
                                    run_id: run_id.to_owned(),
                                    delta: text.to_owned(),
                                });
                            }
                        }
                        Some("tool_use") => {
                            let call_id = block
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("cli_tool")
                                .to_owned();
                            if state.seen_tool_calls.insert(call_id.clone()) {
                                let name = block
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("tool")
                                    .to_owned();
                                sink.emit(AgentEvent::ToolCallStarted {
                                    run_id: run_id.to_owned(),
                                    call_id,
                                    tool_name: name.clone(),
                                    source: ToolSource::CliDriver,
                                    risk: ApprovalRisk::ShellExec,
                                    summary: name,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Some("result") => handle_claude_result(&v, run_id, sink, state),
        Some("error") => {
            let msg = v
                .get("error")
                .and_then(|e| e.get("message").or(Some(e)))
                .and_then(Value::as_str)
                .map_or_else(
                    || "claude CLI reported an error".to_owned(),
                    |s| sanitize_single_line(s, 240),
                );
            state.stream_error = Some(msg);
        }
        _ => {}
    }
}

fn handle_claude_stream_event(
    ev: &Value,
    run_id: &str,
    sink: &dyn AgentEventSink,
    state: &mut ClaudeStreamState,
) {
    match ev.get("type").and_then(Value::as_str) {
        Some("content_block_delta") => {
            if let Some(delta) = ev.get("delta") {
                if let Some(text) = delta.get("text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    state.saw_stream_delta = true;
                    state.text.push_str(text);
                    sink.emit(AgentEvent::TextDelta {
                        run_id: run_id.to_owned(),
                        delta: text.to_owned(),
                    });
                }
                if let Some(thinking) = delta.get("thinking").and_then(Value::as_str)
                    && !thinking.is_empty()
                {
                    sink.emit(AgentEvent::ReasoningDelta {
                        run_id: run_id.to_owned(),
                        delta: thinking.to_owned(),
                    });
                }
            }
        }
        Some("content_block_start") => {
            if let Some(cb) = ev.get("content_block")
                && cb.get("type").and_then(Value::as_str) == Some("tool_use")
            {
                let call_id = cb
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("cli_tool")
                    .to_owned();
                if state.seen_tool_calls.insert(call_id.clone()) {
                    let name = cb
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_owned();
                    sink.emit(AgentEvent::ToolCallStarted {
                        run_id: run_id.to_owned(),
                        call_id,
                        tool_name: name.clone(),
                        source: ToolSource::CliDriver,
                        risk: ApprovalRisk::ShellExec,
                        summary: name,
                    });
                }
            }
        }
        _ => {}
    }
}

fn handle_claude_result(
    v: &Value,
    run_id: &str,
    sink: &dyn AgentEventSink,
    state: &mut ClaudeStreamState,
) {
    if v.get("is_error").and_then(Value::as_bool) == Some(true) {
        let msg = v.get("result").and_then(Value::as_str).map_or_else(
            || "claude CLI returned an error result".to_owned(),
            |s| sanitize_single_line(s, 240),
        );
        state.stream_error = Some(msg);
        return;
    }
    if state.text.is_empty()
        && let Some(result_text) = v.get("result").and_then(Value::as_str)
        && !result_text.is_empty()
    {
        state.text.push_str(result_text);
        sink.emit(AgentEvent::TextDelta {
            run_id: run_id.to_owned(),
            delta: result_text.to_owned(),
        });
    }
    if let Some(usage) = v.get("usage") {
        let input_tokens = usage
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output_tokens = usage
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_read_tokens = usage
            .get("cache_read_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_write_tokens = usage
            .get("cache_creation_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "non-negative USD cost scaled to micro-USD integer"
        )]
        let estimated_cost_usd_micros = v
            .get("total_cost_usd")
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && *c >= 0.0)
            .map(|c| (c * 1_000_000.0).round() as u64);

        state.input_tokens = state.input_tokens.saturating_add(input_tokens);
        state.output_tokens = state.output_tokens.saturating_add(output_tokens);
        if input_tokens > 0 || output_tokens > 0 || estimated_cost_usd_micros.is_some() {
            sink.emit(AgentEvent::UsageReported {
                run_id: run_id.to_owned(),
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_write_tokens,
                estimated_cost_usd_micros,
            });
        }
    }
}
