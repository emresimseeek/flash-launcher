use std::path::PathBuf;
#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::thread;
use std::time::Duration;

use flash_plugin_host::program::RunStop;

#[cfg(unix)]
use crate::driver::acp::{AcpServerConfig, AcpStdioDriver};
use crate::driver::cli_agy::{AgyCliDriver, parse_agy_stream_line};
use crate::driver::cli_claude::{ClaudeCliDriver, ClaudeStreamState, parse_claude_stream_line};
use crate::driver::cli_codex::{CodexCliDriver, CodexStreamState, parse_codex_jsonl_line};
use crate::driver::cli_common::ExternalCliRequest;
#[cfg(unix)]
use crate::model::RunStatus;
use crate::model::{AgentEvent, ApprovalDecision, ApprovalPolicy, ApprovalRisk};
#[cfg(unix)]
use crate::runtime::ApprovalGate;
use crate::runtime::VecEventSink;
use crate::sparks_types::{InteractionMode, ReasoningEffort};

fn sample_cli_request(worktree: PathBuf) -> ExternalCliRequest {
    ExternalCliRequest {
        run_id: "run-cli-1".to_owned(),
        thread_id: "th-cli-1".to_owned(),
        worktree_root: worktree,
        prompt: "Inspect repo and summarize.".to_owned(),
        attachments: Vec::new(),
        model: "sonnet".to_owned(),
        resume_session_id: None,
        policy: ApprovalPolicy::WorkspaceAuto,
        interaction_mode: InteractionMode::Default,
        reasoning_effort: ReasoningEffort::Medium,
        is_automation: false,
        base_commit: None,
        binary_override: None,
        extra_args: Vec::new(),
        mcp_config_json: None,
        mcp_servers: Vec::new(),
        timeout: Some(Duration::from_secs(10)),
    }
}

#[test]
fn cli_argv_builders_enforce_policies_and_automation_ceiling() {
    let mut req = sample_cli_request(PathBuf::from("/tmp/wt"));

    // Claude CLI: WorkspaceAuto -> acceptEdits, automation FullAccess clamped to acceptEdits
    let claude_args: Vec<String> = ClaudeCliDriver::build_args(&req, None)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(claude_args.contains(&"stream-json".to_owned()));
    assert!(claude_args.contains(&"acceptEdits".to_owned()));
    assert!(claude_args.contains(&"--model=sonnet".to_owned()));
    assert!(!claude_args.iter().any(|a| a.contains("Inspect repo")));

    req.policy = ApprovalPolicy::FullAccess;
    req.is_automation = true;
    let claude_auto: Vec<String> = ClaudeCliDriver::build_args(&req, None)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(!claude_auto.contains(&"bypassPermissions".to_owned()));
    assert!(claude_auto.contains(&"acceptEdits".to_owned()));

    // Codex CLI: automation FullAccess clamped to workspace-write; resume uses `exec resume`
    let codex_auto: Vec<String> = CodexCliDriver::build_args(&req)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert_eq!(codex_auto[0], "exec");
    assert!(codex_auto.contains(&"workspace-write".to_owned()));
    assert!(!codex_auto.contains(&"danger-full-access".to_owned()));
    assert_eq!(codex_auto.last().map(String::as_str), Some("-"));

    req.resume_session_id = Some("thr_abc123".to_owned());
    let codex_resume: Vec<String> = CodexCliDriver::build_args(&req)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert_eq!(&codex_resume[..2], &["exec", "resume"]);
    assert!(codex_resume.contains(&"sandbox_mode=\"workspace-write\"".to_owned()));
    assert!(codex_resume.contains(&"--".to_owned()));
    assert!(codex_resume.contains(&"thr_abc123".to_owned()));

    // Agy CLI: includes `--print`, `--output-format stream-json`, `--mode`, `--resume=...`
    let agy_args: Vec<String> = AgyCliDriver::build_args(&req)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(agy_args.contains(&"--print".to_owned()));
    assert!(agy_args.contains(&"accept-edits".to_owned()));
    assert!(agy_args.contains(&"--resume=thr_abc123".to_owned()));

    // Agy ReadOnly includes `--mode plan --sandbox`
    req.policy = ApprovalPolicy::ReadOnly;
    let agy_ro: Vec<String> = AgyCliDriver::build_args(&req)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(agy_ro.contains(&"plan".to_owned()));
    assert!(agy_ro.contains(&"--sandbox".to_owned()));
}

#[test]
fn claude_codex_and_agy_parsers_decode_structured_ndjson_streams() {
    // 1. Claude stream-json
    let sink = VecEventSink::new();
    let mut cstate = ClaudeStreamState::default();
    for line in [
        r#"{"type":"system","subtype":"init","session_id":"claude-sess-42"}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"planning"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"tu_1","name":"Bash"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"All checks pass."}}}"#,
        r#"{"type":"result","is_error":false,"session_id":"claude-sess-42","result":"All checks pass.","total_cost_usd":0.012,"usage":{"input_tokens":120,"output_tokens":45,"cache_read_input_tokens":30}}"#,
    ] {
        parse_claude_stream_line(line, "r1", &sink, &mut cstate);
    }
    assert_eq!(cstate.session_id.as_deref(), Some("claude-sess-42"));
    assert_eq!(cstate.text, "All checks pass.");
    assert_eq!(cstate.input_tokens, 120);
    assert_eq!(cstate.output_tokens, 45);
    assert!(cstate.stream_error.is_none());
    let cevents = sink.snapshot();
    assert!(
        cevents
            .iter()
            .any(|e| matches!(e, AgentEvent::ReasoningDelta { .. }))
    );
    assert!(
        cevents
            .iter()
            .any(|e| matches!(e, AgentEvent::ToolCallStarted { .. }))
    );
    assert!(cevents.iter().any(|e| matches!(
        e,
        AgentEvent::UsageReported {
            estimated_cost_usd_micros: Some(12_000),
            ..
        }
    )));

    // 2. Codex JSONL
    let sink2 = VecEventSink::new();
    let mut xstate = CodexStreamState::default();
    for line in [
        r#"{"type":"thread.started","thread_id":"codex-th-9"}"#,
        r#"{"type":"item.started","item":{"id":"cmd_1","type":"command_execution","command":"cargo test"}}"#,
        r#"{"type":"item.completed","item":{"id":"cmd_1","type":"command_execution","status":"completed","exit_code":0,"aggregated_output":"ok"}}"#,
        r#"{"type":"item.completed","item":{"id":"msg_1","type":"agent_message","text":"Tests green."}}"#,
        r#"{"type":"turn.completed","usage":{"input_tokens":200,"cached_input_tokens":50,"output_tokens":30}}"#,
    ] {
        parse_codex_jsonl_line(line, "r2", &sink2, &mut xstate);
    }
    assert_eq!(xstate.thread_id.as_deref(), Some("codex-th-9"));
    assert_eq!(xstate.text, "Tests green.");
    assert_eq!(xstate.input_tokens, 200);
    assert_eq!(xstate.output_tokens, 30);

    // 3. Agy generic NDJSON
    let sink3 = VecEventSink::new();
    let mut astate = ClaudeStreamState::default();
    for line in [
        r#"{"type":"reasoning_delta","conversation_id":"agy-7","delta":"checking"}"#,
        r#"{"type":"text_delta","delta":"Done!"}"#,
    ] {
        parse_agy_stream_line(line, "r3", &sink3, &mut astate);
    }
    assert_eq!(astate.session_id.as_deref(), Some("agy-7"));
    assert_eq!(astate.text, "Done!");
}

#[cfg(unix)]
fn write_executable_script(path: &std::path::Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, body).unwrap();
    let mut perms = std::fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).unwrap();
}

#[cfg(unix)]
#[test]
fn mock_stdio_subprocesses_verify_claude_codex_agy_and_bidirectional_acp() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "mock-cli-acp");
    let worktree = scratch.path().join("wt");
    std::fs::create_dir_all(&worktree).unwrap();

    // 1. Mock Claude CLI subprocess reading prompt from stdin and emitting stream-json
    let mock_claude = scratch.path().join("mock-claude.sh");
    write_executable_script(
        &mock_claude,
        r#"#!/bin/sh
cat >/dev/null
printf '%s\n' '{"type":"system","subtype":"init","session_id":"cs-1"}'
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Claude ok"}}}'
printf '%s\n' '{"type":"result","is_error":false,"session_id":"cs-1","usage":{"input_tokens":10,"output_tokens":5}}'
"#,
    );
    let mut creq = sample_cli_request(worktree.clone());
    creq.binary_override = Some(mock_claude);
    creq.mcp_config_json = Some(r#"{"mcpServers":{}}"#.to_owned());
    let stop = RunStop::new();
    let csink = VecEventSink::new();
    let cout = ClaudeCliDriver::run(&creq, &stop, &csink).unwrap();
    assert_eq!(cout.status, RunStatus::Completed);
    assert_eq!(cout.session_id.as_deref(), Some("cs-1"));
    assert_eq!(cout.final_text, "Claude ok");

    // 2. Mock Codex CLI subprocess
    let mock_codex = scratch.path().join("mock-codex.sh");
    write_executable_script(
        &mock_codex,
        r#"#!/bin/sh
cat >/dev/null
printf '%s\n' '{"type":"thread.started","thread_id":"cx-9"}'
printf '%s\n' '{"type":"item.completed","item":{"id":"m1","type":"agent_message","text":"Codex ok"}}'
printf '%s\n' '{"type":"turn.completed","usage":{"input_tokens":15,"output_tokens":7}}'
"#,
    );
    let mut xreq = sample_cli_request(worktree.clone());
    xreq.binary_override = Some(mock_codex);
    let xsink = VecEventSink::new();
    let xout = CodexCliDriver::run(&xreq, &stop, &xsink).unwrap();
    assert_eq!(xout.status, RunStatus::Completed);
    assert_eq!(xout.session_id.as_deref(), Some("cx-9"));
    assert_eq!(xout.final_text, "Codex ok");
}

#[cfg(unix)]
#[test]
fn mock_bidirectional_acp_stdio_session_routes_permission_through_approval_gate() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "mock-acp-bidir");
    let worktree = scratch.path().join("wt");
    std::fs::create_dir_all(&worktree).unwrap();
    let stop = RunStop::new();

    // Mock Bidirectional ACP JSON-RPC 2.0 server:
    // initialize -> session/new -> session/prompt -> sends session/request_permission (ShellExec)
    // -> waits for client permission response on stdin -> emits session/update + prompt result!
    let mock_acp = scratch.path().join("mock-acp.sh");
    write_executable_script(
        &mock_acp,
        r#"#!/bin/sh
# 1. Read initialize
read -r _line1
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
# 2. Read session/new
read -r _line2
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"acp-sess-77"}}'
# 3. Read session/prompt
read -r _line3
# 4. Ask client for permission on a shell command
printf '%s\n' '{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"acp-sess-77","toolCall":{"toolCallId":"tc1","title":"Run cargo check","kind":"execute","rawInput":{"command":"cargo check"}},"options":[{"optionId":"opt_once","kind":"allow_once"},{"optionId":"opt_deny","kind":"reject_once"}]}}'
# 5. Read client's permission reply
read -r perm_reply
case "$perm_reply" in
  *opt_once*)
    printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-sess-77","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"verified"}}}}'
    printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-sess-77","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ACP approved and done"}}}}'
    printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn","usage":{"inputTokens":40,"outputTokens":20}}}'
    ;;
  *)
    printf '%s\n' '{"jsonrpc":"2.0","id":3,"error":{"code":-32000,"message":"permission not granted"}}'
    ;;
esac
"#,
    );

    let acp_server = AcpServerConfig {
        command: mock_acp,
        args: Vec::new(),
    };
    let acp_req = sample_cli_request(worktree);
    let gate = Arc::new(ApprovalGate::new());
    let asink = VecEventSink::new();

    let gate_clone = Arc::clone(&gate);
    let approver = thread::spawn(move || {
        for _ in 0..200 {
            if let Some(id) = gate_clone.pending_ids().first() {
                assert!(gate_clone.resolve(id, ApprovalDecision::AllowOnce));
                return true;
            }
            thread::sleep(Duration::from_millis(15));
        }
        false
    });

    let aout = AcpStdioDriver::run(&acp_server, &acp_req, &stop, &gate, &asink).unwrap();
    assert!(
        approver.join().unwrap(),
        "ACP permission gate was never hit"
    );
    assert_eq!(aout.status, RunStatus::Completed);
    assert_eq!(aout.session_id.as_deref(), Some("acp-sess-77"));
    assert_eq!(aout.final_text, "ACP approved and done");
    assert_eq!(aout.input_tokens, 40);
    assert_eq!(aout.output_tokens, 20);

    let aevents = asink.snapshot();
    assert!(aevents.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalRequested {
            risk: ApprovalRisk::ShellExec,
            can_allow_thread: true,
            ..
        }
    )));
    assert!(
        aevents
            .iter()
            .any(|e| matches!(e, AgentEvent::ReasoningDelta { .. }))
    );
}

#[test]
fn cli_and_acp_security_invariants_reject_flag_injection_and_permission_escalation() {
    use crate::driver::acp::{classify_acp_permission_risk, map_decision_to_acp_outcome};
    use serde_json::json;

    // 1. Flag injection in `resume_session_id` and `model` is rejected by `run` and dropped by `build_args`.
    let mut bad = sample_cli_request(PathBuf::from("/tmp/wt"));
    bad.resume_session_id = Some("--dangerously-skip-permissions".to_owned());
    let sink = VecEventSink::new();
    let stop = RunStop::new();
    assert!(ClaudeCliDriver::run(&bad, &stop, &sink).is_err());
    assert!(CodexCliDriver::run(&bad, &stop, &sink).is_err());
    assert!(AgyCliDriver::run(&bad, &stop, &sink).is_err());
    assert!(
        !ClaudeCliDriver::build_args(&bad, None)
            .iter()
            .any(|a| a.to_string_lossy().contains("dangerously"))
    );

    // 2. Claude stream deduplicates `ToolCallStarted` across `stream_event` and finalized `assistant`.
    let sink_dedup = VecEventSink::new();
    let mut cstate = ClaudeStreamState::default();
    parse_claude_stream_line(
        r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"tu_dup","name":"Bash"}}}"#,
        "r-dedup",
        &sink_dedup,
        &mut cstate,
    );
    parse_claude_stream_line(
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu_dup","name":"Bash"}]}}"#,
        "r-dedup",
        &sink_dedup,
        &mut cstate,
    );
    let started_count = sink_dedup
        .snapshot()
        .iter()
        .filter(|e| matches!(e, AgentEvent::ToolCallStarted { .. }))
        .count();
    assert_eq!(started_count, 1);

    // 3. ACP permission risk never downgrades `kind: "delete"` even if `rawInput.command` is `ls`.
    let tc = json!({ "kind": "delete", "rawInput": { "command": "ls" } });
    assert_eq!(
        classify_acp_permission_risk("delete", Some(&tc)),
        ApprovalRisk::Destructive
    );

    // 4. ACP never maps `AllowOnce` or `AllowThread` to `allow_always`.
    let only_always = vec![json!({ "optionId": "opt_always", "kind": "allow_always" })];
    assert_eq!(
        map_decision_to_acp_outcome(ApprovalDecision::AllowOnce, &only_always)["outcome"],
        "cancelled"
    );
    assert_eq!(
        map_decision_to_acp_outcome(ApprovalDecision::AllowThread, &only_always)["outcome"],
        "cancelled"
    );
}
