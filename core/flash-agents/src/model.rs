//! Core domain models, status enums, unified event stream, and multi-model review records.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::AgentError;
pub use crate::events::{AgentEvent, ReviewFinding, ReviewReport, ReviewSeverity};
use crate::sparks_types::{InteractionMode, ReasoningEffort, default_environment_id};

/// Execution driver backing an agent thread or run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverKind {
    /// Built-in Rust agent loop backed by `flash-ai` and `flash-mcp`.
    Native,
    /// External Claude Code CLI driver.
    ClaudeCli,
    /// External Codex CLI driver.
    CodexCli,
    /// External Agy CLI driver.
    AgyCli,
    /// Generic Agent Client Protocol stdio driver.
    AcpStdio,
}

impl DriverKind {
    /// Stable snake-case wire and SQLite identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::ClaudeCli => "claude_cli",
            Self::CodexCli => "codex_cli",
            Self::AgyCli => "agy_cli",
            Self::AcpStdio => "acp_stdio",
        }
    }
}

impl fmt::Display for DriverKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DriverKind {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "native" => Ok(Self::Native),
            "claude_cli" => Ok(Self::ClaudeCli),
            "codex_cli" => Ok(Self::CodexCli),
            "agy_cli" => Ok(Self::AgyCli),
            "acp_stdio" => Ok(Self::AcpStdio),
            _ => Err(AgentError::InvalidInput("unknown driver kind".to_owned())),
        }
    }
}

/// Lifecycle state of an individual agent run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Waiting to start.
    Queued,
    /// Actively executing tools or streaming output.
    Running,
    /// Paused awaiting user approval on a tool call.
    WaitingApproval,
    /// Finished cleanly.
    Completed,
    /// Terminated with an error.
    Failed,
    /// Cancelled by the user.
    Cancelled,
    /// Interrupted (for example by app shutdown or process crash).
    Interrupted,
}

impl RunStatus {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }

    /// Returns `true` when the run will no longer make progress.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Interrupted
        )
    }
}

impl FromStr for RunStatus {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "queued" => Ok(Self::Queued),
            "running" => Ok(Self::Running),
            "waiting_approval" => Ok(Self::WaitingApproval),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            "interrupted" => Ok(Self::Interrupted),
            _ => Err(AgentError::InvalidInput("unknown run status".to_owned())),
        }
    }
}

/// High-level state of an agent thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    /// No active run and no unread terminal result.
    Idle,
    /// One run is currently active.
    Running,
    /// Active run is blocked on user approval.
    WaitingApproval,
    /// Latest run finished successfully.
    Completed,
    /// Latest run failed.
    Failed,
}

impl ThreadStatus {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

impl FromStr for ThreadStatus {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "idle" => Ok(Self::Idle),
            "running" => Ok(Self::Running),
            "waiting_approval" => Ok(Self::WaitingApproval),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            _ => Err(AgentError::InvalidInput("unknown thread status".to_owned())),
        }
    }
}

/// How an agent thread operates on a git project workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeMode {
    /// Dedicated git worktree under `<data_dir>/agent-worktrees/<project_id>/<thread_id>`.
    Isolated,
    /// Operates directly inside the project's primary working tree.
    InPlace,
}

impl WorktreeMode {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Isolated => "isolated",
            Self::InPlace => "in_place",
        }
    }
}

impl FromStr for WorktreeMode {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "isolated" => Ok(Self::Isolated),
            "in_place" => Ok(Self::InPlace),
            _ => Err(AgentError::InvalidInput("unknown worktree mode".to_owned())),
        }
    }
}

/// Permission posture governing tool invocations in a project, thread, or automation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPolicy {
    /// Only read-only operations are permitted; all mutations and shell executions are denied.
    ReadOnly,
    /// Reads are allowed; workspace writes, shell commands, and external writes require approval.
    AskOnWrite,
    /// Reads and confined workspace writes are auto-allowed; shell and external writes ask.
    WorkspaceAuto,
    /// Reads, workspace writes, shell, and external writes are auto-allowed (interactive only;
    /// destructive commands still require explicit per-call approval).
    FullAccess,
}

impl ApprovalPolicy {
    /// Returns the safe default approval policy for a given [`WorktreeMode`].
    ///
    /// Isolated worktrees default to [`Self::WorkspaceAuto`]; in-place editing defaults to
    /// [`Self::AskOnWrite`].
    #[must_use]
    pub const fn default_for_worktree_mode(mode: WorktreeMode) -> Self {
        match mode {
            WorktreeMode::Isolated => Self::WorkspaceAuto,
            WorktreeMode::InPlace => Self::AskOnWrite,
        }
    }

    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::AskOnWrite => "ask_on_write",
            Self::WorkspaceAuto => "workspace_auto",
            Self::FullAccess => "full_access",
        }
    }

    /// Numeric permissiveness rank (`0` = `ReadOnly` .. `3` = `FullAccess`).
    #[must_use]
    pub const fn permissiveness_rank(self) -> u8 {
        match self {
            Self::ReadOnly => 0,
            Self::AskOnWrite => 1,
            Self::WorkspaceAuto => 2,
            Self::FullAccess => 3,
        }
    }

    /// Clamps `self` so it is never more permissive than `ceiling`.
    #[must_use]
    pub const fn clamp_ceiling(self, ceiling: Self) -> Self {
        if self.permissiveness_rank() <= ceiling.permissiveness_rank() {
            self
        } else {
            ceiling
        }
    }
}

impl FromStr for ApprovalPolicy {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "read_only" => Ok(Self::ReadOnly),
            "ask_on_write" => Ok(Self::AskOnWrite),
            "workspace_auto" => Ok(Self::WorkspaceAuto),
            "full_access" => Ok(Self::FullAccess),
            _ => Err(AgentError::InvalidInput(
                "unknown approval policy".to_owned(),
            )),
        }
    }
}

/// Risk classification of a tool invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRisk {
    /// Pure read-only inspection without side effects.
    Read,
    /// File write confined within the active workspace root.
    WorkspaceWrite,
    /// Arbitrary non-destructive shell command execution.
    ShellExec,
    /// Side-effecting write outside the local workspace (network, MCP, external service).
    ExternalWrite,
    /// Destructive or irreversible action (force push, recursive delete, disk erase, etc.).
    Destructive,
}

impl ApprovalRisk {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::WorkspaceWrite => "workspace_write",
            Self::ShellExec => "shell_exec",
            Self::ExternalWrite => "external_write",
            Self::Destructive => "destructive",
        }
    }
}

impl FromStr for ApprovalRisk {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "read" => Ok(Self::Read),
            "workspace_write" => Ok(Self::WorkspaceWrite),
            "shell_exec" => Ok(Self::ShellExec),
            "external_write" => Ok(Self::ExternalWrite),
            "destructive" => Ok(Self::Destructive),
            _ => Err(AgentError::InvalidInput("unknown approval risk".to_owned())),
        }
    }
}

/// Resolution state of a tool approval request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// Awaiting user action.
    Pending,
    /// Approved for this single tool call only.
    AllowOnce,
    /// Approved for this tool within the current thread (never permitted for `Destructive`).
    AllowThread,
    /// Explicitly denied by the user.
    Deny,
    /// Cancelled because the owning run stopped before resolution.
    Cancelled,
}

impl ApprovalDecision {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::AllowOnce => "allow_once",
            Self::AllowThread => "allow_thread",
            Self::Deny => "deny",
            Self::Cancelled => "cancelled",
        }
    }
}

impl FromStr for ApprovalDecision {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending" => Ok(Self::Pending),
            "allow_once" => Ok(Self::AllowOnce),
            "allow_thread" => Ok(Self::AllowThread),
            "deny" => Ok(Self::Deny),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(AgentError::InvalidInput(
                "unknown approval decision".to_owned(),
            )),
        }
    }
}

/// Origin of a tool invoked during an agent run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    /// Native workspace/file/git/shell tool provided by `flash-agents`.
    Builtin,
    /// Tool exposed by a configured MCP server.
    Mcp,
    /// Tool exposed by an installed Flash plugin.
    Plugin,
    /// Tool executed internally by an external CLI/ACP driver.
    CliDriver,
}

impl ToolSource {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Mcp => "mcp",
            Self::Plugin => "plugin",
            Self::CliDriver => "cli_driver",
        }
    }
}

impl FromStr for ToolSource {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "builtin" => Ok(Self::Builtin),
            "mcp" => Ok(Self::Mcp),
            "plugin" => Ok(Self::Plugin),
            "cli_driver" => Ok(Self::CliDriver),
            _ => Err(AgentError::InvalidInput("unknown tool source".to_owned())),
        }
    }
}

/// Registered repository or directory workspace managed by Flash Agents.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProject {
    /// Stable project identifier.
    pub id: String,
    /// Human-readable project label.
    pub name: String,
    /// Absolute filesystem root of the project (redacted in `Debug`).
    pub root_path: String,
    /// Default git branch name (for example `"main"`).
    pub default_branch: String,
    /// Default worktree isolation mode for new threads.
    pub worktree_mode: WorktreeMode,
    /// Default tool approval policy for new threads.
    pub approval_policy: ApprovalPolicy,
    /// Default execution driver.
    pub default_driver: DriverKind,
    /// Default model identifier (empty = driver default).
    pub default_model: String,
    /// Opt-in flag enabling MCP write bridge access for external CLI drivers.
    pub mcp_write_enabled: bool,
    /// Target execution environment (`"local"` default; reserves Phase 2 remote node routing).
    #[serde(default = "default_environment_id")]
    pub environment_id: String,
    /// Normalized `origin` git remote URL (credentials stripped, e.g. `github.com/owner/repo`).
    #[serde(default)]
    pub git_remote_norm: String,
    /// Whether paired remote peers may discover and execute runs in this project.
    #[serde(default = "default_true")]
    pub remote_exposed: bool,
    /// Creation timestamp (Unix ms).
    pub created_at_ms: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at_ms: i64,
}

const fn default_true() -> bool {
    true
}

redacted_debug!(AgentProject {
    id, name, default_branch, worktree_mode, approval_policy, default_driver, default_model,
    mcp_write_enabled, environment_id, git_remote_norm, remote_exposed, created_at_ms,
    updated_at_ms ; root_path
});

/// Persistent conversation thread bound to a project and optional isolated git worktree.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent thread inbox and PR watch boolean flags"
)]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentThread {
    /// Stable thread identifier.
    pub id: String,
    /// Owning project identifier.
    pub project_id: String,
    /// Optional parent thread identifier when spawned via subagent delegation.
    #[serde(default)]
    pub parent_thread_id: Option<String>,
    /// Target execution environment (`"local"` default).
    #[serde(default = "default_environment_id")]
    pub environment_id: String,
    /// Remote host thread identifier when `environment_id != "local"`.
    #[serde(default)]
    pub remote_thread_id: Option<String>,
    /// Latest remote host run identifier when `environment_id != "local"`.
    #[serde(default)]
    pub remote_run_id: Option<String>,
    /// Whether terminal child completion should automatically wake an idle parent thread.
    #[serde(default)]
    pub wake_parent: bool,
    /// Optional functional role label for child threads (e.g. `"Review"`, `"Research"`).
    #[serde(default)]
    pub role: String,
    /// Thread display title (redacted in `Debug`).
    pub title: String,
    /// Current high-level status.
    pub status: ThreadStatus,
    /// Currently selected execution driver.
    pub driver: DriverKind,
    /// Currently selected model identifier.
    pub model: String,
    /// Active interaction mode (`Default` vs hard-enforced read-only `Plan`).
    #[serde(default)]
    pub interaction_mode: InteractionMode,
    /// Default reasoning effort level for runs in this thread.
    #[serde(default)]
    pub reasoning_effort: ReasoningEffort,
    /// Effective worktree mode for this thread.
    pub worktree_mode: WorktreeMode,
    /// Effective approval policy for this thread.
    pub approval_policy: ApprovalPolicy,
    /// Absolute path to the isolated worktree when `worktree_mode == Isolated` (redacted).
    pub worktree_path: Option<String>,
    /// Dedicated git branch name when isolated.
    pub branch_name: Option<String>,
    /// Base commit SHA from which the worktree or diff is measured.
    pub base_commit: Option<String>,
    /// Per-driver resumable session IDs enabling seamless mid-thread driver/model switching.
    #[serde(default)]
    pub driver_sessions: BTreeMap<DriverKind, String>,
    /// Optional linked pull request URL (redacted in `Debug`).
    #[serde(default)]
    pub linked_pr_url: Option<String>,
    /// True while CI/review status polling is active for [`Self::linked_pr_url`].
    #[serde(default)]
    pub pr_watch_enabled: bool,
    /// Cached JSON snapshot of the latest PR status check (redacted in `Debug`).
    #[serde(default)]
    pub pr_last_state_json: Option<String>,
    /// True when the thread has unseen completion/failure updates.
    pub unread: bool,
    /// True when pinned to the top of the inbox.
    pub pinned: bool,
    /// True when archived out of the active inbox.
    pub archived: bool,
    /// Creation timestamp (Unix ms).
    pub created_at_ms: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at_ms: i64,
}

redacted_debug!(AgentThread {
    id, project_id, parent_thread_id, environment_id, remote_thread_id, remote_run_id,
    wake_parent, role, status, driver, model, interaction_mode, reasoning_effort, worktree_mode,
    approval_policy, branch_name, base_commit, pr_watch_enabled, unread, pinned, archived,
    created_at_ms, updated_at_ms ;
    title, worktree_path, driver_sessions, linked_pr_url, pr_last_state_json
});

impl AgentThread {
    /// Serializes [`Self::driver_sessions`] into the JSON column format stored in SQLite.
    pub fn driver_sessions_json(&self) -> Result<String, AgentError> {
        Ok(serde_json::to_string(&self.driver_sessions)?)
    }

    /// Parses the `driver_sessions_json` column into a typed session map.
    pub fn parse_driver_sessions(json: &str) -> Result<BTreeMap<DriverKind, String>, AgentError> {
        let trimmed = json.trim();
        if trimmed.is_empty() {
            return Ok(BTreeMap::new());
        }
        Ok(serde_json::from_str(trimmed)?)
    }
}

/// One execution turn inside an [`AgentThread`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    /// Stable run identifier.
    pub id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Driver used for this run.
    pub driver: DriverKind,
    /// Model identifier used for this run.
    pub model: String,
    /// Effective interaction mode for this run.
    #[serde(default)]
    pub interaction_mode: InteractionMode,
    /// Effective reasoning effort for this run.
    #[serde(default)]
    pub reasoning_effort: ReasoningEffort,
    /// Current or terminal run status.
    pub status: RunStatus,
    /// User prompt or automation trigger prompt (redacted in `Debug`).
    pub prompt: String,
    /// Optional error message if the run failed (redacted in `Debug`).
    pub error_message: Option<String>,
    /// Total prompt tokens reported for this run.
    pub input_tokens: u64,
    /// Total output tokens reported for this run.
    pub output_tokens: u64,
    /// Start timestamp (Unix ms).
    pub started_at_ms: i64,
    /// Completion timestamp (Unix ms), if finished.
    pub finished_at_ms: Option<i64>,
}

redacted_debug!(AgentRun {
    id, thread_id, driver, model, interaction_mode, reasoning_effort, status, input_tokens,
    output_tokens, started_at_ms, finished_at_ms ; prompt, error_message
});

/// Persisted event log row for an [`AgentRun`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEventRecord {
    /// Auto-assigned row identifier (`0` before insert).
    pub id: i64,
    /// Owning run identifier.
    pub run_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Monotonic sequence number within the run.
    pub seq: i64,
    /// Event kind tag (matches [`AgentEvent::kind`]).
    pub kind: String,
    /// Serialized [`AgentEvent`] JSON payload (redacted in `Debug`).
    pub payload_json: String,
    /// Creation timestamp (Unix ms).
    pub created_at_ms: i64,
}

redacted_debug!(AgentEventRecord {
    id, run_id, thread_id, seq, kind, created_at_ms ; payload_json
});

/// Persisted tool approval request awaiting or recording a user decision.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentApproval {
    /// Stable approval identifier.
    pub id: String,
    /// Owning run identifier.
    pub run_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Tool call identifier within the run.
    pub call_id: String,
    /// Tool name requested by the agent.
    pub tool_name: String,
    /// Origin of the tool.
    pub source: ToolSource,
    /// Risk tier evaluated by the policy engine.
    pub risk: ApprovalRisk,
    /// Human summary of the requested action (redacted in `Debug`).
    pub summary: String,
    /// Serialized tool arguments JSON (redacted in `Debug`).
    pub arguments_json: String,
    /// True when the UI may offer `Allow for thread` (`false` for all `Destructive` calls).
    pub can_allow_thread: bool,
    /// Current decision state.
    pub decision: ApprovalDecision,
    /// Request timestamp (Unix ms).
    pub created_at_ms: i64,
    /// Resolution timestamp (Unix ms), if resolved.
    pub resolved_at_ms: Option<i64>,
}

redacted_debug!(AgentApproval {
    id, run_id, thread_id, call_id, tool_name, source, risk, can_allow_thread, decision,
    created_at_ms, resolved_at_ms ; summary, arguments_json
});

/// Schedule definition for a background [`AgentAutomation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleKind {
    /// Fires once at a specific Unix millisecond timestamp.
    OneShot {
        /// Scheduled execution timestamp (Unix ms).
        run_at_ms: i64,
    },
    /// Fires repeatedly every `every_secs` seconds.
    Interval {
        /// Interval duration in seconds.
        every_secs: u64,
    },
    /// Fires once per day at `hour:minute` in the specified IANA timezone.
    Daily {
        /// Hour of day (`0..=23`).
        hour: u8,
        /// Minute of hour (`0..=59`).
        minute: u8,
        /// IANA timezone name (for example `"UTC"` or `"America/New_York"`).
        tz: String,
    },
    /// Standard 5-field cron expression in the specified IANA timezone.
    Cron {
        /// Cron expression string.
        expr: String,
        /// IANA timezone name.
        tz: String,
    },
}

impl ScheduleKind {
    /// Stable snake-case discriminant stored in SQLite.
    #[must_use]
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::OneShot { .. } => "one_shot",
            Self::Interval { .. } => "interval",
            Self::Daily { .. } => "daily",
            Self::Cron { .. } => "cron",
        }
    }
}

/// Behavior when scheduled automation ticks were missed while the machine slept or Flash was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissPolicy {
    /// Skip missed ticks and wait for the next future occurrence.
    Skip,
    /// Coalesce any number of missed ticks into a single catch-up run.
    RunOnce,
}

impl MissPolicy {
    /// Stable snake-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::RunOnce => "run_once",
        }
    }
}

impl FromStr for MissPolicy {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "skip" => Ok(Self::Skip),
            "run_once" => Ok(Self::RunOnce),
            _ => Err(AgentError::InvalidInput("unknown miss policy".to_owned())),
        }
    }
}

/// Scheduled recurring or one-shot background agent job.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAutomation {
    /// Stable automation identifier.
    pub id: String,
    /// Target project identifier.
    pub project_id: String,
    /// Display name for the automation.
    pub name: String,
    /// Prompt executed on each scheduled run (redacted in `Debug`).
    pub prompt: String,
    /// Driver used for scheduled runs.
    pub driver: DriverKind,
    /// Model identifier used for scheduled runs.
    pub model: String,
    /// Approval policy (hard ceiling: automations never permit `FullAccess`).
    pub approval_policy: ApprovalPolicy,
    /// Trigger schedule.
    pub schedule: ScheduleKind,
    /// Catch-up behavior on missed ticks.
    pub miss_policy: MissPolicy,
    /// Whether the automation is active.
    pub enabled: bool,
    /// Next scheduled fire time (Unix ms).
    pub next_run_at_ms: Option<i64>,
    /// Most recent fire time (Unix ms).
    pub last_run_at_ms: Option<i64>,
    /// Thread created by the most recent run.
    pub last_thread_id: Option<String>,
    /// Creation timestamp (Unix ms).
    pub created_at_ms: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at_ms: i64,
}

redacted_debug!(AgentAutomation {
    id, project_id, name, driver, model, approval_policy, schedule, miss_policy, enabled,
    next_run_at_ms, last_run_at_ms, last_thread_id, created_at_ms, updated_at_ms ; prompt
});
