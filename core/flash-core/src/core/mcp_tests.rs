//! Hermetic integration tests for Flash MCP Hub (`McpService`, Flash Local MCP Server,
//! and Flash AI `@mcp` approval-gated tool calling).
//!
//! All tests use temp directories and ephemeral loopback port `0` — NEVER touching live
//! `~/.config/mcpgw`, `~/.local/share/mcpgw`, or port `8137`.

use std::io::Write;
use std::net::TcpListener;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use flash_mcp::paths::McpPaths;
use serde_json::{Value, json};

use crate::ai::context::{AiContextInputs, assemble_context};
use crate::ai::{AiService, AiSettings};
use crate::calendar::CalendarService;
use crate::clock::CoreClock;
use crate::core::mcp::{McpService, McpSettings};
use crate::core::mcp_local::{FlashLocalMcpServer, LocalMcpDeps};
use crate::notes::NotesService;
use crate::test_support::http::read_http_request;
use crate::test_support::start::{T0, temp_dir};

fn build_hermetic_mcp(label: &str, write_enabled: bool) -> (std::path::PathBuf, Arc<McpService>) {
    let root = temp_dir(label);
    let paths = McpPaths::in_temp_root(&root);
    let db_path = root.join("db");
    let _ = std::fs::create_dir_all(&db_path);
    let mut opened = flash_store::open(
        &db_path,
        flash_store::CivilDate {
            year: 2026,
            month: 12,
            day: 13,
        },
    )
    .unwrap_or_else(|e| panic!("open db: {e}"));
    opened
        .writer
        .apply(&[flash_store::WriteOp::FlashNotePut(
            flash_store::FlashNoteRow {
                id: "note-seed-1".into(),
                title: "M5 Launch Checklist".into(),
                body: "Ship Flash MCP Hub v0.1.8".into(),
                pinned: true,
                created_at: T0,
                updated_at: T0,
                deleted_at: None,
            },
        )])
        .unwrap_or_else(|e| panic!("seed note: {e}"));
    drop(opened);
    let clock = Arc::new(CoreClock::fixed(T0));
    let notes = Arc::new(NotesService::new(
        db_path.clone(),
        None,
        Arc::clone(&clock),
        None,
        crate::search::Shared::new(),
    ));
    let calendar = CalendarService::new(db_path, Arc::clone(&clock), None);
    let local = Arc::new(FlashLocalMcpServer::new(
        true,
        write_enabled,
        LocalMcpDeps {
            clock,
            notes: Some(notes),
            calendar,
            clipboard: None,
            snippets: None,
            files: None,
            windows: None,
            agents: None,
        },
    ));
    let mcp = Arc::new(McpService::new("0.1.8".into()));
    {
        let mut g = crate::sync::lock(&mcp.inner);
        g.paths = paths;
        g.local_server = Some(local);
        g.settings = McpSettings {
            enabled: true,
            gateway_autostart: false,
            bind_host: "127.0.0.1".into(),
            port: 0,
            require_auth: true,
            local_server_enabled: true,
            local_server_write_enabled: write_enabled,
            ai_tools_enabled: true,
            capture_mode: flash_mcp::traffic::CaptureMode::Redacted,
            config_path: String::new(),
        };
    }
    (root, mcp)
}

#[test]
fn mcp_service_gateway_lifecycle_servers_acl_doctor_and_local_write_gating() {
    let (root, mcp) = build_hermetic_mcp("mcp-lifecycle", false);

    // 1. Starts stopped (zero background listeners)
    let state_raw = mcp.state_json().unwrap_or_else(|e| panic!("{e}"));
    let state: Value = serde_json::from_str(&state_raw).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state["mode"], "stopped");
    assert_eq!(state["running"], false);

    // 2. Local tools list omits write tools when local_server_write_enabled = false
    let local_raw = mcp
        .handle_command_json(r#"{"op":"local_tools_list"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    let local_v: Value = serde_json::from_str(&local_raw).unwrap_or_else(|e| panic!("{e}"));
    let tools = local_v["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("expected tools array"));
    assert!(tools.iter().any(|t| t["name"] == "flash_notes_list"));
    assert!(!tools.iter().any(|t| t["name"] == "flash_notes_create"));

    // 3. Direct write call rejected when local_server_write_enabled = false
    let write_res = mcp.call_ai_tool("flash", "flash_notes_create", &json!({"title": "Blocked"}));
    assert!(write_res.is_err());

    // 4. Read call succeeds and returns seeded note
    let read_res = mcp
        .call_ai_tool("flash", "flash_notes_list", &json!({"limit": 5}))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(read_res.contains("M5 Launch Checklist"));

    // 5. Save a server with env secret and verify state_json NEVER leaks secret value
    let _ = mcp
        .handle_command_json(
            &json!({
                "op": "server_save",
                "name": "demo",
                "transport_type": "stdio",
                "command": "echo",
                "args": ["hello"],
                "env": { "SECRET_TOKEN": "top-secret-env-999" },
                "calls_per_minute": 60
            })
            .to_string(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let state2 = mcp.state_json().unwrap_or_else(|e| panic!("{e}"));
    assert!(!state2.contains("top-secret-env-999"));
    assert!(state2.contains("SECRET_TOKEN"));

    // 6. Start embedded gateway on ephemeral port 0, copy token, rotate token, stop
    let start_raw = mcp
        .handle_command_json(r#"{"op":"gateway_start","port":0}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    let start_v: Value = serde_json::from_str(&start_raw).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(start_v["mode"], "embedded");
    let bound_port = start_v["port"].as_u64().unwrap_or(0);
    assert!(bound_port > 0);

    let tok1_raw = mcp
        .handle_command_json(r#"{"op":"token_copy"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    let tok1: Value = serde_json::from_str(&tok1_raw).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(tok1["token"].as_str().unwrap_or("").len(), 43);

    let _ = mcp
        .handle_command_json(r#"{"op":"token_rotate"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    let tok2_raw = mcp
        .handle_command_json(r#"{"op":"token_copy"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(tok1_raw, tok2_raw);

    // 7. Doctor + Watch recent work cleanly
    let doc_raw = mcp
        .handle_command_json(r#"{"op":"doctor_run","probe":false}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    let doc_v: Value = serde_json::from_str(&doc_raw).unwrap_or_else(|e| panic!("{e}"));
    assert!(doc_v["checks"].as_array().is_some_and(|a| !a.is_empty()));

    let watch_raw = mcp
        .handle_command_json(r#"{"op":"watch_recent","limit":20}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(watch_raw.contains("flash_notes_list"));

    mcp.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end two-round loopback Ollama mock + approval gate verification"
)]
fn ai_mcp_context_and_approval_gated_tool_calling_end_to_end() {
    let ctx = assemble_context(
        "Check my notes using @mcp:flash",
        &[],
        &AiContextInputs::default(),
    );
    assert!(ctx.wants_mcp);
    assert_eq!(ctx.mcp_server_filter.as_deref(), Some("flash"));
    assert!(ctx.tags.iter().any(|t| t == "@mcp"));

    let (root, mcp) = build_hermetic_mcp("ai-mcp-approve", false);

    // Mock loopback Ollama server that:
    // Turn 1: emits a tool call for `mcp__flash__flash_notes_list`
    // Turn 2: reads the tool output from request body and responds with final text
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let server_thread = thread::spawn(move || {
        // Round 1
        let (mut s1, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
        let _ = read_http_request(&mut s1);
        let body1 = concat!(
            "{\"message\":{\"role\":\"assistant\",\"content\":\"\",\"tool_calls\":[{\"id\":\"call_notes_1\",\"function\":{\"name\":\"mcp__flash__flash_notes_list\",\"arguments\":{\"limit\":5}}}]},\"done\":false}\n",
            "{\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true}\n"
        );
        let resp1 = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body1.len(),
            body1
        );
        let _ = s1.write_all(resp1.as_bytes());
        drop(s1);

        // Round 2
        let (mut s2, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
        let raw2 = read_http_request(&mut s2);
        let req2 = String::from_utf8_lossy(&raw2);
        let saw_note = req2.contains("M5 Launch Checklist");
        let answer = if saw_note {
            "Found your note: M5 Launch Checklist."
        } else {
            "Tool result missing."
        };
        let body2 = format!(
            "{{\"message\":{{\"role\":\"assistant\",\"content\":\"{answer}\"}},\"done\":false}}\n{{\"message\":{{\"role\":\"assistant\",\"content\":\"\"}},\"done\":true}}\n"
        );
        let resp2 = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body2.len(),
            body2
        );
        let _ = s2.write_all(resp2.as_bytes());
    });

    let clock = Arc::new(CoreClock::fixed(T0));
    let ai = AiService::new(clock, "0.1.8".into());
    ai.attach_mcp(Arc::clone(&mcp));
    ai.set_test_settings(AiSettings {
        ollama_url: format!("http://{addr}"),
        ..AiSettings::default()
    });

    let ask_raw = ai
        .handle_command_json(
            &json!({
                "op": "ask",
                "prompt": "List my notes using @mcp:flash",
                "provider": "ollama",
                "model": "llama3.2"
            })
            .to_string(),
            &AiContextInputs::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let ask_v: Value = serde_json::from_str(&ask_raw).unwrap_or_else(|e| panic!("{e}"));
    let stream_id = ask_v["stream_id"].as_u64().unwrap_or(0);

    // Wait until the stream pauses in `awaiting_tool_approval`
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut call_id = String::new();
    while Instant::now() < deadline {
        let snap_raw = ai
            .handle_command_json(r#"{"op":"stream_snapshot"}"#, &AiContextInputs::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let snap: Value = serde_json::from_str(&snap_raw).unwrap_or_else(|e| panic!("{e}"));
        if snap["status"] == "awaiting_tool_approval" {
            let pending = snap["pending_tool_calls"]
                .as_array()
                .unwrap_or_else(|| panic!("expected pending_tool_calls"));
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0]["server"], "flash");
            assert_eq!(pending[0]["tool"], "flash_notes_list");
            assert_eq!(pending[0]["is_mutating"], false);
            assert_eq!(pending[0]["acl_allowed"], true);
            call_id = pending[0]["call_id"].as_str().unwrap_or("").to_owned();
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !call_id.is_empty(),
        "stream should halt in awaiting_tool_approval before executing any MCP tool"
    );

    // User clicks Allow Once
    let _ = ai
        .handle_command_json(
            &json!({
                "op": "tool_approve",
                "stream_id": stream_id,
                "call_id": call_id,
                "decision": "allow"
            })
            .to_string(),
            &AiContextInputs::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"));

    // Wait for stream completion
    let mut final_snap = Value::Null;
    while Instant::now() < deadline {
        let snap_raw = ai
            .handle_command_json(r#"{"op":"stream_snapshot"}"#, &AiContextInputs::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let snap: Value = serde_json::from_str(&snap_raw).unwrap_or_else(|e| panic!("{e}"));
        if snap["status"] == "done" {
            final_snap = snap;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = server_thread.join();
    assert_eq!(final_snap["status"], "done");
    assert_eq!(final_snap["text"], "Found your note: M5 Launch Checklist.");
    assert_eq!(final_snap["tool_events"][0]["status"], "completed");

    ai.shutdown();
    mcp.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn chat_allow_readonly_tools_auto_approves_readonly_and_persists_tool_events() {
    let (root, mcp) = build_hermetic_mcp("mcp-ai-readonly-session", false);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let server_thread = thread::spawn(move || {
        // Round 1: request read-only flash_notes_list tool.
        let (mut s1, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
        let _ = read_http_request(&mut s1);
        let body1 = concat!(
            r#"{"message":{"role":"assistant","content":"","tool_calls":[{"id":"call_ro_1","function":{"name":"mcp__flash__flash_notes_list","arguments":{}}}]},"done":false}"#,
            "\n",
            r#"{"message":{"role":"assistant","content":""},"done":true}"#,
            "\n"
        );
        let resp1 = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body1.len(),
            body1
        );
        let _ = s1.write_all(resp1.as_bytes());

        // Round 2: receive tool result and answer.
        let (mut s2, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
        let _ = read_http_request(&mut s2);
        let body2 = "{\"message\":{\"role\":\"assistant\",\"content\":\"Done with auto read-only.\"},\"done\":false}\n{\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true}\n";
        let resp2 = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body2.len(),
            body2
        );
        let _ = s2.write_all(resp2.as_bytes());
    });

    let clock = Arc::new(CoreClock::fixed(T0));
    let ai = AiService::new(clock, "0.3.2".into());
    ai.attach_mcp(Arc::clone(&mcp));
    ai.set_test_settings(AiSettings {
        ollama_url: format!("http://{addr}"),
        ..AiSettings::default()
    });
    let ctx = AiContextInputs::default();

    let created: Value = serde_json::from_str(
        &ai.handle_command_json(r#"{"op":"chat_create","title":"MCP Session"}"#, &ctx)
            .unwrap(),
    )
    .unwrap();
    let chat_id = created["chat"]["id"].as_str().unwrap().to_owned();

    ai.handle_command_json(
        &json!({"op":"chat_allow_readonly_tools","chat_id":chat_id,"allow":true}).to_string(),
        &ctx,
    )
    .unwrap();

    let send: Value = serde_json::from_str(
        &ai.handle_command_json(
            &json!({
                "op": "chat_send",
                "chat_id": chat_id,
                "prompt": "List notes with @mcp:flash",
                "provider": "ollama",
                "model": "llama3.2"
            })
            .to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let stream_id = send["stream_id"].as_u64().unwrap();

    // Must complete WITHOUT pausing for manual tool_approve.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut done = false;
    while Instant::now() < deadline {
        let snap: Value = serde_json::from_str(
            &ai.handle_command_json(
                &json!({"op":"stream_snapshot","stream_id":stream_id}).to_string(),
                &ctx,
            )
            .unwrap(),
        )
        .unwrap();
        if snap["status"] == "done" {
            done = true;
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let _ = server_thread.join();
    assert!(done, "read-only tool should auto-approve in session");

    // Verify tool_events persisted on the assistant message returned by chat_get.
    let loaded: Value = serde_json::from_str(
        &ai.handle_command_json(&json!({"op":"chat_get","id":chat_id}).to_string(), &ctx)
            .unwrap(),
    )
    .unwrap();
    let msgs = loaded["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[1]["content"], "Done with auto read-only.");
    let events = msgs[1]["tool_events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["tool"], "flash_notes_list");
    assert_eq!(events[0]["status"], "completed");

    ai.shutdown();
    mcp.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
