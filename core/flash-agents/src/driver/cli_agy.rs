//! External BYOS Agy CLI (`agy --print --output-format stream-json`) execution driver.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

use flash_ai::{AiProviderKind, resolve_cli_binary};
use flash_plugin_host::program::RunStop;
use serde_json::Value;

use crate::AgentError;
use crate::driver::cli_claude::{ClaudeStreamState, parse_claude_stream_line};
use crate::driver::cli_common::{
    CollectedCliState, DEFAULT_CLI_TIMEOUT, ExternalCliOutcome, ExternalCliRequest,
    finalize_cli_run, is_valid_cli_token, run_streaming_cli, sanitize_single_line,
    validate_cli_token,
};
use crate::model::{AgentEvent, ApprovalPolicy, RunStatus};
use crate::policy::effective_policy;
use crate::runtime::AgentEventSink;
use crate::sparks_types::InteractionMode;

/// BYOS driver invoking the user's installed `agy` CLI binary in structured `stream-json` mode.
pub struct AgyCliDriver;

impl AgyCliDriver {
    /// Builds CLI argv for one Agy CLI turn (prompt is always sent over stdin).
    #[must_use]
    pub fn build_args(req: &ExternalCliRequest) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "--print".into(),
            "--output-format".into(),
            "stream-json".into(),
        ];
        let eff = if req.interaction_mode == InteractionMode::Plan {
            ApprovalPolicy::ReadOnly
        } else {
            effective_policy(req.policy, req.is_automation)
        };
        match eff {
            ApprovalPolicy::ReadOnly => {
                args.push("--mode".into());
                args.push("plan".into());
                args.push("--sandbox".into());
            }
            ApprovalPolicy::AskOnWrite => {
                args.push("--mode".into());
                args.push("default".into());
            }
            ApprovalPolicy::WorkspaceAuto => {
                args.push("--mode".into());
                args.push("accept-edits".into());
            }
            ApprovalPolicy::FullAccess => {
                args.push("--mode".into());
                args.push("auto".into());
            }
        }
        args.push("--effort".into());
        args.push(req.reasoning_effort.as_str().into());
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
        for extra in &req.extra_args {
            args.push(extra.into());
        }
        args
    }

    /// Executes one turn against `agy` CLI, streaming unified [`AgentEvent`]s into `sink`.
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
            None => resolve_cli_binary(AiProviderKind::AgyCli).ok_or_else(|| {
                AgentError::InvalidInput("agy CLI binary was not found in PATH".to_owned())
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
                parse_agy_stream_line(line, &req.run_id, sink, &mut state);
                state.stream_error.is_none()
            },
        )?;

        Ok(finalize_cli_run(
            "agy CLI",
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

/// Parses one NDJSON line from `agy`, accepting both Claude-compatible `stream-json` frames and
/// generic `{type: "text" | "reasoning" | "delta"}` frames.
pub(crate) fn parse_agy_stream_line(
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
        .or_else(|| v.get("conversation_id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| is_valid_cli_token(s))
    {
        state.session_id = Some(sid.to_owned());
    }

    match v.get("type").and_then(Value::as_str) {
        Some("text" | "text_delta" | "delta") => {
            if let Some(text) = v
                .get("delta")
                .or_else(|| v.get("text"))
                .and_then(Value::as_str)
                && !text.is_empty()
            {
                state.saw_stream_delta = true;
                state.text.push_str(text);
                sink.emit(AgentEvent::TextDelta {
                    run_id: run_id.to_owned(),
                    delta: text.to_owned(),
                });
            }
        }
        Some("reasoning" | "reasoning_delta" | "thought") => {
            if let Some(delta) = v
                .get("delta")
                .or_else(|| v.get("text"))
                .and_then(Value::as_str)
                && !delta.is_empty()
            {
                sink.emit(AgentEvent::ReasoningDelta {
                    run_id: run_id.to_owned(),
                    delta: delta.to_owned(),
                });
            }
        }
        Some("error") => {
            let msg = v
                .get("message")
                .or_else(|| v.get("error").and_then(|e| e.get("message").or(Some(e))))
                .and_then(Value::as_str)
                .map_or_else(
                    || "agy CLI error".to_owned(),
                    |s| sanitize_single_line(s, 240),
                );
            state.stream_error = Some(msg);
        }
        _ => parse_claude_stream_line(line, run_id, sink, state),
    }
}
