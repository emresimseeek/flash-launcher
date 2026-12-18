//! Unified streaming event stream and multi-model `/review` report types.

use std::fmt;

use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::model::{ApprovalDecision, ApprovalRisk, DriverKind, RunStatus, ToolSource};
use crate::sparks_types::{ArtifactKind, SecretDelivery};

/// Unified event emitted by any agent driver during a run.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    /// Run transitioned to a new status.
    StatusChanged {
        /// Run identifier.
        run_id: String,
        /// Owning thread identifier.
        thread_id: String,
        /// New lifecycle status.
        status: RunStatus,
        /// Optional short detail (redacted in `Debug`).
        detail: Option<String>,
    },
    /// Incremental chain-of-thought or reasoning chunk.
    ReasoningDelta {
        /// Run identifier.
        run_id: String,
        /// Reasoning text chunk (redacted in `Debug`).
        delta: String,
    },
    /// Incremental assistant output text chunk.
    TextDelta {
        /// Run identifier.
        run_id: String,
        /// Output text chunk (redacted in `Debug`).
        delta: String,
    },
    /// A tool invocation began.
    ToolCallStarted {
        /// Run identifier.
        run_id: String,
        /// Driver-scoped tool call identifier.
        call_id: String,
        /// Tool name.
        tool_name: String,
        /// Tool origin.
        source: ToolSource,
        /// Computed risk level.
        risk: ApprovalRisk,
        /// Short summary (redacted in `Debug`).
        summary: String,
    },
    /// Execution paused waiting for user approval.
    ApprovalRequested {
        /// Run identifier.
        run_id: String,
        /// Approval record identifier.
        approval_id: String,
        /// Associated tool call identifier.
        call_id: String,
        /// Tool name.
        tool_name: String,
        /// Tool origin.
        source: ToolSource,
        /// Computed risk level.
        risk: ApprovalRisk,
        /// Human summary shown in the approval sheet (redacted in `Debug`).
        summary: String,
        /// Whether `AllowThread` is permitted for this request.
        can_allow_thread: bool,
    },
    /// A pending approval request was resolved.
    ApprovalResolved {
        /// Run identifier.
        run_id: String,
        /// Approval record identifier.
        approval_id: String,
        /// Resulting decision.
        decision: ApprovalDecision,
    },
    /// A tool invocation finished.
    ToolCallCompleted {
        /// Run identifier.
        run_id: String,
        /// Driver-scoped tool call identifier.
        call_id: String,
        /// Tool name.
        tool_name: String,
        /// Whether the tool succeeded.
        ok: bool,
        /// Elapsed wall time in milliseconds.
        duration_ms: u64,
        /// Short output summary (redacted in `Debug`).
        output_summary: String,
    },
    /// Workspace diff statistics changed.
    DiffUpdated {
        /// Run identifier.
        run_id: String,
        /// Owning thread identifier.
        thread_id: String,
        /// Number of changed files.
        files_changed: u32,
        /// Total added lines.
        insertions: u32,
        /// Total removed lines.
        deletions: u32,
    },
    /// Token and optional cost accounting reported by the driver.
    UsageReported {
        /// Run identifier.
        run_id: String,
        /// Prompt/input tokens consumed.
        input_tokens: u64,
        /// Completion/output tokens generated.
        output_tokens: u64,
        /// Cached prompt read tokens.
        cache_read_tokens: u64,
        /// Cached prompt write tokens.
        cache_write_tokens: u64,
        /// Estimated cost in micro-USD (`1_000_000 == $1.00`), if known.
        estimated_cost_usd_micros: Option<u64>,
    },
    /// The agent turn reached a terminal state.
    TurnCompleted {
        /// Run identifier.
        run_id: String,
        /// Owning thread identifier.
        thread_id: String,
        /// Terminal status of the turn.
        status: RunStatus,
        /// Total wall time in milliseconds.
        duration_ms: u64,
    },
    /// An error occurred during the run.
    Error {
        /// Run identifier.
        run_id: String,
        /// Stable machine-readable error code.
        code: String,
        /// Error message (redacted in `Debug`).
        message: String,
        /// Whether the run may recover or retry.
        recoverable: bool,
    },
    /// Run paused requesting a private user secret (never stored in chat/SQLite/logs).
    SecretRequested {
        /// Run identifier.
        run_id: String,
        /// Secret request identifier.
        request_id: String,
        /// Human label shown on the masked Secret Card (redacted in `Debug`).
        label: String,
        /// Explanation of why the secret is needed (redacted in `Debug`).
        reason: String,
        /// How the secret will be delivered to the approved command (`env` or `file`).
        delivery: SecretDelivery,
        /// Optional environment variable key name when `delivery == Env`.
        env_key: Option<String>,
    },
    /// A pending secret request was fulfilled, denied, or cancelled.
    SecretResolved {
        /// Run identifier.
        run_id: String,
        /// Secret request identifier.
        request_id: String,
        /// Whether a secret value was supplied (the value itself is never in the event).
        fulfilled: bool,
    },
    /// A delegated child subagent thread was spawned from this thread.
    ChildSpawned {
        /// Parent run identifier (or empty when triggered out-of-band).
        run_id: String,
        /// Newly spawned child thread identifier.
        child_thread_id: String,
        /// Newly started child run identifier.
        child_run_id: String,
        /// Functional role label of the child.
        role: String,
        /// Driver assigned to the child.
        driver: DriverKind,
        /// Model assigned to the child.
        model: String,
    },
    /// A delegated child thread reached a terminal status.
    ChildCompleted {
        /// Parent thread identifier.
        parent_thread_id: String,
        /// Completed child thread identifier.
        child_thread_id: String,
        /// Completed child run identifier.
        child_run_id: String,
        /// Functional role label of the child.
        role: String,
        /// Terminal status of the child run.
        status: RunStatus,
        /// Bounded non-secret summary excerpt (redacted in `Debug`).
        summary: String,
    },
    /// A watched pull request's check or review status changed.
    PrStatusChanged {
        /// Thread identifier.
        thread_id: String,
        /// PR state (`OPEN` / `MERGED` / `CLOSED`).
        state: String,
        /// Aggregated checks state (`pending` / `success` / `failure` / `none`).
        checks_state: String,
        /// Review decision (`APPROVED` / `CHANGES_REQUESTED` / `REVIEW_REQUIRED` / `""`).
        review_decision: String,
    },
    /// A repository `.mcp.json` requires explicit user trust approval before its servers can run.
    RepoMcpTrustRequired {
        /// Project identifier.
        project_id: String,
        /// Relative config path (`".mcp.json"`).
        rel_path: String,
        /// SHA-256 hex digest of the untrusted manifest.
        sha256_hex: String,
        /// Number of declared servers awaiting review.
        server_count: u32,
    },
    /// A sandboxed inline artifact preview card was emitted by `html_render`.
    ArtifactPreview {
        /// Run identifier (empty if emitted out-of-band).
        run_id: String,
        /// Owning thread identifier.
        thread_id: String,
        /// Artifact identifier (`art_<hex>`) fetched via `artifact_get`.
        artifact_id: String,
        /// Short card title (redacted in `Debug`).
        title: String,
        /// Artifact format (`html`, `svg`, or `markdown`).
        kind: ArtifactKind,
        /// Size of the full artifact payload in UTF-8 bytes.
        byte_len: usize,
    },
}

impl AgentEvent {
    /// Stable event kind tag matching the serialized `type` field.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::StatusChanged { .. } => "status_changed",
            Self::ReasoningDelta { .. } => "reasoning_delta",
            Self::TextDelta { .. } => "text_delta",
            Self::ToolCallStarted { .. } => "tool_call_started",
            Self::ApprovalRequested { .. } => "approval_requested",
            Self::ApprovalResolved { .. } => "approval_resolved",
            Self::ToolCallCompleted { .. } => "tool_call_completed",
            Self::DiffUpdated { .. } => "diff_updated",
            Self::UsageReported { .. } => "usage_reported",
            Self::TurnCompleted { .. } => "turn_completed",
            Self::Error { .. } => "error",
            Self::SecretRequested { .. } => "secret_requested",
            Self::SecretResolved { .. } => "secret_resolved",
            Self::ChildSpawned { .. } => "child_spawned",
            Self::ChildCompleted { .. } => "child_completed",
            Self::PrStatusChanged { .. } => "pr_status_changed",
            Self::RepoMcpTrustRequired { .. } => "repo_mcp_trust_required",
            Self::ArtifactPreview { .. } => "artifact_preview",
        }
    }
}

impl fmt::Debug for AgentEvent {
    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive redacted Debug formatting across all AgentEvent variants"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StatusChanged {
                run_id,
                thread_id,
                status,
                detail,
            } => f
                .debug_struct("StatusChanged")
                .field("run_id", run_id)
                .field("thread_id", thread_id)
                .field("status", status)
                .field("has_detail", &detail.is_some())
                .finish(),
            Self::ReasoningDelta { run_id, delta } => f
                .debug_struct("ReasoningDelta")
                .field("run_id", run_id)
                .field("delta_bytes", &delta.len())
                .finish(),
            Self::TextDelta { run_id, delta } => f
                .debug_struct("TextDelta")
                .field("run_id", run_id)
                .field("delta_bytes", &delta.len())
                .finish(),
            Self::ToolCallStarted {
                run_id,
                call_id,
                tool_name,
                source,
                risk,
                summary: _,
            } => f
                .debug_struct("ToolCallStarted")
                .field("run_id", run_id)
                .field("call_id", call_id)
                .field("tool_name", tool_name)
                .field("source", source)
                .field("risk", risk)
                .field("summary", &"***")
                .finish(),
            Self::ApprovalRequested {
                run_id,
                approval_id,
                call_id,
                tool_name,
                source,
                risk,
                summary: _,
                can_allow_thread,
            } => f
                .debug_struct("ApprovalRequested")
                .field("run_id", run_id)
                .field("approval_id", approval_id)
                .field("call_id", call_id)
                .field("tool_name", tool_name)
                .field("source", source)
                .field("risk", risk)
                .field("summary", &"***")
                .field("can_allow_thread", can_allow_thread)
                .finish(),
            Self::ApprovalResolved {
                run_id,
                approval_id,
                decision,
            } => f
                .debug_struct("ApprovalResolved")
                .field("run_id", run_id)
                .field("approval_id", approval_id)
                .field("decision", decision)
                .finish(),
            Self::ToolCallCompleted {
                run_id,
                call_id,
                tool_name,
                ok,
                duration_ms,
                output_summary: _,
            } => f
                .debug_struct("ToolCallCompleted")
                .field("run_id", run_id)
                .field("call_id", call_id)
                .field("tool_name", tool_name)
                .field("ok", ok)
                .field("duration_ms", duration_ms)
                .field("output_summary", &"***")
                .finish(),
            Self::DiffUpdated {
                run_id,
                thread_id,
                files_changed,
                insertions,
                deletions,
            } => f
                .debug_struct("DiffUpdated")
                .field("run_id", run_id)
                .field("thread_id", thread_id)
                .field("files_changed", files_changed)
                .field("insertions", insertions)
                .field("deletions", deletions)
                .finish(),
            Self::UsageReported {
                run_id,
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_write_tokens,
                estimated_cost_usd_micros,
            } => f
                .debug_struct("UsageReported")
                .field("run_id", run_id)
                .field("input_tokens", input_tokens)
                .field("output_tokens", output_tokens)
                .field("cache_read_tokens", cache_read_tokens)
                .field("cache_write_tokens", cache_write_tokens)
                .field("estimated_cost_usd_micros", estimated_cost_usd_micros)
                .finish(),
            Self::TurnCompleted {
                run_id,
                thread_id,
                status,
                duration_ms,
            } => f
                .debug_struct("TurnCompleted")
                .field("run_id", run_id)
                .field("thread_id", thread_id)
                .field("status", status)
                .field("duration_ms", duration_ms)
                .finish(),
            Self::Error {
                run_id,
                code,
                message: _,
                recoverable,
            } => f
                .debug_struct("Error")
                .field("run_id", run_id)
                .field("code", code)
                .field("message", &"***")
                .field("recoverable", recoverable)
                .finish(),
            Self::SecretRequested {
                run_id,
                request_id,
                label: _,
                reason: _,
                delivery,
                env_key,
            } => f
                .debug_struct("SecretRequested")
                .field("run_id", run_id)
                .field("request_id", request_id)
                .field("label", &"***")
                .field("reason", &"***")
                .field("delivery", delivery)
                .field("has_env_key", &env_key.is_some())
                .finish(),
            Self::SecretResolved {
                run_id,
                request_id,
                fulfilled,
            } => f
                .debug_struct("SecretResolved")
                .field("run_id", run_id)
                .field("request_id", request_id)
                .field("fulfilled", fulfilled)
                .finish(),
            Self::ChildSpawned {
                run_id,
                child_thread_id,
                child_run_id,
                role,
                driver,
                model,
            } => f
                .debug_struct("ChildSpawned")
                .field("run_id", run_id)
                .field("child_thread_id", child_thread_id)
                .field("child_run_id", child_run_id)
                .field("role", role)
                .field("driver", driver)
                .field("model", model)
                .finish(),
            Self::ChildCompleted {
                parent_thread_id,
                child_thread_id,
                child_run_id,
                role,
                status,
                summary: _,
            } => f
                .debug_struct("ChildCompleted")
                .field("parent_thread_id", parent_thread_id)
                .field("child_thread_id", child_thread_id)
                .field("child_run_id", child_run_id)
                .field("role", role)
                .field("status", status)
                .field("summary", &"***")
                .finish(),
            Self::PrStatusChanged {
                thread_id,
                state,
                checks_state,
                review_decision,
            } => f
                .debug_struct("PrStatusChanged")
                .field("thread_id", thread_id)
                .field("state", state)
                .field("checks_state", checks_state)
                .field("review_decision", review_decision)
                .finish(),
            Self::RepoMcpTrustRequired {
                project_id,
                rel_path,
                sha256_hex,
                server_count,
            } => f
                .debug_struct("RepoMcpTrustRequired")
                .field("project_id", project_id)
                .field("rel_path", rel_path)
                .field("sha256_hex", sha256_hex)
                .field("server_count", server_count)
                .finish(),
            Self::ArtifactPreview {
                run_id,
                thread_id,
                artifact_id,
                title: _,
                kind,
                byte_len,
            } => f
                .debug_struct("ArtifactPreview")
                .field("run_id", run_id)
                .field("thread_id", thread_id)
                .field("artifact_id", artifact_id)
                .field("title", &"***")
                .field("kind", kind)
                .field("byte_len", byte_len)
                .finish(),
        }
    }
}

/// Severity rank for a finding in a multi-model `/review` report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewSeverity {
    /// Informational note or suggestion.
    Info,
    /// Minor code quality or polish issue.
    Low,
    /// Moderate correctness, maintainability, or performance concern.
    Medium,
    /// Serious bug or edge-case failure likely to impact users.
    High,
    /// Security vulnerability, data loss, or build-breaking defect.
    Critical,
}

/// One structured finding produced during a multi-model `/review` pass.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFinding {
    /// Stable finding identifier within a report.
    pub id: String,
    /// Finding severity.
    pub severity: ReviewSeverity,
    /// Short finding headline (redacted in `Debug`).
    pub title: String,
    /// Detailed explanation (redacted in `Debug`).
    pub body: String,
    /// Optional workspace-relative file path (redacted in `Debug`).
    pub file_path: Option<String>,
    /// Optional 1-based start line.
    pub line_start: Option<u32>,
    /// Optional 1-based inclusive end line.
    pub line_end: Option<u32>,
    /// Optional concrete remediation or patch snippet (redacted in `Debug`).
    pub suggestion: Option<String>,
    /// Driver that produced this finding.
    pub reviewer_driver: DriverKind,
    /// Model identifier that produced this finding.
    pub reviewer_model: String,
}

redacted_debug!(ReviewFinding {
    id, severity, line_start, line_end, reviewer_driver, reviewer_model ;
    title, body, file_path, suggestion
});

/// Aggregated multi-model `/review` report across one or more reviewer drivers/models.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewReport {
    /// Stable report identifier.
    pub id: String,
    /// Thread whose diff was reviewed.
    pub thread_id: String,
    /// Base commit SHA reviewed against, if known.
    pub base_commit: Option<String>,
    /// Participating `(driver, model)` pairs.
    pub reviewers: Vec<(DriverKind, String)>,
    /// Consolidated executive summary (redacted in `Debug`).
    pub summary: String,
    /// Deduplicated and prioritized findings.
    pub findings: Vec<ReviewFinding>,
    /// Report generation timestamp (Unix ms).
    pub created_at_ms: i64,
}

redacted_debug!(ReviewReport {
    id, thread_id, base_commit, reviewers, created_at_ms ; summary, findings
});
