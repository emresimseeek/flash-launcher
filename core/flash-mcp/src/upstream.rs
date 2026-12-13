//! MCP JSON-RPC 2.0 upstream execution for stdio child processes, HTTP Streamable HTTP endpoints,
//! external attached `mcpgw` daemons, and the in-process Flash Local MCP Server.
//!
//! Security invariants:
//! - Stdio `command` and HTTP `headers_command` are spawned strictly via argv (`Command::new`),
//!   with zero shell interpolation.
//! - Never log tool arguments, tool outputs, environment values, or Authorization headers.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::McpError;
use crate::acl::McpToolDescriptor;
use crate::config::{ServerConfig, ServerTransport};
use crate::token::GatewayToken;

const PROTOCOL_VERSION: &str = "2025-03-26";
const DEFAULT_UPSTREAM_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_HTTP_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PAGINATION_PAGES: usize = 16;

/// In-process local MCP server handler (implemented by `flash-core` for the built-in `flash`
/// server exposing Notes, Tasks, Calendar, Clipboard, Snippets, File Search, and Window Layouts).
pub trait LocalMcpHandler: Send + Sync {
    /// Returns true when the local MCP server is currently enabled.
    fn is_enabled(&self) -> bool;

    /// Lists all tools exposed by the built-in local server.
    fn list_tools(&self) -> Vec<McpToolDescriptor>;

    /// Invokes one local tool and returns an MCP `tools/call` `result` object
    /// (`{"content": [{"type": "text", "text": "..."}], "isError": false}`).
    fn call_tool(&self, name: &str, arguments: &Value) -> Result<Value, McpError>;
}

/// Calls `tools/list` (merging pagination cursors) on an upstream MCP server.
pub fn upstream_list_tools(
    server: &ServerConfig,
    timeout: Duration,
) -> Result<Vec<McpToolDescriptor>, McpError> {
    let timeout = if timeout.is_zero() {
        DEFAULT_UPSTREAM_TIMEOUT
    } else {
        timeout
    };
    match &server.transport {
        ServerTransport::Stdio { command, args, env } => {
            stdio_list_tools(command, args, env, timeout)
        }
        ServerTransport::Http {
            url,
            headers_command,
            headers,
            ..
        } => {
            let merged_headers = resolve_http_headers(headers, headers_command)?;
            http_list_tools(url, &merged_headers, timeout)
        }
    }
}

/// Forwards an arbitrary MCP JSON-RPC 2.0 request (`tools/call`, `resources/*`, `prompts/*`,
/// `completion/complete`) to an upstream server and returns its JSON-RPC `result` value.
pub fn upstream_rpc(
    server: &ServerConfig,
    method: &str,
    params: &Value,
    timeout: Duration,
) -> Result<Value, McpError> {
    let timeout = if timeout.is_zero() {
        DEFAULT_UPSTREAM_TIMEOUT
    } else {
        timeout
    };
    match &server.transport {
        ServerTransport::Stdio { command, args, env } => {
            stdio_rpc(command, args, env, method, params, timeout)
        }
        ServerTransport::Http {
            url,
            headers_command,
            headers,
            ..
        } => {
            let merged_headers = resolve_http_headers(headers, headers_command)?;
            http_rpc(url, &merged_headers, method, params, timeout)
        }
    }
}

/// Lists tools via an already-running external `mcpgw` gateway (`http://<host>:<port>/s/<server>`).
pub fn attached_list_tools(
    gateway_base_url: &str,
    server_name: &str,
    client_kind: Option<&str>,
    token: Option<&GatewayToken>,
    timeout: Duration,
) -> Result<Vec<McpToolDescriptor>, McpError> {
    let url = attached_endpoint(gateway_base_url, server_name, client_kind);
    let mut headers = BTreeMap::new();
    if let Some(tok) = token {
        headers.insert("Authorization".into(), format!("Bearer {}", tok.expose()));
    }
    http_list_tools(&url, &headers, timeout)
}

/// Invokes a JSON-RPC method via an already-running external `mcpgw` gateway.
pub fn attached_rpc(
    gateway_base_url: &str,
    server_name: &str,
    client_kind: Option<&str>,
    token: Option<&GatewayToken>,
    method: &str,
    params: &Value,
    timeout: Duration,
) -> Result<Value, McpError> {
    let url = attached_endpoint(gateway_base_url, server_name, client_kind);
    let mut headers = BTreeMap::new();
    if let Some(tok) = token {
        headers.insert("Authorization".into(), format!("Bearer {}", tok.expose()));
    }
    http_rpc(&url, &headers, method, params, timeout)
}

fn attached_endpoint(base: &str, server: &str, client: Option<&str>) -> String {
    let trimmed = base.trim_end_matches('/');
    match client.map(str::trim).filter(|s| !s.is_empty()) {
        Some(c) => format!("{trimmed}/s/{server}?client={c}"),
        None => format!("{trimmed}/s/{server}"),
    }
}

fn stdio_list_tools(
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    timeout: Duration,
) -> Result<Vec<McpToolDescriptor>, McpError> {
    let mut child = spawn_stdio(command, args, env)?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| McpError::Upstream("stdio child missing stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| McpError::Upstream("stdio child missing stdout".into()))?;
    let (line_rx, reader_handle) = spawn_bounded_stdio_reader(stdout)?;
    let deadline = Instant::now() + timeout;

    let result = (|| {
        stdio_handshake(&mut stdin, &line_rx, deadline)?;
        let mut all_tools = Vec::new();
        let mut cursor: Option<String> = None;
        for page in 0..MAX_PAGINATION_PAGES {
            let req_id = 10 + i64::try_from(page).unwrap_or(0);
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let res = stdio_exchange(
                &mut stdin,
                &line_rx,
                req_id,
                "tools/list",
                &params,
                deadline,
            )?;
            all_tools.extend(parse_tools_array(&res));
            cursor = res
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(all_tools)
    })();

    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    drop(line_rx);
    let _ = reader_handle.join();
    result
}

fn stdio_rpc(
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    method: &str,
    params: &Value,
    timeout: Duration,
) -> Result<Value, McpError> {
    let mut child = spawn_stdio(command, args, env)?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| McpError::Upstream("stdio child missing stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| McpError::Upstream("stdio child missing stdout".into()))?;
    let (line_rx, reader_handle) = spawn_bounded_stdio_reader(stdout)?;
    let deadline = Instant::now() + timeout;

    let result = (|| {
        stdio_handshake(&mut stdin, &line_rx, deadline)?;
        stdio_exchange(&mut stdin, &line_rx, 2, method, params, deadline)
    })();

    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    drop(line_rx);
    let _ = reader_handle.join();
    result
}

type StdioLineRx = std::sync::mpsc::Receiver<Result<String, String>>;

fn spawn_bounded_stdio_reader(
    stdout: std::process::ChildStdout,
) -> Result<(StdioLineRx, std::thread::JoinHandle<()>), McpError> {
    let (line_tx, line_rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(64);
    let handle = std::thread::Builder::new()
        .name("flash-mcp-stdio-read".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut buf = Vec::new();
                let limit = u64::try_from(MAX_STDIO_LINE_BYTES + 1).unwrap_or(u64::MAX);
                match reader.by_ref().take(limit).read_until(b'\n', &mut buf) {
                    Ok(0) => break,
                    Ok(n) if n > MAX_STDIO_LINE_BYTES => {
                        let _ = line_tx.send(Err("stdio response line exceeds size cap".into()));
                        break;
                    }
                    Ok(_) => {
                        if let Ok(s) = String::from_utf8(buf) {
                            if line_tx.send(Ok(s)).is_err() {
                                break;
                            }
                        } else {
                            let _ = line_tx.send(Err("stdio response line is not UTF-8".into()));
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = line_tx.send(Err(format!("stdio read error: {e}")));
                        break;
                    }
                }
            }
        })
        .map_err(|e| McpError::Upstream(format!("failed to spawn stdio reader: {e}")))?;
    Ok((line_rx, handle))
}

fn spawn_stdio(
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
) -> Result<std::process::Child, McpError> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(McpError::InvalidConfig(
            "stdio server command must not be empty".into(),
        ));
    }
    let mut cmd = Command::new(trimmed);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.spawn()
        .map_err(|e| McpError::Upstream(format!("failed to spawn '{trimmed}': {e}")))
}

const MAX_STDIO_LINE_BYTES: usize = 4 * 1024 * 1024;

fn stdio_handshake<W: Write>(
    stdin: &mut W,
    lines: &std::sync::mpsc::Receiver<Result<String, String>>,
    deadline: Instant,
) -> Result<(), McpError> {
    let init_params = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {
            "name": "flash-mcp",
            "version": env!("CARGO_PKG_VERSION"),
        }
    });
    let _ = stdio_exchange(stdin, lines, 1, "initialize", &init_params, deadline)?;
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized",
        "params": {}
    });
    write_json_line(stdin, &notif)?;
    Ok(())
}

fn stdio_exchange<W: Write>(
    stdin: &mut W,
    lines: &std::sync::mpsc::Receiver<Result<String, String>>,
    id: i64,
    method: &str,
    params: &Value,
    deadline: Instant,
) -> Result<Value, McpError> {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    write_json_line(stdin, &req)?;

    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(McpError::Timeout(format!(
                "stdio upstream timed out waiting for {method}"
            )));
        }
        let remaining = deadline.saturating_duration_since(now);
        let line = match lines.recv_timeout(remaining) {
            Ok(Ok(line)) => line,
            Ok(Err(detail)) => return Err(McpError::Upstream(detail)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Err(McpError::Timeout(format!(
                    "stdio upstream timed out waiting for {method}"
                )));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(McpError::Upstream(
                    "stdio upstream closed stdout before responding".into(),
                ));
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if msg.get("id").and_then(Value::as_i64) != Some(id) {
            continue;
        }
        return unwrap_jsonrpc_response(&msg);
    }
}

fn write_json_line<W: Write>(writer: &mut W, payload: &Value) -> Result<(), McpError> {
    let mut line = serde_json::to_string(payload)
        .map_err(|e| McpError::Internal(format!("serialize json-rpc: {e}")))?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|e| McpError::Upstream(format!("stdio write error: {e}")))
}

fn http_list_tools(
    url: &str,
    headers: &BTreeMap<String, String>,
    timeout: Duration,
) -> Result<Vec<McpToolDescriptor>, McpError> {
    let agent = build_http_agent(timeout);
    let session_id = http_initialize(&agent, url, headers)?;
    let mut all_tools = Vec::new();
    let mut cursor: Option<String> = None;
    for page in 0..MAX_PAGINATION_PAGES {
        let params = match &cursor {
            Some(c) => json!({ "cursor": c }),
            None => json!({}),
        };
        let res = http_post_jsonrpc(
            &agent,
            url,
            headers,
            session_id.as_deref(),
            10 + i64::try_from(page).unwrap_or(0),
            "tools/list",
            &params,
        )?
        .0;
        all_tools.extend(parse_tools_array(&res));
        cursor = res
            .get("nextCursor")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(all_tools)
}

fn http_rpc(
    url: &str,
    headers: &BTreeMap<String, String>,
    method: &str,
    params: &Value,
    timeout: Duration,
) -> Result<Value, McpError> {
    let agent = build_http_agent(timeout);
    let session_id = http_initialize(&agent, url, headers)?;
    let (res, _) = http_post_jsonrpc(
        &agent,
        url,
        headers,
        session_id.as_deref(),
        2,
        method,
        params,
    )?;
    Ok(res)
}

fn http_initialize(
    agent: &ureq::Agent,
    url: &str,
    headers: &BTreeMap<String, String>,
) -> Result<Option<String>, McpError> {
    let init_params = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {
            "name": "flash-mcp",
            "version": env!("CARGO_PKG_VERSION"),
        }
    });
    let (_, session_id) =
        http_post_jsonrpc(agent, url, headers, None, 1, "initialize", &init_params)?;
    Ok(session_id)
}

/// Validates an MCP HTTP upstream URL: requires `https://` for remote hosts, allowing `http://`
/// only for loopback hosts (`localhost`, `127.0.0.0/8`, `::1`).
pub fn validate_http_upstream_url(url: &str) -> Result<(), McpError> {
    let trimmed = url.trim();
    let (is_http, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (false, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (true, r)
    } else {
        return Err(McpError::InvalidConfig(
            "MCP HTTP upstream URL must use https:// (or http:// on loopback)".into(),
        ));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(McpError::InvalidConfig(
            "MCP HTTP upstream URL has an invalid authority".into(),
        ));
    }
    let host = if let Some(after) = authority.strip_prefix('[') {
        after
            .split_once(']')
            .map(|(ip, _)| ip)
            .ok_or_else(|| McpError::InvalidConfig("invalid IPv6 host in upstream URL".into()))?
    } else if let Some((h, _)) = authority.rsplit_once(':') {
        h
    } else {
        authority
    };
    if host.is_empty() {
        return Err(McpError::InvalidConfig(
            "MCP HTTP upstream URL is missing a host".into(),
        ));
    }
    if is_http && !crate::token::is_loopback_host(host) {
        return Err(McpError::InvalidConfig(
            "MCP HTTP upstream URL must use https:// for non-loopback hosts".into(),
        ));
    }
    Ok(())
}

fn http_post_jsonrpc(
    agent: &ureq::Agent,
    url: &str,
    headers: &BTreeMap<String, String>,
    session_id: Option<&str>,
    id: i64,
    method: &str,
    params: &Value,
) -> Result<(Value, Option<String>), McpError> {
    validate_http_upstream_url(url)?;
    let body = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    }))
    .map_err(|e| McpError::Internal(format!("serialize json-rpc: {e}")))?;

    let mut req = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream");
    if let Some(sid) = session_id {
        req = req.header("Mcp-Session-Id", sid);
    }
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }

    let mut resp = req
        .send(body)
        .map_err(|e| McpError::Upstream(format!("HTTP upstream request failed: {e}")))?;
    let status = resp.status().as_u16();
    let returned_session = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|h| h.to_str().ok())
        .map(str::to_owned);
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_HTTP_RESPONSE_BYTES as u64)
        .read_to_vec()
        .map_err(|e| McpError::Upstream(format!("HTTP upstream read failed: {e}")))?;

    if !(200..300).contains(&status) {
        return Err(McpError::Upstream(format!(
            "HTTP upstream returned status {status}"
        )));
    }
    let text = String::from_utf8_lossy(&bytes);
    let msg = if content_type.contains("text/event-stream") {
        parse_sse_jsonrpc(&text, id)?
    } else {
        serde_json::from_str::<Value>(text.trim())
            .map_err(|e| McpError::Upstream(format!("invalid JSON-RPC response: {e}")))?
    };
    let result = unwrap_jsonrpc_response(&msg)?;
    Ok((
        result,
        returned_session.or_else(|| session_id.map(str::to_owned)),
    ))
}

fn parse_sse_jsonrpc(raw: &str, expected_id: i64) -> Result<Value, McpError> {
    let mut last_obj: Option<Value> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(data) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let payload = data.trim();
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(payload) {
            if v.get("id").and_then(Value::as_i64) == Some(expected_id) {
                return Ok(v);
            }
            last_obj = Some(v);
        }
    }
    last_obj.ok_or_else(|| McpError::Upstream("SSE stream contained no JSON-RPC payload".into()))
}

fn unwrap_jsonrpc_response(msg: &Value) -> Result<Value, McpError> {
    if let Some(err) = msg.get("error") {
        let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32000);
        let text = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("upstream JSON-RPC error");
        return Err(McpError::Upstream(format!("JSON-RPC {code}: {text}")));
    }
    Ok(msg.get("result").cloned().unwrap_or_else(|| json!({})))
}

fn parse_tools_array(result: &Value) -> Vec<McpToolDescriptor> {
    result
        .get("tools")
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let name = item.get("name").and_then(Value::as_str)?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    let description = item
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let input_schema = item
                        .get("inputSchema")
                        .or_else(|| item.get("input_schema"))
                        .cloned()
                        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                    let is_mutating = item
                        .get("annotations")
                        .and_then(|a| {
                            a.get("destructiveHint")
                                .and_then(Value::as_bool)
                                .or_else(|| {
                                    a.get("readOnlyHint").and_then(Value::as_bool).map(|ro| !ro)
                                })
                        })
                        .unwrap_or(false);
                    Some(McpToolDescriptor {
                        name: name.to_owned(),
                        description,
                        input_schema,
                        is_mutating,
                    })
                })
                .collect()
        })
}

fn resolve_http_headers(
    static_headers: &BTreeMap<String, String>,
    headers_command: &[String],
) -> Result<BTreeMap<String, String>, McpError> {
    let mut out = static_headers.clone();
    if let Some((prog, args)) = headers_command.split_first() {
        let trimmed = prog.trim();
        if !trimmed.is_empty() {
            let output = Command::new(trimmed)
                .args(args)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .map_err(|e| McpError::Upstream(format!("headers_command failed: {e}")))?;
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        if !key.is_empty() && !val.is_empty() {
                            out.insert(key.to_owned(), val.to_owned());
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

fn build_http_agent(timeout: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}
