//! Static and live MCP Hub diagnostics (`doctor_run`): config syntax, stdio PATH binaries,
//! HTTP upstream URLs, `gateway.token` permissions, client sync drift & `max_tools` caps,
//! tool pin drift, and optional live gateway/server probe.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::acl::list_pin_drifts;
use crate::clients::{list_clients, preview_client_sync};
use crate::config::{CONFIG_VERSION, McpConfig, ServerTransport, load_config};
use crate::paths::{McpPaths, is_mode_0600};
use crate::token::{probe_gateway, read_token};
use crate::upstream::upstream_list_tools;

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Severity level for a single doctor check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSeverity {
    /// Check passed cleanly.
    Ok,
    /// Advisory warning or recoverable drift.
    Warn,
    /// Configuration, binary, permission, or connectivity error.
    Error,
}

/// One diagnostic finding returned by [`run_doctor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    /// Stable machine identifier (e.g. `"config.syntax"`, `"server.binary.github"`).
    pub id: String,
    /// Grouping category (`"config"`, `"security"`, `"server"`, `"client"`, `"gateway"`).
    pub category: String,
    /// Severity (`"ok"`, `"warn"`, `"error"`).
    pub severity: CheckSeverity,
    /// Short human-readable title.
    pub title: String,
    /// Detailed finding text (never contains secrets, tokens, or raw tool descriptions).
    pub detail: String,
    /// Optional actionable hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_hint: Option<String>,
}

/// Summary counts for a doctor report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorSummary {
    /// Number of `"ok"` checks.
    pub ok: usize,
    /// Number of `"warn"` checks.
    pub warn: usize,
    /// Number of `"error"` checks.
    pub error: usize,
}

/// Full structured report returned by `doctor_run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    /// Ordered list of diagnostic findings.
    pub checks: Vec<DoctorCheck>,
    /// Aggregated counts.
    pub summary: DoctorSummary,
}

/// Runs static (and optionally live `probe`) diagnostics over the canonical `mcpgw` environment.
#[must_use]
pub fn run_doctor(
    paths: &McpPaths,
    bind_host: &str,
    port: u16,
    require_auth: bool,
    include_local_flash: bool,
    probe: bool,
) -> DoctorReport {
    let mut checks = Vec::new();

    // 1. Config syntax & version
    let config = match load_config(&paths.config_path) {
        Ok(cfg) => {
            if cfg.version == CONFIG_VERSION {
                checks.push(DoctorCheck {
                    id: "config.syntax".into(),
                    category: "config".into(),
                    severity: CheckSeverity::Ok,
                    title: "Config valid".into(),
                    detail: format!(
                        "{} parsed cleanly ({} server(s)).",
                        paths.config_path.display(),
                        cfg.servers.len()
                    ),
                    fix_hint: None,
                });
            } else {
                checks.push(DoctorCheck {
                    id: "config.version".into(),
                    category: "config".into(),
                    severity: CheckSeverity::Warn,
                    title: "Unexpected config version".into(),
                    detail: format!(
                        "Found version = {} in {}; canonical mcpgw uses version = {CONFIG_VERSION}.",
                        cfg.version,
                        paths.config_path.display()
                    ),
                    fix_hint: Some("Verify config.toml schema version.".into()),
                });
            }
            cfg
        }
        Err(e) => {
            checks.push(DoctorCheck {
                id: "config.syntax".into(),
                category: "config".into(),
                severity: CheckSeverity::Error,
                title: "Config parse error".into(),
                detail: e.to_string(),
                fix_hint: Some("Fix TOML syntax in config.toml.".into()),
            });
            McpConfig::default()
        }
    };

    // 2. Token existence & permissions
    check_token(
        paths,
        require_auth || config.gateway.require_token,
        &mut checks,
    );

    // 3. Server static checks (stdio binary in PATH, HTTP URL scheme)
    check_servers(&config, probe, &mut checks);

    // 4. Tool pin drift checks
    check_pin_drifts(paths, &mut checks);

    // 5. Client sync drift & Windsurf/max_tools caps
    check_clients(paths, &config, include_local_flash, &mut checks);

    // 6. Optional live gateway probe
    if probe {
        let gw = probe_gateway(paths, bind_host, port);
        if gw.reachable {
            let mode_str = if gw.is_external {
                "External mcpgw daemon attached"
            } else {
                "Embedded Flash MCP Gateway running"
            };
            checks.push(DoctorCheck {
                id: "gateway.live".into(),
                category: "gateway".into(),
                severity: CheckSeverity::Ok,
                title: mode_str.into(),
                detail: format!("GET http://{bind_host}:{port}/mcp returned 200 OK."),
                fix_hint: None,
            });
        } else {
            checks.push(DoctorCheck {
                id: "gateway.live".into(),
                category: "gateway".into(),
                severity: CheckSeverity::Warn,
                title: "Gateway not reachable".into(),
                detail: format!("No gateway responded on http://{bind_host}:{port}/mcp."),
                fix_hint: Some("Start the MCP Gateway from MCP Hub.".into()),
            });
        }
    }

    let mut summary = DoctorSummary::default();
    for c in &checks {
        match c.severity {
            CheckSeverity::Ok => summary.ok += 1,
            CheckSeverity::Warn => summary.warn += 1,
            CheckSeverity::Error => summary.error += 1,
        }
    }
    DoctorReport { checks, summary }
}

fn check_token(paths: &McpPaths, require_auth: bool, checks: &mut Vec<DoctorCheck>) {
    let token_path = paths.token_path();
    match read_token(paths) {
        Ok(Some(_)) => {
            if is_mode_0600(&token_path) {
                checks.push(DoctorCheck {
                    id: "security.token".into(),
                    category: "security".into(),
                    severity: CheckSeverity::Ok,
                    title: "Gateway token ready".into(),
                    detail: "gateway.token exists with owner-only permissions.".into(),
                    fix_hint: None,
                });
            } else {
                checks.push(DoctorCheck {
                    id: "security.token_perms".into(),
                    category: "security".into(),
                    severity: CheckSeverity::Warn,
                    title: "Permissive gateway.token permissions".into(),
                    detail: "gateway.token is readable by group/others; should be 0600.".into(),
                    fix_hint: Some("Rotate the token in MCP Hub to rewrite with 0600.".into()),
                });
            }
        }
        Ok(None) => {
            checks.push(DoctorCheck {
                id: "security.token".into(),
                category: "security".into(),
                severity: if require_auth {
                    CheckSeverity::Warn
                } else {
                    CheckSeverity::Ok
                },
                title: "Gateway token not generated yet".into(),
                detail: "gateway.token will be created automatically when the gateway starts."
                    .into(),
                fix_hint: Some("Start the MCP Gateway or click Rotate Token.".into()),
            });
        }
        Err(e) => {
            checks.push(DoctorCheck {
                id: "security.token".into(),
                category: "security".into(),
                severity: CheckSeverity::Error,
                title: "Cannot read gateway.token".into(),
                detail: e.to_string(),
                fix_hint: None,
            });
        }
    }
}

fn check_servers(config: &McpConfig, probe: bool, checks: &mut Vec<DoctorCheck>) {
    for (name, srv) in &config.servers {
        match &srv.transport {
            ServerTransport::Stdio { command, .. } => {
                if binary_exists(command) {
                    checks.push(DoctorCheck {
                        id: format!("server.binary.{name}"),
                        category: "server".into(),
                        severity: CheckSeverity::Ok,
                        title: format!("{name}: executable found"),
                        detail: format!("Resolved stdio binary '{command}'."),
                        fix_hint: None,
                    });
                } else {
                    checks.push(DoctorCheck {
                        id: format!("server.binary.{name}"),
                        category: "server".into(),
                        severity: if srv.enabled {
                            CheckSeverity::Error
                        } else {
                            CheckSeverity::Warn
                        },
                        title: format!("{name}: binary not found"),
                        detail: format!("Executable '{command}' was not found on PATH."),
                        fix_hint: Some(format!("Install '{command}' or use an absolute path.")),
                    });
                }
            }
            ServerTransport::Http { url, .. } => {
                if url.starts_with("https://") || url.starts_with("http://") {
                    checks.push(DoctorCheck {
                        id: format!("server.url.{name}"),
                        category: "server".into(),
                        severity: CheckSeverity::Ok,
                        title: format!("{name}: HTTP URL valid"),
                        detail: format!("Configured upstream URL '{url}'."),
                        fix_hint: None,
                    });
                } else {
                    checks.push(DoctorCheck {
                        id: format!("server.url.{name}"),
                        category: "server".into(),
                        severity: CheckSeverity::Error,
                        title: format!("{name}: invalid URL"),
                        detail: "HTTP server URL must start with http:// or https://.".into(),
                        fix_hint: Some("Edit the server URL in MCP Hub.".into()),
                    });
                }
            }
        }
        if probe && srv.enabled {
            match upstream_list_tools(srv, PROBE_TIMEOUT) {
                Ok(tools) => {
                    checks.push(DoctorCheck {
                        id: format!("server.probe.{name}"),
                        category: "server".into(),
                        severity: CheckSeverity::Ok,
                        title: format!("{name}: live probe OK"),
                        detail: format!("Responded with {} tool(s).", tools.len()),
                        fix_hint: None,
                    });
                }
                Err(e) => {
                    checks.push(DoctorCheck {
                        id: format!("server.probe.{name}"),
                        category: "server".into(),
                        severity: CheckSeverity::Error,
                        title: format!("{name}: live probe failed"),
                        detail: e.to_string(),
                        fix_hint: Some(
                            "Check credentials, binary, or network reachability.".into(),
                        ),
                    });
                }
            }
        }
    }
}

fn check_pin_drifts(paths: &McpPaths, checks: &mut Vec<DoctorCheck>) {
    let drifts = list_pin_drifts(paths);
    if drifts.is_empty() {
        checks.push(DoctorCheck {
            id: "security.pins".into(),
            category: "security".into(),
            severity: CheckSeverity::Ok,
            title: "Tool pins clean".into(),
            detail: "No unaccepted tool-definition drift detected.".into(),
            fix_hint: None,
        });
    } else {
        for (server, tools) in drifts {
            checks.push(DoctorCheck {
                id: format!("security.drift.{server}"),
                category: "security".into(),
                severity: CheckSeverity::Warn,
                title: format!("{server}: tool definition drift"),
                detail: format!("Changed or added tool(s): {}.", tools.join(", ")),
                fix_hint: Some("Review tools and accept pin in MCP Hub if expected.".into()),
            });
        }
    }
}

fn check_clients(
    paths: &McpPaths,
    config: &McpConfig,
    include_local_flash: bool,
    checks: &mut Vec<DoctorCheck>,
) {
    let clients = list_clients(paths, config);
    let previews = preview_client_sync(paths, config, include_local_flash, &[]);
    let detected_count = clients.iter().filter(|c| c.detected).count();
    let synced_count = clients.iter().filter(|c| c.synced).count();
    checks.push(DoctorCheck {
        id: "client.summary".into(),
        category: "client".into(),
        severity: CheckSeverity::Ok,
        title: "Detected MCP clients".into(),
        detail: format!("{detected_count} client(s) detected, {synced_count} synced."),
        fix_hint: None,
    });
    for p in previews {
        if !p.add.is_empty() || !p.remove.is_empty() {
            checks.push(DoctorCheck {
                id: format!("client.drift.{}", p.id),
                category: "client".into(),
                severity: CheckSeverity::Warn,
                title: format!("{}: client sync out of date", p.name),
                detail: format!(
                    "{} server(s) to add, {} to remove.",
                    p.add.len(),
                    p.remove.len()
                ),
                fix_hint: Some("Run Sync MCP Clients to update.".into()),
            });
        }
        if p.id == "windsurf" {
            let cap = config
                .clients
                .get("windsurf")
                .and_then(|c| c.max_tools)
                .unwrap_or(100);
            if cap > 100 {
                checks.push(DoctorCheck {
                    id: "client.windsurf.max_tools".into(),
                    category: "client".into(),
                    severity: CheckSeverity::Warn,
                    title: "Windsurf max_tools exceeds 100".into(),
                    detail: format!(
                        "Configured max_tools = {cap}; Windsurf enforces a 100-tool cap."
                    ),
                    fix_hint: Some("Set Windsurf max_tools <= 100 in MCP Access Control.".into()),
                });
            }
        }
    }
}

fn binary_exists(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return false;
    }
    let direct = Path::new(trimmed);
    if direct.components().count() > 1 {
        return direct.is_file();
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(trimmed);
        if candidate.is_file() {
            return true;
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                if dir.join(format!("{trimmed}.{ext}")).is_file() {
                    return true;
                }
            }
        }
    }
    false
}
