//! Headless Flash Sparks Host daemon lifecycle and interactive console command processor.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_core::{Core, CoreConfig};
use serde_json::{Value as JsonValue, json};

use crate::cli::StartArgs;
use crate::keystore::FileSecretStore;

/// Errors returned while booting or operating [`HeadlessHost`].
#[derive(Debug)]
pub enum HostError {
    /// Local filesystem or keystore setup failed.
    Io(std::io::Error),
    /// Flash core startup or command execution failed.
    Core(String),
    /// Core returned malformed JSON.
    Protocol(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Core(msg) => write!(f, "core error: {msg}"),
            Self::Protocol(msg) => write!(f, "protocol error: {msg}"),
        }
    }
}

impl std::error::Error for HostError {}

impl From<std::io::Error> for HostError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

/// Outcome of executing one interactive console command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleOutcome {
    /// Continue serving and optionally print `message` to stdout.
    Output(String),
    /// No output required (blank line).
    Empty,
    /// User requested graceful shutdown (`quit` / `exit`).
    Quit,
}

/// Running headless Flash Sparks E2EE Host daemon backed by [`Core`] and [`FileSecretStore`].
pub struct HeadlessHost {
    core: Core,
    tailscale_serve_port: Option<u16>,
    default_endpoint_url: Option<String>,
    default_share_sessions: bool,
    stopped: bool,
}

impl HeadlessHost {
    /// Opens SQLite + `0600` keystore, registers configured projects, starts the loopback E2EE
    /// Host daemon, and optionally enables private Tailscale Serve.
    pub fn start(args: &StartArgs) -> Result<Self, HostError> {
        let validated_endpoint = match &args.endpoint_url {
            Some(ep) => Some(
                flash_agents::remote::validate_endpoint_url(ep)
                    .map_err(|err| HostError::Core(format!("invalid endpoint_url: {err}")))?,
            ),
            None => None,
        };
        let keystore = FileSecretStore::open(&args.data_dir)?;
        let core = Core::new(CoreConfig {
            data_dir: args.data_dir.clone(),
            agents: true,
            host_services: Some(Arc::new(keystore)),
            ..Default::default()
        })
        .map_err(|err| HostError::Core(err.to_string()))?;

        let mut host = Self {
            core,
            tailscale_serve_port: None,
            default_endpoint_url: validated_endpoint,
            default_share_sessions: args.share_sessions,
            stopped: false,
        };

        for path in &args.projects {
            host.register_and_expose_project(path)?;
        }

        let _ = host.command(&json!({
            "op": "env_host_start",
            "port": args.port,
            "share_local_sessions": args.share_sessions,
        }))?;

        if args.tailscale_serve {
            let _ = host.command(&json!({
                "op": "env_tailscale_serve_enable",
                "https_port": args.tailscale_port,
            }))?;
            host.tailscale_serve_port = Some(args.tailscale_port);
        }

        if args.share_sessions {
            host.enable_share_for_all_peers()?;
        }

        Ok(host)
    }

    /// Executes an `agents_command_json` request against the embedded [`Core`].
    pub fn command(&self, payload: &JsonValue) -> Result<JsonValue, HostError> {
        let raw = self
            .core
            .agents_command_json(&payload.to_string())
            .map_err(|err| HostError::Core(err.to_string()))?;
        serde_json::from_str(&raw).map_err(|err| HostError::Protocol(err.to_string()))
    }

    /// Reads the redacted top-level `agents_state_json` snapshot.
    pub fn state(&self) -> Result<JsonValue, HostError> {
        let raw = self
            .core
            .agents_state_json()
            .map_err(|err| HostError::Core(err.to_string()))?;
        serde_json::from_str(&raw).map_err(|err| HostError::Protocol(err.to_string()))
    }

    /// Queries live local Host daemon status (`env_host_status`).
    pub fn host_status(&self) -> Result<JsonValue, HostError> {
        self.command(&json!({ "op": "env_host_status" }))
    }

    /// Registers `path` as a workspace (reusing an existing entry if already registered) and
    /// ensures `remote_exposed = true`.
    pub fn register_and_expose_project(&self, path: &Path) -> Result<JsonValue, HostError> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let state = self.state()?;
        if let Some(existing) = state["projects"].as_array().and_then(|arr| {
            arr.iter().find(|p| {
                p["environment_id"].as_str() == Some("local")
                    && p["root_path"].as_str().is_some_and(|rp| {
                        std::fs::canonicalize(rp).unwrap_or_else(|_| PathBuf::from(rp)) == canonical
                    })
            })
        }) && let Some(id) = existing["id"].as_str()
        {
            if existing["remote_exposed"].as_bool() != Some(true) {
                let _ = self.command(&json!({
                    "op": "project_update",
                    "id": id,
                    "remote_exposed": true,
                }))?;
            }
            return Ok(existing.clone());
        }

        let created = self.command(&json!({
            "op": "project_add",
            "root_path": canonical.to_string_lossy(),
        }))?;
        let project = created["project"].clone();
        if let Some(id) = project["id"].as_str() {
            let _ = self.command(&json!({
                "op": "project_update",
                "id": id,
                "remote_exposed": true,
            }))?;
        }
        Ok(project)
    }

    /// Generates a single-use 5-minute 256-bit `flash-link://` pairing bundle.
    pub fn generate_flash_link(
        &self,
        endpoint_override: Option<&str>,
    ) -> Result<JsonValue, HostError> {
        let mut req = json!({ "op": "env_pair_flash_link" });
        if let Some(ep) = endpoint_override.or(self.default_endpoint_url.as_deref())
            && !ep.trim().is_empty()
        {
            req["endpoint_url"] = JsonValue::String(ep.trim().to_owned());
        }
        self.command(&req)
    }

    /// Opens a 120-second interactive visual SAS pairing window.
    pub fn open_pair_window(&self) -> Result<JsonValue, HostError> {
        self.command(&json!({ "op": "env_pair_window_open" }))
    }

    /// Approves a pending interactive visual SAS pairing request.
    pub fn approve_pair(
        &self,
        pair_id: &str,
        share_sessions: bool,
    ) -> Result<JsonValue, HostError> {
        self.command(&json!({
            "op": "env_pair_approve",
            "pair_id": pair_id,
            "share_local_sessions": share_sessions,
        }))
    }

    /// Rejects a pending interactive visual SAS pairing request.
    pub fn reject_pair(&self, pair_id: &str) -> Result<JsonValue, HostError> {
        self.command(&json!({
            "op": "env_pair_reject",
            "pair_id": pair_id,
        }))
    }

    /// Toggles T3 Connect `share_local_sessions` for a paired peer.
    pub fn set_peer_share_sessions(
        &self,
        env_id: &str,
        enabled: bool,
    ) -> Result<JsonValue, HostError> {
        self.command(&json!({
            "op": "env_update",
            "environment_id": env_id,
            "share_local_sessions": enabled,
        }))
    }

    /// Unlinks and revokes a paired peer.
    pub fn unlink_peer(&self, env_id: &str) -> Result<JsonValue, HostError> {
        self.command(&json!({
            "op": "env_unlink",
            "environment_id": env_id,
        }))
    }

    /// Formats a safe, secret-free startup/status summary for stdout.
    pub fn format_status_banner(&self) -> Result<String, HostError> {
        let status = self.host_status()?;
        let state = self.state()?;
        let host_name = status["host_name"].as_str().unwrap_or("host");
        let os = status["os"].as_str().unwrap_or("unknown");
        let running = status["running"].as_bool().unwrap_or(false);
        let loopback = status["loopback_url"].as_str().unwrap_or("(stopped)");
        let fp = status["fingerprint_hex"].as_str().unwrap_or("");
        let fp_short: String = fp.chars().take(16).collect();
        let peers = state["environments"].as_array().map_or(0, Vec::len);
        let projects = state["projects"].as_array().map_or(0, |a| {
            a.iter()
                .filter(|p| p["environment_id"].as_str() == Some("local"))
                .count()
        });
        let pending = status["pending_pair_approvals"]
            .as_array()
            .map_or(0, Vec::len);

        let mut lines = vec![
            format!("Flash Sparks Headless Host ({host_name} / {os})"),
            format!(
                "  Status:      {}",
                if running { "running" } else { "stopped" }
            ),
            format!("  Loopback:    {loopback}"),
            format!("  Fingerprint: {fp_short}"),
        ];
        if let Some(ts) = status["tailscale_https_url"].as_str() {
            lines.push(format!("  Tailscale:   {ts}"));
        }
        if let Some(ep) = &self.default_endpoint_url {
            lines.push(format!("  Endpoint:    {ep}"));
        }
        lines.push(format!(
            "  State:       {projects} local project(s), {peers} paired peer(s), {pending} pending SAS request(s)"
        ));
        Ok(lines.join("\n"))
    }

    /// Executes one line from the interactive host console.
    pub fn execute_console_line(&mut self, line: &str) -> Result<ConsoleOutcome, HostError> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(ConsoleOutcome::Empty);
        }
        let mut parts = trimmed.split_whitespace();
        let cmd = parts.next().unwrap_or("");
        let arg1 = parts.next();
        let arg2 = parts.next();
        let extra = parts.next();

        match cmd {
            "quit" | "exit" => Ok(ConsoleOutcome::Quit),
            "help" | "?" => Ok(ConsoleOutcome::Output(
                "Commands: status | link [url] | window | pending | approve <pair_id> | reject <pair_id> | peers | share <env_id> on|off | unlink <env_id> | projects | add <path> | quit".to_owned(),
            )),
            "status" => self.format_status_banner().map(ConsoleOutcome::Output),
            "link" => {
                if arg2.is_some() {
                    return Ok(ConsoleOutcome::Output("Usage: link [endpoint_url]".to_owned()));
                }
                let res = self.generate_flash_link(arg1)?;
                let uri = res["flash_link"].as_str().unwrap_or("");
                Ok(ConsoleOutcome::Output(format!(
                    "Single-use 5-min pairing link (paste in Flash Sparks -> Machines):\n{uri}"
                )))
            }
            "window" => {
                let _ = self.open_pair_window()?;
                Ok(ConsoleOutcome::Output(
                    "Visual SAS pairing window open for 120 seconds. Run 'pending' to see incoming codes.".to_owned(),
                ))
            }
            "pending" => self.format_pending().map(ConsoleOutcome::Output),
            "approve" => {
                let (Some(pair_id), None) = (arg1, arg2) else {
                    return Ok(ConsoleOutcome::Output("Usage: approve <pair_id>".to_owned()));
                };
                let _ = self.approve_pair(pair_id, self.default_share_sessions)?;
                Ok(ConsoleOutcome::Output(format!("Approved pairing request {pair_id}.")))
            }
            "reject" => {
                let (Some(pair_id), None) = (arg1, arg2) else {
                    return Ok(ConsoleOutcome::Output("Usage: reject <pair_id>".to_owned()));
                };
                let _ = self.reject_pair(pair_id)?;
                Ok(ConsoleOutcome::Output(format!("Rejected pairing request {pair_id}.")))
            }
            "peers" => self.format_peers().map(ConsoleOutcome::Output),
            "share" => {
                let (Some(env_id), Some(flag), None) = (arg1, arg2, extra) else {
                    return Ok(ConsoleOutcome::Output("Usage: share <env_id> on|off".to_owned()));
                };
                let enabled = match flag {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => {
                        return Ok(ConsoleOutcome::Output(
                            "Usage: share <env_id> on|off".to_owned(),
                        ));
                    }
                };
                let _ = self.set_peer_share_sessions(env_id, enabled)?;
                Ok(ConsoleOutcome::Output(format!(
                    "Set share_local_sessions={} for {env_id}.",
                    if enabled { "on" } else { "off" }
                )))
            }
            "unlink" => {
                let (Some(env_id), None) = (arg1, arg2) else {
                    return Ok(ConsoleOutcome::Output("Usage: unlink <env_id>".to_owned()));
                };
                let _ = self.unlink_peer(env_id)?;
                Ok(ConsoleOutcome::Output(format!("Unlinked and revoked {env_id}.")))
            }
            "projects" => self.format_projects().map(ConsoleOutcome::Output),
            "add" => {
                let rest = strip_outer_quotes(trimmed.strip_prefix("add").map_or("", str::trim));
                if rest.is_empty() {
                    return Ok(ConsoleOutcome::Output("Usage: add <workspace_path>".to_owned()));
                }
                let proj = self.register_and_expose_project(Path::new(rest))?;
                let id = proj["id"].as_str().unwrap_or("");
                let name = proj["name"].as_str().unwrap_or("workspace");
                Ok(ConsoleOutcome::Output(format!(
                    "Registered and exposed project '{name}' ({id})."
                )))
            }
            other => Ok(ConsoleOutcome::Output(format!(
                "Unknown command '{other}'. Type 'help' for available commands."
            ))),
        }
    }

    /// Gracefully disables Tailscale Serve (if enabled by this daemon) and stops the loopback
    /// E2EE Host daemon. Idempotent.
    pub fn shutdown(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if let Some(port) = self.tailscale_serve_port.take() {
            let _ = self.command(&json!({
                "op": "env_tailscale_serve_disable",
                "https_port": port,
            }));
        }
        let _ = self.command(&json!({ "op": "env_host_stop" }));
    }

    fn enable_share_for_all_peers(&self) -> Result<(), HostError> {
        let state = self.state()?;
        if let Some(envs) = state["environments"].as_array() {
            for env in envs {
                if env["status"].as_str() != Some("revoked")
                    && env["share_local_sessions"].as_bool() != Some(true)
                    && let Some(id) = env["id"].as_str()
                {
                    let _ = self.set_peer_share_sessions(id, true)?;
                }
            }
        }
        Ok(())
    }

    fn format_pending(&self) -> Result<String, HostError> {
        let status = self.host_status()?;
        let Some(arr) = status["pending_pair_approvals"].as_array() else {
            return Ok("No pending visual SAS pairing requests.".to_owned());
        };
        if arr.is_empty() {
            return Ok("No pending visual SAS pairing requests.".to_owned());
        }
        let mut lines = Vec::with_capacity(arr.len());
        for req in arr {
            let id = req["pair_id"].as_str().unwrap_or("");
            let name = req["client_name"].as_str().unwrap_or("client");
            let os = req["client_os"].as_str().unwrap_or("");
            let sas = req["sas_code"].as_str().unwrap_or("");
            lines.push(format!("  {id}  {name} ({os})  SAS: {sas}"));
        }
        Ok(lines.join("\n"))
    }

    fn format_peers(&self) -> Result<String, HostError> {
        let state = self.state()?;
        let Some(arr) = state["environments"].as_array() else {
            return Ok("No paired peers.".to_owned());
        };
        if arr.is_empty() {
            return Ok("No paired peers.".to_owned());
        }
        let mut lines = Vec::with_capacity(arr.len());
        for env in arr {
            let id = env["id"].as_str().unwrap_or("");
            let label = env["label"].as_str().unwrap_or("");
            let os = env["os"].as_str().unwrap_or("");
            let status = env["status"].as_str().unwrap_or("");
            let share = env["share_local_sessions"].as_bool().unwrap_or(false);
            let fp: String = env["fingerprint_hex"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(12)
                .collect();
            lines.push(format!(
                "  {id}  {label} ({os})  [{status}]  share_sessions={}  fp:{fp}",
                if share { "on" } else { "off" }
            ));
        }
        Ok(lines.join("\n"))
    }

    fn format_projects(&self) -> Result<String, HostError> {
        let state = self.state()?;
        let Some(arr) = state["projects"].as_array() else {
            return Ok("No workspaces registered.".to_owned());
        };
        let locals: Vec<&JsonValue> = arr
            .iter()
            .filter(|p| p["environment_id"].as_str() == Some("local"))
            .collect();
        if locals.is_empty() {
            return Ok(
                "No local workspaces registered. Use 'add <path>' to expose one.".to_owned(),
            );
        }
        let mut lines = Vec::with_capacity(locals.len());
        for p in locals {
            let id = p["id"].as_str().unwrap_or("");
            let name = p["name"].as_str().unwrap_or("");
            let branch = p["default_branch"].as_str().unwrap_or("main");
            let exposed = p["remote_exposed"].as_bool().unwrap_or(true);
            lines.push(format!(
                "  {id}  {name} ({branch})  exposed={}",
                if exposed { "yes" } else { "no" }
            ));
        }
        Ok(lines.join("\n"))
    }
}

impl Drop for HeadlessHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Inspects a data directory strictly read-only without creating files, mutating SQLite, or
/// binding any network port (safe to run alongside a live `flash-sparks-host start` daemon).
pub fn offline_status_summary(data_dir: &Path) -> Result<String, HostError> {
    let db_dir = flash_core::db_dir(data_dir);
    let db_file = db_dir.join("flash.db");
    if !db_file.is_file() {
        return Ok(
            "Flash Sparks Headless Store: uninitialized (no flash.db in data directory)".to_owned(),
        );
    }
    let reader =
        flash_store::open_reader(&db_dir).map_err(|err| HostError::Core(err.to_string()))?;
    let projects = reader
        .load_agent_projects()
        .map_err(|err| HostError::Core(err.to_string()))?
        .into_iter()
        .filter(|p| p.environment_id == "local")
        .count();
    let threads = reader
        .load_agent_inbox_threads(true)
        .map_err(|err| HostError::Core(err.to_string()))?
        .len();
    let peers = reader
        .load_agent_environments()
        .map_err(|err| HostError::Core(err.to_string()))?
        .len();
    Ok(format!(
        "Flash Sparks Headless Store: {projects} local project(s), {threads} thread(s), {peers} paired peer(s)"
    ))
}

fn strip_outer_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}
