//! Canonical `mcpgw` client sync, diff preview, `0600` backups, `managed.json` tracking, and
//! clean eject across major MCP clients (`claude-code`, `cursor`, `vscode`, `codex`, `windsurf`,
//! `claude-desktop`, `gemini`, `zed`, `antigravity`).
//!
//! Safety invariants:
//! - Never overwrites foreign (non-managed) server entries already in a client's config file.
//! - Always writes a `0600` backup in `<state>/backups/<client>/` before modifying any file.
//! - Preserves comments in TOML (`codex`) via `toml_edit`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::McpError;
use crate::acl::is_server_allowed_for_client;
use crate::config::McpConfig;
use crate::paths::{McpPaths, ensure_dir_secure, write_atomic, write_atomic_secure};
use crate::token::{GatewayToken, now_iso8601};

/// Supported MCP client definitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientFormat {
    /// JSON object with `"mcpServers"` (Claude Code, Cursor, Antigravity, Gemini).
    JsonMcpServers,
    /// JSON object with `"servers"` (VS Code).
    JsonServers,
    /// JSON object with `"mcpServers"` using `"serverUrl"` key (Windsurf).
    JsonWindsurf,
    /// JSON/JSONC object with `"context_servers"` (Zed, no HTTP headers).
    JsonZed,
    /// JSON object with `"mcpServers"` stdio-only entries (Claude Desktop).
    JsonClaudeDesktop,
    /// TOML file with `[mcp_servers.<name>]` (Codex).
    TomlCodex,
}

/// Static descriptor for one supported MCP client.
#[derive(Debug, Clone, Copy)]
pub struct ClientSpec {
    /// Canonical `mcpgw` client id.
    pub id: &'static str,
    /// Display name shown in UI.
    pub name: &'static str,
    /// Config serialization format.
    pub format: ClientFormat,
    /// Soft tool cap warning threshold (e.g. Windsurf = 100).
    pub default_tool_cap: Option<usize>,
}

/// Ordered list of supported MCP clients.
pub const SUPPORTED_CLIENTS: &[ClientSpec] = &[
    ClientSpec {
        id: "claude-code",
        name: "Claude Code",
        format: ClientFormat::JsonMcpServers,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "cursor",
        name: "Cursor",
        format: ClientFormat::JsonMcpServers,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "vscode",
        name: "VS Code",
        format: ClientFormat::JsonServers,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "codex",
        name: "Codex",
        format: ClientFormat::TomlCodex,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "windsurf",
        name: "Windsurf",
        format: ClientFormat::JsonWindsurf,
        default_tool_cap: Some(100),
    },
    ClientSpec {
        id: "claude-desktop",
        name: "Claude Desktop",
        format: ClientFormat::JsonClaudeDesktop,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "gemini",
        name: "Gemini CLI",
        format: ClientFormat::JsonMcpServers,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "zed",
        name: "Zed",
        format: ClientFormat::JsonZed,
        default_tool_cap: None,
    },
    ClientSpec {
        id: "antigravity",
        name: "Antigravity",
        format: ClientFormat::JsonMcpServers,
        default_tool_cap: None,
    },
];

/// Canonical `managed.json` state tracking synced entries per client.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ManagedState {
    /// Client id -> list of managed server names.
    #[serde(default)]
    pub clients: BTreeMap<String, Vec<String>>,
    /// Client id -> resolved target file path.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// Legacy migration flag preserved for `mcpgw` compatibility.
    #[serde(default)]
    pub migrated: bool,
}

/// Detected client status returned by `client_list` and `mcp_state_json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientStatus {
    /// Canonical client id (`"claude-code"`, `"cursor"`, ...).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// True when the client's config file or parent app directory exists on this machine.
    pub detected: bool,
    /// True when at least one server is currently managed/synced for this client.
    pub synced: bool,
    /// Resolved path to the client's MCP config file.
    pub config_path: String,
    /// Server names currently managed in this client.
    pub managed_servers: Vec<String>,
    /// Configured `max_tools` (or client default tool cap if set).
    pub max_tools: Option<usize>,
}

/// Per-client dry-run diff preview before applying sync.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientSyncPreview {
    /// Client id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Config path that would be updated.
    pub config_path: String,
    /// True when client is detected on disk.
    pub detected: bool,
    /// Servers to be added.
    pub add: Vec<String>,
    /// Already-managed servers that will be updated.
    pub update: Vec<String>,
    /// Previously-managed servers that will be removed.
    pub remove: Vec<String>,
    /// Foreign entries left untouched (never overwritten).
    pub foreign_preserved: Vec<String>,
    /// Advisory warnings (e.g. Windsurf 100-tool cap, Zed header omission).
    pub warnings: Vec<String>,
}

/// Result of applying sync or eject for one client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientSyncOutcome {
    /// Client id.
    pub id: String,
    /// True when applied successfully.
    pub ok: bool,
    /// Path to the `0600` backup created prior to write (if file existed).
    pub backup_path: Option<String>,
    /// Servers added/updated/removed counts.
    pub added: usize,
    /// Servers updated count.
    pub updated: usize,
    /// Servers removed count.
    pub removed: usize,
    /// Error message when `!ok`.
    pub error: Option<String>,
}

/// Looks up a client spec by id.
#[must_use]
pub fn find_client_spec(id: &str) -> Option<&'static ClientSpec> {
    let norm = id.trim().to_ascii_lowercase();
    SUPPORTED_CLIENTS.iter().find(|c| c.id == norm)
}

/// Resolves the canonical config file path for `spec` relative to `paths.effective_home()`.
#[must_use]
pub fn client_config_path(paths: &McpPaths, spec: &ClientSpec) -> PathBuf {
    let home = paths.effective_home();
    match spec.id {
        "claude-code" => home.join(".claude.json"),
        "cursor" => home.join(".cursor").join("mcp.json"),
        "vscode" => {
            #[cfg(target_os = "macos")]
            {
                home.join("Library")
                    .join("Application Support")
                    .join("Code")
                    .join("User")
                    .join("mcp.json")
            }
            #[cfg(target_os = "windows")]
            {
                home.join("AppData")
                    .join("Roaming")
                    .join("Code")
                    .join("User")
                    .join("mcp.json")
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                home.join(".config")
                    .join("Code")
                    .join("User")
                    .join("mcp.json")
            }
        }
        "codex" => home.join(".codex").join("config.toml"),
        "windsurf" => home
            .join(".codeium")
            .join("windsurf")
            .join("mcp_config.json"),
        "claude-desktop" => {
            #[cfg(target_os = "macos")]
            {
                home.join("Library")
                    .join("Application Support")
                    .join("Claude")
                    .join("claude_desktop_config.json")
            }
            #[cfg(target_os = "windows")]
            {
                home.join("AppData")
                    .join("Roaming")
                    .join("Claude")
                    .join("claude_desktop_config.json")
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                home.join(".config")
                    .join("Claude")
                    .join("claude_desktop_config.json")
            }
        }
        "gemini" => home.join(".gemini").join("settings.json"),
        "zed" => home.join(".config").join("zed").join("settings.json"),
        "antigravity" => home
            .join(".gemini")
            .join("antigravity")
            .join("mcp_config.json"),
        _ => home.join(format!(".{}.json", spec.id)),
    }
}

/// Loads `managed.json` (returning empty state if missing).
#[must_use]
pub fn load_managed(paths: &McpPaths) -> ManagedState {
    fs::read_to_string(paths.managed_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Saves `managed.json` atomically (`0600`).
pub fn save_managed(paths: &McpPaths, managed: &ManagedState) -> Result<(), McpError> {
    let bytes = serde_json::to_vec_pretty(managed)
        .map_err(|e| McpError::Internal(format!("serialize managed.json: {e}")))?;
    write_atomic_secure(&paths.managed_path(), &bytes)
}

/// Lists all supported clients along with detection and sync status.
#[must_use]
pub fn list_clients(paths: &McpPaths, config: &McpConfig) -> Vec<ClientStatus> {
    let managed = load_managed(paths);
    SUPPORTED_CLIENTS
        .iter()
        .map(|spec| {
            let cfg_path = client_config_path(paths, spec);
            let detected = is_client_detected(spec, &cfg_path);
            let managed_servers = managed.clients.get(spec.id).cloned().unwrap_or_default();
            let max_tools = config
                .clients
                .get(spec.id)
                .and_then(|r| r.max_tools)
                .or(spec.default_tool_cap);
            ClientStatus {
                id: spec.id.to_owned(),
                name: spec.name.to_owned(),
                detected,
                synced: !managed_servers.is_empty(),
                config_path: cfg_path.display().to_string(),
                managed_servers,
                max_tools,
            }
        })
        .collect()
}

/// Computes a non-mutating sync preview for one or all detected clients.
#[must_use]
pub fn preview_client_sync(
    paths: &McpPaths,
    config: &McpConfig,
    include_local_flash: bool,
    target_clients: &[String],
) -> Vec<ClientSyncPreview> {
    let managed = load_managed(paths);
    select_specs(paths, target_clients)
        .into_iter()
        .map(|spec| build_preview(paths, config, &managed, spec, include_local_flash))
        .collect()
}

/// Applies sync to the requested clients (or all detected clients when `target_clients` is empty),
/// creating `0600` backups first and updating `managed.json`.
pub fn apply_client_sync(
    paths: &McpPaths,
    config: &McpConfig,
    gateway_base_url: &str,
    token: Option<&GatewayToken>,
    require_auth: bool,
    include_local_flash: bool,
    target_clients: &[String],
) -> Result<Vec<ClientSyncOutcome>, McpError> {
    let mut managed = load_managed(paths);
    let specs = select_specs(paths, target_clients);
    let mut outcomes = Vec::with_capacity(specs.len());

    for spec in specs {
        let preview = build_preview(paths, config, &managed, spec, include_local_flash);
        let cfg_path = client_config_path(paths, spec);
        let desired = desired_servers_for_client(config, spec.id, include_local_flash);
        let prev_managed: BTreeSet<String> = managed
            .clients
            .get(spec.id)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect();

        let backup_path = create_backup_if_exists(paths, spec.id, &cfg_path)?;
        let res = match spec.format {
            ClientFormat::TomlCodex => apply_toml_sync(
                &cfg_path,
                spec.id,
                &desired,
                &prev_managed,
                gateway_base_url,
                token,
                require_auth,
            ),
            _ => apply_json_sync(
                &cfg_path,
                spec,
                &desired,
                &prev_managed,
                gateway_base_url,
                token,
                require_auth,
            ),
        };
        match res {
            Ok(written_names) => {
                managed.clients.insert(spec.id.to_owned(), written_names);
                managed
                    .files
                    .insert(spec.id.to_owned(), cfg_path.display().to_string());
                outcomes.push(ClientSyncOutcome {
                    id: spec.id.to_owned(),
                    ok: true,
                    backup_path,
                    added: preview.add.len(),
                    updated: preview.update.len(),
                    removed: preview.remove.len(),
                    error: None,
                });
            }
            Err(e) => {
                outcomes.push(ClientSyncOutcome {
                    id: spec.id.to_owned(),
                    ok: false,
                    backup_path,
                    added: 0,
                    updated: 0,
                    removed: 0,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    save_managed(paths, &managed)?;
    Ok(outcomes)
}

/// Removes Flash/mcpgw-managed entries from the requested client(s) while leaving all foreign
/// entries completely untouched.
pub fn eject_clients(
    paths: &McpPaths,
    target_clients: &[String],
) -> Result<Vec<ClientSyncOutcome>, McpError> {
    let mut managed = load_managed(paths);
    let specs: Vec<&'static ClientSpec> = if target_clients.is_empty() {
        SUPPORTED_CLIENTS
            .iter()
            .filter(|s| managed.clients.contains_key(s.id))
            .collect()
    } else {
        target_clients
            .iter()
            .filter_map(|id| find_client_spec(id))
            .collect()
    };

    let mut outcomes = Vec::with_capacity(specs.len());
    for spec in specs {
        let prev_managed: BTreeSet<String> = managed
            .clients
            .get(spec.id)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect();
        if prev_managed.is_empty() {
            outcomes.push(ClientSyncOutcome {
                id: spec.id.to_owned(),
                ok: true,
                backup_path: None,
                added: 0,
                updated: 0,
                removed: 0,
                error: None,
            });
            continue;
        }
        let cfg_path = client_config_path(paths, spec);
        let backup_path = create_backup_if_exists(paths, spec.id, &cfg_path)?;
        let res = match spec.format {
            ClientFormat::TomlCodex => remove_toml_entries(&cfg_path, &prev_managed),
            _ => remove_json_entries(&cfg_path, spec, &prev_managed),
        };
        match res {
            Ok(removed) => {
                managed.clients.remove(spec.id);
                managed.files.remove(spec.id);
                outcomes.push(ClientSyncOutcome {
                    id: spec.id.to_owned(),
                    ok: true,
                    backup_path,
                    added: 0,
                    updated: 0,
                    removed,
                    error: None,
                });
            }
            Err(e) => outcomes.push(ClientSyncOutcome {
                id: spec.id.to_owned(),
                ok: false,
                backup_path,
                added: 0,
                updated: 0,
                removed: 0,
                error: Some(e.to_string()),
            }),
        }
    }
    save_managed(paths, &managed)?;
    Ok(outcomes)
}

fn select_specs(paths: &McpPaths, target_clients: &[String]) -> Vec<&'static ClientSpec> {
    if target_clients.is_empty() {
        SUPPORTED_CLIENTS
            .iter()
            .filter(|spec| is_client_detected(spec, &client_config_path(paths, spec)))
            .collect()
    } else {
        target_clients
            .iter()
            .filter_map(|id| find_client_spec(id))
            .collect()
    }
}

fn is_client_detected(spec: &ClientSpec, cfg_path: &Path) -> bool {
    if cfg_path.is_file() {
        return true;
    }
    // For `~/.claude.json`, don't treat `~` existing as Claude Code installed; require the file.
    if spec.id == "claude-code" {
        return false;
    }
    cfg_path.parent().is_some_and(Path::is_dir)
}

fn desired_servers_for_client(
    config: &McpConfig,
    client_id: &str,
    include_local_flash: bool,
) -> Vec<String> {
    let mut names: Vec<String> = config
        .servers
        .iter()
        .filter(|(name, srv)| {
            srv.enabled && is_server_allowed_for_client(config, name, Some(client_id))
        })
        .map(|(name, _)| name.clone())
        .collect();
    if include_local_flash
        && !names.iter().any(|n| n == "flash")
        && is_server_allowed_for_client(config, "flash", Some(client_id))
    {
        names.push("flash".to_owned());
    }
    names.sort();
    names
}

fn build_preview(
    paths: &McpPaths,
    config: &McpConfig,
    managed: &ManagedState,
    spec: &ClientSpec,
    include_local_flash: bool,
) -> ClientSyncPreview {
    let cfg_path = client_config_path(paths, spec);
    let detected = is_client_detected(spec, &cfg_path);
    let desired = desired_servers_for_client(config, spec.id, include_local_flash);
    let prev_managed: BTreeSet<String> = managed
        .clients
        .get(spec.id)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .collect();
    let existing_keys = read_existing_entry_keys(&cfg_path, spec);

    let mut add = Vec::new();
    let mut update = Vec::new();
    let mut foreign_preserved = Vec::new();
    for name in &desired {
        if prev_managed.contains(name) {
            update.push(name.clone());
        } else if existing_keys.contains(name) {
            foreign_preserved.push(name.clone());
        } else {
            add.push(name.clone());
        }
    }
    for key in &existing_keys {
        if !prev_managed.contains(key) && !foreign_preserved.contains(key) {
            foreign_preserved.push(key.clone());
        }
    }
    let desired_set: BTreeSet<&str> = desired.iter().map(String::as_str).collect();
    let remove: Vec<String> = prev_managed
        .iter()
        .filter(|name| !desired_set.contains(name.as_str()))
        .cloned()
        .collect();

    let mut warnings = Vec::new();
    if let Some(cap) = spec.default_tool_cap {
        warnings.push(format!(
            "{} enforces a {cap}-tool soft cap; use Client ACL max_tools if needed.",
            spec.name
        ));
    }
    if spec.format == ClientFormat::JsonZed {
        warnings
            .push("Zed context_servers does not support custom HTTP Authorization headers.".into());
    }
    if spec.format == ClientFormat::JsonClaudeDesktop {
        warnings
            .push("Claude Desktop uses stdio bridge entries pointing at the local gateway.".into());
    }

    ClientSyncPreview {
        id: spec.id.to_owned(),
        name: spec.name.to_owned(),
        config_path: cfg_path.display().to_string(),
        detected,
        add,
        update,
        remove,
        foreign_preserved,
        warnings,
    }
}

fn read_existing_entry_keys(path: &Path, spec: &ClientSpec) -> BTreeSet<String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeSet::new();
    };
    if spec.format == ClientFormat::TomlCodex {
        let Ok(doc) = raw.parse::<DocumentMut>() else {
            return BTreeSet::new();
        };
        return doc
            .get("mcp_servers")
            .and_then(Item::as_table_like)
            .map_or_default(|t| t.iter().map(|(k, _)| k.to_owned()).collect());
    }
    let cleaned = strip_jsonc_comments(&raw);
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&cleaned) else {
        return BTreeSet::new();
    };
    let key = json_root_key(spec.format);
    root.get(key)
        .and_then(Value::as_object)
        .map_or_default(|obj| obj.keys().cloned().collect())
}

fn apply_json_sync(
    path: &Path,
    spec: &ClientSpec,
    desired: &[String],
    prev_managed: &BTreeSet<String>,
    gateway_base_url: &str,
    token: Option<&GatewayToken>,
    require_auth: bool,
) -> Result<Vec<String>, McpError> {
    let mut root: Map<String, Value> = match fs::read_to_string(path) {
        Ok(raw) if !raw.trim().is_empty() => {
            let cleaned = strip_jsonc_comments(&raw);
            serde_json::from_str::<Value>(&cleaned)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default()
        }
        _ => Map::new(),
    };

    let root_key = json_root_key(spec.format);
    let mut servers_obj = root
        .get(root_key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let desired_set: BTreeSet<&str> = desired.iter().map(String::as_str).collect();
    for old in prev_managed {
        if !desired_set.contains(old.as_str()) {
            servers_obj.remove(old);
        }
    }

    let mut written = Vec::new();
    let base = gateway_base_url.trim_end_matches('/');
    for name in desired {
        if servers_obj.contains_key(name) && !prev_managed.contains(name) {
            // Foreign entry: never overwrite!
            continue;
        }
        let endpoint = format!("{base}/s/{name}?client={}", spec.id);
        let entry = build_json_entry(spec.format, &endpoint, token, require_auth);
        servers_obj.insert(name.clone(), entry);
        written.push(name.clone());
    }

    root.insert(root_key.to_owned(), Value::Object(servers_obj));
    let rendered = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| McpError::Internal(format!("serialize client json: {e}")))?;
    write_atomic(path, format!("{rendered}\n").as_bytes())?;
    Ok(written)
}

fn remove_json_entries(
    path: &Path,
    spec: &ClientSpec,
    prev_managed: &BTreeSet<String>,
) -> Result<usize, McpError> {
    let raw = match fs::read_to_string(path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => {
            return Err(McpError::Io {
                op: "read_client_json",
                detail: e.to_string(),
            });
        }
    };
    let cleaned = strip_jsonc_comments(&raw);
    let mut root = serde_json::from_str::<Value>(&cleaned)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let root_key = json_root_key(spec.format);
    let mut removed = 0;
    if let Some(obj) = root.get_mut(root_key).and_then(Value::as_object_mut) {
        for name in prev_managed {
            if obj.remove(name).is_some() {
                removed += 1;
            }
        }
    }
    let rendered = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| McpError::Internal(format!("serialize client json: {e}")))?;
    write_atomic(path, format!("{rendered}\n").as_bytes())?;
    Ok(removed)
}

fn apply_toml_sync(
    path: &Path,
    client_id: &str,
    desired: &[String],
    prev_managed: &BTreeSet<String>,
    gateway_base_url: &str,
    token: Option<&GatewayToken>,
    require_auth: bool,
) -> Result<Vec<String>, McpError> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut doc: DocumentMut = if existing.trim().is_empty() {
        DocumentMut::new()
    } else {
        existing
            .parse()
            .map_err(|e| McpError::InvalidConfig(format!("invalid Codex TOML: {e}")))?
    };

    if !doc.get("mcp_servers").is_some_and(Item::is_table) {
        let mut t = Table::new();
        t.set_implicit(true);
        doc.insert("mcp_servers", Item::Table(t));
    }
    let Some(servers_tbl) = doc.get_mut("mcp_servers").and_then(Item::as_table_mut) else {
        return Err(McpError::Internal("missing mcp_servers table".into()));
    };

    let desired_set: BTreeSet<&str> = desired.iter().map(String::as_str).collect();
    for old in prev_managed {
        if !desired_set.contains(old.as_str()) {
            servers_tbl.remove(old);
        }
    }

    let mut written = Vec::new();
    let base = gateway_base_url.trim_end_matches('/');
    for name in desired {
        if servers_tbl.contains_key(name) && !prev_managed.contains(name) {
            continue;
        }
        let endpoint = format!("{base}/s/{name}?client={client_id}");
        let mut entry = Table::new();
        entry["url"] = value(endpoint);
        if require_auth && let Some(tok) = token {
            let mut hdr = Table::new();
            hdr["Authorization"] = value(format!("Bearer {}", tok.expose()));
            entry["http_headers"] = Item::Table(hdr);
        }
        servers_tbl.insert(name, Item::Table(entry));
        written.push(name.clone());
    }

    write_atomic(path, doc.to_string().as_bytes())?;
    Ok(written)
}

fn remove_toml_entries(path: &Path, prev_managed: &BTreeSet<String>) -> Result<usize, McpError> {
    let existing = match fs::read_to_string(path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => {
            return Err(McpError::Io {
                op: "read_codex_toml",
                detail: e.to_string(),
            });
        }
    };
    let mut doc: DocumentMut = existing
        .parse()
        .map_err(|e| McpError::InvalidConfig(format!("invalid Codex TOML: {e}")))?;
    let mut removed = 0;
    if let Some(tbl) = doc.get_mut("mcp_servers").and_then(Item::as_table_mut) {
        for name in prev_managed {
            if tbl.remove(name).is_some() {
                removed += 1;
            }
        }
    }
    write_atomic(path, doc.to_string().as_bytes())?;
    Ok(removed)
}

fn build_json_entry(
    format: ClientFormat,
    endpoint: &str,
    token: Option<&GatewayToken>,
    require_auth: bool,
) -> Value {
    let auth_header = if require_auth {
        token.map(|t| format!("Bearer {}", t.expose()))
    } else {
        None
    };
    match format {
        ClientFormat::JsonMcpServers | ClientFormat::JsonServers => {
            if let Some(auth) = auth_header {
                json!({
                    "type": "http",
                    "url": endpoint,
                    "headers": { "Authorization": auth }
                })
            } else {
                json!({
                    "type": "http",
                    "url": endpoint
                })
            }
        }
        ClientFormat::JsonWindsurf => {
            if let Some(auth) = auth_header {
                json!({
                    "serverUrl": endpoint,
                    "headers": { "Authorization": auth }
                })
            } else {
                json!({ "serverUrl": endpoint })
            }
        }
        ClientFormat::JsonZed => {
            json!({ "url": endpoint })
        }
        ClientFormat::JsonClaudeDesktop => {
            json!({
                "command": "mcpgw",
                "args": ["connect", endpoint]
            })
        }
        ClientFormat::TomlCodex => json!({ "url": endpoint }),
    }
}

const fn json_root_key(format: ClientFormat) -> &'static str {
    match format {
        ClientFormat::JsonServers => "servers",
        ClientFormat::JsonZed => "context_servers",
        ClientFormat::JsonMcpServers
        | ClientFormat::JsonWindsurf
        | ClientFormat::JsonClaudeDesktop
        | ClientFormat::TomlCodex => "mcpServers",
    }
}

fn create_backup_if_exists(
    paths: &McpPaths,
    client_id: &str,
    cfg_path: &Path,
) -> Result<Option<String>, McpError> {
    let Ok(bytes) = fs::read(cfg_path) else {
        return Ok(None);
    };
    let backup_dir = paths.backups_dir(client_id);
    ensure_dir_secure(&backup_dir)?;
    let ts = now_iso8601().replace([':', '-'], "");
    let ext = cfg_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bak");
    let target = backup_dir.join(format!("{ts}.{ext}"));
    write_atomic_secure(&target, &bytes)?;
    Ok(Some(target.display().to_string()))
}

/// Strips JSONC `//` line comments and `/* ... */` block comments outside quoted strings.
#[must_use]
pub fn strip_jsonc_comments(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut in_str = false;
    let mut escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            out.push(char::from(b));
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(char::from(b));
        i += 1;
    }
    out
}
