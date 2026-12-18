//! Core-owned Flash MCP Hub service (`McpService`).
//!
//! Coordinates:
//! - Canonical `mcpgw` config (`config.toml`) and state (`gateway.token`, `managed.json`, `pins/`,
//!   `backups/`, `traffic/YYYY-MM-DD.jsonl`)
//! - Hybrid Embedded / Attached gateway lifecycle (never conflicts with a live external `mcpgw`
//!   daemon on `:8137`, and starts zero background listeners unless `gateway_autostart = true` or
//!   explicitly started by the user)
//! - On-demand 500ms Live Watch tailer active ONLY while the Live Watch UI is open
//! - Flash Local MCP Server (`flash`) + Flash AI `@mcp` tool discovery & execution bridge

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use flash_mcp::acl::{
    McpToolDescriptor, RateLimiter, client_max_tools, is_tool_allowed, list_pin_drifts,
};
use flash_mcp::clients::list_clients;
use flash_mcp::config::{McpConfig, ServerSummary, load_config, save_config_preserving};
use flash_mcp::gateway::{EmbeddedGateway, GatewayLaunch};
use flash_mcp::paths::McpPaths;
use flash_mcp::token::{ensure_token, probe_gateway, read_token};
use flash_mcp::traffic::{
    CaptureMode, MAX_TRAFFIC_BODY_BYTES, append_traffic_event, count_today_traffic, make_event,
    redact_and_truncate_json, redact_and_truncate_text,
};
use flash_mcp::upstream::{
    LocalMcpHandler, attached_list_tools, attached_rpc, upstream_list_tools, upstream_rpc,
};
use serde::Serialize;
use serde_json::{Value as JsonValue, json};

use crate::core::mcp_local::FlashLocalMcpServer;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{SettingsSnapshot, Value};
use crate::sync::lock;

const AI_CLIENT_ID: &str = "flash-ai";
const DEFAULT_AI_MAX_TOOLS: usize = 40;
const AI_TOOL_TIMEOUT: Duration = Duration::from_secs(30);
const AI_TOOL_OUTPUT_CAP_BYTES: usize = 8 * 1024;

/// Live snapshot of `[mcp]` settings.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the independent [mcp] settings toggles directly"
)]
#[derive(Debug, Clone)]
pub struct McpSettings {
    /// Master enable switch.
    pub enabled: bool,
    /// Automatically start/attach gateway on launch (default `false`).
    pub gateway_autostart: bool,
    /// Loopback bind host (default `"127.0.0.1"`).
    pub bind_host: String,
    /// Gateway TCP port (default `8137`).
    pub port: u16,
    /// Require Bearer token auth on `/s/*` and `POST /mcp`.
    pub require_auth: bool,
    /// Expose Flash Local MCP Server read tools.
    pub local_server_enabled: bool,
    /// Expose Flash Local MCP Server mutating write tools.
    pub local_server_write_enabled: bool,
    /// Allow Flash AI `@mcp` tool calling (always approval-gated).
    pub ai_tools_enabled: bool,
    /// Traffic capture mode (`"off"` or `"redacted"`).
    pub capture_mode: CaptureMode,
    /// Optional explicit `config.toml` override path.
    pub config_path: String,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            gateway_autostart: false,
            bind_host: "127.0.0.1".into(),
            port: 8137,
            require_auth: true,
            local_server_enabled: true,
            local_server_write_enabled: false,
            ai_tools_enabled: true,
            capture_mode: CaptureMode::Redacted,
            config_path: String::new(),
        }
    }
}

impl McpSettings {
    /// Reads `[mcp]` keys from a live `SettingsSnapshot`.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let mut out = Self::default();
        let Some(table) = snap.section("mcp") else {
            return out;
        };
        if let Some(v) = table.get("enabled").and_then(Value::as_bool) {
            out.enabled = v;
        }
        if let Some(v) = table.get("gateway_autostart").and_then(Value::as_bool) {
            out.gateway_autostart = v;
        }
        if let Some(s) = table.get("bind_host").and_then(Value::as_str)
            && flash_mcp::token::is_loopback_host(s)
        {
            s.trim().clone_into(&mut out.bind_host);
        }
        if let Some(p) = table.get("port").and_then(Value::as_integer)
            && let Ok(port) = u16::try_from(p)
            && port >= 1024
        {
            out.port = port;
        }
        if let Some(v) = table.get("require_auth").and_then(Value::as_bool) {
            out.require_auth = v;
        }
        if let Some(v) = table.get("local_server_enabled").and_then(Value::as_bool) {
            out.local_server_enabled = v;
        }
        if let Some(v) = table
            .get("local_server_write_enabled")
            .and_then(Value::as_bool)
        {
            out.local_server_write_enabled = v;
        }
        if let Some(v) = table.get("ai_tools_enabled").and_then(Value::as_bool) {
            out.ai_tools_enabled = v;
        }
        if let Some(s) = table.get("capture_mode").and_then(Value::as_str) {
            out.capture_mode = CaptureMode::parse(s);
        }
        if let Some(s) = table.get("config_path").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.config_path);
        }
        out
    }
}

/// Qualified tool descriptor returned to Flash AI `@mcp` sessions.
#[derive(Debug, Clone)]
pub struct AiMcpTool {
    /// Qualified LLM function name (`mcp__<server>__<tool>`).
    pub wire_name: String,
    /// Owning MCP server name.
    pub server: String,
    /// Unprefixed MCP tool name.
    pub tool: String,
    /// Tool description.
    pub description: String,
    /// Tool input JSON Schema.
    pub input_schema: JsonValue,
    /// True when the tool is mutating/destructive.
    pub is_mutating: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GatewayMode {
    Stopped,
    Embedded,
    Attached,
}

impl GatewayMode {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Embedded => "embedded",
            Self::Attached => "attached",
        }
    }
}

pub(super) struct WatchTailer {
    pub(super) stop: Arc<AtomicBool>,
    pub(super) handle: Option<JoinHandle<()>>,
}

impl WatchTailer {
    pub(super) fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub(crate) struct McpInner {
    pub(crate) settings: McpSettings,
    pub(crate) paths: McpPaths,
    pub(super) config: Arc<ArcSwap<McpConfig>>,
    pub(super) mode: GatewayMode,
    pub(super) active_port: u16,
    pub(super) gateway: Option<EmbeddedGateway>,
    pub(crate) local_server: Option<Arc<FlashLocalMcpServer>>,
    pub(super) shared: Option<Arc<Shared>>,
    pub(super) watch_tailer: Option<WatchTailer>,
    pub(super) cached_tools: HashMap<String, Vec<McpToolDescriptor>>,
    version: String,
}

/// Core-owned Flash MCP Hub service.
pub struct McpService {
    pub(crate) inner: Arc<Mutex<McpInner>>,
    ai_limiter: RateLimiter,
}

impl McpService {
    /// Creates an idle `McpService` with zero background threads or sockets.
    #[must_use]
    pub fn new(flash_version: String) -> Self {
        let settings = McpSettings::default();
        let paths = McpPaths::resolve(None);
        Self {
            inner: Arc::new(Mutex::new(McpInner {
                settings,
                paths,
                config: Arc::new(ArcSwap::from_pointee(McpConfig::default())),
                mode: GatewayMode::Stopped,
                active_port: 8137,
                gateway: None,
                local_server: None,
                shared: None,
                watch_tailer: None,
                cached_tools: HashMap::new(),
                version: flash_version,
            })),
            ai_limiter: RateLimiter::default(),
        }
    }

    /// Attaches the search notice bus, built-in local server, and initial `[mcp]` settings.
    pub(crate) fn attach(
        &self,
        shared: Arc<Shared>,
        local_server: Arc<FlashLocalMcpServer>,
        settings: McpSettings,
    ) {
        let autostart = settings.enabled && settings.gateway_autostart;
        {
            let mut g = lock(&self.inner);
            g.shared = Some(shared);
            local_server.set_flags(
                settings.local_server_enabled,
                settings.local_server_write_enabled,
            );
            g.local_server = Some(local_server);
            g.paths = resolve_paths(&settings);
            g.active_port = settings.port;
            if let Ok(cfg) = load_config(&g.paths.config_path) {
                g.config.store(Arc::new(cfg));
            }
            g.settings = settings;
        }
        if autostart {
            let _ = self.start_gateway_internal(None);
        }
    }

    /// Applies live `[mcp]` settings updates.
    pub fn on_settings_changed(&self, snap: &SettingsSnapshot) {
        let next = McpSettings::from_snapshot(snap);
        let shared = {
            let mut g = lock(&self.inner);
            let paths_changed = g.settings.config_path != next.config_path;
            if let Some(local) = &g.local_server {
                local.set_flags(next.local_server_enabled, next.local_server_write_enabled);
            }
            if let Some(gw) = &g.gateway {
                gw.set_require_auth(next.require_auth);
                gw.set_capture_mode(next.capture_mode);
            }
            if paths_changed {
                g.paths = resolve_paths(&next);
                if let Ok(cfg) = load_config(&g.paths.config_path) {
                    g.config.store(Arc::new(cfg));
                }
            }
            g.settings = next;
            if g.gateway.is_none() {
                g.active_port = g.settings.port;
            }
            g.shared.clone()
        };
        emit_mcp_changed(shared.as_ref());
    }

    /// Stops any running embedded gateway and Live Watch tailer during shutdown.
    pub fn shutdown(&self) {
        let mut g = lock(&self.inner);
        if let Some(mut tailer) = g.watch_tailer.take() {
            tailer.stop();
        }
        if let Some(mut gw) = g.gateway.take() {
            gw.stop();
        }
        g.mode = GatewayMode::Stopped;
    }

    /// Serializes the top-level Flash MCP Hub state snapshot as JSON.
    /// Never includes bearer tokens, env values, HTTP headers, or OAuth secrets.
    pub fn state_json(&self) -> Result<String, Error> {
        let (settings, paths, cfg, mode, active_port, local_tools_count, cached_tool_total) = {
            let g = lock(&self.inner);
            let cfg = g.config.load_full();
            let local_cnt = g.local_server.as_ref().map_or(0, |l| l.list_tools().len());
            let cached_cnt: usize = g.cached_tools.values().map(Vec::len).sum();
            (
                g.settings.clone(),
                g.paths.clone(),
                cfg,
                g.mode,
                g.active_port,
                local_cnt,
                cached_cnt,
            )
        };

        let has_token = read_token(&paths).ok().flatten().is_some();
        let servers: Vec<ServerSummary> = cfg
            .servers
            .iter()
            .map(|(name, s)| s.summary(name))
            .collect();
        let enabled_servers = servers.iter().filter(|s| s.enabled).count();
        let clients = list_clients(&paths, &cfg);
        let synced_clients = clients.iter().filter(|c| c.synced).count();
        let watch_events = count_today_traffic(&paths);
        let drifts = list_pin_drifts(&paths);
        let drift_warnings = drifts.len();

        to_json(&json!({
            "mode": mode.as_str(),
            "enabled": settings.enabled,
            "running": mode != GatewayMode::Stopped,
            "bind_host": settings.bind_host,
            "port": active_port,
            "require_auth": settings.require_auth || cfg.gateway.require_token,
            "has_token": has_token,
            "local_server_enabled": settings.local_server_enabled,
            "local_server_write_enabled": settings.local_server_write_enabled,
            "ai_tools_enabled": settings.ai_tools_enabled,
            "capture_mode": settings.capture_mode.as_str(),
            "config_path": paths.config_path.display().to_string(),
            "servers": servers,
            "clients": clients,
            "drifts": drifts,
            "counts": {
                "servers": cfg.servers.len(),
                "enabled_servers": enabled_servers,
                "tools": local_tools_count + cached_tool_total,
                "synced_clients": synced_clients,
                "watch_events": watch_events,
                "drift_warnings": drift_warnings,
            }
        }))
    }

    /// Dispatches one JSON-encoded MCP Hub command (`{"op": ...}`) and returns its JSON reply.
    pub fn handle_command_json(&self, raw: &str) -> Result<String, Error> {
        let v: JsonValue = serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
            what: "mcp command json",
        })?;
        let op = v
            .get("op")
            .and_then(JsonValue::as_str)
            .ok_or(Error::InvalidArgument { what: "op" })?;

        match op {
            "state" => self.state_json(),
            "gateway_start" => self.op_gateway_start(&v),
            "gateway_stop" => self.op_gateway_stop(),
            "gateway_restart" => self.op_gateway_restart(&v),
            "gateway_probe" => self.op_gateway_probe(),
            "token_rotate" => self.op_token_rotate(),
            "token_copy" => self.op_token_copy(),
            "server_list" => self.op_server_list(),
            "server_save" => self.op_server_save(&v),
            "server_delete" => self.op_server_delete(&v),
            "server_toggle" => self.op_server_toggle(&v),
            "server_probe" => self.op_server_probe(&v),
            "server_accept_pin" => self.op_server_accept_pin(&v),
            "client_list" => self.op_client_list(),
            "client_sync_preview" => self.op_client_sync_preview(&v),
            "client_sync_apply" => self.op_client_sync_apply(&v),
            "client_eject" => self.op_client_eject(&v),
            "acl_get" => self.op_acl_get(),
            "acl_save" => self.op_acl_save(&v),
            "watch_recent" => self.op_watch_recent(&v),
            "watch_set_active" => self.op_watch_set_active(&v),
            "doctor_run" => self.op_doctor_run(&v),
            "local_tools_list" => self.op_local_tools_list(),
            _ => Err(Error::InvalidArgument { what: "op" }),
        }
    }

    /// Returns ACL-filtered MCP tools available for Flash AI (`client = "flash-ai"`), optionally
    /// restricted to one server (`@mcp:<server>`).
    #[must_use]
    pub fn list_ai_tools(&self, server_filter: Option<&str>) -> Vec<AiMcpTool> {
        let (ai_enabled, paths, cfg, mode, bind_host, port, local_server) = {
            let g = lock(&self.inner);
            (
                g.settings.enabled && g.settings.ai_tools_enabled,
                g.paths.clone(),
                g.config.load_full(),
                g.mode,
                g.settings.bind_host.clone(),
                g.active_port,
                g.local_server.clone(),
            )
        };
        if !ai_enabled {
            return Vec::new();
        }
        let max_tools = client_max_tools(&cfg, Some(AI_CLIENT_ID)).unwrap_or(DEFAULT_AI_MAX_TOOLS);
        let mut out = Vec::new();

        // 1. Built-in Flash Local MCP Server ("flash")
        let want_flash = server_filter.is_none_or(|f| f.eq_ignore_ascii_case("flash"));
        if want_flash && let Some(local) = &local_server {
            for t in local.list_tools() {
                if !is_tool_allowed(&cfg, "flash", Some(AI_CLIENT_ID), &t.name) {
                    continue;
                }
                out.push(AiMcpTool {
                    wire_name: qualify_ai_tool("flash", &t.name),
                    server: "flash".into(),
                    tool: t.name,
                    description: t.description,
                    input_schema: t.input_schema,
                    is_mutating: t.is_mutating,
                });
                if out.len() >= max_tools {
                    return out;
                }
            }
        }

        // 2. Configured upstream servers (via Attached gateway if attached, else direct/cached)
        let token = read_token(&paths).ok().flatten();
        let base_url = format!("http://{bind_host}:{port}");
        for (srv_name, srv) in &cfg.servers {
            if !srv.enabled {
                continue;
            }
            if let Some(filter) = server_filter
                && !srv_name.eq_ignore_ascii_case(filter)
            {
                continue;
            }
            let tools = if mode == GatewayMode::Attached {
                attached_list_tools(
                    &base_url,
                    srv_name,
                    Some(AI_CLIENT_ID),
                    token.as_ref(),
                    Duration::from_secs(5),
                )
                .unwrap_or_default()
            } else {
                lock(&self.inner)
                    .cached_tools
                    .get(srv_name)
                    .cloned()
                    .unwrap_or_else(|| {
                        upstream_list_tools(srv, Duration::from_secs(5)).unwrap_or_default()
                    })
            };
            for t in tools {
                if !is_tool_allowed(&cfg, srv_name, Some(AI_CLIENT_ID), &t.name) {
                    continue;
                }
                out.push(AiMcpTool {
                    wire_name: qualify_ai_tool(srv_name, &t.name),
                    server: srv_name.clone(),
                    tool: t.name,
                    description: t.description,
                    input_schema: t.input_schema,
                    is_mutating: t.is_mutating,
                });
                if out.len() >= max_tools {
                    return out;
                }
            }
        }
        out
    }

    /// Executes one user-approved MCP tool call for Flash AI (`client = "flash-ai"`), enforcing
    /// ACL + rate limiting + 30s timeout + 8KB output cap + redacted traffic event recording.
    pub fn call_ai_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: &JsonValue,
    ) -> Result<String, Error> {
        let (paths, cfg, mode, bind_host, port, capture_mode, local_server) = {
            let g = lock(&self.inner);
            if !g.settings.enabled || !g.settings.ai_tools_enabled {
                return Err(Error::InvalidArgument {
                    what: "MCP AI tools are disabled",
                });
            }
            (
                g.paths.clone(),
                g.config.load_full(),
                g.mode,
                g.settings.bind_host.clone(),
                g.active_port,
                g.settings.capture_mode,
                g.local_server.clone(),
            )
        };

        if !is_tool_allowed(&cfg, server, Some(AI_CLIENT_ID), tool) {
            let mut ev = make_event(server, Some(AI_CLIENT_ID), Some(tool), "denied", 0, false);
            ev.error = Some("tool denied by flash-ai ACL".into());
            append_traffic_event(&paths, capture_mode, &ev);
            return Err(Error::InvalidArgument {
                what: "tool denied by MCP access control",
            });
        }
        let cpm = cfg.servers.get(server).and_then(|s| s.calls_per_minute);
        if !self.ai_limiter.check_and_record(server, cpm) {
            let mut ev = make_event(
                server,
                Some(AI_CLIENT_ID),
                Some(tool),
                "throttled",
                0,
                false,
            );
            ev.error = Some("rate limit exceeded".into());
            append_traffic_event(&paths, capture_mode, &ev);
            return Err(Error::InvalidArgument {
                what: "MCP server rate limit exceeded",
            });
        }

        let started = Instant::now();
        let res = if server == "flash" && !cfg.servers.contains_key("flash") {
            local_server.as_ref().map_or_else(
                || {
                    Err(flash_mcp::McpError::Disabled(
                        "local server disabled".into(),
                    ))
                },
                |l| l.call_tool(tool, arguments),
            )
        } else if mode == GatewayMode::Attached {
            let token = read_token(&paths).ok().flatten();
            let base = format!("http://{bind_host}:{port}");
            attached_rpc(
                &base,
                server,
                Some(AI_CLIENT_ID),
                token.as_ref(),
                "tools/call",
                &json!({ "name": tool, "arguments": arguments }),
                AI_TOOL_TIMEOUT,
            )
        } else if let Some(srv) = cfg.servers.get(server) {
            upstream_rpc(
                srv,
                "tools/call",
                &json!({ "name": tool, "arguments": arguments }),
                AI_TOOL_TIMEOUT,
            )
        } else {
            Err(flash_mcp::McpError::NotFound(server.to_owned()))
        };

        let dur = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        let args_preview =
            redact_and_truncate_json(arguments, &cfg.capture.redact, MAX_TRAFFIC_BODY_BYTES);
        match res {
            Ok(val) => {
                let mut ev = make_event(server, Some(AI_CLIENT_ID), Some(tool), "call", dur, true);
                ev.args = Some(args_preview);
                ev.response = Some(redact_and_truncate_json(
                    &val,
                    &cfg.capture.redact,
                    MAX_TRAFFIC_BODY_BYTES,
                ));
                append_traffic_event(&paths, capture_mode, &ev);
                Ok(extract_tool_output_capped(&val, AI_TOOL_OUTPUT_CAP_BYTES))
            }
            Err(e) => {
                let mut ev = make_event(server, Some(AI_CLIENT_ID), Some(tool), "call", dur, false);
                ev.args = Some(args_preview);
                ev.error = Some(redact_and_truncate_text(
                    &e.to_string(),
                    &cfg.capture.redact,
                    240,
                ));
                append_traffic_event(&paths, capture_mode, &ev);
                Err(map_mcp_err(&e))
            }
        }
    }

    /// Checks whether `(server, tool)` is currently allowed for `flash-ai` ACL.
    #[must_use]
    pub fn is_ai_tool_allowed(&self, server: &str, tool: &str) -> bool {
        let cfg = lock(&self.inner).config.load_full();
        is_tool_allowed(&cfg, server, Some(AI_CLIENT_ID), tool)
    }

    /// Returns the sorted names of all currently enabled upstream MCP servers in the Global Hub.
    #[must_use]
    pub(crate) fn enabled_server_names(&self) -> Vec<String> {
        let cfg = {
            let g = lock(&self.inner);
            if !g.settings.enabled {
                return Vec::new();
            }
            g.config.load_full()
        };
        cfg.servers
            .iter()
            .filter(|(_, srv)| srv.enabled)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Builds loopback MCP Gateway proxy endpoints (`/s/<server>`) for a Sparks run, starting or
    /// attaching the embedded loopback gateway lazily on demand if `>= 1` endpoints are required.
    ///
    /// Upstream API keys, OAuth credentials, and stdio env vars never leave `flash-mcp`.
    /// When `allow_write` is `false` (e.g. `InteractionMode::Plan`, `ApprovalPolicy::ReadOnly`,
    /// or `mcp_write_enabled == false`), upstream `/s/<name>` endpoints are withheld so external
    /// CLI/ACP drivers cannot bypass Flash's read-only ceiling via mutating upstream MCP tools.
    #[must_use]
    pub(crate) fn build_agent_gateway_endpoints(
        &self,
        server_names: &[String],
        allow_write: bool,
        allow_flash_personal: bool,
    ) -> Vec<flash_agents::McpGatewayEndpoint> {
        // The local MCP gateway uses a single master bearer token that also authorizes `/s/flash`.
        // Never hand that unscoped token to a remote-originated external CLI/ACP subprocess.
        if !allow_flash_personal {
            return Vec::new();
        }
        let attach_upstream = allow_write && !server_names.is_empty();
        let (enabled, include_flash, is_stopped) = {
            let g = lock(&self.inner);
            let include_flash = g.settings.local_server_enabled
                && (!g.settings.local_server_write_enabled || allow_write);
            (
                g.settings.enabled,
                include_flash,
                g.mode == GatewayMode::Stopped,
            )
        };
        if !enabled || (!include_flash && !attach_upstream) {
            return Vec::new();
        }
        if is_stopped && self.start_gateway_internal(None).is_err() {
            return Vec::new();
        }
        let (mode, bind_host, port, paths, cfg) = {
            let g = lock(&self.inner);
            (
                g.mode,
                g.settings.bind_host.clone(),
                g.active_port,
                g.paths.clone(),
                g.config.load_full(),
            )
        };
        if mode == GatewayMode::Stopped {
            return Vec::new();
        }
        let token = read_token(&paths)
            .ok()
            .flatten()
            .map(|t| t.expose().to_owned());

        let mut endpoints = Vec::new();
        if include_flash {
            endpoints.push(flash_agents::McpGatewayEndpoint {
                name: "flash".to_owned(),
                url: format!("http://{bind_host}:{port}/s/flash"),
                bearer_token: token.clone(),
            });
        }
        if attach_upstream {
            for name in server_names {
                if name != "flash" && cfg.servers.get(name).is_some_and(|s| s.enabled) {
                    endpoints.push(flash_agents::McpGatewayEndpoint {
                        name: name.clone(),
                        url: format!("http://{bind_host}:{port}/s/{name}"),
                        bearer_token: token.clone(),
                    });
                }
            }
        }
        endpoints
    }

    pub(super) fn start_gateway_internal(
        &self,
        port_override: Option<u16>,
    ) -> Result<GatewayMode, Error> {
        let (paths, bind_host, port, require_auth, capture_mode, config, local, version, shared) = {
            let g = lock(&self.inner);
            if g.gateway.is_some() {
                return Ok(GatewayMode::Embedded);
            }
            let port = port_override.unwrap_or(g.settings.port);
            if let Ok(fresh) = load_config(&g.paths.config_path) {
                g.config.store(Arc::new(fresh));
            }
            (
                g.paths.clone(),
                g.settings.bind_host.clone(),
                port,
                g.settings.require_auth,
                g.settings.capture_mode,
                Arc::clone(&g.config),
                g.local_server
                    .as_ref()
                    .map(|l| Arc::clone(l) as Arc<dyn LocalMcpHandler>),
                g.version.clone(),
                g.shared.clone(),
            )
        };

        // Check if an external `mcpgw` daemon is already running on `bind_host:port` (skip probe on ephemeral port 0).
        if port != 0 {
            let probe = probe_gateway(&paths, &bind_host, port);
            if probe.reachable && probe.is_external {
                {
                    let mut g = lock(&self.inner);
                    g.mode = GatewayMode::Attached;
                    g.active_port = port;
                }
                emit_mcp_changed(shared.as_ref());
                return Ok(GatewayMode::Attached);
            }
        }

        let token = ensure_token(&paths).map_err(|e| map_mcp_err(&e))?;
        let gw = EmbeddedGateway::start(GatewayLaunch {
            paths,
            bind_host,
            port,
            require_auth,
            token: Some(token),
            capture_mode,
            config,
            local_server: local,
            version,
        })
        .map_err(|e| map_mcp_err(&e))?;
        let bound_port = gw.local_addr().port();

        {
            let mut g = lock(&self.inner);
            g.gateway = Some(gw);
            g.mode = GatewayMode::Embedded;
            g.active_port = bound_port;
        }
        emit_mcp_changed(shared.as_ref());
        Ok(GatewayMode::Embedded)
    }

    pub(super) fn reload_config(&self) -> Result<McpConfig, Error> {
        let paths = lock(&self.inner).paths.clone();
        let cfg = load_config(&paths.config_path).map_err(|e| map_mcp_err(&e))?;
        lock(&self.inner).config.store(Arc::new(cfg.clone()));
        Ok(cfg)
    }

    pub(super) fn save_and_publish_config(&self, cfg: McpConfig) -> Result<(), Error> {
        let (paths, shared) = {
            let g = lock(&self.inner);
            (g.paths.clone(), g.shared.clone())
        };
        save_config_preserving(&paths.config_path, &cfg).map_err(|e| map_mcp_err(&e))?;
        lock(&self.inner).config.store(Arc::new(cfg));
        emit_mcp_changed(shared.as_ref());
        Ok(())
    }
}

/// Formats a qualified Flash AI tool name `mcp__<server>__<tool>`.
#[must_use]
pub fn qualify_ai_tool(server: &str, tool: &str) -> String {
    let s = sanitize_tool_part(server);
    let t = sanitize_tool_part(tool);
    format!("mcp__{s}__{t}")
}

fn sanitize_tool_part(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn extract_tool_output_capped(result: &JsonValue, max_bytes: usize) -> String {
    let raw = if let Some(arr) = result.get("content").and_then(JsonValue::as_array) {
        let parts: Vec<&str> = arr
            .iter()
            .filter_map(|item| item.get("text").and_then(JsonValue::as_str))
            .collect();
        if parts.is_empty() {
            serde_json::to_string(result).unwrap_or_default()
        } else {
            parts.join("\n")
        }
    } else {
        serde_json::to_string(result).unwrap_or_default()
    };
    if raw.len() <= max_bytes {
        return raw;
    }
    let suffix = "\n…[output capped at 8KB]";
    let budget = max_bytes.saturating_sub(suffix.len());
    let mut end = 0;
    for (idx, ch) in raw.char_indices() {
        if idx + ch.len_utf8() > budget {
            break;
        }
        end = idx + ch.len_utf8();
    }
    let mut out = String::with_capacity(end + suffix.len());
    out.push_str(&raw[..end]);
    out.push_str(suffix);
    out
}

fn resolve_paths(settings: &McpSettings) -> McpPaths {
    let override_str = settings.config_path.trim();
    if override_str.is_empty() {
        McpPaths::resolve(None)
    } else {
        McpPaths::resolve(Some(override_str))
    }
}

pub(super) fn parse_string_vec(val: Option<&JsonValue>) -> Option<Vec<String>> {
    val.and_then(JsonValue::as_array).map(|arr| {
        arr.iter()
            .filter_map(JsonValue::as_str)
            .map(str::to_owned)
            .collect()
    })
}

pub(super) fn parse_string_map(val: Option<&JsonValue>) -> Option<BTreeMap<String, String>> {
    val.and_then(JsonValue::as_object).map(|obj| {
        obj.iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
            .collect()
    })
}

pub(super) fn emit_mcp_changed(shared: Option<&Arc<Shared>>) {
    if let Some(s) = shared {
        s.post(Notice::McpChanged);
    }
}

pub(super) fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::Internal {
        message: "serializing mcp json".into(),
    })
}

pub(super) fn map_mcp_err(err: &flash_mcp::McpError) -> Error {
    match err {
        flash_mcp::McpError::InvalidConfig(_) | flash_mcp::McpError::Security(_) => {
            Error::InvalidArgument {
                what: "mcp request",
            }
        }
        flash_mcp::McpError::NotFound(_) => Error::NotFound {
            what: "mcp resource",
        },
        _ => Error::Internal {
            message: err.to_string(),
        },
    }
}
