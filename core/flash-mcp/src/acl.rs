//! Glob-lite stacked ACL evaluation, per-server rate limiting, and `pins/<server>.json` tool
//! definition drift detection.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::McpError;
use crate::config::{ClientRule, McpConfig, ToolRules};
use crate::paths::{McpPaths, write_atomic_secure};
use crate::token::now_iso8601;

/// Glob-lite pattern matcher matching canonical `mcpgw` semantics:
/// - `"*"` matches everything
/// - `"prefix*"` matches any name starting with `"prefix"`
/// - `"*suffix"` matches any name ending with `"suffix"`
/// - literal matches exact equality
#[must_use]
pub fn matches_glob_lite(pattern: &str, name: &str) -> bool {
    let p = pattern.trim();
    if p.is_empty() {
        return false;
    }
    if p == "*" {
        return true;
    }
    if let Some(prefix) = p.strip_suffix('*') {
        return name.starts_with(prefix);
    }
    if let Some(suffix) = p.strip_prefix('*') {
        return name.ends_with(suffix);
    }
    p == name
}

/// Evaluates one [`ToolRules`] layer:
/// 1. If `allow` is non-empty, `tool` must match at least one `allow` pattern.
/// 2. If `tool` matches any `deny` pattern, it is denied (deny always wins).
#[must_use]
pub fn tool_rules_allow(rules: &ToolRules, tool: &str) -> bool {
    if !rules.allow.is_empty() && !rules.allow.iter().any(|p| matches_glob_lite(p, tool)) {
        return false;
    }
    if rules.deny.iter().any(|p| matches_glob_lite(p, tool)) {
        return false;
    }
    true
}

/// Evaluates stacked server-level + optional client-level ACL for `(server, client, tool)`.
#[must_use]
pub fn is_tool_allowed(config: &McpConfig, server: &str, client: Option<&str>, tool: &str) -> bool {
    let Some(srv) = config.servers.get(server) else {
        // Built-in local server `"flash"` may not be in config.toml `[servers]`, so only check
        // client-level rules when present.
        if server == "flash" {
            return client_allows_server_and_tool(config, server, client, tool);
        }
        return false;
    };
    if !srv.enabled {
        return false;
    }
    if !tool_rules_allow(&srv.tools, tool) {
        return false;
    }
    client_allows_server_and_tool(config, server, client, tool)
}

/// Evaluates whether a client is allowed to reach `server` at all.
#[must_use]
pub fn is_server_allowed_for_client(
    config: &McpConfig,
    server: &str,
    client: Option<&str>,
) -> bool {
    let Some(kind) = client.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Some(rule) = config.clients.get(kind) else {
        return true;
    };
    rule.servers.is_empty() || rule.servers.iter().any(|s| s == server)
}

fn client_allows_server_and_tool(
    config: &McpConfig,
    server: &str,
    client: Option<&str>,
    tool: &str,
) -> bool {
    let Some(kind) = client.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Some(rule) = config.clients.get(kind) else {
        return true;
    };
    if !rule.servers.is_empty() && !rule.servers.iter().any(|s| s == server) {
        return false;
    }
    tool_rules_allow(&rule.tools, tool)
}

/// Returns the effective `max_tools` limit for `client`, if configured.
#[must_use]
pub fn client_max_tools(config: &McpConfig, client: Option<&str>) -> Option<usize> {
    let kind = client.map(str::trim).filter(|s| !s.is_empty())?;
    config.clients.get(kind).and_then(|c| c.max_tools)
}

/// Returns whether tool drift warnings are active for `(server, client)`.
#[must_use]
pub fn drift_warnings_enabled(config: &McpConfig, server: &str, client: Option<&str>) -> bool {
    if let Some(srv) = config.servers.get(server)
        && srv.tools.drift == "off"
    {
        return false;
    }
    if let Some(kind) = client.map(str::trim).filter(|s| !s.is_empty())
        && let Some(rule) = config.clients.get(kind)
        && rule.tools.drift == "off"
    {
        return false;
    }
    true
}

/// Sliding 60-second window rate limiter per upstream server.
#[derive(Debug, Default)]
pub struct RateLimiter {
    windows: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    /// Records one call to `server` if under `calls_per_minute`, returning `true` when allowed and
    /// `false` when throttled.
    #[must_use]
    pub fn check_and_record(&self, server: &str, calls_per_minute: Option<u32>) -> bool {
        let Some(limit) = calls_per_minute.filter(|&n| n >= 1) else {
            return true;
        };
        let now = Instant::now();
        let cutoff = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        let mut guard = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let queue = guard.entry(server.to_owned()).or_default();
        while queue.front().is_some_and(|&ts| ts < cutoff) {
            queue.pop_front();
        }
        if queue.len() >= limit as usize {
            return false;
        }
        queue.push_back(now);
        true
    }
}

/// One pinned tool fingerprint stored in `pins/<server>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPinEntry {
    /// BLAKE3 hex digest of canonical tool name, description, and inputSchema.
    pub hash: String,
    /// Character length of description (never stores raw description text).
    pub desc_len: usize,
}

/// Canonical `pins/<server>.json` file format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerPinFile {
    /// Schema version (`1`).
    pub version: u32,
    /// Server name.
    pub server: String,
    /// ISO-8601 timestamp when accepted/pinned.
    pub pinned_at: String,
    /// Map of tool name -> fingerprint.
    pub tools: BTreeMap<String, ToolPinEntry>,
    /// Tool names observed with drift since last pin (never contains raw tool text).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drift: Vec<String>,
}

/// One MCP tool descriptor returned by `tools/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolDescriptor {
    /// Tool name.
    pub name: String,
    /// Human-readable description.
    #[serde(default)]
    pub description: String,
    /// JSON Schema for tool input arguments.
    #[serde(default = "default_schema")]
    pub input_schema: Value,
    /// Optional mutating/write hint (true for Flash Local write tools or destructive annotations).
    #[serde(default)]
    pub is_mutating: bool,
}

fn default_schema() -> Value {
    serde_json::json!({ "type": "object", "properties": {} })
}

/// Computes the canonical BLAKE3 fingerprint for one MCP tool definition.
#[must_use]
pub fn hash_tool_descriptor(tool: &McpToolDescriptor) -> ToolPinEntry {
    let mut hasher = blake3::Hasher::new();
    hasher.update(tool.name.as_bytes());
    hasher.update(&[0]);
    hasher.update(tool.description.as_bytes());
    hasher.update(&[0]);
    let schema_str = canonical_json(&tool.input_schema);
    hasher.update(schema_str.as_bytes());
    ToolPinEntry {
        hash: hasher.finalize().to_hex().to_string(),
        desc_len: tool.description.chars().count(),
    }
}

/// Reads a server's `pins/<server>.json` if present.
#[must_use]
pub fn load_pin_file(paths: &McpPaths, server: &str) -> Option<ServerPinFile> {
    let raw = fs::read_to_string(paths.pin_path(server)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Writes or updates `pins/<server>.json` accepting the current `tools` as canonical (clears drift).
pub fn accept_tool_pins(
    paths: &McpPaths,
    server: &str,
    tools: &[McpToolDescriptor],
) -> Result<ServerPinFile, McpError> {
    let mut map = BTreeMap::new();
    for t in tools {
        map.insert(t.name.clone(), hash_tool_descriptor(t));
    }
    let pin = ServerPinFile {
        version: 1,
        server: server.to_owned(),
        pinned_at: now_iso8601(),
        tools: map,
        drift: Vec::new(),
    };
    let bytes = serde_json::to_vec_pretty(&pin)
        .map_err(|e| McpError::Internal(format!("serialize pin file: {e}")))?;
    write_atomic_secure(&paths.pin_path(server), &bytes)?;
    Ok(pin)
}

/// Compares live `tools` against `pins/<server>.json`:
/// - On first sight (no pin file yet), creates the initial pin file and returns empty drift.
/// - If a pin file exists, returns sorted names of tools whose hash changed or were added/removed,
///   and records only those tool names in `pin.drift`.
pub fn check_tool_drift(
    paths: &McpPaths,
    server: &str,
    tools: &[McpToolDescriptor],
) -> Result<Vec<String>, McpError> {
    let Some(mut existing) = load_pin_file(paths, server) else {
        let _ = accept_tool_pins(paths, server, tools)?;
        return Ok(Vec::new());
    };
    let mut current = BTreeMap::new();
    for t in tools {
        current.insert(t.name.clone(), hash_tool_descriptor(t));
    }
    let mut drifted = Vec::new();
    for (name, entry) in &current {
        match existing.tools.get(name) {
            Some(prev) if prev.hash == entry.hash => {}
            _ => drifted.push(name.clone()),
        }
    }
    for name in existing.tools.keys() {
        if !current.contains_key(name) {
            drifted.push(name.clone());
        }
    }
    drifted.sort();
    drifted.dedup();
    if existing.drift != drifted {
        existing.drift.clone_from(&drifted);
        let bytes = serde_json::to_vec_pretty(&existing)
            .map_err(|e| McpError::Internal(format!("serialize pin drift: {e}")))?;
        write_atomic_secure(&paths.pin_path(server), &bytes)?;
    }
    Ok(drifted)
}

/// Lists all servers currently recording drift warnings in `pins/*.json`.
#[must_use]
pub fn list_pin_drifts(paths: &McpPaths) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Ok(entries) = fs::read_dir(paths.pins_dir()) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(pin) = serde_json::from_str::<ServerPinFile>(&raw)
            && !pin.drift.is_empty()
        {
            out.insert(pin.server, pin.drift);
        }
    }
    out
}

/// Helper to build a serialized ACL view for UI editing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AclSnapshot {
    /// Per-client routing & tool rules.
    pub clients: BTreeMap<String, ClientRule>,
    /// Per-server tool rules (`server_name -> ToolRules`).
    pub servers: BTreeMap<String, ToolRules>,
}

fn canonical_json(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_default(),
        Value::Array(arr) => {
            let items: Vec<String> = arr.iter().map(canonical_json).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let pairs: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    let ks = serde_json::to_string(k).unwrap_or_default();
                    let vs = map.get(k).map_or_else(|| "null".to_owned(), canonical_json);
                    format!("{ks}:{vs}")
                })
                .collect();
            format!("{{{}}}", pairs.join(","))
        }
    }
}
