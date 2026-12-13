//! JSON command handlers (`op_*`) for `McpService`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use flash_mcp::acl::{AclSnapshot, accept_tool_pins, check_tool_drift};
use flash_mcp::clients::{apply_client_sync, eject_clients, list_clients, preview_client_sync};
use flash_mcp::config::{
    ClientRule, ServerAuthConfig, ServerConfig, ServerSummary, ServerTransport, ToolRules,
    validate_server_name,
};
use flash_mcp::doctor::run_doctor;
use flash_mcp::token::{ensure_token, probe_gateway, read_token, rotate_token};
use flash_mcp::traffic::{read_recent_traffic, traffic_fingerprint};
use flash_mcp::upstream::{LocalMcpHandler, upstream_list_tools};
use serde_json::{Value as JsonValue, json};

use crate::core::mcp::{
    GatewayMode, McpService, WatchTailer, emit_mcp_changed, map_mcp_err, parse_string_map,
    parse_string_vec, to_json,
};
use crate::error::Error;
use crate::sync::lock;

const WATCH_POLL_INTERVAL: Duration = Duration::from_millis(500);

impl McpService {
    pub(super) fn op_gateway_start(&self, v: &JsonValue) -> Result<String, Error> {
        let port_override = v
            .get("port")
            .and_then(JsonValue::as_u64)
            .and_then(|p| u16::try_from(p).ok());
        let mode = self.start_gateway_internal(port_override)?;
        let active_port = lock(&self.inner).active_port;
        to_json(&json!({
            "ok": true,
            "mode": mode.as_str(),
            "port": active_port,
        }))
    }

    pub(super) fn op_gateway_stop(&self) -> Result<String, Error> {
        let shared = {
            let mut g = lock(&self.inner);
            if let Some(mut gw) = g.gateway.take() {
                gw.stop();
            }
            g.mode = GatewayMode::Stopped;
            g.shared.clone()
        };
        emit_mcp_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "mode": "stopped" }))
    }

    pub(super) fn op_gateway_restart(&self, v: &JsonValue) -> Result<String, Error> {
        let _ = self.op_gateway_stop()?;
        self.op_gateway_start(v)
    }

    pub(super) fn op_gateway_probe(&self) -> Result<String, Error> {
        let (paths, host, port) = {
            let g = lock(&self.inner);
            (g.paths.clone(), g.settings.bind_host.clone(), g.active_port)
        };
        let probe = probe_gateway(&paths, &host, port);
        if probe.reachable && probe.is_external {
            let mut g = lock(&self.inner);
            if g.gateway.is_none() {
                g.mode = GatewayMode::Attached;
            }
        }
        to_json(&json!({
            "reachable": probe.reachable,
            "is_external": probe.is_external,
            "meta": probe.meta,
        }))
    }

    pub(super) fn op_token_rotate(&self) -> Result<String, Error> {
        let (paths, shared) = {
            let g = lock(&self.inner);
            (g.paths.clone(), g.shared.clone())
        };
        let fresh = rotate_token(&paths).map_err(|e| map_mcp_err(&e))?;
        {
            let g = lock(&self.inner);
            if let Some(gw) = &g.gateway {
                gw.set_token(Some(fresh));
            }
        }
        emit_mcp_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "has_token": true }))
    }

    pub(super) fn op_token_copy(&self) -> Result<String, Error> {
        let paths = lock(&self.inner).paths.clone();
        let tok = ensure_token(&paths).map_err(|e| map_mcp_err(&e))?;
        to_json(&json!({ "token": tok.expose() }))
    }

    pub(super) fn op_server_list(&self) -> Result<String, Error> {
        let cfg = self.reload_config()?;
        let servers: Vec<ServerSummary> = cfg
            .servers
            .iter()
            .map(|(name, s)| s.summary(name))
            .collect();
        to_json(&json!({ "servers": servers }))
    }

    pub(super) fn op_server_save(&self, v: &JsonValue) -> Result<String, Error> {
        let name = v
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .ok_or(Error::InvalidArgument { what: "name" })?;
        validate_server_name(name).map_err(|e| map_mcp_err(&e))?;

        let mut cfg = self.reload_config()?;
        let existing = cfg.servers.get(name);
        let enabled = v
            .get("enabled")
            .and_then(JsonValue::as_bool)
            .unwrap_or_else(|| existing.is_none_or(|e| e.enabled));
        let tags = parse_string_vec(v.get("tags"))
            .unwrap_or_else(|| existing.map_or_default(|e| e.tags.clone()));
        let calls_per_minute = if v.get("calls_per_minute").is_some() {
            v.get("calls_per_minute")
                .and_then(JsonValue::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| n >= 1)
        } else {
            existing.and_then(|e| e.calls_per_minute)
        };
        let tools = v
            .get("tools")
            .and_then(|tv| serde_json::from_value::<ToolRules>(tv.clone()).ok())
            .unwrap_or_else(|| existing.map_or_default(|e| e.tools.clone()));

        let ttype = v
            .get("transport_type")
            .or_else(|| v.get("type"))
            .and_then(JsonValue::as_str)
            .unwrap_or("stdio");
        let transport = if ttype == "http" {
            let url = v
                .get("url")
                .or_else(|| v.get("target"))
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                .ok_or(Error::InvalidArgument { what: "url" })?
                .to_owned();
            let headers = parse_string_map(v.get("headers")).unwrap_or_else(|| {
                existing.map_or_default(|e| match &e.transport {
                    ServerTransport::Http { headers, .. } => headers.clone(),
                    ServerTransport::Stdio { .. } => BTreeMap::new(),
                })
            });
            let headers_command = parse_string_vec(v.get("headers_command")).unwrap_or_else(|| {
                existing.map_or_default(|e| match &e.transport {
                    ServerTransport::Http {
                        headers_command, ..
                    } => headers_command.clone(),
                    ServerTransport::Stdio { .. } => Vec::new(),
                })
            });
            let auth = v
                .get("auth")
                .and_then(|av| serde_json::from_value::<ServerAuthConfig>(av.clone()).ok())
                .or_else(|| {
                    existing.and_then(|e| match &e.transport {
                        ServerTransport::Http { auth, .. } => auth.clone(),
                        ServerTransport::Stdio { .. } => None,
                    })
                });
            ServerTransport::Http {
                url,
                headers_command,
                headers,
                auth,
            }
        } else {
            let command = v
                .get("command")
                .or_else(|| v.get("target"))
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(Error::InvalidArgument { what: "command" })?
                .to_owned();
            let args = parse_string_vec(v.get("args")).unwrap_or_default();
            let env = parse_string_map(v.get("env")).unwrap_or_else(|| {
                existing.map_or_default(|e| match &e.transport {
                    ServerTransport::Stdio { env, .. } => env.clone(),
                    ServerTransport::Http { .. } => BTreeMap::new(),
                })
            });
            ServerTransport::Stdio { command, args, env }
        };

        let srv = ServerConfig {
            enabled,
            tags,
            calls_per_minute,
            transport,
            tools,
        };
        let summary = srv.summary(name);
        cfg.servers.insert(name.to_owned(), srv);
        self.save_and_publish_config(cfg)?;
        to_json(&json!({ "ok": true, "server": summary }))
    }

    pub(super) fn op_server_delete(&self, v: &JsonValue) -> Result<String, Error> {
        let name = v
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "name" })?;
        let mut cfg = self.reload_config()?;
        cfg.servers.remove(name);
        lock(&self.inner).cached_tools.remove(name);
        self.save_and_publish_config(cfg)?;
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_server_toggle(&self, v: &JsonValue) -> Result<String, Error> {
        let name = v
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "name" })?;
        let mut cfg = self.reload_config()?;
        let srv = cfg
            .servers
            .get_mut(name)
            .ok_or(Error::NotFound { what: "mcp server" })?;
        srv.enabled = v
            .get("enabled")
            .and_then(JsonValue::as_bool)
            .unwrap_or(!srv.enabled);
        let enabled = srv.enabled;
        self.save_and_publish_config(cfg)?;
        to_json(&json!({ "ok": true, "name": name, "enabled": enabled }))
    }

    pub(super) fn op_server_probe(&self, v: &JsonValue) -> Result<String, Error> {
        let name = v
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "name" })?;
        let (paths, local_server, cfg) = {
            let g = lock(&self.inner);
            (
                g.paths.clone(),
                g.local_server.clone(),
                g.config.load_full(),
            )
        };
        let tools = if name == "flash" && !cfg.servers.contains_key("flash") {
            local_server
                .as_ref()
                .map_or_else(Vec::new, |l| l.list_tools())
        } else {
            let srv = cfg
                .servers
                .get(name)
                .ok_or(Error::NotFound { what: "mcp server" })?;
            upstream_list_tools(srv, Duration::from_secs(10)).map_err(|e| map_mcp_err(&e))?
        };
        let drift = check_tool_drift(&paths, name, &tools).unwrap_or_default();
        let shared = {
            let mut g = lock(&self.inner);
            g.cached_tools.insert(name.to_owned(), tools.clone());
            g.shared.clone()
        };
        emit_mcp_changed(shared.as_ref());
        to_json(&json!({
            "server": name,
            "tools": tools,
            "drift": drift,
        }))
    }

    pub(super) fn op_server_accept_pin(&self, v: &JsonValue) -> Result<String, Error> {
        let name = v
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "name" })?;
        let (paths, tools, shared) = {
            let g = lock(&self.inner);
            let cached = g.cached_tools.get(name).cloned();
            (g.paths.clone(), cached, g.shared.clone())
        };
        let tools = if let Some(t) = tools {
            t
        } else {
            let cfg = self.reload_config()?;
            let srv = cfg
                .servers
                .get(name)
                .ok_or(Error::NotFound { what: "mcp server" })?;
            upstream_list_tools(srv, Duration::from_secs(10)).map_err(|e| map_mcp_err(&e))?
        };
        let pin = accept_tool_pins(&paths, name, &tools).map_err(|e| map_mcp_err(&e))?;
        emit_mcp_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "pin": pin }))
    }

    pub(super) fn op_client_list(&self) -> Result<String, Error> {
        let paths = lock(&self.inner).paths.clone();
        let cfg = self.reload_config()?;
        let clients = list_clients(&paths, &cfg);
        to_json(&json!({ "clients": clients }))
    }

    pub(super) fn op_client_sync_preview(&self, v: &JsonValue) -> Result<String, Error> {
        let targets = parse_string_vec(v.get("clients")).unwrap_or_default();
        let (paths, include_local) = {
            let g = lock(&self.inner);
            (g.paths.clone(), g.settings.local_server_enabled)
        };
        let cfg = self.reload_config()?;
        let previews = preview_client_sync(&paths, &cfg, include_local, &targets);
        to_json(&json!({ "previews": previews }))
    }

    pub(super) fn op_client_sync_apply(&self, v: &JsonValue) -> Result<String, Error> {
        let targets = parse_string_vec(v.get("clients")).unwrap_or_default();
        let (paths, host, port, require_auth, include_local, shared) = {
            let g = lock(&self.inner);
            (
                g.paths.clone(),
                g.settings.bind_host.clone(),
                g.active_port,
                g.settings.require_auth,
                g.settings.local_server_enabled,
                g.shared.clone(),
            )
        };
        let cfg = self.reload_config()?;
        let eff_auth = require_auth || cfg.gateway.require_token;
        let token = if eff_auth {
            Some(ensure_token(&paths).map_err(|e| map_mcp_err(&e))?)
        } else {
            read_token(&paths).ok().flatten()
        };
        let base_url = format!("http://{host}:{port}");
        let outcomes = apply_client_sync(
            &paths,
            &cfg,
            &base_url,
            token.as_ref(),
            eff_auth,
            include_local,
            &targets,
        )
        .map_err(|e| map_mcp_err(&e))?;
        emit_mcp_changed(shared.as_ref());
        to_json(&json!({ "outcomes": outcomes }))
    }

    pub(super) fn op_client_eject(&self, v: &JsonValue) -> Result<String, Error> {
        let targets = parse_string_vec(v.get("clients")).unwrap_or_default();
        let (paths, shared) = {
            let g = lock(&self.inner);
            (g.paths.clone(), g.shared.clone())
        };
        let outcomes = eject_clients(&paths, &targets).map_err(|e| map_mcp_err(&e))?;
        emit_mcp_changed(shared.as_ref());
        to_json(&json!({ "outcomes": outcomes }))
    }

    pub(super) fn op_acl_get(&self) -> Result<String, Error> {
        let cfg = self.reload_config()?;
        let servers = cfg
            .servers
            .iter()
            .map(|(k, s)| (k.clone(), s.tools.clone()))
            .collect();
        let snap = AclSnapshot {
            clients: cfg.clients,
            servers,
        };
        to_json(&snap)
    }

    pub(super) fn op_acl_save(&self, v: &JsonValue) -> Result<String, Error> {
        let mut cfg = self.reload_config()?;
        if let Some(clients_val) = v.get("clients")
            && let Ok(parsed) =
                serde_json::from_value::<BTreeMap<String, ClientRule>>(clients_val.clone())
        {
            cfg.clients = parsed;
        }
        if let Some(servers_val) = v.get("servers")
            && let Ok(parsed) =
                serde_json::from_value::<BTreeMap<String, ToolRules>>(servers_val.clone())
        {
            for (srv_name, rules) in parsed {
                if let Some(srv) = cfg.servers.get_mut(&srv_name) {
                    srv.tools = rules;
                }
            }
        }
        self.save_and_publish_config(cfg)?;
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_watch_recent(&self, v: &JsonValue) -> Result<String, Error> {
        let limit = v
            .get("limit")
            .and_then(JsonValue::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(100);
        let server = v.get("server").and_then(JsonValue::as_str);
        let client = v.get("client").and_then(JsonValue::as_str);
        let kind = v.get("kind").and_then(JsonValue::as_str);
        let paths = lock(&self.inner).paths.clone();
        let events = read_recent_traffic(&paths, limit, server, client, kind);
        to_json(&json!({ "events": events }))
    }

    pub(super) fn op_watch_set_active(&self, v: &JsonValue) -> Result<String, Error> {
        let active = v
            .get("active")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let mut g = lock(&self.inner);
        if !active {
            if let Some(mut t) = g.watch_tailer.take() {
                t.stop();
            }
            return to_json(&json!({ "active": false }));
        }
        if g.watch_tailer.is_some() {
            return to_json(&json!({ "active": true }));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let paths = g.paths.clone();
        let shared = g.shared.clone();
        let handle = thread::Builder::new()
            .name("flash-mcp-watch".into())
            .spawn(move || {
                let mut last_fp = traffic_fingerprint(&paths);
                while !stop_clone.load(Ordering::Acquire) {
                    thread::sleep(WATCH_POLL_INTERVAL);
                    if stop_clone.load(Ordering::Acquire) {
                        break;
                    }
                    let next_fp = traffic_fingerprint(&paths);
                    if next_fp != last_fp {
                        last_fp = next_fp;
                        emit_mcp_changed(shared.as_ref());
                    }
                }
            })
            .ok();
        g.watch_tailer = Some(WatchTailer { stop, handle });
        to_json(&json!({ "active": true }))
    }

    pub(super) fn op_doctor_run(&self, v: &JsonValue) -> Result<String, Error> {
        let probe = v.get("probe").and_then(JsonValue::as_bool).unwrap_or(false);
        let (paths, host, port, require_auth, include_local) = {
            let g = lock(&self.inner);
            (
                g.paths.clone(),
                g.settings.bind_host.clone(),
                g.active_port,
                g.settings.require_auth,
                g.settings.local_server_enabled,
            )
        };
        let report = run_doctor(&paths, &host, port, require_auth, include_local, probe);
        to_json(&report)
    }

    pub(super) fn op_local_tools_list(&self) -> Result<String, Error> {
        let (enabled, write_enabled, tools) = {
            let g = lock(&self.inner);
            let tools = g
                .local_server
                .as_ref()
                .map_or_else(Vec::new, |l| l.list_tools());
            (
                g.settings.local_server_enabled,
                g.settings.local_server_write_enabled,
                tools,
            )
        };
        to_json(&json!({
            "enabled": enabled,
            "write_enabled": write_enabled,
            "tools": tools,
        }))
    }
}
