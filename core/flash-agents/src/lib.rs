//! Flash Agents foundation crate: domain models, security policies, path confinement,
//! presence aggregation, git worktree/diff/memory workspace helpers, and skill discovery.
//!
//! All sensitive fields (prompts, paths, diffs, session tokens) use redacted `Debug` output,
//! and structured logs emit only opaque IDs, kinds, counts, exit codes, and durations.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(test)]
mod cli_acp_tests;
pub mod command_guard;
pub mod driver;
pub mod events;
pub mod mcp_repo;
pub mod model;
#[cfg(test)]
mod native_driver_tests;
pub mod policy;
#[cfg(test)]
mod policy_tests;
pub mod presence;
#[cfg(test)]
mod presence_tests;
pub mod remote;
pub mod runtime;
pub mod schedule;
#[cfg(test)]
mod schedule_tests;
pub mod secret_gate;
pub mod skills;
#[cfg(test)]
mod skills_tests;
#[cfg(test)]
mod sparks_tests;
pub mod sparks_types;
pub mod tools;
pub mod workspace;
#[cfg(test)]
mod workspace_tests;

use thiserror::Error;

pub use crate::driver::acp::{AcpServerConfig, AcpStdioDriver};
pub use crate::driver::cli_agy::AgyCliDriver;
pub use crate::driver::cli_claude::ClaudeCliDriver;
pub use crate::driver::cli_codex::CodexCliDriver;
pub use crate::driver::cli_common::{DEFAULT_CLI_TIMEOUT, ExternalCliOutcome, ExternalCliRequest};
pub use crate::driver::native::NativeDriver;
pub use crate::driver::{DEFAULT_MAX_STEPS, DriverRunOutcome, DriverRunRequest, HARD_MAX_STEPS};
pub use crate::mcp_repo::{
    EffectiveMcpPlan, REPO_MCP_CONFIG_REL_PATH, RepoMcpManifest, RepoMcpServerEntry,
    RepoMcpTransport, inspect_repo_mcp_manifest, is_valid_mcp_server_name,
    resolve_effective_mcp_plan,
};
pub use crate::model::{
    AgentApproval, AgentAutomation, AgentEvent, AgentEventRecord, AgentProject, AgentRun,
    AgentThread, ApprovalDecision, ApprovalPolicy, ApprovalRisk, DriverKind, MissPolicy,
    ReviewFinding, ReviewReport, ReviewSeverity, RunStatus, ScheduleKind, ThreadStatus, ToolSource,
    WorktreeMode,
};
pub use crate::policy::{
    CommandClass, CommandGuard, PathConfine, PolicyDecision, effective_policy,
    evaluate_tool_policy, is_scrubbed_env_key, scrub_child_env, scrubbed_env_keys_from_current,
    validate_automation_policy,
};
pub use crate::presence::{
    AgentPresenceSummary, PresenceApprovalPreview, PresenceAttention, compute_presence,
};
pub use crate::remote::{AgentEnvironment, AgentProjectLink, RemoteTransportKind};
pub use crate::runtime::{
    AgentEventSink, ApprovalGate, McpBridgeTool, McpToolBridge, NoopEventSink,
    ToolExecutionContext, ToolOutput, VecEventSink, allocate_id,
};
pub use crate::schedule::cron::CronSchedule;
pub use crate::schedule::{
    AutomationScheduler, MAX_CONSECUTIVE_FAILURES, MAX_SCHEDULER_SLEEP, MIN_INTERVAL_SECS,
    compute_next_run_ms, evaluate_due_schedule, failure_backoff_ms,
};
pub use crate::secret_gate::{SecretGate, SecretResolution, TempSecretFile};
pub use crate::skills::{
    MAX_SKILL_BODY_BYTES, MAX_SKILLS_IN_INDEX, MAX_SKILLS_INDEX_BYTES, SkillDocument, SkillScope,
    SkillSummary, discover_skills, format_skills_index, load_skill_body,
};
pub use crate::sparks_types::{
    AgentAttachment, ArtifactKind, ArtifactPreviewRecord, DEFAULT_ENVIRONMENT_ID,
    InlineDiffComment, InteractionMode, MAX_ARTIFACT_HTML_BYTES, MAX_ARTIFACTS_PER_THREAD,
    MAX_ATTACHMENTS_PER_TURN, MAX_DIFF_COMMENTS_BYTES, MAX_DIFF_COMMENTS_PER_TURN,
    MAX_IMAGE_ATTACHMENT_BYTES, MAX_PR_FAILED_CHECKS, MAX_SUBAGENT_DEPTH,
    MAX_TEXT_ATTACHMENT_BYTES, McpGatewayEndpoint, PrStatusSnapshot, ProjectMcpOverride,
    ProjectMcpTrust, ReasoningEffort, SecretDelivery, SubagentIsolation, default_environment_id,
    format_diff_comments_block, format_text_attachments_block, validate_attachments,
};
pub use crate::tools::{MAX_TOOL_OUTPUT_BYTES, ToolRegistry};
pub use crate::workspace::diff::{
    DiffFileEntry, DiffFilePatch, DiffFileStatus, DiffSummary, MAX_FILE_DIFF_BYTES,
    MAX_UNTRACKED_DIFF_BYTES, diff_file, diff_summary,
};
pub use crate::workspace::memory::{
    ComposedInstructions, HandoffContextInput, HandoffTurn, InstructionLayer,
    MAX_HANDOFF_CONTEXT_BYTES, MAX_PROJECT_MEMORY_BYTES, MAX_TOTAL_INSTRUCTIONS_BYTES,
    append_project_memory, build_driver_handoff_context, compose_instructions,
};
pub use crate::workspace::worktree::{
    WorktreeInfo, apply_patch, check_apply_patch, create_worktree, is_dirty, remove_worktree,
    worktree_dir,
};

/// Errors produced by `flash-agents` operations.
///
/// Messages intentionally avoid embedding raw prompts, file contents, diffs, or secrets.
#[derive(Debug, Error)]
pub enum AgentError {
    /// Caller supplied invalid input (empty identifier, unsafe path segment, malformed schedule).
    #[error("invalid agent input: {0}")]
    InvalidInput(String),

    /// An operation is forbidden by the active approval policy or hard security ceiling.
    #[error("policy denied: {reason}")]
    PolicyDenied {
        /// Human-readable static or non-sensitive reason.
        reason: String,
    },

    /// A candidate path attempted traversal, symlink escape, or writing to a protected location.
    #[error("path confinement violation: {reason}")]
    PathViolation {
        /// Static or path-free description of the violation.
        reason: String,
    },

    /// No usable `git` executable could be located on this machine.
    #[error("git executable not found")]
    GitNotFound,

    /// A `git` subprocess failed, timed out, or was cancelled.
    #[error("git failed while {context} (exit code: {code:?})")]
    GitFailed {
        /// Static description of the git step.
        context: &'static str,
        /// Process exit code when available.
        code: Option<i32>,
    },

    /// Attempted to remove a dirty worktree without `force == true`.
    #[error("worktree has uncommitted changes; pass force to remove")]
    WorktreeDirty,

    /// An input or output exceeded its hard byte limit.
    #[error("{what} exceeded maximum size of {limit_bytes} bytes")]
    SizeLimitExceeded {
        /// Static label of the bounded resource.
        what: &'static str,
        /// Configured byte cap.
        limit_bytes: usize,
    },

    /// JSON serialization or deserialization failed.
    #[error("agent serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// Filesystem I/O failed.
    #[error("i/o error while {context}: {source}")]
    Io {
        /// Static description of the operation.
        context: &'static str,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },
}

/// Validates that an identifier used as a single path segment contains only safe ASCII
/// characters (`[A-Za-z0-9_-]`) and is bounded in length.
pub(crate) fn validate_safe_segment(label: &'static str, value: &str) -> Result<(), AgentError> {
    if value.is_empty() || value.len() > 128 {
        return Err(AgentError::InvalidInput(format!(
            "{label} must be between 1 and 128 bytes"
        )));
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(AgentError::InvalidInput(format!(
            "{label} must contain only ASCII letters, digits, '-' or '_'"
        )));
    }
    Ok(())
}

/// Truncates `text` to at most `max_bytes` on a UTF-8 character boundary.
///
/// Returns `(prefix, was_truncated)`.
#[must_use]
pub(crate) fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}
