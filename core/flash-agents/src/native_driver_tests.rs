use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use flash_ai::{AiMessageInput, AiProviderConfig, AiProviderKind, AiRole, ReasoningEffort};
use flash_plugin_host::program::RunStop;
use serde_json::{Value, json};

use crate::driver::DriverRunRequest;
use crate::driver::native::{NativeDriver, compact_messages_if_needed};
use crate::model::{AgentEvent, ApprovalDecision, ApprovalPolicy, ApprovalRisk, RunStatus};
use crate::runtime::{ApprovalGate, McpBridgeTool, McpToolBridge, VecEventSink};
use crate::workspace::resolve_git_binary;

struct MockMcpBridge {
    calls: AtomicUsize,
}

impl MockMcpBridge {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }
}

impl McpToolBridge for MockMcpBridge {
    fn list_tools(&self) -> Vec<McpBridgeTool> {
        vec![
            McpBridgeTool {
                server_id: "flash".to_owned(),
                tool_name: "flash_notes_list".to_owned(),
                wire_name: "mcp__flash__flash_notes_list".to_owned(),
                description: "List local Flash notes".to_owned(),
                input_schema: json!({ "type": "object", "properties": {} }),
                is_mutating: false,
            },
            McpBridgeTool {
                server_id: "flash".to_owned(),
                tool_name: "flash_tasks_create".to_owned(),
                wire_name: "mcp__flash__flash_tasks_create".to_owned(),
                description: "Create a local Flash task".to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": { "title": { "type": "string" } },
                    "required": ["title"]
                }),
                is_mutating: true,
            },
        ]
    }

    fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        _arguments: &Value,
        _stop: &RunStop,
    ) -> Result<String, crate::AgentError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(format!("mcp_ok:{server_id}/{tool_name}"))
    }
}

fn spawn_mock_sse_server(responses: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://127.0.0.1:{}", addr.port());
    let handle = thread::spawn(move || {
        let mut captured_bodies = Vec::new();
        for sse_body in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let req_body = read_http_request(&mut stream);
            captured_bodies.push(req_body);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                sse_body.len(),
                sse_body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
        captured_bodies
    });
    (base_url, handle)
}

fn read_http_request(stream: &mut std::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&buf[..pos]);
                    for line in headers.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_len
                {
                    break;
                }
            }
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn sse_tool_call(call_id: &str, name: &str, args: &Value, reasoning: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(r) = reasoning {
        let frame = json!({
            "choices": [{ "delta": { "reasoning_content": r } }]
        });
        let _ = write!(out, "data: {frame}\n\n");
    }
    let args_str = serde_json::to_string(args).unwrap();
    let frame = json!({
        "choices": [{
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": call_id,
                    "function": { "name": name, "arguments": args_str }
                }]
            }
        }],
        "usage": { "prompt_tokens": 20, "completion_tokens": 10 }
    });
    let _ = write!(out, "data: {frame}\n\ndata: [DONE]\n\n");
    out
}

fn sse_final_text(text: &str) -> String {
    let frame = json!({
        "choices": [{ "delta": { "content": text } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 15 }
    });
    format!("data: {frame}\n\ndata: [DONE]\n\n")
}

fn init_git_repo(root: &Path) {
    let git = resolve_git_binary().expect("git installed");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        "pub fn greet() -> &'static str {\n    \"hello\"\n}\n",
    )
    .unwrap();
    for args in [
        &["init", "-b", "main"][..],
        &["config", "user.name", "Flash Test"][..],
        &["config", "user.email", "test@flash.local"][..],
        &["add", "."][..],
        &["commit", "-m", "init"][..],
    ] {
        let st = Command::new(&git)
            .current_dir(root)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .status()
            .unwrap();
        assert!(st.success(), "git {args:?} failed");
    }
}

fn base_request(
    base_url: String,
    repo: &Path,
    data_dir: &Path,
    policy: ApprovalPolicy,
) -> DriverRunRequest {
    DriverRunRequest {
        run_id: "run-1".to_owned(),
        thread_id: "th-1".to_owned(),
        project_id: "proj-1".to_owned(),
        worktree_root: repo.to_path_buf(),
        data_dir: data_dir.to_path_buf(),
        base_commit: None,
        policy,
        interaction_mode: crate::sparks_types::InteractionMode::Default,
        is_automation: false,
        provider: AiProviderKind::LmStudio,
        provider_config: AiProviderConfig {
            base_url,
            api_key: None,
            flash_version: "0.3.3-test".to_owned(),
            proxy_choice: flash_http::ProxyChoice::default(),
        },
        model: "local-mock".to_owned(),
        temperature: 0.0,
        reasoning_effort: ReasoningEffort::Medium,
        user_prompt: "Update greet() to return hi and verify.".to_owned(),
        attachments: Vec::new(),
        history: Vec::new(),
        global_memories: vec!["Prefer concise Rust".to_owned()],
        handoff_context: None,
        max_steps: 10,
    }
}

fn spawn_auto_approver(
    gate: Arc<ApprovalGate>,
    decision: ApprovalDecision,
) -> thread::JoinHandle<bool> {
    thread::spawn(move || {
        for _ in 0..200 {
            if let Some(id) = gate.pending_ids().first() {
                assert!(gate.resolve(id, decision));
                return true;
            }
            thread::sleep(Duration::from_millis(15));
        }
        false
    })
}

#[test]
fn native_driver_end_to_end_tools_approval_diff_and_mcp() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "native-e2e");
    let repo = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");
    init_git_repo(&repo);
    std::fs::create_dir_all(repo.join(".flash/skills/rust-check")).unwrap();
    std::fs::write(
        repo.join(".flash/skills/rust-check/SKILL.md"),
        "---\nname: Rust Check\ndescription: Verify edits\n---\nAlways inspect files before editing.\n",
    )
    .unwrap();

    // Multi-step scripted LLM:
    // 1. load_skill + read_file
    // 2. edit_file (auto-allowed under WorkspaceAuto -> triggers DiffUpdated!)
    // 3. mcp__flash__flash_notes_list (read-only MCP -> auto-allowed)
    // 4. run_shell with `touch marker.txt` (ShellExec -> pauses on ApprovalGate!)
    // 5. Final answer
    let responses = vec![
        sse_tool_call(
            "c1",
            "load_skill",
            &json!({ "id": "rust-check" }),
            Some("Loading workspace skill first."),
        ),
        sse_tool_call("c2", "read_file", &json!({ "path": "src/lib.rs" }), None),
        sse_tool_call(
            "c3",
            "edit_file",
            &json!({
                "path": "src/lib.rs",
                "old_text": "\"hello\"",
                "new_text": "\"hi\""
            }),
            None,
        ),
        sse_tool_call("c4", "mcp__flash__flash_notes_list", &json!({}), None),
        sse_tool_call(
            "c5",
            "run_shell",
            &json!({ "command": "echo ok > marker.txt" }),
            None,
        ),
        sse_final_text("Updated greet() to return \"hi\" and created marker.txt."),
    ];

    let (base_url, server_handle) = spawn_mock_sse_server(responses);
    let req = base_request(base_url, &repo, &data_dir, ApprovalPolicy::WorkspaceAuto);
    let stop = RunStop::new();
    let gate = Arc::new(ApprovalGate::new());
    let sink = VecEventSink::new();
    let mcp = MockMcpBridge::new();

    // Background approver thread watches `gate.pending_ids()` and approves the shell call.
    let approver = spawn_auto_approver(Arc::clone(&gate), ApprovalDecision::AllowOnce);

    let outcome = NativeDriver::run(&req, &stop, &gate, &sink, Some(&mcp)).unwrap();
    assert!(
        approver.join().unwrap(),
        "approval gate was never triggered"
    );
    let _ = server_handle.join().unwrap();

    assert_eq!(outcome.status, RunStatus::Completed);
    assert_eq!(outcome.steps_executed, 6);
    assert!(outcome.final_text.contains("\"hi\""));
    assert_eq!(outcome.input_tokens, 130);
    assert_eq!(outcome.output_tokens, 65);
    assert_eq!(mcp.calls.load(Ordering::SeqCst), 1);

    // Verify real workspace mutations
    let lib_rs = std::fs::read_to_string(repo.join("src/lib.rs")).unwrap();
    assert!(lib_rs.contains("\"hi\""));
    assert!(repo.join("marker.txt").exists());

    // Verify event stream milestones
    let events = sink.snapshot();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentEvent::ReasoningDelta { .. }))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalRequested {
            risk: ApprovalRisk::ShellExec,
            can_allow_thread: true,
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalResolved {
            decision: ApprovalDecision::AllowOnce,
            ..
        }
    )));
    assert!(events.iter().any(
        |e| matches!(e, AgentEvent::DiffUpdated { files_changed, .. } if *files_changed >= 1)
    ));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentEvent::UsageReported { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentEvent::TurnCompleted { .. }))
    );
}

#[test]
fn native_driver_blocks_writes_under_readonly_and_enforces_destructive_ceiling() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "native-policy");
    let repo = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");
    init_git_repo(&repo);

    // 1. ReadOnly denies `write_file` outright without pausing for approval.
    let (base_url, srv1) = spawn_mock_sse_server(vec![
        sse_tool_call(
            "c1",
            "write_file",
            &json!({ "path": "evil.txt", "content": "nope" }),
            None,
        ),
        sse_final_text("Understood, write denied."),
    ]);
    let req = base_request(base_url, &repo, &data_dir, ApprovalPolicy::ReadOnly);
    let stop = RunStop::new();
    let gate = ApprovalGate::new();
    let sink = VecEventSink::new();
    let outcome = NativeDriver::run(&req, &stop, &gate, &sink, None).unwrap();
    let _ = srv1.join().unwrap();
    assert_eq!(outcome.status, RunStatus::Completed);
    assert!(!repo.join("evil.txt").exists());
    assert!(
        !sink
            .snapshot()
            .iter()
            .any(|e| matches!(e, AgentEvent::ApprovalRequested { .. }))
    );

    // 2. FullAccess STILL requires per-call approval with `can_allow_thread: false` for Destructive.
    let (base_url2, srv2) = spawn_mock_sse_server(vec![
        sse_tool_call("c2", "run_shell", &json!({ "command": "rm -rf /" }), None),
        sse_final_text("Skipped destructive command."),
    ]);
    let req2 = base_request(base_url2, &repo, &data_dir, ApprovalPolicy::FullAccess);
    let gate2 = Arc::new(ApprovalGate::new());
    let sink2 = VecEventSink::new();
    let gate2_clone = Arc::clone(&gate2);
    let denier = thread::spawn(move || {
        for _ in 0..200 {
            if let Some(id) = gate2_clone.pending_ids().first() {
                assert!(gate2_clone.resolve(id, ApprovalDecision::Deny));
                return true;
            }
            thread::sleep(Duration::from_millis(15));
        }
        false
    });
    let outcome2 = NativeDriver::run(&req2, &stop, &gate2, &sink2, None).unwrap();
    assert!(denier.join().unwrap());
    let _ = srv2.join().unwrap();
    assert_eq!(outcome2.status, RunStatus::Completed);
    assert!(sink2.snapshot().iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalRequested {
            risk: ApprovalRisk::Destructive,
            can_allow_thread: false,
            ..
        }
    )));
}

#[test]
fn native_driver_compaction_and_search_git_commit_tools() {
    // Compaction trims oldest huge tool outputs while keeping recent turns intact.
    let mut msgs = Vec::new();
    for i in 0..10 {
        msgs.push(AiMessageInput {
            role: AiRole::Tool,
            content: format!("step-{i}:{}", "x".repeat(40_000)),
            image: None,
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: Some(format!("c{i}")),
            tool_name: Some("read_file".to_owned()),
        });
    }
    compact_messages_if_needed(&mut msgs);
    assert!(msgs[0].content.contains("[compacted earlier tool output]"));
    assert!(msgs[9].content.len() > 30_000);

    // Search + grep + write_file + git_commit end-to-end
    let scratch = flash_testkit::Scratch::new("flash-agents", "native-git-tools");
    let repo = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");
    init_git_repo(&repo);

    let (base_url, srv) = spawn_mock_sse_server(vec![
        sse_tool_call("c1", "search_files", &json!({ "query": "*.rs" }), None),
        sse_tool_call("c2", "grep", &json!({ "pattern": "greet" }), None),
        sse_tool_call(
            "c3",
            "write_file",
            &json!({ "path": "src/extra.rs", "content": "pub const X: u32 = 7;\n" }),
            None,
        ),
        sse_tool_call(
            "c4",
            "git_commit",
            &json!({ "message": "feat: add extra", "paths": ["src/extra.rs"] }),
            None,
        ),
        sse_tool_call("c5", "nonexistent_tool", &json!({}), None),
        sse_final_text("Done."),
    ]);
    let req = base_request(base_url, &repo, &data_dir, ApprovalPolicy::WorkspaceAuto);
    let stop = RunStop::new();
    let gate = ApprovalGate::new();
    let sink = VecEventSink::new();
    let outcome = NativeDriver::run(&req, &stop, &gate, &sink, None).unwrap();
    let _ = srv.join().unwrap();

    assert_eq!(outcome.status, RunStatus::Completed);
    assert!(repo.join("src/extra.rs").exists());
    // Verify commit was actually created in git history.
    let git = resolve_git_binary().unwrap();
    let log = Command::new(git)
        .current_dir(&repo)
        .args(["log", "-n", "1", "--pretty=%s"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&log.stdout).trim(),
        "feat: add extra"
    );
}

#[test]
fn approval_gate_never_caches_allow_thread_for_destructive_risk() {
    let gate = Arc::new(ApprovalGate::new());
    let stop = RunStop::new();

    // Even if a caller resolves a destructive approval with `AllowThread`, the gate clamps it to
    // `AllowOnce` and `is_allowed_for_thread` remains `false`.
    let g1 = Arc::clone(&gate);
    let h = thread::spawn(move || {
        for _ in 0..100 {
            if let Some(id) = g1.pending_ids().first() {
                assert!(g1.resolve(id, ApprovalDecision::AllowThread));
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("pending approval never appeared");
    });

    let decision = gate.wait_for_decision(
        "apr-destr-1",
        crate::model::ToolSource::Builtin,
        "run_shell",
        ApprovalRisk::Destructive,
        &stop,
    );
    h.join().unwrap();
    assert_eq!(decision, ApprovalDecision::AllowOnce);
    assert!(!gate.is_allowed_for_thread(
        crate::model::ToolSource::Builtin,
        "run_shell",
        ApprovalRisk::Destructive
    ));
}

#[test]
fn approval_gate_register_pending_handles_synchronous_resolve_and_deny_restores_running() {
    struct SyncDenySink {
        gate: Arc<ApprovalGate>,
        events: std::sync::Mutex<Vec<AgentEvent>>,
    }
    impl crate::AgentEventSink for SyncDenySink {
        fn emit(&self, event: AgentEvent) {
            if let AgentEvent::ApprovalRequested { approval_id, .. } = &event {
                assert!(self.gate.resolve(approval_id, ApprovalDecision::Deny));
            }
            self.events.lock().unwrap().push(event);
        }
    }

    let scratch = flash_testkit::Scratch::new("flash-agents", "sync-deny-status");
    let repo = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");
    init_git_repo(&repo);

    // `run_shell` with `cat` must NOT downgrade to `Read`; under ReadOnly it is denied outright.
    let (ro_url, ro_srv) = spawn_mock_sse_server(vec![
        sse_tool_call(
            "c-ro",
            "run_shell",
            &json!({ "command": "cat /etc/hosts" }),
            None,
        ),
        sse_final_text("Blocked under read-only."),
    ]);
    let ro_req = base_request(ro_url, &repo, &data_dir, ApprovalPolicy::ReadOnly);
    let ro_stop = RunStop::new();
    let ro_gate = ApprovalGate::new();
    let ro_sink = VecEventSink::new();
    let ro_out = NativeDriver::run(&ro_req, &ro_stop, &ro_gate, &ro_sink, None).unwrap();
    let _ = ro_srv.join().unwrap();
    assert_eq!(ro_out.status, RunStatus::Completed);
    assert!(
        ro_sink
            .snapshot()
            .iter()
            .any(|e| matches!(e, AgentEvent::ToolCallCompleted { ok: false, .. }))
    );

    // Under WorkspaceAuto, `run_shell` requests approval; synchronous Deny inside sink.emit must
    // resolve immediately without deadlocking and emit `StatusChanged(Running)` afterwards.
    let (url, srv) = spawn_mock_sse_server(vec![
        sse_tool_call("c-deny", "run_shell", &json!({ "command": "ls -la" }), None),
        sse_final_text("Denied, continuing."),
    ]);
    let req = base_request(url, &repo, &data_dir, ApprovalPolicy::WorkspaceAuto);
    let stop = RunStop::new();
    let gate = Arc::new(ApprovalGate::new());
    let sink = SyncDenySink {
        gate: Arc::clone(&gate),
        events: std::sync::Mutex::new(Vec::new()),
    };
    let out = NativeDriver::run(&req, &stop, &gate, &sink, None).unwrap();
    let _ = srv.join().unwrap();
    assert_eq!(out.status, RunStatus::Completed);
    let evs = sink.events.lock().unwrap();
    let resolved_idx = evs
        .iter()
        .position(|e| {
            matches!(
                e,
                AgentEvent::ApprovalResolved {
                    decision: ApprovalDecision::Deny,
                    ..
                }
            )
        })
        .expect("ApprovalResolved(Deny) emitted");
    assert!(
        evs[resolved_idx + 1..].iter().any(|e| matches!(
            e,
            AgentEvent::StatusChanged {
                status: RunStatus::Running,
                ..
            }
        )),
        "expected StatusChanged(Running) after Deny"
    );
}

#[test]
fn git_commit_rejects_non_array_paths_without_staging_all() {
    let scratch = flash_testkit::Scratch::new("flash-agents", "git-commit-nonarray");
    let repo = scratch.path().join("repo");
    let data_dir = scratch.path().join("data");
    init_git_repo(&repo);
    std::fs::write(repo.join("untracked.txt"), "do not stage\n").unwrap();

    let (url, srv) = spawn_mock_sse_server(vec![
        sse_tool_call(
            "c-bad-paths",
            "git_commit",
            &json!({ "message": "should fail", "paths": "untracked.txt" }),
            None,
        ),
        sse_final_text("Validation failed as expected."),
    ]);
    let req = base_request(url, &repo, &data_dir, ApprovalPolicy::WorkspaceAuto);
    let stop = RunStop::new();
    let gate = ApprovalGate::new();
    let sink = VecEventSink::new();
    let out = NativeDriver::run(&req, &stop, &gate, &sink, None).unwrap();
    let _ = srv.join().unwrap();
    assert_eq!(out.status, RunStatus::Completed);
    assert!(
        sink.snapshot()
            .iter()
            .any(|e| matches!(e, AgentEvent::ToolCallCompleted { ok: false, .. }))
    );
    // Verify untracked.txt was NOT committed.
    let git = resolve_git_binary().unwrap();
    let log = Command::new(git)
        .current_dir(&repo)
        .args(["log", "-n", "1", "--pretty=%s"])
        .output()
        .unwrap();
    assert_ne!(String::from_utf8_lossy(&log.stdout).trim(), "should fail");
}
