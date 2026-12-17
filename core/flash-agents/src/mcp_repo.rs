//! Safe repository-scoped `.mcp.json` discovery, SHA-256 trust pinning, and effective MCP server
//! set resolution across Global Hub, Project overrides, Repo `.mcp.json`, and Thread `@mcp` pins.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use flash_types::redacted_debug;
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AgentError;
use crate::policy::PathConfine;
use crate::sparks_types::{ProjectMcpOverride, ProjectMcpTrust};

/// Canonical repo-relative MCP manifest path.
pub const REPO_MCP_CONFIG_REL_PATH: &str = ".mcp.json";
/// Hard cap on `.mcp.json` size (256 KiB).
const MAX_REPO_MCP_BYTES: usize = 256 * 1024;
/// Maximum number of MCP servers accepted from one repo `.mcp.json`.
const MAX_REPO_MCP_SERVERS: usize = 32;

/// Parsed transport summary of one server declared inside a repository `.mcp.json`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case")]
pub enum RepoMcpTransport {
    /// Local argv-only stdio executable (never invoked via a shell).
    Stdio {
        /// Executable name or path.
        command: String,
        /// Positional argv arguments.
        args: Vec<String>,
        /// Declared environment variable key names (values are redacted and never emitted in UI).
        env_keys: Vec<String>,
    },
    /// Streamable HTTP / HTTPS MCP endpoint.
    Http {
        /// Target `http://` or `https://` URL.
        url: String,
        /// Declared HTTP header names (values are redacted and never emitted in UI).
        header_keys: Vec<String>,
    },
}

impl std::fmt::Debug for RepoMcpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stdio { env_keys, .. } => f
                .debug_struct("Stdio")
                .field("command", &"***")
                .field("env_keys_len", &env_keys.len())
                .finish(),
            Self::Http { header_keys, .. } => f
                .debug_struct("Http")
                .field("url", &"***")
                .field("header_keys_len", &header_keys.len())
                .finish(),
        }
    }
}

/// One validated MCP server entry parsed from `<project_root>/.mcp.json`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoMcpServerEntry {
    /// Validated server name (`[A-Za-z0-9_-]{1,64}`, never `"flash"`).
    pub name: String,
    /// Transport specification shown to the user in the Repo MCP Trust Card.
    pub transport: RepoMcpTransport,
}

redacted_debug!(RepoMcpServerEntry { name ; transport });

/// Parsed `<project_root>/.mcp.json` snapshot paired with its content SHA-256 digest.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoMcpManifest {
    /// Project-relative path (`".mcp.json"`).
    pub rel_path: String,
    /// Lowercase hex SHA-256 digest of the raw `.mcp.json` bytes.
    pub sha256_hex: String,
    /// Validated servers declared in the file.
    pub servers: Vec<RepoMcpServerEntry>,
}

redacted_debug!(RepoMcpManifest { rel_path, sha256_hex ; servers });

/// Resolved MCP server attachment plan for one Sparks project/thread run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveMcpPlan {
    /// Ordered, deduplicated server names active for this run (from Global Hub + trusted repo).
    pub active_servers: Vec<String>,
    /// Servers present in `.mcp.json` that are currently blocked awaiting user trust approval.
    pub untrusted_manifest: Option<RepoMcpManifest>,
    /// True when `.mcp.json` exists and matches a stored SHA-256 trust approval.
    pub repo_manifest_trusted: bool,
}

/// Validates an MCP server identifier (`1..=64` ASCII `[A-Za-z0-9_-]`, cannot shadow `"flash"`).
#[must_use]
pub fn is_valid_mcp_server_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.eq_ignore_ascii_case("flash")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Inspects `<project_root>/.mcp.json` through [`PathConfine`] without executing anything.
///
/// Returns `Ok(None)` when `.mcp.json` does not exist. Rejects symlinks escaping `project_root`,
/// non-regular files, and files exceeding 256 KiB.
pub fn inspect_repo_mcp_manifest(
    project_root: &Path,
) -> Result<Option<RepoMcpManifest>, AgentError> {
    let raw_candidate = project_root.join(REPO_MCP_CONFIG_REL_PATH);
    if std::fs::symlink_metadata(&raw_candidate).is_err() {
        return Ok(None);
    }

    let confine = PathConfine::new(project_root)?;
    let resolved = confine.resolve_read(Path::new(REPO_MCP_CONFIG_REL_PATH))?;
    let meta = std::fs::symlink_metadata(&resolved).map_err(|source| AgentError::Io {
        context: "inspecting repo .mcp.json",
        source,
    })?;
    if !meta.file_type().is_file() {
        return Err(AgentError::PathViolation {
            reason: ".mcp.json must be a regular file inside the project".to_owned(),
        });
    }

    let file = File::open(&resolved).map_err(|source| AgentError::Io {
        context: "opening repo .mcp.json",
        source,
    })?;
    let mut bytes = Vec::new();
    let cap = u64::try_from(MAX_REPO_MCP_BYTES + 1).unwrap_or(u64::MAX);
    file.take(cap)
        .read_to_end(&mut bytes)
        .map_err(|source| AgentError::Io {
            context: "reading repo .mcp.json",
            source,
        })?;
    if bytes.len() > MAX_REPO_MCP_BYTES {
        return Err(AgentError::SizeLimitExceeded {
            what: ".mcp.json",
            limit_bytes: MAX_REPO_MCP_BYTES,
        });
    }

    let sha256_hex = sha256_hex(&bytes);
    let parsed: Value = serde_json::from_slice(&bytes)?;
    let servers = parse_repo_mcp_servers(&parsed)?;
    Ok(Some(RepoMcpManifest {
        rel_path: REPO_MCP_CONFIG_REL_PATH.to_owned(),
        sha256_hex,
        servers,
    }))
}

/// Computes the effective MCP server set for a run given Global Hub servers, an optional parsed
/// `.mcp.json` manifest, stored SHA-256 trust records, per-project enable/disable overrides, and
/// optional thread-level `@mcp` pin/exclude overrides.
#[must_use]
pub fn resolve_effective_mcp_plan(
    global_enabled_servers: &[String],
    repo_manifest: Option<RepoMcpManifest>,
    trust_records: &[ProjectMcpTrust],
    project_overrides: &[ProjectMcpOverride],
    thread_pinned: &[String],
    thread_disabled: &[String],
) -> EffectiveMcpPlan {
    let mut override_map: BTreeMap<&str, bool> = BTreeMap::new();
    for ov in project_overrides {
        override_map.insert(ov.server_name.as_str(), ov.enabled);
    }
    let disabled_set: BTreeSet<&str> = thread_disabled.iter().map(String::as_str).collect();

    let (repo_trusted, untrusted_manifest, trusted_repo_names) = match repo_manifest {
        None => (false, None, Vec::new()),
        Some(manifest) => {
            let is_trusted = trust_records.iter().any(|t| {
                t.config_rel_path == manifest.rel_path
                    && t.sha256_hex.eq_ignore_ascii_case(&manifest.sha256_hex)
            });
            if is_trusted {
                let names: Vec<String> = manifest.servers.iter().map(|s| s.name.clone()).collect();
                (true, None, names)
            } else if manifest.servers.is_empty() {
                (false, None, Vec::new())
            } else {
                (false, Some(manifest), Vec::new())
            }
        }
    };

    let mut active: BTreeSet<String> = BTreeSet::new();
    for name in global_enabled_servers
        .iter()
        .chain(trusted_repo_names.iter())
    {
        if !is_valid_mcp_server_name(name) {
            continue;
        }
        if override_map.get(name.as_str()) == Some(&false) {
            continue;
        }
        if disabled_set.contains(name.as_str()) {
            continue;
        }
        active.insert(name.clone());
    }

    // Explicit per-project `enabled = true` or thread `@mcp:<name>` pins can re-enable a known
    // server (never bypassing untrusted repo `.mcp.json`!).
    let known_allowed: BTreeSet<&str> = global_enabled_servers
        .iter()
        .chain(trusted_repo_names.iter())
        .map(String::as_str)
        .collect();
    for pin in thread_pinned {
        if is_valid_mcp_server_name(pin)
            && known_allowed.contains(pin.as_str())
            && !disabled_set.contains(pin.as_str())
        {
            active.insert(pin.clone());
        }
    }

    EffectiveMcpPlan {
        active_servers: active.into_iter().collect(),
        untrusted_manifest,
        repo_manifest_trusted: repo_trusted,
    }
}

fn parse_repo_mcp_servers(root: &Value) -> Result<Vec<RepoMcpServerEntry>, AgentError> {
    let Some(map) = root.get("mcpServers").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    if map.len() > MAX_REPO_MCP_SERVERS {
        return Err(AgentError::InvalidInput(format!(
            ".mcp.json declares more than {MAX_REPO_MCP_SERVERS} servers"
        )));
    }
    let mut out = Vec::new();
    for (name, spec) in map {
        if !is_valid_mcp_server_name(name) {
            return Err(AgentError::InvalidInput(format!(
                "invalid MCP server name '{name}' in .mcp.json"
            )));
        }
        let Some(obj) = spec.as_object() else {
            return Err(AgentError::InvalidInput(format!(
                "MCP server '{name}' must be a JSON object"
            )));
        };
        if let Some(url) = obj.get("url").and_then(Value::as_str).map(str::trim)
            && !url.is_empty()
        {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(AgentError::InvalidInput(format!(
                    "MCP server '{name}' url must use http:// or https://"
                )));
            }
            let header_keys = obj
                .get("headers")
                .and_then(Value::as_object)
                .map_or_default(|m| m.keys().cloned().collect());
            out.push(RepoMcpServerEntry {
                name: name.clone(),
                transport: RepoMcpTransport::Http {
                    url: url.to_owned(),
                    header_keys,
                },
            });
        } else if let Some(command) = obj.get("command").and_then(Value::as_str).map(str::trim)
            && !command.is_empty()
        {
            let args = obj
                .get("args")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                });
            let env_keys = obj
                .get("env")
                .and_then(Value::as_object)
                .map_or_default(|m| m.keys().cloned().collect());
            out.push(RepoMcpServerEntry {
                name: name.clone(),
                transport: RepoMcpTransport::Stdio {
                    command: command.to_owned(),
                    args,
                    env_keys,
                },
            });
        } else {
            return Err(AgentError::InvalidInput(format!(
                "MCP server '{name}' must define either 'url' or 'command'"
            )));
        }
    }
    Ok(out)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    let digest = ctx.finish();
    let mut hex = String::with_capacity(64);
    for b in digest.as_ref() {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}
