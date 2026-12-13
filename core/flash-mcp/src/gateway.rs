//! Pure-Rust loopback HTTP/1.1 Streamable HTTP MCP gateway (`std::net::TcpListener`).
//!
//! Endpoints (100% canonical `mcpgw` wire compatibility):
//! - `GET /mcp` — unauthenticated liveness check (`200 OK`)
//! - `POST /mcp` — gateway base JSON-RPC identity (`initialize`, `ping`)
//! - `POST /s/<server>[?client=<kind>]` — 1:1 upstream or local `flash` JSON-RPC 2.0 router
//!   with constant-time Bearer auth, non-loopback `Origin` `403` guard, stacked ACL, rate
//!   limiting, tool pinning drift detection, and redacted daily JSONL traffic capture.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use serde_json::{Value, json};

use crate::McpError;
use crate::acl::{
    RateLimiter, check_tool_drift, client_max_tools, drift_warnings_enabled,
    is_server_allowed_for_client, is_tool_allowed,
};
use crate::config::McpConfig;
use crate::paths::McpPaths;
use crate::token::{
    GatewayMeta, GatewayToken, is_loopback_host, is_origin_allowed, now_iso8601,
    remove_own_gateway_meta, write_gateway_meta,
};
use crate::traffic::{
    CaptureMode, MAX_TRAFFIC_BODY_BYTES, append_traffic_event, make_event,
    redact_and_truncate_json, redact_and_truncate_text,
};
use crate::upstream::{LocalMcpHandler, upstream_list_tools, upstream_rpc};

const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_HTTP_HEADER_LINES: usize = 64;
const MAX_CONCURRENT_CONNS: usize = 64;
const SOCKET_IO_TIMEOUT: Duration = Duration::from_secs(30);
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(30);
const PROTOCOL_VERSION: &str = "2025-03-26";

/// Configuration for launching an embedded [`EmbeddedGateway`].
pub struct GatewayLaunch {
    /// Canonical `mcpgw` paths.
    pub paths: McpPaths,
    /// Bind host (default `"127.0.0.1"`).
    pub bind_host: String,
    /// Bind port (`0` allocates an ephemeral port for tests).
    pub port: u16,
    /// Whether `Authorization: Bearer <token>` is required on `/s/*` and `POST /mcp`.
    pub require_auth: bool,
    /// Active gateway bearer token (if any).
    pub token: Option<GatewayToken>,
    /// Traffic capture mode (`"off"` or `"redacted"`).
    pub capture_mode: CaptureMode,
    /// Shared live config (updated atomically via `ArcSwap`).
    pub config: Arc<ArcSwap<McpConfig>>,
    /// Optional built-in Flash Local MCP Server mounted at `/s/flash`.
    pub local_server: Option<Arc<dyn LocalMcpHandler>>,
    /// Flash version string reported in `gateway-{port}.json` and `initialize`.
    pub version: String,
}

struct GatewayState {
    paths: McpPaths,
    require_auth: AtomicBool,
    token: ArcSwap<Option<GatewayToken>>,
    capture_mode: ArcSwap<CaptureMode>,
    config: Arc<ArcSwap<McpConfig>>,
    local_server: Option<Arc<dyn LocalMcpHandler>>,
    limiter: RateLimiter,
    version: String,
    active_conns: AtomicUsize,
}

/// Running embedded loopback MCP gateway handle.
pub struct EmbeddedGateway {
    addr: SocketAddr,
    paths: McpPaths,
    state: Arc<GatewayState>,
    stop_flag: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl EmbeddedGateway {
    /// Binds and starts the embedded HTTP/1.1 Streamable HTTP MCP gateway.
    pub fn start(launch: GatewayLaunch) -> Result<Self, McpError> {
        let host = if launch.bind_host.trim().is_empty() {
            "127.0.0.1"
        } else {
            launch.bind_host.trim()
        };
        if !is_loopback_host(host) && (!launch.require_auth || launch.token.is_none()) {
            return Err(McpError::Security(
                "non-loopback gateway bind requires require_auth=true and a valid gateway.token"
                    .into(),
            ));
        }

        let bind_str = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]:{}", launch.port)
        } else {
            format!("{host}:{}", launch.port)
        };
        let listener = TcpListener::bind(&bind_str).map_err(|e| McpError::Io {
            op: "bind_gateway",
            detail: e.to_string(),
        })?;
        let addr = listener.local_addr().map_err(|e| McpError::Io {
            op: "gateway_local_addr",
            detail: e.to_string(),
        })?;
        listener.set_nonblocking(true).map_err(|e| McpError::Io {
            op: "set_nonblocking",
            detail: e.to_string(),
        })?;

        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned))
            .unwrap_or_else(|| "flash".to_owned());
        let meta = GatewayMeta {
            version: launch.version.clone(),
            pid: std::process::id(),
            exe,
            bind: addr.ip().to_string(),
            port: addr.port(),
            started_at: now_iso8601(),
        };
        let _ = write_gateway_meta(&launch.paths, &meta);

        let state = Arc::new(GatewayState {
            paths: launch.paths.clone(),
            require_auth: AtomicBool::new(launch.require_auth),
            token: ArcSwap::from_pointee(launch.token),
            capture_mode: ArcSwap::from_pointee(launch.capture_mode),
            config: launch.config,
            local_server: launch.local_server,
            limiter: RateLimiter::default(),
            version: launch.version,
            active_conns: AtomicUsize::new(0),
        });
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let state_clone = Arc::clone(&state);

        let accept_thread = thread::Builder::new()
            .name(format!("flash-mcp-gw-{}", addr.port()))
            .spawn(move || {
                accept_loop(&listener, &state_clone, &stop_clone);
            })
            .map_err(|e| McpError::Io {
                op: "spawn_gateway_thread",
                detail: e.to_string(),
            })?;

        Ok(Self {
            addr,
            paths: launch.paths,
            state,
            stop_flag,
            accept_thread: Some(accept_thread),
        })
    }

    /// Returns the actual bound socket address (useful when binding port `0`).
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Updates the live bearer token without restarting the listener.
    pub fn set_token(&self, token: Option<GatewayToken>) {
        self.state.token.store(Arc::new(token));
    }

    /// Updates live `require_auth` without restarting the listener.
    pub fn set_require_auth(&self, require_auth: bool) {
        self.state
            .require_auth
            .store(require_auth, Ordering::Release);
    }

    /// Updates live capture mode without restarting the listener.
    pub fn set_capture_mode(&self, mode: CaptureMode) {
        self.state.capture_mode.store(Arc::new(mode));
    }

    /// Stops the listener thread cleanly and deletes our `gateway-{port}.json`.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        remove_own_gateway_meta(&self.paths, self.addr.port());
    }
}

impl Drop for EmbeddedGateway {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: &TcpListener, state: &Arc<GatewayState>, stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if state.active_conns.load(Ordering::Acquire) >= MAX_CONCURRENT_CONNS {
                    let mut s = stream;
                    let _ = write_http_json(
                        &mut s,
                        503,
                        "Service Unavailable",
                        &[],
                        &json!({ "error": "gateway connection limit reached" }),
                    );
                    continue;
                }
                let st = Arc::clone(state);
                st.active_conns.fetch_add(1, Ordering::AcqRel);
                let _ = thread::Builder::new()
                    .name("flash-mcp-conn".into())
                    .spawn(move || {
                        handle_connection(stream, &st);
                        st.active_conns.fetch_sub(1, Ordering::AcqRel);
                    });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn handle_connection(mut stream: TcpStream, state: &GatewayState) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT));

    let Ok(req) = read_http_request(&mut stream) else {
        let _ = write_http_json(
            &mut stream,
            400,
            "Bad Request",
            &[],
            &json!({ "error": "malformed HTTP request" }),
        );
        return;
    };

    // DNS-rebinding Origin guard on every endpoint.
    if !is_origin_allowed(req.headers.get("origin").map(String::as_str)) {
        let _ = write_http_json(
            &mut stream,
            403,
            "Forbidden",
            &[],
            &json!({ "error": "non-loopback Origin rejected" }),
        );
        return;
    }

    // Unauthenticated liveness probe on `GET /mcp`. When a valid hex `challenge` query param is
    // provided and a token is configured, attach a keyed proof so callers can verify gateway
    // ownership before sending their bearer token.
    if req.method == "GET" && req.path == "/mcp" {
        let mut payload = json!({
            "status": "ok",
            "gateway": "flash-mcp",
            "version": state.version,
        });
        if let Some(challenge) = req.query.get("challenge")
            && crate::token::is_valid_attach_challenge(challenge)
            && let Some(token) = state.token.load().as_ref()
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert(
                "proof".into(),
                Value::String(crate::token::compute_attach_proof(token, challenge)),
            );
        }
        let _ = write_http_json(&mut stream, 200, "OK", &[], &payload);
        return;
    }

    // Check Bearer authentication when required by settings or config.toml.
    let cfg = state.config.load();
    let enforce_auth = state.require_auth.load(Ordering::Acquire) || cfg.gateway.require_token;
    if enforce_auth && !check_bearer_auth(&req.headers, state) {
        let _ = write_http_json(
            &mut stream,
            401,
            "Unauthorized",
            &[("WWW-Authenticate", "Bearer")],
            &json!({ "error": "missing or invalid bearer token" }),
        );
        return;
    }

    if req.method == "POST" && req.path == "/mcp" {
        handle_gateway_base_rpc(&mut stream, &req.body, &state.version);
        return;
    }

    if let Some(server_name) = req.path.strip_prefix("/s/") {
        let server_name = server_name.trim_matches('/');
        if server_name.is_empty() || server_name.contains('/') {
            let _ = write_http_json(
                &mut stream,
                404,
                "Not Found",
                &[],
                &json!({ "error": "invalid server path" }),
            );
            return;
        }
        if req.method == "GET" {
            let _ = write_http_json(
                &mut stream,
                200,
                "OK",
                &[],
                &json!({ "server": server_name, "status": "ready" }),
            );
            return;
        }
        if req.method == "POST" {
            let client = req.query.get("client").map(String::as_str);
            handle_server_rpc(&mut stream, state, &cfg, server_name, client, &req.body);
            return;
        }
    }

    let _ = write_http_json(
        &mut stream,
        404,
        "Not Found",
        &[],
        &json!({ "error": "route not found" }),
    );
}

fn handle_gateway_base_rpc(stream: &mut TcpStream, body: &[u8], version: &str) {
    let Ok(msg) = serde_json::from_slice::<Value>(body) else {
        let _ = write_jsonrpc_error(stream, &Value::Null, -32700, "parse error");
        return;
    };
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    match method {
        "initialize" => {
            let _ = write_jsonrpc_result(
                stream,
                &id,
                &json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "flash-mcp", "version": version }
                }),
            );
        }
        "notifications/initialized" => {
            let _ = write_http_json(stream, 202, "Accepted", &[], &json!({}));
        }
        "ping" => {
            let _ = write_jsonrpc_result(stream, &id, &json!({}));
        }
        "tools/list" => {
            let _ = write_jsonrpc_result(stream, &id, &json!({ "tools": [] }));
        }
        _ => {
            let _ = write_jsonrpc_error(stream, &id, -32601, "method not found on /mcp base");
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "single JSON-RPC /s/<server> dispatch covering ACL, rate limit, drift, and traffic logging"
)]
fn handle_server_rpc(
    stream: &mut TcpStream,
    state: &GatewayState,
    cfg: &McpConfig,
    server_name: &str,
    client: Option<&str>,
    body: &[u8],
) {
    let Ok(msg) = serde_json::from_slice::<Value>(body) else {
        let _ = write_jsonrpc_error(stream, &Value::Null, -32700, "parse error");
        return;
    };
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    if !is_server_allowed_for_client(cfg, server_name, client) {
        let mut ev = make_event(server_name, client, None, "denied", 0, false);
        ev.error = Some("server denied by client ACL".into());
        append_traffic_event(&state.paths, **state.capture_mode.load(), &ev);
        let _ = write_jsonrpc_error(stream, &id, -32001, "server denied by client ACL");
        return;
    }

    let is_local_flash = server_name == "flash"
        && !cfg.servers.contains_key("flash")
        && state
            .local_server
            .as_ref()
            .is_some_and(|local| local.is_enabled());

    let server_cfg = cfg.servers.get(server_name);
    if !is_local_flash {
        match server_cfg {
            None => {
                let _ = write_http_json(
                    stream,
                    404,
                    "Not Found",
                    &[],
                    &json!({ "error": format!("unknown server '{server_name}'") }),
                );
                return;
            }
            Some(s) if !s.enabled => {
                let _ = write_jsonrpc_error(stream, &id, -32002, "server is disabled");
                return;
            }
            Some(_) => {}
        }
    }

    let started = Instant::now();
    let capture_mode = **state.capture_mode.load();

    match method {
        "initialize" => {
            let _ = write_jsonrpc_result(
                stream,
                &id,
                &json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": format!("flash-mcp/{server_name}"),
                        "version": state.version,
                    }
                }),
            );
        }
        "notifications/initialized" => {
            let _ = write_http_json(stream, 202, "Accepted", &[], &json!({}));
        }
        "ping" => {
            let _ = write_jsonrpc_result(stream, &id, &json!({}));
        }
        "tools/list" => {
            let tools_res = if is_local_flash {
                Ok(state
                    .local_server
                    .as_ref()
                    .map_or_else(Vec::new, |l| l.list_tools()))
            } else if let Some(s) = server_cfg {
                upstream_list_tools(s, UPSTREAM_TIMEOUT)
            } else {
                Ok(Vec::new())
            };
            let dur = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            match tools_res {
                Ok(all_tools) => {
                    if drift_warnings_enabled(cfg, server_name, client)
                        && let Ok(drifted) = check_tool_drift(&state.paths, server_name, &all_tools)
                        && !drifted.is_empty()
                    {
                        let mut drift_ev =
                            make_event(server_name, client, None, "drift", dur, true);
                        drift_ev.error = Some(format!("tool drift: {}", drifted.join(", ")));
                        append_traffic_event(&state.paths, capture_mode, &drift_ev);
                    }
                    let mut filtered: Vec<Value> = all_tools
                        .into_iter()
                        .filter(|t| is_tool_allowed(cfg, server_name, client, &t.name))
                        .map(|t| {
                            json!({
                                "name": t.name,
                                "description": t.description,
                                "inputSchema": t.input_schema,
                            })
                        })
                        .collect();
                    if let Some(cap) = client_max_tools(cfg, client) {
                        filtered.truncate(cap);
                    }
                    let ev = make_event(server_name, client, None, "list", dur, true);
                    append_traffic_event(&state.paths, capture_mode, &ev);
                    let _ = write_jsonrpc_result(stream, &id, &json!({ "tools": filtered }));
                }
                Err(e) => {
                    let mut ev = make_event(server_name, client, None, "list", dur, false);
                    ev.error = Some(redact_and_truncate_text(
                        &e.to_string(),
                        &cfg.capture.redact,
                        240,
                    ));
                    append_traffic_event(&state.paths, capture_mode, &ev);
                    let _ = write_jsonrpc_error(stream, &id, -32000, &e.to_string());
                }
            }
        }
        "tools/call" => {
            let tool_name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if tool_name.is_empty() {
                let _ = write_jsonrpc_error(stream, &id, -32602, "missing tool name");
                return;
            }
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            if !is_tool_allowed(cfg, server_name, client, &tool_name) {
                let mut ev = make_event(server_name, client, Some(&tool_name), "denied", 0, false);
                ev.error = Some("tool denied by ACL".into());
                append_traffic_event(&state.paths, capture_mode, &ev);
                let _ = write_jsonrpc_error(stream, &id, -32001, "tool denied by ACL");
                return;
            }
            let cpm = server_cfg.and_then(|s| s.calls_per_minute);
            if !state.limiter.check_and_record(server_name, cpm) {
                let mut ev =
                    make_event(server_name, client, Some(&tool_name), "throttled", 0, false);
                ev.error = Some("rate limit exceeded".into());
                append_traffic_event(&state.paths, capture_mode, &ev);
                let _ = write_jsonrpc_error(stream, &id, -32003, "server rate limit exceeded");
                return;
            }

            let call_res = if is_local_flash {
                state.local_server.as_ref().map_or_else(
                    || Err(McpError::Disabled("local server unavailable".into())),
                    |l| l.call_tool(&tool_name, &args),
                )
            } else if let Some(s) = server_cfg {
                upstream_rpc(s, "tools/call", &params, UPSTREAM_TIMEOUT)
            } else {
                Err(McpError::NotFound(server_name.to_owned()))
            };

            let dur = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            let args_preview =
                redact_and_truncate_json(&args, &cfg.capture.redact, MAX_TRAFFIC_BODY_BYTES);
            match call_res {
                Ok(res) => {
                    let mut ev =
                        make_event(server_name, client, Some(&tool_name), "call", dur, true);
                    ev.args = Some(args_preview);
                    ev.response = Some(redact_and_truncate_json(
                        &res,
                        &cfg.capture.redact,
                        MAX_TRAFFIC_BODY_BYTES,
                    ));
                    append_traffic_event(&state.paths, capture_mode, &ev);
                    let _ = write_jsonrpc_result(stream, &id, &res);
                }
                Err(e) => {
                    let mut ev =
                        make_event(server_name, client, Some(&tool_name), "call", dur, false);
                    ev.args = Some(args_preview);
                    ev.error = Some(redact_and_truncate_text(
                        &e.to_string(),
                        &cfg.capture.redact,
                        240,
                    ));
                    append_traffic_event(&state.paths, capture_mode, &ev);
                    let _ = write_jsonrpc_error(stream, &id, -32000, &e.to_string());
                }
            }
        }
        "resources/list"
        | "resources/templates/list"
        | "resources/read"
        | "prompts/list"
        | "prompts/get"
        | "completion/complete" => {
            let kind = match method {
                "resources/list" => "resources",
                "resources/templates/list" => "resource_templates",
                "resources/read" => "resource_read",
                "prompts/list" => "prompts",
                "prompts/get" => "prompt_get",
                _ => "complete",
            };
            if is_local_flash {
                let empty = match method {
                    "resources/list" => json!({ "resources": [] }),
                    "resources/templates/list" => json!({ "resourceTemplates": [] }),
                    "prompts/list" => json!({ "prompts": [] }),
                    _ => {
                        let _ =
                            write_jsonrpc_error(stream, &id, -32601, "unsupported on local server");
                        return;
                    }
                };
                let _ = write_jsonrpc_result(stream, &id, &empty);
                return;
            }
            if let Some(s) = server_cfg {
                let res = upstream_rpc(s, method, &params, UPSTREAM_TIMEOUT);
                let dur = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                match res {
                    Ok(val) => {
                        let ev = make_event(server_name, client, None, kind, dur, true);
                        append_traffic_event(&state.paths, capture_mode, &ev);
                        let _ = write_jsonrpc_result(stream, &id, &val);
                    }
                    Err(e) => {
                        let mut ev = make_event(server_name, client, None, kind, dur, false);
                        ev.error = Some(redact_and_truncate_text(
                            &e.to_string(),
                            &cfg.capture.redact,
                            240,
                        ));
                        append_traffic_event(&state.paths, capture_mode, &ev);
                        let _ = write_jsonrpc_error(stream, &id, -32000, &e.to_string());
                    }
                }
            }
        }
        _ => {
            let _ = write_jsonrpc_error(stream, &id, -32601, "method not found");
        }
    }
}

fn check_bearer_auth(headers: &HashMap<String, String>, state: &GatewayState) -> bool {
    let tok_guard = state.token.load();
    let Some(expected) = tok_guard.as_ref().as_ref() else {
        return false;
    };
    let Some(auth) = headers.get("authorization") else {
        return false;
    };
    let Some(candidate) = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
    else {
        return false;
    };
    expected.verify(candidate.trim())
}

const MAX_HTTP_LINE_BYTES: usize = 8 * 1024;

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    op: &'static str,
) -> Result<String, McpError> {
    let mut buf = Vec::new();
    let limit = u64::try_from(max_bytes + 1).unwrap_or(u64::MAX);
    let n = reader
        .take(limit)
        .read_until(b'\n', &mut buf)
        .map_err(|e| McpError::Io {
            op,
            detail: e.to_string(),
        })?;
    if n > max_bytes {
        return Err(McpError::InvalidConfig(
            "HTTP header line exceeds size cap".into(),
        ));
    }
    String::from_utf8(buf)
        .map_err(|_| McpError::InvalidConfig("HTTP line is not valid UTF-8".into()))
}

fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttpRequest, McpError> {
    let mut reader = BufReader::new(stream);
    let request_line = read_bounded_line(&mut reader, MAX_HTTP_LINE_BYTES, "read_request_line")?;
    if request_line.is_empty() {
        return Err(McpError::Io {
            op: "read_request_line",
            detail: "EOF".into(),
        });
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err(McpError::InvalidConfig(
            "malformed HTTP request line".into(),
        ));
    }
    let method = parts[0].to_ascii_uppercase();
    let raw_target = parts[1];
    let (path, query_str) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let mut query = HashMap::new();
    for pair in query_str.split('&').filter(|s| !s.is_empty()) {
        if let Some((k, v)) = pair.split_once('=') {
            query.insert(k.to_owned(), v.to_owned());
        }
    }

    let mut headers = HashMap::new();
    for _ in 0..MAX_HTTP_HEADER_LINES {
        let line = read_bounded_line(&mut reader, MAX_HTTP_LINE_BYTES, "read_header")?;
        if line.is_empty() || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    if content_len > MAX_HTTP_BODY_BYTES {
        return Err(McpError::InvalidConfig("HTTP body exceeds size cap".into()));
    }
    let mut body = vec![0_u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body).map_err(|e| McpError::Io {
            op: "read_body",
            detail: e.to_string(),
        })?;
    }

    Ok(ParsedHttpRequest {
        method,
        path: path.to_owned(),
        query,
        headers,
        body,
    })
}

fn write_jsonrpc_result(
    stream: &mut TcpStream,
    id: &Value,
    result: &Value,
) -> Result<(), McpError> {
    write_http_json(
        stream,
        200,
        "OK",
        &[],
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }),
    )
}

fn write_jsonrpc_error(
    stream: &mut TcpStream,
    id: &Value,
    code: i64,
    message: &str,
) -> Result<(), McpError> {
    write_http_json(
        stream,
        200,
        "OK",
        &[],
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message,
            }
        }),
    )
}

fn write_http_json(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    payload: &Value,
) -> Result<(), McpError> {
    let body = serde_json::to_vec(payload)
        .map_err(|e| McpError::Internal(format!("serialize http response: {e}")))?;
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(&body))
        .and_then(|()| stream.flush())
        .map_err(|e| McpError::Io {
            op: "write_response",
            detail: e.to_string(),
        })
}
