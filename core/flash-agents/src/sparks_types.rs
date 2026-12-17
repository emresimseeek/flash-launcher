//! Extended Flash Sparks domain types for interaction modes, reasoning effort, environment
//! targeting, subagent orchestration, secret delivery, PR watching, and project MCP scoping.

use std::fmt;
use std::str::FromStr;

use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::AgentError;

/// Default local machine environment identifier (reserves clean multi-machine routing for Phase 2).
pub const DEFAULT_ENVIRONMENT_ID: &str = "local";

/// Maximum nesting depth for parent -> child subagent delegation (`0 = root`, `1 = child`, `2 = grandchild`).
pub const MAX_SUBAGENT_DEPTH: u8 = 2;

/// Interaction mode governing whether a run may mutate workspace/external state or is strictly
/// restricted to read-only research and planning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionMode {
    /// Normal autonomous execution honoring the thread's approval policy.
    #[default]
    Default,
    /// Hard-enforced read-only planning mode (blocks all writes, shell exec, and mutating MCP tools).
    Plan,
}

impl InteractionMode {
    /// Stable snake-case wire and SQLite identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Plan => "plan",
        }
    }
}

impl fmt::Display for InteractionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for InteractionMode {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "" | "default" => Ok(Self::Default),
            "plan" => Ok(Self::Plan),
            _ => Err(AgentError::InvalidInput(
                "unknown interaction mode (expected default or plan)".to_owned(),
            )),
        }
    }
}

/// Per-thread / per-turn reasoning depth mapped consistently across Native, Claude, Codex, Agy,
/// and ACP drivers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    /// Fast, minimal reasoning tokens.
    Low,
    /// Balanced default reasoning depth.
    #[default]
    Medium,
    /// Deep multi-step reasoning for complex architecture or debugging.
    High,
    /// Maximum reasoning budget (clamped to `high` on drivers that cap at `high`).
    #[serde(rename = "xhigh")]
    XHigh,
}

impl ReasoningEffort {
    /// Stable snake-case wire and SQLite identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
        }
    }

    /// Maps into the `claude` CLI `--effort` level (`low | medium | high`).
    #[must_use]
    pub const fn claude_flag(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High | Self::XHigh => "high",
        }
    }

    /// Maps into the `codex` CLI `-c model_reasoning_effort=<val>` level.
    #[must_use]
    pub const fn codex_value(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
        }
    }

    /// Maps into `flash_ai::ReasoningEffort` for `NativeDriver`.
    #[must_use]
    pub const fn to_ai_effort(self) -> flash_ai::ReasoningEffort {
        match self {
            Self::Low => flash_ai::ReasoningEffort::Low,
            Self::Medium => flash_ai::ReasoningEffort::Medium,
            Self::High | Self::XHigh => flash_ai::ReasoningEffort::High,
        }
    }
}

impl fmt::Display for ReasoningEffort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ReasoningEffort {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "low" => Ok(Self::Low),
            "" | "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "xhigh" | "x_high" | "max" => Ok(Self::XHigh),
            _ => Err(AgentError::InvalidInput(
                "unknown reasoning effort (expected low, medium, high, or xhigh)".to_owned(),
            )),
        }
    }
}

/// Workspace isolation strategy for a delegated child thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentIsolation {
    /// Shares the parent thread's active worktree / project directory.
    #[default]
    Shared,
    /// Creates a dedicated isolated git worktree branched from the parent's `HEAD`.
    Worktree,
}

impl SubagentIsolation {
    /// Stable snake-case wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }
}

impl FromStr for SubagentIsolation {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "" | "shared" => Ok(Self::Shared),
            "worktree" => Ok(Self::Worktree),
            _ => Err(AgentError::InvalidInput(
                "unknown subagent isolation (expected shared or worktree)".to_owned(),
            )),
        }
    }
}

/// Delivery mechanism for a private secret collected via `request_secret` (never persisted to disk
/// or chat history).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretDelivery {
    /// Injected strictly via `RunSpec.env_secret` into the single approved command.
    #[default]
    Env,
    /// Written to an ephemeral `0600` file, overwritten and unlinked immediately after command exit.
    File,
}

impl SecretDelivery {
    /// Stable snake-case wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::File => "file",
        }
    }
}

impl FromStr for SecretDelivery {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "" | "env" => Ok(Self::Env),
            "file" => Ok(Self::File),
            _ => Err(AgentError::InvalidInput(
                "unknown secret delivery (expected env or file)".to_owned(),
            )),
        }
    }
}

/// Loopback MCP Gateway proxy endpoint passed to external CLI and ACP drivers so upstream API keys
/// and OAuth secrets never enter subprocess environment or temp config files.
#[derive(Clone, PartialEq, Eq)]
pub struct McpGatewayEndpoint {
    /// Logical MCP server name (e.g. `"flash"`, `"stitch"`, `"cloudflare"`).
    pub name: String,
    /// Loopback HTTP gateway URL (e.g. `"http://127.0.0.1:8137/s/stitch"`).
    pub url: String,
    /// Optional loopback gateway bearer token (redacted in `Debug`).
    pub bearer_token: Option<String>,
}

redacted_debug!(McpGatewayEndpoint { name, url ; bearer_token });

/// Per-project override enabling or disabling one MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMcpOverride {
    /// Owning project identifier.
    pub project_id: String,
    /// MCP server name.
    pub server_name: String,
    /// Whether this server is enabled for runs in `project_id`.
    pub enabled: bool,
    /// Last update timestamp (Unix ms).
    pub updated_at_ms: i64,
}

/// Recorded SHA-256 trust approval for a repository-scoped `.mcp.json` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMcpTrust {
    /// Owning project identifier.
    pub project_id: String,
    /// Project-relative config path (currently `".mcp.json"`).
    pub config_rel_path: String,
    /// Lowercase hex SHA-256 digest of the approved `.mcp.json` contents.
    pub sha256_hex: String,
    /// Approval timestamp (Unix ms).
    pub approved_at_ms: i64,
}

/// Compact snapshot of a GitHub pull request linked to a Sparks thread.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrStatusSnapshot {
    /// Canonical PR URL.
    pub url: String,
    /// PR state (`"OPEN"`, `"MERGED"`, `"CLOSED"`).
    pub state: String,
    /// Head commit SHA (`headRefOid`).
    pub head_sha: String,
    /// Aggregated check state (`"pending"`, `"success"`, `"failure"`, `"none"`).
    pub checks_state: String,
    /// Review decision (`"APPROVED"`, `"CHANGES_REQUESTED"`, `"REVIEW_REQUIRED"`, `""`).
    pub review_decision: String,
    /// Number of passed checks.
    pub checks_passed: u32,
    /// Number of pending checks.
    pub checks_pending: u32,
    /// Number of failed checks.
    pub checks_failed: u32,
    /// Last poll timestamp (Unix ms).
    pub updated_at_ms: i64,
}

redacted_debug!(PrStatusSnapshot {
    state, checks_state, review_decision, checks_passed, checks_pending, checks_failed,
    updated_at_ms ; url, head_sha
});

/// Returns [`DEFAULT_ENVIRONMENT_ID`] for serde `default` attributes.
#[must_use]
pub fn default_environment_id() -> String {
    DEFAULT_ENVIRONMENT_ID.to_owned()
}
