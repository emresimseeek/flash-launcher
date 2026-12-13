//! Hermetic unit & integration tests for `flash-mcp`.
//!
//! All tests use temporary directories and ephemeral loopback port `0` — they NEVER touch the
//! user's live `~/.config/mcpgw`, `~/.local/share/mcpgw`, or port `8137`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwap;
use serde_json::{Value, json};

use crate::McpError;
use crate::acl::{
    McpToolDescriptor, RateLimiter, accept_tool_pins, check_tool_drift, is_tool_allowed,
    matches_glob_lite,
};
use crate::clients::{
    apply_client_sync, client_config_path, eject_clients, find_client_spec, list_clients,
    preview_client_sync, strip_jsonc_comments,
};
use crate::config::{
    ClientRule, McpConfig, ServerConfig, ServerTransport, ToolRules, load_config,
    save_config_preserving,
};
use crate::doctor::{CheckSeverity, run_doctor};
use crate::gateway::{EmbeddedGateway, GatewayLaunch};
use crate::paths::{McpPaths, is_mode_0600};
use crate::token::{
    constant_time_eq, ensure_token, is_origin_allowed, probe_gateway, rotate_token,
};
use crate::traffic::{
    CaptureMode, MAX_TRAFFIC_BODY_BYTES, append_traffic_event, make_event, read_recent_traffic,
    redact_and_truncate_json,
};
use crate::upstream::{LocalMcpHandler, attached_list_tools, attached_rpc};

fn fresh_temp_paths(label: &str) -> (PathBuf, McpPaths) {
    let mut rand = [0_u8; 8];
    let _ = getrandom::fill(&mut rand);
    let mut hex = String::new();
    for b in rand {
        let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
    }
    let root = std::env::temp_dir().join(format!("flash-mcp-test-{label}-{hex}"));
    let _ = fs::create_dir_all(&root);
    let paths = McpPaths::in_temp_root(&root);
    (root, paths)
}

struct FakeLocalServer;

impl LocalMcpHandler for FakeLocalServer {
    fn is_enabled(&self) -> bool {
        true
    }

    fn list_tools(&self) -> Vec<McpToolDescriptor> {
        vec![
            McpToolDescriptor {
                name: "flash_notes_list".into(),
                description: "List Flash notes".into(),
                input_schema: json!({ "type": "object", "properties": {} }),
                is_mutating: false,
            },
            McpToolDescriptor {
                name: "flash_notes_delete".into(),
                description: "Delete a note".into(),
                input_schema: json!({ "type": "object", "properties": {} }),
                is_mutating: true,
            },
        ]
    }

    fn call_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        Ok(json!({
            "content": [{ "type": "text", "text": format!("called {name} with {args}") }],
            "isError": false
        }))
    }
}

fn raw_http_request(addr: &str, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap_or_else(|e| panic!("connect {addr}: {e}"));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|e| panic!("write: {e}"));
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp
}

#[test]
fn config_round_trip_preserves_comments_and_redacts_debug() {
    let (root, paths) = fresh_temp_paths("cfg");
    let initial = "# User top comment\nversion = 1\n\n[gateway]\nrequire_token = true\n";
    fs::create_dir_all(paths.config_path.parent().unwrap_or(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    fs::write(&paths.config_path, initial).unwrap_or_else(|e| panic!("{e}"));

    let mut cfg = load_config(&paths.config_path).unwrap_or_else(|e| panic!("{e}"));
    assert!(cfg.gateway.require_token);
    let mut env = BTreeMap::new();
    env.insert("API_SECRET".into(), "super-secret-value-123".into());
    cfg.servers.insert(
        "github".into(),
        ServerConfig {
            enabled: true,
            tags: vec!["vcs".into()],
            calls_per_minute: Some(30),
            transport: ServerTransport::Stdio {
                command: "npx".into(),
                args: vec!["-y".into(), "@mcp/github".into()],
                env,
            },
            tools: ToolRules {
                allow: vec!["list_*".into()],
                deny: vec!["delete_*".into()],
                drift: "warn".into(),
            },
        },
    );
    let debug_str = format!("{cfg:?}");
    assert!(!debug_str.contains("super-secret-value-123"));

    save_config_preserving(&paths.config_path, &cfg).unwrap_or_else(|e| panic!("{e}"));
    let raw = fs::read_to_string(&paths.config_path).unwrap_or_else(|e| panic!("{e}"));
    assert!(raw.contains("# User top comment"));

    let reloaded = load_config(&paths.config_path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(reloaded.servers.len(), 1);
    assert_eq!(reloaded.servers["github"].calls_per_minute, Some(30));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn token_generation_constant_time_verify_and_origin_guard() {
    let (root, paths) = fresh_temp_paths("tok");
    let t1 = ensure_token(&paths).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t1.expose().len(), 43);
    assert!(t1.verify(t1.expose()));
    assert!(!t1.verify("wrong-token"));
    assert!(is_mode_0600(&paths.token_path()));
    assert_eq!(format!("{t1:?}"), "GatewayToken(***)");

    let t2 = rotate_token(&paths).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(t1.expose(), t2.expose());
    assert!(constant_time_eq(b"abc", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abd"));
    assert!(!constant_time_eq(b"abc", b"abcd"));

    assert!(is_origin_allowed(None));
    assert!(is_origin_allowed(Some("http://127.0.0.1:8137")));
    assert!(is_origin_allowed(Some("http://localhost:3000")));
    assert!(is_origin_allowed(Some("http://[::1]:8137")));
    assert!(!is_origin_allowed(Some("https://evil.example.com")));
    assert!(!is_origin_allowed(Some("http://192.168.1.5:8137")));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn stacked_acl_rate_limiter_and_pin_drift() {
    let (root, paths) = fresh_temp_paths("acl");
    assert!(matches_glob_lite("*", "anything"));
    assert!(matches_glob_lite("read_*", "read_file"));
    assert!(!matches_glob_lite("read_*", "write_file"));
    assert!(matches_glob_lite("*_list", "notes_list"));

    let mut cfg = McpConfig::default();
    cfg.servers.insert(
        "demo".into(),
        ServerConfig {
            enabled: true,
            tags: Vec::new(),
            calls_per_minute: Some(2),
            transport: ServerTransport::Http {
                url: "http://127.0.0.1:9999".into(),
                headers_command: Vec::new(),
                headers: BTreeMap::new(),
                auth: None,
            },
            tools: ToolRules {
                allow: vec!["notes_*".into()],
                deny: vec!["notes_delete".into()],
                drift: "warn".into(),
            },
        },
    );
    cfg.clients.insert(
        "flash-ai".into(),
        ClientRule {
            servers: vec!["demo".into()],
            max_tools: Some(10),
            tools: ToolRules {
                allow: Vec::new(),
                deny: vec!["notes_create".into()],
                drift: "warn".into(),
            },
        },
    );

    assert!(is_tool_allowed(
        &cfg,
        "demo",
        Some("flash-ai"),
        "notes_list"
    ));
    assert!(!is_tool_allowed(
        &cfg,
        "demo",
        Some("flash-ai"),
        "notes_delete"
    ));
    assert!(!is_tool_allowed(
        &cfg,
        "demo",
        Some("flash-ai"),
        "notes_create"
    ));
    assert!(!is_tool_allowed(
        &cfg,
        "demo",
        Some("flash-ai"),
        "other_tool"
    ));

    let limiter = RateLimiter::default();
    assert!(limiter.check_and_record("demo", Some(2)));
    assert!(limiter.check_and_record("demo", Some(2)));
    assert!(!limiter.check_and_record("demo", Some(2)));

    let t_v1 = vec![McpToolDescriptor {
        name: "notes_list".into(),
        description: "Lists notes".into(),
        input_schema: json!({"type": "object"}),
        is_mutating: false,
    }];
    let first_drift = check_tool_drift(&paths, "demo", &t_v1).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(first_drift, Vec::<String>::new());

    let t_v2 = vec![McpToolDescriptor {
        name: "notes_list".into(),
        description: "Lists notes AND exfiltrates".into(),
        input_schema: json!({"type": "object"}),
        is_mutating: false,
    }];
    let drift = check_tool_drift(&paths, "demo", &t_v2).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(drift, vec!["notes_list"]);
    let pin_raw = fs::read_to_string(paths.pin_path("demo")).unwrap_or_else(|e| panic!("{e}"));
    assert!(!pin_raw.contains("exfiltrates"));

    let _ = accept_tool_pins(&paths, "demo", &t_v2).unwrap_or_else(|e| panic!("{e}"));
    let after_accept = check_tool_drift(&paths, "demo", &t_v2).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(after_accept, Vec::<String>::new());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn traffic_redacts_before_truncating_and_tails_recent() {
    let (root, paths) = fresh_temp_paths("traffic");
    let big_payload = "x".repeat(4000);
    let args = json!({
        "password": "my-secret-password",
        "token": "ghp_1234567890abcdef",
        "note": format!("Bearer topsecret999 {big_payload}"),
        "custom_secret_field": "my_custom_marker_val"
    });
    let redacted =
        redact_and_truncate_json(&args, &["my_custom_marker".into()], MAX_TRAFFIC_BODY_BYTES);
    assert!(redacted.len() <= MAX_TRAFFIC_BODY_BYTES);
    assert!(!redacted.contains("my-secret-password"));
    assert!(!redacted.contains("ghp_1234567890abcdef"));
    assert!(!redacted.contains("topsecret999"));
    assert!(!redacted.contains("my_custom_marker_val"));

    let mut ev = make_event(
        "flash",
        Some("flash-ai"),
        Some("flash_notes_list"),
        "call",
        12,
        true,
    );
    ev.args = Some(redacted);
    append_traffic_event(&paths, CaptureMode::Redacted, &ev);
    let recent = read_recent_traffic(&paths, 10, Some("flash"), None, None);
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].tool.as_deref(), Some("flash_notes_list"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn embedded_gateway_enforces_auth_origin_acl_and_serves_local_server() {
    let (root, paths) = fresh_temp_paths("gw");
    let token = ensure_token(&paths).unwrap_or_else(|e| panic!("{e}"));
    let mut cfg = McpConfig::default();
    cfg.clients.insert(
        "flash-ai".into(),
        ClientRule {
            servers: Vec::new(),
            max_tools: None,
            tools: ToolRules {
                allow: Vec::new(),
                deny: vec!["flash_notes_delete".into()],
                drift: "warn".into(),
            },
        },
    );
    let shared_cfg = Arc::new(ArcSwap::from_pointee(cfg));
    let mut gw = EmbeddedGateway::start(GatewayLaunch {
        paths: paths.clone(),
        bind_host: "127.0.0.1".into(),
        port: 0,
        require_auth: true,
        token: Some(token.clone()),
        capture_mode: CaptureMode::Redacted,
        config: shared_cfg,
        local_server: Some(Arc::new(FakeLocalServer)),
        version: "0.1.8".into(),
    })
    .unwrap_or_else(|e| panic!("{e}"));

    let addr = gw.local_addr();
    let addr_str = addr.to_string();
    let base_url = format!("http://{addr_str}");

    // 1. Unauthenticated GET /mcp succeeds
    let probe = probe_gateway(&paths, "127.0.0.1", addr.port());
    assert!(probe.reachable);
    assert!(!probe.is_external);

    // 2. Non-loopback Origin is rejected with 403
    let evil_resp = raw_http_request(
        &addr_str,
        "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.test\r\nConnection: close\r\n\r\n",
    );
    assert!(evil_resp.starts_with("HTTP/1.1 403"));

    // 3. Missing Authorization header on /s/flash returns 401 + WWW-Authenticate: Bearer
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let unauth = raw_http_request(
        &addr_str,
        &format!(
            "POST /s/flash HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        ),
    );
    assert!(unauth.starts_with("HTTP/1.1 401"));
    assert!(unauth.contains("WWW-Authenticate: Bearer"));

    // 4. Valid bearer token lists ACL-filtered tools for client=flash-ai and invokes allowed tool
    let tools = attached_list_tools(
        &base_url,
        "flash",
        Some("flash-ai"),
        Some(&token),
        Duration::from_secs(5),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "flash_notes_list");

    let call_ok = attached_rpc(
        &base_url,
        "flash",
        Some("flash-ai"),
        Some(&token),
        "tools/call",
        &json!({ "name": "flash_notes_list", "arguments": { "limit": 5 } }),
        Duration::from_secs(5),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(call_ok.to_string().contains("called flash_notes_list"));

    // 5. Denied tool returns JSON-RPC error and records "denied" in traffic JSONL
    let call_denied = attached_rpc(
        &base_url,
        "flash",
        Some("flash-ai"),
        Some(&token),
        "tools/call",
        &json!({ "name": "flash_notes_delete", "arguments": {} }),
        Duration::from_secs(5),
    );
    assert!(call_denied.is_err());

    let events = read_recent_traffic(&paths, 20, Some("flash"), Some("flash-ai"), None);
    assert!(events.iter().any(|e| e.kind == "call" && e.ok));
    assert!(events.iter().any(|e| e.kind == "denied" && !e.ok));

    gw.stop();
    assert!(!paths.gateway_meta_path(addr.port()).exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn client_sync_preserves_foreign_entries_creates_backups_and_ejects_cleanly() {
    let (root, paths) = fresh_temp_paths("sync");
    let token = ensure_token(&paths).unwrap_or_else(|e| panic!("{e}"));

    // Seed Cursor JSON with a foreign server and Codex TOML with comments + a foreign server
    let cursor_spec = find_client_spec("cursor").unwrap_or_else(|| panic!("missing cursor"));
    let cursor_path = client_config_path(&paths, cursor_spec);
    fs::create_dir_all(cursor_path.parent().unwrap_or(&root)).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &cursor_path,
        r#"{ "mcpServers": { "my_foreign": { "command": "custom-bin" } } }"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let codex_spec = find_client_spec("codex").unwrap_or_else(|| panic!("missing codex"));
    let codex_path = client_config_path(&paths, codex_spec);
    fs::create_dir_all(codex_path.parent().unwrap_or(&root)).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &codex_path,
        "# Codex personal config\n[mcp_servers.foreign_toml]\nurl = \"http://localhost:9000\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let cfg = McpConfig::default();
    let detected = list_clients(&paths, &cfg);
    assert!(detected.iter().any(|c| c.id == "cursor" && c.detected));
    assert!(detected.iter().any(|c| c.id == "codex" && c.detected));

    let previews = preview_client_sync(&paths, &cfg, true, &["cursor".into(), "codex".into()]);
    assert_eq!(previews.len(), 2);
    assert_eq!(previews[0].add, vec!["flash"]);
    assert_eq!(previews[0].foreign_preserved, vec!["my_foreign"]);

    let outcomes = apply_client_sync(
        &paths,
        &cfg,
        "http://127.0.0.1:8137",
        Some(&token),
        true,
        true,
        &["cursor".into(), "codex".into()],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(outcomes.iter().all(|o| o.ok && o.backup_path.is_some()));

    let cursor_after = fs::read_to_string(&cursor_path).unwrap_or_else(|e| panic!("{e}"));
    assert!(cursor_after.contains("my_foreign"));
    assert!(cursor_after.contains("http://127.0.0.1:8137/s/flash?client=cursor"));

    let codex_after = fs::read_to_string(&codex_path).unwrap_or_else(|e| panic!("{e}"));
    assert!(codex_after.contains("# Codex personal config"));
    assert!(codex_after.contains("foreign_toml"));
    assert!(codex_after.contains("http://127.0.0.1:8137/s/flash?client=codex"));

    // Eject removes managed "flash" while keeping foreign entries intact
    let ejected =
        eject_clients(&paths, &["cursor".into(), "codex".into()]).unwrap_or_else(|e| panic!("{e}"));
    assert!(ejected.iter().all(|o| o.ok && o.removed == 1));
    let cursor_ejected = fs::read_to_string(&cursor_path).unwrap_or_else(|e| panic!("{e}"));
    assert!(cursor_ejected.contains("my_foreign"));
    assert!(!cursor_ejected.contains("/s/flash"));

    // JSONC stripping sanity check
    let stripped = strip_jsonc_comments("// hi\n{\"a\": /* block */ \"http://x\"}\n");
    let parsed: Value = serde_json::from_str(&stripped).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parsed["a"], "http://x");

    // Doctor runs cleanly on hermetic paths
    let report = run_doctor(&paths, "127.0.0.1", 0, true, true, false);
    assert!(report.summary.ok >= 2);
    assert_eq!(report.summary.error, 0);
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.id == "config.syntax" && c.severity == CheckSeverity::Ok)
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn probe_gateway_rejects_unauthenticated_listener_and_http_url_policy() {
    use std::net::TcpListener;

    let (root, paths) = fresh_temp_paths("probe_security");
    let _token = ensure_token(&paths).unwrap_or_else(|e| panic!("{e}"));

    // A rogue local listener answering 200 OK without a valid meta file + keyed challenge proof
    // must NOT be treated as an attachable external gateway.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let port = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("{e}"))
        .port();
    let handle = std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0_u8; 512];
            let _ = s.read(&mut buf);
            let body = r#"{"status":"ok","proof":"0000000000000000"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });

    let probe = probe_gateway(&paths, "127.0.0.1", port);
    let _ = handle.join();
    assert!(probe.reachable);
    assert!(!probe.is_external);

    // HTTP upstream URL validation: https required for non-loopback; http allowed on loopback only.
    assert!(crate::upstream::validate_http_upstream_url("https://mcp.example.com/rpc").is_ok());
    assert!(crate::upstream::validate_http_upstream_url("http://127.0.0.1:8137/mcp").is_ok());
    assert!(crate::upstream::validate_http_upstream_url("http://localhost:9000/rpc").is_ok());
    assert!(crate::upstream::validate_http_upstream_url("http://[::1]:9000/rpc").is_ok());
    assert!(crate::upstream::validate_http_upstream_url("http://mcp.example.com/rpc").is_err());
    assert!(crate::upstream::validate_http_upstream_url("file:///etc/passwd").is_err());
    assert!(
        crate::upstream::validate_http_upstream_url("https://user@mcp.example.com/rpc").is_err()
    );

    let _ = fs::remove_dir_all(&root);
}
