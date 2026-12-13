//! Canonical `mcpgw` `config.toml` (`version = 1`) model and comment-preserving `toml_edit` I/O.
//!
//! Credentials (`env` values, HTTP `headers`, OAuth secrets) are redacted in `Debug` output and
//! never emitted in UI state snapshots.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{Array, DocumentMut, Item, Table, value};

use crate::McpError;
use crate::paths::write_atomic_secure;

/// Canonical `mcpgw` config schema version.
pub const CONFIG_VERSION: i64 = 1;

/// Top-level canonical `mcpgw` configuration (`~/.config/mcpgw/config.toml`).
#[derive(Clone, PartialEq, Eq)]
pub struct McpConfig {
    /// Schema version (canonical `1`).
    pub version: i64,
    /// Gateway authentication and listener policy.
    pub gateway: GatewaySection,
    /// Traffic capture redaction and retention settings.
    pub capture: CaptureSection,
    /// Per-client routing and ACL rules (`[clients.<kind>]`).
    pub clients: BTreeMap<String, ClientRule>,
    /// Configured upstream MCP servers (`[servers.<name>]`).
    pub servers: BTreeMap<String, ServerConfig>,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            gateway: GatewaySection::default(),
            capture: CaptureSection::default(),
            clients: BTreeMap::new(),
            servers: BTreeMap::new(),
        }
    }
}

impl fmt::Debug for McpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpConfig")
            .field("version", &self.version)
            .field("gateway", &self.gateway)
            .field("capture", &self.capture)
            .field("clients", &self.clients)
            .field("servers_count", &self.servers.len())
            .finish()
    }
}

/// `[gateway]` section in `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewaySection {
    /// When true, every request requires `Authorization: Bearer <token>`.
    #[serde(default)]
    pub require_token: bool,
}

/// `[capture]` section in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureSection {
    /// Additional case-insensitive substrings / key patterns to redact in traffic JSONL.
    #[serde(default)]
    pub redact: Vec<String>,
    /// Days to retain daily JSONL files (`0` = keep all).
    #[serde(default = "default_retain_days")]
    pub retain_days: u32,
}

const fn default_retain_days() -> u32 {
    14
}

impl Default for CaptureSection {
    fn default() -> Self {
        Self {
            redact: Vec::new(),
            retain_days: default_retain_days(),
        }
    }
}

/// Glob-lite tool ACL and drift policy (`[servers.<n>.tools]` or `[clients.<k>.tools]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRules {
    /// Non-empty means deny-by-default unless matched by at least one glob-lite pattern.
    #[serde(default)]
    pub allow: Vec<String>,
    /// Explicitly denied glob-lite patterns (always wins over `allow`).
    #[serde(default)]
    pub deny: Vec<String>,
    /// Tool-definition pin drift behavior: `"warn"` (default) or `"off"`.
    #[serde(default = "default_drift")]
    pub drift: String,
}

fn default_drift() -> String {
    "warn".to_owned()
}

impl Default for ToolRules {
    fn default() -> Self {
        Self {
            allow: Vec::new(),
            deny: Vec::new(),
            drift: default_drift(),
        }
    }
}

/// Per-client server routing and ACL section (`[clients.<kind>]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientRule {
    /// Empty means all enabled servers; non-empty restricts client to named servers.
    #[serde(default)]
    pub servers: Vec<String>,
    /// Optional cap on exposed tools (e.g. Windsurf 100-tool limit).
    #[serde(default)]
    pub max_tools: Option<usize>,
    /// Client-level tool allow/deny/drift rules stacked on top of server rules.
    #[serde(default)]
    pub tools: ToolRules,
}

/// Optional OAuth metadata on HTTP upstreams (`[servers.<name>.auth]`).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerAuthConfig {
    /// Optional static OAuth `client_id`.
    #[serde(default)]
    pub client_id: Option<String>,
    /// Environment variable name holding client secret (never the secret itself).
    #[serde(default)]
    pub client_secret_env: Option<String>,
    /// Requested OAuth scopes.
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl fmt::Debug for ServerAuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerAuthConfig")
            .field("has_client_id", &self.client_id.is_some())
            .field("has_client_secret_env", &self.client_secret_env.is_some())
            .field("scopes_count", &self.scopes.len())
            .finish()
    }
}

/// Upstream server transport specification (flattened inside `[servers.<name>]`).
#[derive(Clone, PartialEq, Eq)]
pub enum ServerTransport {
    /// Local child process communicating over newline-delimited JSON-RPC on stdio.
    Stdio {
        /// Executable name or path (never executed through a shell).
        command: String,
        /// Positional argv arguments.
        args: Vec<String>,
        /// Additional environment variables passed to the child process.
        env: BTreeMap<String, String>,
    },
    /// Remote or local Streamable HTTP MCP server.
    Http {
        /// Target HTTP/HTTPS endpoint URL.
        url: String,
        /// Optional argv-only command that prints `Name: Value` headers on stdout.
        headers_command: Vec<String>,
        /// Static headers attached to upstream HTTP calls.
        headers: BTreeMap<String, String>,
        /// Optional OAuth client metadata.
        auth: Option<ServerAuthConfig>,
    },
}

impl fmt::Debug for ServerTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdio { command, args, env } => f
                .debug_struct("Stdio")
                .field("command", command)
                .field("args_count", &args.len())
                .field("env_keys", &env.keys().collect::<Vec<_>>())
                .finish(),
            Self::Http {
                url,
                headers_command,
                headers,
                auth,
            } => f
                .debug_struct("Http")
                .field("url", url)
                .field("has_headers_command", &!headers_command.is_empty())
                .field("header_keys", &headers.keys().collect::<Vec<_>>())
                .field("auth", auth)
                .finish(),
        }
    }
}

/// One upstream MCP server entry (`[servers.<name>]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    /// Whether this server is active for routing and client sync.
    pub enabled: bool,
    /// Optional descriptive tags.
    pub tags: Vec<String>,
    /// Optional per-server rate limit (`>= 1` calls per minute).
    pub calls_per_minute: Option<u32>,
    /// Transport (`stdio` or `http`).
    pub transport: ServerTransport,
    /// Server-level tool ACL and drift policy.
    pub tools: ToolRules,
}

/// Sanitized server summary safe for UI state JSON (zero env values, headers, or OAuth secrets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerSummary {
    /// Server identifier.
    pub name: String,
    /// Enabled flag.
    pub enabled: bool,
    /// `"stdio"` or `"http"`.
    pub transport_type: String,
    /// Command (stdio) or URL (http).
    pub target: String,
    /// Stdio args (non-secret argv list; empty for http).
    pub args: Vec<String>,
    /// Env variable names only (values omitted).
    pub env_keys: Vec<String>,
    /// Header names only (values omitted).
    pub header_keys: Vec<String>,
    /// Tags.
    pub tags: Vec<String>,
    /// Per-server calls/minute limit if set.
    pub calls_per_minute: Option<u32>,
    /// Server-level tool rules.
    pub tools: ToolRules,
}

impl ServerConfig {
    /// Produces a secret-free summary suitable for FFI JSON responses.
    #[must_use]
    pub fn summary(&self, name: &str) -> ServerSummary {
        match &self.transport {
            ServerTransport::Stdio { command, args, env } => ServerSummary {
                name: name.to_owned(),
                enabled: self.enabled,
                transport_type: "stdio".to_owned(),
                target: command.clone(),
                args: args.clone(),
                env_keys: env.keys().cloned().collect(),
                header_keys: Vec::new(),
                tags: self.tags.clone(),
                calls_per_minute: self.calls_per_minute,
                tools: self.tools.clone(),
            },
            ServerTransport::Http { url, headers, .. } => ServerSummary {
                name: name.to_owned(),
                enabled: self.enabled,
                transport_type: "http".to_owned(),
                target: url.clone(),
                args: Vec::new(),
                env_keys: Vec::new(),
                header_keys: headers.keys().cloned().collect(),
                tags: self.tags.clone(),
                calls_per_minute: self.calls_per_minute,
                tools: self.tools.clone(),
            },
        }
    }
}

/// Validates a canonical MCP server name (`[A-Za-z0-9_-]`, 1..=64 chars).
pub fn validate_server_name(name: &str) -> Result<(), McpError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(McpError::InvalidConfig(
            "server name must be 1..=64 characters".into(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(McpError::InvalidConfig(
            "server name may contain only ASCII letters, digits, '-', '_', or '.'".into(),
        ));
    }
    Ok(())
}

/// Loads `config.toml` if present, or returns an empty default [`McpConfig`] when missing.
pub fn load_config(path: &Path) -> Result<McpConfig, McpError> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(McpConfig::default()),
        Err(e) => {
            return Err(McpError::Io {
                op: "read_config",
                detail: e.to_string(),
            });
        }
    };
    parse_config_str(&raw)
}

/// Parses a `config.toml` document string into [`McpConfig`].
pub fn parse_config_str(raw: &str) -> Result<McpConfig, McpError> {
    let doc: DocumentMut = raw
        .parse()
        .map_err(|e| McpError::InvalidConfig(format!("invalid TOML syntax: {e}")))?;

    let version = doc
        .get("version")
        .and_then(Item::as_integer)
        .unwrap_or(CONFIG_VERSION);

    let gateway = doc
        .get("gateway")
        .and_then(Item::as_table_like)
        .map_or_else(GatewaySection::default, |t| GatewaySection {
            require_token: t
                .get("require_token")
                .and_then(Item::as_bool)
                .unwrap_or(false),
        });

    let capture = doc
        .get("capture")
        .and_then(Item::as_table_like)
        .map_or_else(CaptureSection::default, |t| CaptureSection {
            redact: read_string_array(t.get("redact")),
            retain_days: t
                .get("retain_days")
                .and_then(Item::as_integer)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(default_retain_days()),
        });

    let mut clients = BTreeMap::new();
    if let Some(table) = doc.get("clients").and_then(Item::as_table_like) {
        for (kind, item) in table.iter() {
            if let Some(ct) = item.as_table_like() {
                let rule = ClientRule {
                    servers: read_string_array(ct.get("servers")),
                    max_tools: ct
                        .get("max_tools")
                        .and_then(Item::as_integer)
                        .and_then(|v| usize::try_from(v).ok()),
                    tools: parse_tool_rules(ct.get("tools")),
                };
                clients.insert(kind.to_owned(), rule);
            }
        }
    }

    let mut servers = BTreeMap::new();
    if let Some(table) = doc.get("servers").and_then(Item::as_table_like) {
        for (name, item) in table.iter() {
            if let Some(st) = item.as_table_like()
                && let Some(srv) = parse_server_table(st)
            {
                servers.insert(name.to_owned(), srv);
            }
        }
    }

    Ok(McpConfig {
        version,
        gateway,
        capture,
        clients,
        servers,
    })
}

/// Writes `config` back to `path` while preserving existing TOML comments, formatting, and
/// unknown keys via `toml_edit`.
pub fn save_config_preserving(path: &Path, config: &McpConfig) -> Result<(), McpError> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let rendered = update_config_str(&existing, config)?;
    write_atomic_secure(path, rendered.as_bytes())
}

/// Applies `config` onto an existing TOML string, preserving comments and untouched tables.
#[expect(
    clippy::too_many_lines,
    reason = "single comment-preserving toml_edit document update across gateway, capture, clients, and servers"
)]
pub fn update_config_str(existing: &str, config: &McpConfig) -> Result<String, McpError> {
    let mut doc: DocumentMut = if existing.trim().is_empty() {
        DocumentMut::new()
    } else {
        existing
            .parse()
            .map_err(|e| McpError::InvalidConfig(format!("invalid existing TOML: {e}")))?
    };

    doc["version"] = value(config.version);

    {
        let gw = ensure_subtable(doc.as_table_mut(), "gateway");
        gw["require_token"] = value(config.gateway.require_token);
    }
    {
        let cap = ensure_subtable(doc.as_table_mut(), "capture");
        if !config.capture.redact.is_empty() || cap.contains_key("redact") {
            cap["redact"] = to_toml_array(&config.capture.redact);
        }
        if config.capture.retain_days != default_retain_days() || cap.contains_key("retain_days") {
            cap["retain_days"] = value(i64::from(config.capture.retain_days));
        }
    }

    // Update [clients.*]
    if !config.clients.is_empty() || doc.contains_key("clients") {
        let clients_tbl = ensure_subtable(doc.as_table_mut(), "clients");
        clients_tbl.set_implicit(true);
        let stale: Vec<String> = clients_tbl
            .iter()
            .map(|(k, _)| k.to_owned())
            .filter(|k| !config.clients.contains_key(k))
            .collect();
        for k in stale {
            clients_tbl.remove(&k);
        }
        for (kind, rule) in &config.clients {
            let ct = ensure_subtable(clients_tbl, kind);
            ct["servers"] = to_toml_array(&rule.servers);
            if let Some(max_tools) = rule.max_tools {
                ct["max_tools"] = value(i64::try_from(max_tools).unwrap_or(i64::MAX));
            } else {
                ct.remove("max_tools");
            }
            write_tool_rules(ct, &rule.tools);
        }
    }

    // Update [servers.*]
    let servers_tbl = ensure_subtable(doc.as_table_mut(), "servers");
    servers_tbl.set_implicit(true);
    let stale_servers: Vec<String> = servers_tbl
        .iter()
        .map(|(k, _)| k.to_owned())
        .filter(|k| !config.servers.contains_key(k))
        .collect();
    for k in stale_servers {
        servers_tbl.remove(&k);
    }
    for (name, srv) in &config.servers {
        let st = ensure_subtable(servers_tbl, name);
        st["enabled"] = value(srv.enabled);
        if !srv.tags.is_empty() || st.contains_key("tags") {
            st["tags"] = to_toml_array(&srv.tags);
        }
        if let Some(cpm) = srv.calls_per_minute {
            st["calls_per_minute"] = value(i64::from(cpm.max(1)));
        } else {
            st.remove("calls_per_minute");
        }
        match &srv.transport {
            ServerTransport::Stdio { command, args, env } => {
                st["type"] = value("stdio");
                st["command"] = value(command.as_str());
                st["args"] = to_toml_array(args);
                st.remove("url");
                st.remove("headers");
                st.remove("headers_command");
                st.remove("auth");
                if env.is_empty() {
                    st.remove("env");
                } else {
                    let env_tbl = ensure_subtable(st, "env");
                    let stale_env: Vec<String> = env_tbl
                        .iter()
                        .map(|(k, _)| k.to_owned())
                        .filter(|k| !env.contains_key(k))
                        .collect();
                    for k in stale_env {
                        env_tbl.remove(&k);
                    }
                    for (k, v) in env {
                        env_tbl[k.as_str()] = value(v.as_str());
                    }
                }
            }
            ServerTransport::Http {
                url,
                headers_command,
                headers,
                auth,
            } => {
                st["type"] = value("http");
                st["url"] = value(url.as_str());
                st.remove("command");
                st.remove("args");
                st.remove("env");
                if headers_command.is_empty() {
                    st.remove("headers_command");
                } else {
                    st["headers_command"] = to_toml_array(headers_command);
                }
                if headers.is_empty() {
                    st.remove("headers");
                } else {
                    let h_tbl = ensure_subtable(st, "headers");
                    let stale_h: Vec<String> = h_tbl
                        .iter()
                        .map(|(k, _)| k.to_owned())
                        .filter(|k| !headers.contains_key(k))
                        .collect();
                    for k in stale_h {
                        h_tbl.remove(&k);
                    }
                    for (k, v) in headers {
                        h_tbl[k.as_str()] = value(v.as_str());
                    }
                }
                if let Some(a) = auth {
                    let a_tbl = ensure_subtable(st, "auth");
                    if let Some(cid) = &a.client_id {
                        a_tbl["client_id"] = value(cid.as_str());
                    } else {
                        a_tbl.remove("client_id");
                    }
                    if let Some(env_name) = &a.client_secret_env {
                        a_tbl["client_secret_env"] = value(env_name.as_str());
                    } else {
                        a_tbl.remove("client_secret_env");
                    }
                    if a.scopes.is_empty() {
                        a_tbl.remove("scopes");
                    } else {
                        a_tbl["scopes"] = to_toml_array(&a.scopes);
                    }
                } else {
                    st.remove("auth");
                }
            }
        }
        write_tool_rules(st, &srv.tools);
    }

    Ok(doc.to_string())
}

fn parse_server_table(st: &dyn toml_edit::TableLike) -> Option<ServerConfig> {
    let enabled = st.get("enabled").and_then(Item::as_bool).unwrap_or(true);
    let tags = read_string_array(st.get("tags"));
    let calls_per_minute = st
        .get("calls_per_minute")
        .and_then(Item::as_integer)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v >= 1);
    let tools = parse_tool_rules(st.get("tools"));

    let ttype = st.get("type").and_then(Item::as_str).unwrap_or_else(|| {
        if st.get("url").is_some() {
            "http"
        } else {
            "stdio"
        }
    });

    let transport = match ttype {
        "http" | "sse" | "streamable-http" => {
            let url = st.get("url").and_then(Item::as_str)?.trim().to_owned();
            let headers_command = read_string_array(st.get("headers_command"));
            let headers = read_string_map(st.get("headers"));
            let auth = st
                .get("auth")
                .and_then(Item::as_table_like)
                .map(|at| ServerAuthConfig {
                    client_id: at
                        .get("client_id")
                        .and_then(Item::as_str)
                        .map(str::to_owned),
                    client_secret_env: at
                        .get("client_secret_env")
                        .and_then(Item::as_str)
                        .map(str::to_owned),
                    scopes: read_string_array(at.get("scopes")),
                });
            ServerTransport::Http {
                url,
                headers_command,
                headers,
                auth,
            }
        }
        _ => {
            let command = st.get("command").and_then(Item::as_str)?.trim().to_owned();
            let args = read_string_array(st.get("args"));
            let env = read_string_map(st.get("env"));
            ServerTransport::Stdio { command, args, env }
        }
    };

    Some(ServerConfig {
        enabled,
        tags,
        calls_per_minute,
        transport,
        tools,
    })
}

fn parse_tool_rules(item: Option<&Item>) -> ToolRules {
    let Some(t) = item.and_then(Item::as_table_like) else {
        return ToolRules::default();
    };
    let drift = t
        .get("drift")
        .and_then(Item::as_str)
        .filter(|s| *s == "warn" || *s == "off")
        .unwrap_or("warn")
        .to_owned();
    ToolRules {
        allow: read_string_array(t.get("allow")),
        deny: read_string_array(t.get("deny")),
        drift,
    }
}

fn write_tool_rules(parent: &mut Table, rules: &ToolRules) {
    let is_default = rules.allow.is_empty() && rules.deny.is_empty() && rules.drift == "warn";
    if is_default && !parent.contains_key("tools") {
        return;
    }
    let tbl = ensure_subtable(parent, "tools");
    if rules.allow.is_empty() {
        tbl.remove("allow");
    } else {
        tbl["allow"] = to_toml_array(&rules.allow);
    }
    if rules.deny.is_empty() {
        tbl.remove("deny");
    } else {
        tbl["deny"] = to_toml_array(&rules.deny);
    }
    if rules.drift == "warn" && !tbl.contains_key("drift") {
        // leave omitted when default
    } else {
        tbl["drift"] = value(rules.drift.as_str());
    }
    if tbl.is_empty() {
        parent.remove("tools");
    }
}

fn ensure_subtable<'a>(parent: &'a mut Table, key: &str) -> &'a mut Table {
    if !parent.get(key).is_some_and(Item::is_table) {
        parent.insert(key, Item::Table(Table::new()));
    }
    // Safe fallback if key somehow wasn't a table (unreachable because we inserted one above).
    match parent.get_mut(key).and_then(Item::as_table_mut) {
        Some(t) => t,
        None => unreachable!("just inserted Table for {key}"),
    }
}

fn to_toml_array(values: &[String]) -> Item {
    let mut arr = Array::new();
    for v in values {
        arr.push(v.as_str());
    }
    value(arr)
}

fn read_string_array(item: Option<&Item>) -> Vec<String> {
    item.and_then(Item::as_array).map_or_default(|arr| {
        arr.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    })
}

fn read_string_map(item: Option<&Item>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(tbl) = item.and_then(Item::as_table_like) {
        for (k, v) in tbl.iter() {
            if let Some(s) = v.as_str() {
                out.insert(k.to_owned(), s.to_owned());
            }
        }
    }
    out
}
