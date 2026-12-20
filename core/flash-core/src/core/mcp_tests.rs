//! Hermetic integration tests for Flash MCP Hub (`McpService`, Flash Local MCP Server).
//!
//! All tests use temp directories and ephemeral loopback port `0` — NEVER touching live
//! `~/.config/mcpgw`, `~/.local/share/mcpgw`, or port `8137`.

use std::sync::Arc;

use flash_mcp::paths::McpPaths;
use flash_mcp::upstream::LocalMcpHandler;
use serde_json::{Value, json};

use crate::calendar::CalendarService;
use crate::clock::CoreClock;
use crate::core::mcp::{McpService, McpSettings};
use crate::core::mcp_local::{FlashLocalMcpServer, LocalMcpDeps};
use crate::notes::NotesService;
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
    let local = {
        let g = crate::sync::lock(&mcp.inner);
        g.local_server.clone().expect("local server")
    };
    let write_res = local.call_tool("flash_notes_create", &json!({"title": "Blocked"}));
    assert!(write_res.is_err());

    // 4. Read call succeeds and returns seeded note
    let read_res = local
        .call_tool("flash_notes_list", &json!({"limit": 5}))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(read_res.to_string().contains("M5 Launch Checklist"));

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
    assert!(watch_raw.contains("events"));

    mcp.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
