//! Core-owned Flash MCP Hub service (`McpService`).
//!
//! Coordinates:
//! - Canonical `mcpgw` config (`config.toml`) and state (`gateway.token`, `managed.json`, `pins/`,
//!   `backups/`, `traffic/YYYY-MM-DD.jsonl`)
//! - Hybrid Embedded / Attached gateway lifecycle (never conflicts with a live external `mcpgw`
//!   daemon on `:8137`, and starts zero background listeners unless `gateway_autostart = true` or
//!   explicitly started by the user)
//! - On-demand 500ms Live Watch tailer active ONLY while the Live Watch UI is open
//! - Flash Local MCP Server (`flash`)

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use arc_swap::ArcSwap;
use flash_mcp::acl::{McpToolDescriptor, list_pin_drifts};
use flash_mcp::clients::list_clients;
use flash_mcp::config::{McpConfig, ServerSummary, load_config, save_config_preserving};
use flash_mcp::gateway::{EmbeddedGateway, GatewayLaunch};
use flash_mcp::paths::McpPaths;
use flash_mcp::token::{ensure_token, probe_gateway, read_token};
use flash_mcp::traffic::{CaptureMode, count_today_traffic};
use flash_mcp::upstream::LocalMcpHandler;
use serde::Serialize;
use serde_json::{Value as JsonValue, json};

use crate::core::mcp_local::FlashLocalMcpServer;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{SettingsSnapshot, Value};
use crate::sync::lock;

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
