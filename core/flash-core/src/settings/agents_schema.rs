//! Core-owned Flash Agents (`[agents]`) settings schema and live snapshot.
//!
//! Appended at the end of `LATE_SECTIONS` so earlier setting indices never shift.

use flash_agents::{ApprovalPolicy, DriverKind, WorktreeMode};
use serde::Serialize;

use crate::abi::SettingKind;

use super::parse::SettingsSnapshot;
use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_BINARY_PATH_BYTES: usize = 512;
const MAX_ACP_ARGS: usize = 32;
const MAX_ACP_ARG_BYTES: usize = 256;

/// Allowed values for `[agents].default_driver`.
pub const ALLOWED_AGENT_DRIVERS: &[&str] =
    &["native", "claude_cli", "codex_cli", "agy_cli", "acp_stdio"];

/// Allowed values for `[agents].default_worktree_mode`.
pub const ALLOWED_AGENT_WORKTREE_MODES: &[&str] = &["isolated", "in_place"];

/// Allowed values for `[agents].default_approval_policy`.
pub const ALLOWED_AGENT_APPROVAL_POLICIES: &[&str] =
    &["read_only", "ask_on_write", "workspace_auto", "full_access"];

/// The `[agents]` settings section for Flash Agents (projects, worktrees, parallel runs,
/// automations, and ambient presence).
pub const AGENTS_SCHEMA: Schema = Schema {
    section: "agents",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Enable Flash Agents workspace, parallel runs, and automations.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_driver",
            kind: SettingKind::String,
            default: "\"native\"",
            doc: "Default execution driver for new threads: native, claude_cli, codex_cli, agy_cli, or acp_stdio.",
            check: Some(check_driver),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_provider",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional Flash AI provider override for native agent runs (empty inherits [ai].default_provider).",
            check: Some(check_short_token),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_model",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional model id override for new agent threads (empty inherits [ai].default_model).",
            check: Some(check_short_token),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_worktree_mode",
            kind: SettingKind::String,
            default: "\"isolated\"",
            doc: "Default workspace mode for new threads in git repositories: isolated or in_place.",
            check: Some(check_worktree_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "default_approval_policy",
            kind: SettingKind::String,
            default: "\"workspace_auto\"",
            doc: "Default tool approval policy: read_only, ask_on_write, workspace_auto, or full_access.",
            check: Some(check_approval_policy),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "max_concurrent_runs",
            kind: SettingKind::Integer,
            default: "4",
            doc: "Maximum number of parallel agent runs active at once (1..=8).",
            check: Some(check_max_concurrent_runs),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "max_steps_per_run",
            kind: SettingKind::Integer,
            default: "32",
            doc: "Maximum autonomous tool-loop steps per native agent run (1..=128).",
            check: Some(check_max_steps),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "step_timeout_ms",
            kind: SettingKind::Integer,
            default: "120000",
            doc: "Per-step timeout in milliseconds for agent tool execution (5000..=600000).",
            check: Some(check_step_timeout_ms),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "run_timeout_ms",
            kind: SettingKind::Integer,
            default: "1800000",
            doc: "Overall per-run wall-clock timeout in milliseconds (30000..=7200000).",
            check: Some(check_run_timeout_ms),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "retention_days",
            kind: SettingKind::Integer,
            default: "30",
            doc: "Days to retain archived agent event history before pruning (1..=365).",
            check: Some(check_retention_days),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "ambient_hud_enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Show the optional top-center ambient presence pill on macOS while agent runs are active or awaiting approval.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "mcp_bridge_enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Bridge ACL-permitted MCP Hub tools and the local /s/flash server into agent runs.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "acp_binary",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional custom binary path or executable name for the ACP stdio driver.",
            check: Some(check_binary_path),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "acp_args",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Optional argument vector passed to the ACP stdio driver binary.",
            check: Some(check_acp_args),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "remote_daemon_enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Listen on localhost for paired remote Flash Sparks machines (via Tailscale Serve or tunnel).",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "remote_daemon_port",
            kind: SettingKind::Integer,
            default: "8139",
            doc: "Loopback TCP port (1024..=65535) for the Flash Sparks remote daemon.",
            check: Some(check_network_port),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "remote_tailscale_port",
            kind: SettingKind::Integer,
            default: "18443",
            doc: "Dedicated Tailscale Serve HTTPS port (1024..=65535) for private tailnet exposure.",
            check: Some(check_network_port),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "remote_policy_ceiling",
            kind: SettingKind::String,
            default: "\"workspace_auto\"",
            doc: "Maximum tool approval policy permitted for remote-originated runs: read_only, ask_on_write, workspace_auto, or full_access.",
            check: Some(check_approval_policy),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "remote_auto_wake_parent",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Automatically wake an idle parent thread when a delegated remote or local child run finishes.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// Typed live snapshot of `[agents]` settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each boolean directly mirrors an independent user-facing [agents] config flag"
)]
pub struct AgentsSettings {
    /// Master enable switch.
    pub enabled: bool,
    /// Default driver kind for newly created threads.
    pub default_driver: DriverKind,
    /// Optional Flash AI provider override (empty inherits `[ai].default_provider`).
    pub default_provider: String,
    /// Optional model id override (empty inherits `[ai].default_model`).
    pub default_model: String,
    /// Default worktree isolation mode.
    pub default_worktree_mode: WorktreeMode,
    /// Default approval policy.
    pub default_approval_policy: ApprovalPolicy,
    /// Maximum number of concurrent active runs (`1..=8`).
    pub max_concurrent_runs: usize,
    /// Maximum tool-loop steps per native run (`1..=128`).
    pub max_steps_per_run: u32,
    /// Per-step timeout in milliseconds (`5_000..=600_000`).
    pub step_timeout_ms: u64,
    /// Overall run timeout in milliseconds (`30_000..=7_200_000`).
    pub run_timeout_ms: u64,
    /// Archived event retention window in days (`1..=365`).
    pub retention_days: u32,
    /// Opt-in macOS ambient presence HUD pill.
    pub ambient_hud_enabled: bool,
    /// Whether ACL-permitted MCP tools are bridged into runs.
    pub mcp_bridge_enabled: bool,
    /// Optional custom ACP stdio binary path.
    pub acp_binary: String,
    /// Optional custom ACP stdio arguments.
    pub acp_args: Vec<String>,
    /// Whether this machine accepts paired remote Sparks connections on localhost.
    pub remote_daemon_enabled: bool,
    /// Loopback TCP port for the remote Sparks daemon (`1024..=65535`).
    pub remote_daemon_port: u16,
    /// Dedicated Tailscale Serve HTTPS port (`1024..=65535`).
    pub remote_tailscale_port: u16,
    /// Host-enforced maximum approval policy for remote-originated runs.
    pub remote_policy_ceiling: ApprovalPolicy,
    /// Automatically wake an idle parent thread when a child run completes.
    pub remote_auto_wake_parent: bool,
}

impl Default for AgentsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            default_driver: DriverKind::Native,
            default_provider: String::new(),
            default_model: String::new(),
            default_worktree_mode: WorktreeMode::Isolated,
            default_approval_policy: ApprovalPolicy::WorkspaceAuto,
            max_concurrent_runs: 4,
            max_steps_per_run: 32,
            step_timeout_ms: 120_000,
            run_timeout_ms: 1_800_000,
            retention_days: 30,
            ambient_hud_enabled: false,
            mcp_bridge_enabled: true,
            acp_binary: String::new(),
            acp_args: Vec::new(),
            remote_daemon_enabled: false,
            remote_daemon_port: flash_agents::remote::DEFAULT_REMOTE_DAEMON_PORT,
            remote_tailscale_port: flash_agents::remote::DEFAULT_TAILSCALE_SERVE_PORT,
            remote_policy_ceiling: ApprovalPolicy::WorkspaceAuto,
            remote_auto_wake_parent: true,
        }
    }
}

impl AgentsSettings {
    /// Reads `[agents]` settings from a live `SettingsSnapshot`.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let mut out = Self::default();
        let Some(table) = snap.section(AGENTS_SCHEMA.section) else {
            return out;
        };
        if let Some(v) = table.get("enabled").and_then(Value::as_bool) {
            out.enabled = v;
        }
        if let Some(s) = table.get("default_driver").and_then(Value::as_str)
            && let Ok(d) = s.parse::<DriverKind>()
        {
            out.default_driver = d;
        }
        if let Some(s) = table.get("default_provider").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.default_provider);
        }
        if let Some(s) = table.get("default_model").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.default_model);
        }
        if let Some(s) = table.get("default_worktree_mode").and_then(Value::as_str)
            && let Ok(m) = s.parse::<WorktreeMode>()
        {
            out.default_worktree_mode = m;
        }
        if let Some(s) = table.get("default_approval_policy").and_then(Value::as_str)
            && let Ok(p) = s.parse::<ApprovalPolicy>()
        {
            out.default_approval_policy = p;
        }
        if let Some(n) = table.get("max_concurrent_runs").and_then(Value::as_integer)
            && let Ok(v) = usize::try_from(n)
        {
            out.max_concurrent_runs = v.clamp(1, 8);
        }
        if let Some(n) = table.get("max_steps_per_run").and_then(Value::as_integer)
            && let Ok(v) = u32::try_from(n)
        {
            out.max_steps_per_run = v.clamp(1, 128);
        }
        if let Some(n) = table.get("step_timeout_ms").and_then(Value::as_integer)
            && let Ok(v) = u64::try_from(n)
        {
            out.step_timeout_ms = v.clamp(5_000, 600_000);
        }
        if let Some(n) = table.get("run_timeout_ms").and_then(Value::as_integer)
            && let Ok(v) = u64::try_from(n)
        {
            out.run_timeout_ms = v.clamp(30_000, 7_200_000);
        }
        if let Some(n) = table.get("retention_days").and_then(Value::as_integer)
            && let Ok(v) = u32::try_from(n)
        {
            out.retention_days = v.clamp(1, 365);
        }
        if let Some(v) = table.get("ambient_hud_enabled").and_then(Value::as_bool) {
            out.ambient_hud_enabled = v;
        }
        if let Some(v) = table.get("mcp_bridge_enabled").and_then(Value::as_bool) {
            out.mcp_bridge_enabled = v;
        }
        if let Some(s) = table.get("acp_binary").and_then(Value::as_str) {
            s.trim().clone_into(&mut out.acp_binary);
        }
        if let Some(Value::Array(list)) = table.get("acp_args") {
            out.acp_args = list
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        }
        if let Some(v) = table.get("remote_daemon_enabled").and_then(Value::as_bool) {
            out.remote_daemon_enabled = v;
        }
        if let Some(n) = table.get("remote_daemon_port").and_then(Value::as_integer)
            && let Ok(p) = u16::try_from(n)
            && p >= 1024
        {
            out.remote_daemon_port = p;
        }
        if let Some(n) = table
            .get("remote_tailscale_port")
            .and_then(Value::as_integer)
            && let Ok(p) = u16::try_from(n)
            && p >= 1024
        {
            out.remote_tailscale_port = p;
        }
        if let Some(s) = table.get("remote_policy_ceiling").and_then(Value::as_str)
            && let Ok(p) = s.parse::<ApprovalPolicy>()
        {
            out.remote_policy_ceiling = p;
        }
        if let Some(v) = table
            .get("remote_auto_wake_parent")
            .and_then(Value::as_bool)
        {
            out.remote_auto_wake_parent = v;
        }
        out
    }
}

fn check_driver(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_AGENT_DRIVERS.contains(&s) => Ok(()),
        _ => Err("must be one of: native, claude_cli, codex_cli, agy_cli, acp_stdio"),
    }
}

fn check_worktree_mode(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_AGENT_WORKTREE_MODES.contains(&s) => Ok(()),
        _ => Err("must be \"isolated\" or \"in_place\""),
    }
}

fn check_approval_policy(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_AGENT_APPROVAL_POLICIES.contains(&s) => Ok(()),
        _ => Err("must be one of: read_only, ask_on_write, workspace_auto, full_access"),
    }
}

fn check_short_token(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if s.len() <= 128 && !s.chars().any(char::is_control) => Ok(()),
        _ => Err("must be a single-line string of at most 128 bytes"),
    }
}

fn check_max_concurrent_runs(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (1..=8).contains(&n) => Ok(()),
        _ => Err("max_concurrent_runs must be between 1 and 8"),
    }
}

fn check_max_steps(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (1..=128).contains(&n) => Ok(()),
        _ => Err("max_steps_per_run must be between 1 and 128"),
    }
}

fn check_step_timeout_ms(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (5_000..=600_000).contains(&n) => Ok(()),
        _ => Err("step_timeout_ms must be between 5000 and 600000"),
    }
}

fn check_run_timeout_ms(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (30_000..=7_200_000).contains(&n) => Ok(()),
        _ => Err("run_timeout_ms must be between 30000 and 7200000"),
    }
}

fn check_retention_days(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (1..=365).contains(&n) => Ok(()),
        _ => Err("retention_days must be between 1 and 365"),
    }
}

fn check_binary_path(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if s.len() <= MAX_BINARY_PATH_BYTES && !s.chars().any(char::is_control) => Ok(()),
        _ => Err("acp_binary must be a single-line path of at most 512 bytes"),
    }
}

fn check_acp_args(val: &Value) -> Result<(), &'static str> {
    match val {
        Value::Array(items)
            if items.len() <= MAX_ACP_ARGS
                && items.iter().all(|v| {
                    v.as_str().is_some_and(|s| {
                        s.len() <= MAX_ACP_ARG_BYTES && !s.chars().any(char::is_control)
                    })
                }) =>
        {
            Ok(())
        }
        _ => Err("acp_args must contain at most 32 single-line strings of at most 256 bytes"),
    }
}

fn check_network_port(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(n) if (1024..=65_535).contains(&n) => Ok(()),
        _ => Err("port must be an integer between 1024 and 65535"),
    }
}
