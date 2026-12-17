//! Generic Agent Client Protocol (ACP) stdio driver speaking newline-delimited JSON-RPC 2.0
//! (`initialize`, `session/new`, `session/load`, `session/prompt`, `session/cancel`) with
//! first-class bidirectional `session/request_permission` routed through Flash's [`ApprovalGate`].

use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flash_plugin_host::program::RunStop;
use flash_types::redacted_debug;
use serde_json::{Value, json};

use crate::AgentError;
use crate::driver::cli_common::{
    DEFAULT_CLI_TIMEOUT, ExternalCliOutcome, ExternalCliRequest, MAX_STDIO_LINE_BYTES,
    build_cli_command, emit_post_run_diff, emit_terminal_events, kill_child, read_bounded_line,
    sanitize_single_line,
};
use crate::model::{AgentEvent, ApprovalDecision, ApprovalRisk, RunStatus, ToolSource};
use crate::policy::{CommandGuard, PolicyDecision, evaluate_tool_policy};
use crate::runtime::{AgentEventSink, ApprovalGate, allocate_id};

/// Launch configuration for a generic ACP stdio agent server.
#[derive(Clone)]
pub struct AcpServerConfig {
    /// Executable path (redacted in `Debug`).
    pub command: PathBuf,
    /// Fixed server launch arguments (e.g. `["--acp"]`).
    pub args: Vec<String>,
}

redacted_debug!(AcpServerConfig { args ; command });

/// Generic bidirectional JSON-RPC 2.0 Agent Client Protocol (ACP) driver over stdio.
pub struct AcpStdioDriver;

struct AcpSessionState {
    text: String,
    session_id: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
    next_rpc_id: u64,
}

impl AcpSessionState {
    fn new(resume: Option<String>) -> Self {
        Self {
            text: String::new(),
            session_id: resume,
            input_tokens: 0,
            output_tokens: 0,
            next_rpc_id: 1,
        }
    }

    fn alloc_rpc_id(&mut self) -> u64 {
        let id = self.next_rpc_id;
        self.next_rpc_id = self.next_rpc_id.saturating_add(1);
        id
    }
}

impl AcpStdioDriver {
    /// Executes one full ACP turn (`initialize` -> `session/new` or `session/load` ->
    /// `session/prompt`), handling live `session/update` notifications and bidirectional
    /// `session/request_permission` requests via `approval_gate`.
    pub fn run(
        server: &AcpServerConfig,
        req: &ExternalCliRequest,
        stop: &RunStop,
        approval_gate: &ApprovalGate,
        sink: &dyn AgentEventSink,
    ) -> Result<ExternalCliOutcome, AgentError> {
        let started_at = Instant::now();
        sink.emit(AgentEvent::StatusChanged {
            run_id: req.run_id.clone(),
            thread_id: req.thread_id.clone(),
            status: RunStatus::Running,
            detail: None,
        });

        let os_args: Vec<OsString> = server.args.iter().map(OsString::from).collect();
        let mut child = build_cli_command(&server.command, &os_args, &req.worktree_root)
            .spawn()
            .map_err(|source| AgentError::Io {
                context: "spawning ACP stdio server",
                source,
            })?;

        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AgentError::InvalidInput(
                "ACP server stdin unavailable".to_owned(),
            ));
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AgentError::InvalidInput(
                "ACP server stdout unavailable".to_owned(),
            ));
        };
        let stderr_handle = spawn_stderr_drain(child.stderr.take());

        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(Some(child)));
        let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let timed_out_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let timeout = req.timeout.unwrap_or(DEFAULT_CLI_TIMEOUT);
        let deadline = Instant::now() + timeout;

        let mut state = AcpSessionState::new(req.resume_session_id.clone());
        let mut reader = BufReader::new(stdout);
        let mut run_error: Option<String> = None;

        thread::scope(|s| {
            let wd_child = Arc::clone(&child_slot);
            let wd_done = Arc::clone(&done_flag);
            let wd_timeout = Arc::clone(&timed_out_flag);
            let stop_flag = stop.cancel_flag();
            let wd = s.spawn(move || {
                while !wd_done.load(std::sync::atomic::Ordering::Acquire) {
                    if stop_flag.load(std::sync::atomic::Ordering::Acquire) {
                        kill_child(&wd_child);
                        return;
                    }
                    if Instant::now() >= deadline {
                        wd_timeout.store(true, std::sync::atomic::Ordering::Release);
                        kill_child(&wd_child);
                        return;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            });

            if let Err(err) = run_acp_protocol(
                &mut stdin,
                &mut reader,
                req,
                stop,
                approval_gate,
                sink,
                &mut state,
            ) {
                run_error = Some(err);
            }

            send_cancel_if_stopped(&mut stdin, stop, &state);
            drop(stdin);
            done_flag.store(true, std::sync::atomic::Ordering::Release);
            let _ = wd.join();
            kill_child(&child_slot);
            if let Some(mut c) = child_slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                let _ = c.wait();
            }
        });

        let stderr_tail = stderr_handle.join().unwrap_or_default();
        Ok(finalize_acp_run(
            req,
            stop,
            sink,
            started_at,
            timed_out_flag.load(std::sync::atomic::Ordering::Acquire),
            run_error,
            &stderr_tail,
            state,
        ))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper mapping ACP run outcome to ExternalCliOutcome"
)]
fn finalize_acp_run(
    req: &ExternalCliRequest,
    stop: &RunStop,
    sink: &dyn AgentEventSink,
    started_at: Instant,
    timed_out: bool,
    run_error: Option<String>,
    stderr_tail: &str,
    state: AcpSessionState,
) -> ExternalCliOutcome {
    if stop.is_stopped() {
        emit_terminal_events(req, sink, started_at, RunStatus::Cancelled, None, None);
        return ExternalCliOutcome {
            status: RunStatus::Cancelled,
            final_text: state.text,
            session_id: state.session_id,
            input_tokens: state.input_tokens,
            output_tokens: state.output_tokens,
            error_message: None,
        };
    }
    if timed_out {
        let msg = "ACP server timed out".to_owned();
        emit_terminal_events(
            req,
            sink,
            started_at,
            RunStatus::Failed,
            Some("timeout"),
            Some(&msg),
        );
        return ExternalCliOutcome {
            status: RunStatus::Failed,
            final_text: state.text,
            session_id: state.session_id,
            input_tokens: state.input_tokens,
            output_tokens: state.output_tokens,
            error_message: Some(msg),
        };
    }
    if let Some(err) = run_error {
        let msg = if stderr_tail.is_empty() {
            err
        } else {
            format!("{err} ({stderr_tail})")
        };
        emit_terminal_events(
            req,
            sink,
            started_at,
            RunStatus::Failed,
            Some("acp_error"),
            Some(&msg),
        );
        return ExternalCliOutcome {
            status: RunStatus::Failed,
            final_text: state.text,
            session_id: state.session_id,
            input_tokens: state.input_tokens,
            output_tokens: state.output_tokens,
            error_message: Some(msg),
        };
    }

    emit_post_run_diff(req, stop, sink);
    emit_terminal_events(req, sink, started_at, RunStatus::Completed, None, None);
    ExternalCliOutcome {
        status: RunStatus::Completed,
        final_text: state.text,
        session_id: state.session_id,
        input_tokens: state.input_tokens,
        output_tokens: state.output_tokens,
        error_message: None,
    }
}

fn establish_acp_session<W: Write, R: std::io::BufRead>(
    stdin: &mut W,
    reader: &mut R,
    req: &ExternalCliRequest,
    stop: &RunStop,
    approval_gate: &ApprovalGate,
    sink: &dyn AgentEventSink,
    state: &mut AcpSessionState,
) -> Result<String, String> {
    let cwd_str = req.worktree_root.to_string_lossy().into_owned();
    let sess_rpc_id = state.alloc_rpc_id();
    if let Some(existing_sid) = state
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    {
        write_json_line(
            stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": sess_rpc_id,
                "method": "session/load",
                "params": {
                    "sessionId": existing_sid,
                    "cwd": cwd_str,
                    "mcpServers": []
                }
            }),
        )?;
        let _ = await_rpc_response(
            stdin,
            reader,
            sess_rpc_id,
            req,
            stop,
            approval_gate,
            sink,
            state,
        )?;
        return Ok(existing_sid);
    }

    write_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": sess_rpc_id,
            "method": "session/new",
            "params": {
                "cwd": cwd_str,
                "mcpServers": []
            }
        }),
    )?;
    let res = await_rpc_response(
        stdin,
        reader,
        sess_rpc_id,
        req,
        stop,
        approval_gate,
        sink,
        state,
    )?;
    let sid = res
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "ACP session/new response missing sessionId".to_owned())?
        .to_owned();
    state.session_id = Some(sid.clone());
    Ok(sid)
}

fn run_acp_protocol<W: Write, R: std::io::BufRead>(
    stdin: &mut W,
    reader: &mut R,
    req: &ExternalCliRequest,
    stop: &RunStop,
    approval_gate: &ApprovalGate,
    sink: &dyn AgentEventSink,
    state: &mut AcpSessionState,
) -> Result<(), String> {
    // 1. initialize
    let init_id = state.alloc_rpc_id();
    write_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientInfo": { "name": "flash-sparks", "version": env!("CARGO_PKG_VERSION") },
                "clientCapabilities": {}
            }
        }),
    )?;
    let _ = await_rpc_response(
        stdin,
        reader,
        init_id,
        req,
        stop,
        approval_gate,
        sink,
        state,
    )?;

    // 2. session/load or session/new
    let session_id = establish_acp_session(stdin, reader, req, stop, approval_gate, sink, state)?;

    // 3. session/prompt
    let prompt_rpc_id = state.alloc_rpc_id();
    write_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": req.prompt }]
            }
        }),
    )?;
    let prompt_res = await_rpc_response(
        stdin,
        reader,
        prompt_rpc_id,
        req,
        stop,
        approval_gate,
        sink,
        state,
    )?;
    if let Some(usage) = prompt_res.get("usage") {
        let input_tokens = usage
            .get("inputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output_tokens = usage
            .get("outputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        state.input_tokens = state.input_tokens.saturating_add(input_tokens);
        state.output_tokens = state.output_tokens.saturating_add(output_tokens);
        if input_tokens > 0 || output_tokens > 0 {
            sink.emit(AgentEvent::UsageReported {
                run_id: req.run_id.clone(),
                input_tokens,
                output_tokens,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                estimated_cost_usd_micros: None,
            });
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "bidirectional JSON-RPC 2.0 loop dispatching notifications and permission requests"
)]
fn await_rpc_response<W: Write, R: std::io::BufRead>(
    stdin: &mut W,
    reader: &mut R,
    expected_id: u64,
    req: &ExternalCliRequest,
    stop: &RunStop,
    approval_gate: &ApprovalGate,
    sink: &dyn AgentEventSink,
    state: &mut AcpSessionState,
) -> Result<Value, String> {
    let mut buf = Vec::new();
    loop {
        if stop.is_stopped() {
            return Err("cancelled".to_owned());
        }
        buf.clear();
        let read_n = read_bounded_line(reader, &mut buf, MAX_STDIO_LINE_BYTES)
            .map_err(|e| format!("reading ACP stdout: {e}"))?;
        if read_n == 0 {
            return Err("ACP server closed stdout unexpectedly".to_owned());
        }
        let line = String::from_utf8_lossy(&buf);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        // Incoming server-to-client RPC request (has both `id` and `method`).
        if let Some(method) = msg.get("method").and_then(Value::as_str) {
            if let Some(rpc_id) = msg.get("id") {
                handle_server_request(
                    stdin,
                    rpc_id,
                    method,
                    msg.get("params"),
                    req,
                    stop,
                    approval_gate,
                    sink,
                )?;
            } else {
                handle_server_notification(method, msg.get("params"), &req.run_id, sink, state);
            }
            continue;
        }

        // Response to one of our outgoing requests.
        if msg.get("id").and_then(Value::as_u64) == Some(expected_id) {
            if let Some(err) = msg.get("error") {
                let err_msg = err.get("message").and_then(Value::as_str).map_or_else(
                    || "ACP RPC error".to_owned(),
                    |s| sanitize_single_line(s, 240),
                );
                return Err(err_msg);
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

fn handle_server_notification(
    method: &str,
    params: Option<&Value>,
    run_id: &str,
    sink: &dyn AgentEventSink,
    state: &mut AcpSessionState,
) {
    if method != "session/update" {
        return;
    }
    let Some(update) = params.and_then(|p| p.get("update").or(Some(p))) else {
        return;
    };
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "agent_message_chunk" => {
            if let Some(text) = extract_acp_text(update) {
                state.text.push_str(&text);
                sink.emit(AgentEvent::TextDelta {
                    run_id: run_id.to_owned(),
                    delta: text,
                });
            }
        }
        "agent_thought_chunk" => {
            if let Some(text) = extract_acp_text(update) {
                sink.emit(AgentEvent::ReasoningDelta {
                    run_id: run_id.to_owned(),
                    delta: text,
                });
            }
        }
        "tool_call" => {
            let call_id = update
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("acp_tool")
                .to_owned();
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("acp_tool")
                .to_owned();
            sink.emit(AgentEvent::ToolCallStarted {
                run_id: run_id.to_owned(),
                call_id,
                tool_name: title.clone(),
                source: ToolSource::CliDriver,
                risk: ApprovalRisk::ShellExec,
                summary: sanitize_single_line(&title, 120),
            });
        }
        "tool_call_update" => {
            let status = update.get("status").and_then(Value::as_str).unwrap_or("");
            if matches!(status, "completed" | "failed") {
                let call_id = update
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .unwrap_or("acp_tool")
                    .to_owned();
                let title = update
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("acp_tool")
                    .to_owned();
                sink.emit(AgentEvent::ToolCallCompleted {
                    run_id: run_id.to_owned(),
                    call_id,
                    tool_name: title,
                    ok: status == "completed",
                    duration_ms: 0,
                    output_summary: status.to_owned(),
                });
            }
        }
        _ => {}
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "handles bidirectional ACP permission requests through policy and ApprovalGate"
)]
fn handle_server_request<W: Write>(
    stdin: &mut W,
    rpc_id: &Value,
    method: &str,
    params: Option<&Value>,
    req: &ExternalCliRequest,
    stop: &RunStop,
    approval_gate: &ApprovalGate,
    sink: &dyn AgentEventSink,
) -> Result<(), String> {
    if method != "session/request_permission" {
        return write_json_line(
            stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "error": { "code": -32601, "message": "method not supported" }
            }),
        );
    }

    let tool_call = params.and_then(|p| p.get("toolCall"));
    let call_id = tool_call
        .and_then(|tc| tc.get("toolCallId"))
        .and_then(Value::as_str)
        .unwrap_or("acp_perm")
        .to_owned();
    let title = tool_call
        .and_then(|tc| tc.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("ACP tool action")
        .to_owned();
    let kind_str = tool_call
        .and_then(|tc| tc.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("execute");

    let risk = classify_acp_permission_risk(kind_str, tool_call);
    let options = params
        .and_then(|p| p.get("options"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let decision = match evaluate_tool_policy(req.policy, risk, req.is_automation) {
        PolicyDecision::Allow => ApprovalDecision::AllowOnce,
        PolicyDecision::Deny { .. } => ApprovalDecision::Deny,
        PolicyDecision::RequireApproval { can_allow_thread } => {
            if approval_gate.is_allowed_for_thread(ToolSource::CliDriver, &title, risk) {
                ApprovalDecision::AllowOnce
            } else {
                let approval_id = allocate_id("apr");
                sink.emit(AgentEvent::StatusChanged {
                    run_id: req.run_id.clone(),
                    thread_id: req.thread_id.clone(),
                    status: RunStatus::WaitingApproval,
                    detail: None,
                });
                sink.emit(AgentEvent::ApprovalRequested {
                    run_id: req.run_id.clone(),
                    approval_id: approval_id.clone(),
                    call_id,
                    tool_name: title.clone(),
                    source: ToolSource::CliDriver,
                    risk,
                    summary: sanitize_single_line(&title, 120),
                    can_allow_thread,
                });
                let dec = approval_gate.wait_for_decision(
                    &approval_id,
                    ToolSource::CliDriver,
                    &title,
                    risk,
                    stop,
                );
                sink.emit(AgentEvent::ApprovalResolved {
                    run_id: req.run_id.clone(),
                    approval_id,
                    decision: dec,
                });
                if matches!(
                    dec,
                    ApprovalDecision::AllowOnce | ApprovalDecision::AllowThread
                ) {
                    sink.emit(AgentEvent::StatusChanged {
                        run_id: req.run_id.clone(),
                        thread_id: req.thread_id.clone(),
                        status: RunStatus::Running,
                        detail: None,
                    });
                }
                dec
            }
        }
    };

    let outcome_json = map_decision_to_acp_outcome(decision, &options);
    write_json_line(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "result": { "outcome": outcome_json }
        }),
    )
}

fn classify_acp_permission_risk(kind: &str, tool_call: Option<&Value>) -> ApprovalRisk {
    if let Some(cmd) = tool_call
        .and_then(|tc| tc.get("rawInput"))
        .and_then(|raw| raw.get("command"))
        .and_then(Value::as_str)
    {
        return CommandGuard::risk_for_command(cmd);
    }
    match kind {
        "read" | "search" => ApprovalRisk::Read,
        "edit" | "write" => ApprovalRisk::WorkspaceWrite,
        "delete" => ApprovalRisk::Destructive,
        _ => ApprovalRisk::ShellExec,
    }
}

fn map_decision_to_acp_outcome(decision: ApprovalDecision, options: &[Value]) -> Value {
    let find_option = |kinds: &[&str]| -> Option<String> {
        for wanted in kinds {
            for opt in options {
                if opt.get("kind").and_then(Value::as_str) == Some(*wanted)
                    && let Some(id) = opt.get("optionId").and_then(Value::as_str)
                {
                    return Some(id.to_owned());
                }
            }
        }
        None
    };

    match decision {
        ApprovalDecision::AllowOnce => {
            let opt_id = find_option(&["allow_once", "allow_always"])
                .unwrap_or_else(|| "allow_once".to_owned());
            json!({ "outcome": "selected", "optionId": opt_id })
        }
        ApprovalDecision::AllowThread => {
            let opt_id = find_option(&["allow_always", "allow_once"])
                .unwrap_or_else(|| "allow_always".to_owned());
            json!({ "outcome": "selected", "optionId": opt_id })
        }
        ApprovalDecision::Deny => {
            if let Some(opt_id) = find_option(&["reject_once", "reject_always"]) {
                json!({ "outcome": "selected", "optionId": opt_id })
            } else {
                json!({ "outcome": "cancelled" })
            }
        }
        ApprovalDecision::Pending | ApprovalDecision::Cancelled => {
            json!({ "outcome": "cancelled" })
        }
    }
}

fn extract_acp_text(update: &Value) -> Option<String> {
    update
        .get("content")
        .and_then(|c| c.get("text").or(Some(c)))
        .or_else(|| update.get("text"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn send_cancel_if_stopped<W: Write>(stdin: &mut W, stop: &RunStop, state: &AcpSessionState) {
    if stop.is_stopped()
        && let Some(sid) = state.session_id.as_deref()
    {
        let _ = write_json_line(
            stdin,
            &json!({
                "jsonrpc": "2.0",
                "method": "session/cancel",
                "params": { "sessionId": sid }
            }),
        );
    }
}

fn spawn_stderr_drain(
    stderr_pipe: Option<std::process::ChildStderr>,
) -> thread::JoinHandle<String> {
    thread::spawn(move || -> String {
        let Some(stderr) = stderr_pipe else {
            return String::new();
        };
        let mut buf = Vec::new();
        let _ = stderr.take(32 * 1024).read_to_end(&mut buf);
        sanitize_single_line(&String::from_utf8_lossy(&buf), 240)
    })
}

fn write_json_line<W: Write>(writer: &mut W, payload: &Value) -> Result<(), String> {
    let serialized = serde_json::to_string(payload).map_err(|e| format!("serializing RPC: {e}"))?;
    writer
        .write_all(serialized.as_bytes())
        .and_then(|()| writer.write_all(b"\n"))
        .and_then(|()| writer.flush())
        .map_err(|e| format!("writing ACP stdin: {e}"))
}
