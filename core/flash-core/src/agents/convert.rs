//! Row conversions, error mapping, JSON helpers, and MCP bridge adapter for Flash Agents.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use flash_agents::{
    AgentApproval, AgentAttachment, AgentAutomation, AgentEnvironment, AgentError, AgentEvent,
    AgentProject, AgentProjectLink, AgentRun, AgentThread, ApprovalDecision, ApprovalPolicy,
    ApprovalRisk, DriverKind, InlineDiffComment, InteractionMode, McpBridgeTool, McpToolBridge,
    MissPolicy, ProjectMcpOverride, ProjectMcpTrust, ReasoningEffort, RemoteTransportKind,
    RunStatus, ScheduleKind, ThreadStatus, ToolSource, WorktreeMode, format_diff_comments_block,
    validate_attachments,
};
use flash_plugin_host::program::RunStop;
use flash_store::{
    AgentApprovalRow, AgentAutomationRow, AgentEnvironmentRow, AgentEventRow, AgentProjectLinkRow,
    AgentProjectMcpOverrideRow, AgentProjectMcpTrustRow, AgentProjectRow, AgentRunRow,
    AgentThreadRow,
};
use serde::Serialize;
use serde_json::Value as JsonValue;

use crate::core::mcp::McpService;
use crate::error::Error;

/// Bridges `flash_core::core::mcp::McpService` into `flash_agents::McpToolBridge`, enforcing
/// per-project MCP enable/disable overrides and write gates.
pub(super) struct CoreMcpBridge {
    mcp: Arc<McpService>,
    allow_write: bool,
    allow_flash_personal: bool,
    allowed_servers: Option<BTreeSet<String>>,
}

impl CoreMcpBridge {
    #[must_use]
    pub(super) fn new(
        mcp: Arc<McpService>,
        allow_write: bool,
        allow_flash_personal: bool,
        allowed_servers: Option<BTreeSet<String>>,
    ) -> Self {
        Self {
            mcp,
            allow_write,
            allow_flash_personal,
            allowed_servers,
        }
    }

    fn server_permitted(&self, server: &str) -> bool {
        if server == "flash" {
            return self.allow_flash_personal;
        }
        self.allowed_servers
            .as_ref()
            .is_none_or(|set| set.contains(server))
    }
}

impl McpToolBridge for CoreMcpBridge {
    fn list_tools(&self) -> Vec<McpBridgeTool> {
        self.mcp
            .list_ai_tools(None)
            .into_iter()
            .filter(|t| (self.allow_write || !t.is_mutating) && self.server_permitted(&t.server))
            .map(|t| McpBridgeTool {
                server_id: t.server,
                tool_name: t.tool,
                wire_name: t.wire_name,
                description: t.description,
                input_schema: t.input_schema,
                is_mutating: t.is_mutating,
            })
            .collect()
    }

    fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: &JsonValue,
        stop: &RunStop,
    ) -> Result<String, AgentError> {
        if stop.is_stopped() {
            return Err(AgentError::PolicyDenied {
                reason: "run cancelled".to_owned(),
            });
        }
        if !self.server_permitted(server_id) {
            return Err(AgentError::PolicyDenied {
                reason: "MCP server is disabled for this project".to_owned(),
            });
        }
        if !self.allow_write {
            let is_mutating = self
                .mcp
                .list_ai_tools(None)
                .iter()
                .find(|t| t.server == server_id && t.tool == tool_name)
                .is_none_or(|t| t.is_mutating);
            if is_mutating {
                return Err(AgentError::PolicyDenied {
                    reason: "mutating MCP tools are disabled for this project".to_owned(),
                });
            }
        }
        self.mcp
            .call_ai_tool(server_id, tool_name, arguments)
            .map_err(|err| AgentError::InvalidInput(err.to_string()))
    }
}

pub(super) fn project_from_row(row: AgentProjectRow) -> AgentProject {
    let worktree_mode = row
        .worktree_mode
        .parse::<WorktreeMode>()
        .unwrap_or(WorktreeMode::Isolated);
    let approval_policy = row
        .approval_policy
        .parse::<ApprovalPolicy>()
        .unwrap_or_else(|_| ApprovalPolicy::default_for_worktree_mode(worktree_mode));
    let default_driver = row
        .default_driver
        .parse::<DriverKind>()
        .unwrap_or(DriverKind::Native);
    AgentProject {
        id: row.id,
        name: row.name,
        root_path: row.root_path,
        default_branch: row.default_branch,
        worktree_mode,
        approval_policy,
        default_driver,
        default_model: row.default_model,
        mcp_write_enabled: row.mcp_write_enabled,
        environment_id: row.environment_id,
        git_remote_norm: row.git_remote_norm,
        remote_exposed: row.remote_exposed,
        created_at_ms: row.created_at,
        updated_at_ms: row.updated_at,
    }
}

pub(super) fn project_to_row(p: &AgentProject) -> AgentProjectRow {
    AgentProjectRow {
        id: p.id.clone(),
        name: p.name.clone(),
        root_path: p.root_path.clone(),
        default_branch: p.default_branch.clone(),
        worktree_mode: p.worktree_mode.as_str().to_owned(),
        approval_policy: p.approval_policy.as_str().to_owned(),
        default_driver: p.default_driver.as_str().to_owned(),
        default_model: p.default_model.clone(),
        mcp_write_enabled: p.mcp_write_enabled,
        environment_id: p.environment_id.clone(),
        git_remote_norm: p.git_remote_norm.clone(),
        remote_exposed: p.remote_exposed,
        created_at: p.created_at_ms,
        updated_at: p.updated_at_ms,
    }
}

pub(super) fn thread_from_row(row: AgentThreadRow) -> AgentThread {
    let worktree_mode = row
        .worktree_mode
        .parse::<WorktreeMode>()
        .unwrap_or(WorktreeMode::Isolated);
    let approval_policy = row
        .approval_policy
        .parse::<ApprovalPolicy>()
        .unwrap_or_else(|_| ApprovalPolicy::default_for_worktree_mode(worktree_mode));
    let driver = row
        .driver
        .parse::<DriverKind>()
        .unwrap_or(DriverKind::Native);
    let interaction_mode = row
        .interaction_mode
        .parse::<InteractionMode>()
        .unwrap_or(InteractionMode::Default);
    let reasoning_effort = row
        .reasoning_effort
        .parse::<ReasoningEffort>()
        .unwrap_or(ReasoningEffort::Medium);
    let status = row
        .status
        .parse::<ThreadStatus>()
        .unwrap_or(ThreadStatus::Idle);
    let driver_sessions = AgentThread::parse_driver_sessions(&row.driver_sessions_json)
        .unwrap_or_else(|_| BTreeMap::new());
    AgentThread {
        id: row.id,
        project_id: row.project_id,
        parent_thread_id: row.parent_thread_id,
        environment_id: row.environment_id,
        remote_thread_id: row.remote_thread_id,
        remote_run_id: row.remote_run_id,
        wake_parent: row.wake_parent,
        role: row.role,
        title: row.title,
        status,
        driver,
        model: row.model,
        interaction_mode,
        reasoning_effort,
        worktree_mode,
        approval_policy,
        worktree_path: (!row.worktree_path.is_empty()).then_some(row.worktree_path),
        branch_name: (!row.branch_name.is_empty()).then_some(row.branch_name),
        base_commit: (!row.base_commit.is_empty()).then_some(row.base_commit),
        driver_sessions,
        linked_pr_url: row.linked_pr_url,
        pr_watch_enabled: row.pr_watch_enabled,
        pr_last_state_json: row.pr_last_state_json,
        unread: row.unread,
        pinned: row.pinned,
        archived: row.archived,
        created_at_ms: row.created_at,
        updated_at_ms: row.updated_at,
    }
}

pub(super) fn thread_to_row(t: &AgentThread) -> Box<AgentThreadRow> {
    Box::new(AgentThreadRow {
        id: t.id.clone(),
        project_id: t.project_id.clone(),
        parent_thread_id: t.parent_thread_id.clone(),
        environment_id: t.environment_id.clone(),
        remote_thread_id: t.remote_thread_id.clone(),
        remote_run_id: t.remote_run_id.clone(),
        wake_parent: t.wake_parent,
        role: t.role.clone(),
        title: t.title.clone(),
        status: t.status.as_str().to_owned(),
        driver: t.driver.as_str().to_owned(),
        model: t.model.clone(),
        interaction_mode: t.interaction_mode.as_str().to_owned(),
        reasoning_effort: t.reasoning_effort.as_str().to_owned(),
        worktree_mode: t.worktree_mode.as_str().to_owned(),
        approval_policy: t.approval_policy.as_str().to_owned(),
        worktree_path: t.worktree_path.clone().unwrap_or_default(),
        branch_name: t.branch_name.clone().unwrap_or_default(),
        base_commit: t.base_commit.clone().unwrap_or_default(),
        driver_sessions_json: t.driver_sessions_json().unwrap_or_else(|_| "{}".to_owned()),
        linked_pr_url: t.linked_pr_url.clone(),
        pr_watch_enabled: t.pr_watch_enabled,
        pr_last_state_json: t.pr_last_state_json.clone(),
        unread: t.unread,
        pinned: t.pinned,
        archived: t.archived,
        created_at: t.created_at_ms,
        updated_at: t.updated_at_ms,
    })
}

pub(super) fn run_from_row(row: AgentRunRow) -> AgentRun {
    AgentRun {
        id: row.id,
        thread_id: row.thread_id,
        driver: row
            .driver
            .parse::<DriverKind>()
            .unwrap_or(DriverKind::Native),
        model: row.model,
        interaction_mode: row
            .interaction_mode
            .parse::<InteractionMode>()
            .unwrap_or(InteractionMode::Default),
        reasoning_effort: row
            .reasoning_effort
            .parse::<ReasoningEffort>()
            .unwrap_or(ReasoningEffort::Medium),
        status: row.status.parse::<RunStatus>().unwrap_or(RunStatus::Failed),
        prompt: row.prompt,
        error_message: (!row.error_message.is_empty()).then_some(row.error_message),
        input_tokens: u64::try_from(row.input_tokens).unwrap_or(0),
        output_tokens: u64::try_from(row.output_tokens).unwrap_or(0),
        started_at_ms: row.started_at,
        finished_at_ms: row.finished_at,
    }
}

pub(super) fn run_to_row(r: &AgentRun) -> AgentRunRow {
    AgentRunRow {
        id: r.id.clone(),
        thread_id: r.thread_id.clone(),
        driver: r.driver.as_str().to_owned(),
        model: r.model.clone(),
        interaction_mode: r.interaction_mode.as_str().to_owned(),
        reasoning_effort: r.reasoning_effort.as_str().to_owned(),
        status: r.status.as_str().to_owned(),
        prompt: r.prompt.clone(),
        error_message: r.error_message.clone().unwrap_or_default(),
        input_tokens: i64::try_from(r.input_tokens).unwrap_or(i64::MAX),
        output_tokens: i64::try_from(r.output_tokens).unwrap_or(i64::MAX),
        started_at: r.started_at_ms,
        finished_at: r.finished_at_ms,
    }
}

pub(super) fn mcp_override_from_row(row: AgentProjectMcpOverrideRow) -> ProjectMcpOverride {
    ProjectMcpOverride {
        project_id: row.project_id,
        server_name: row.server_name,
        enabled: row.enabled,
        updated_at_ms: row.updated_at,
    }
}

pub(super) fn mcp_override_to_row(ov: &ProjectMcpOverride) -> AgentProjectMcpOverrideRow {
    AgentProjectMcpOverrideRow {
        project_id: ov.project_id.clone(),
        server_name: ov.server_name.clone(),
        enabled: ov.enabled,
        updated_at: ov.updated_at_ms,
    }
}

pub(super) fn environment_from_row(row: AgentEnvironmentRow) -> AgentEnvironment {
    AgentEnvironment {
        id: row.id,
        label: row.label,
        os: row.os,
        transport: RemoteTransportKind::parse(&row.transport),
        endpoint_url: row.endpoint_url,
        fingerprint_hex: row.fingerprint_hex,
        status: row.status,
        last_seen_at_ms: row.last_seen_at,
        last_event_seq: row.last_event_seq,
        remote_max_policy: row
            .remote_max_policy
            .parse::<ApprovalPolicy>()
            .unwrap_or(ApprovalPolicy::WorkspaceAuto),
        auto_connect: row.auto_connect,
        share_local_sessions: row.share_local_sessions,
        created_at_ms: row.created_at,
        updated_at_ms: row.updated_at,
    }
}

pub(super) fn environment_to_row(env: &AgentEnvironment) -> AgentEnvironmentRow {
    AgentEnvironmentRow {
        id: env.id.clone(),
        label: env.label.clone(),
        os: env.os.clone(),
        transport: env.transport.as_str().to_owned(),
        endpoint_url: env.endpoint_url.clone(),
        fingerprint_hex: env.fingerprint_hex.clone(),
        status: env.status.clone(),
        last_seen_at: env.last_seen_at_ms,
        last_event_seq: env.last_event_seq,
        remote_max_policy: env.remote_max_policy.as_str().to_owned(),
        auto_connect: env.auto_connect,
        share_local_sessions: env.share_local_sessions,
        created_at: env.created_at_ms,
        updated_at: env.updated_at_ms,
    }
}

pub(super) fn project_link_from_row(row: AgentProjectLinkRow) -> AgentProjectLink {
    AgentProjectLink {
        local_project_id: row.local_project_id,
        environment_id: row.environment_id,
        remote_project_id: row.remote_project_id,
        updated_at_ms: row.updated_at,
    }
}

pub(super) fn project_link_to_row(link: &AgentProjectLink) -> AgentProjectLinkRow {
    AgentProjectLinkRow {
        local_project_id: link.local_project_id.clone(),
        environment_id: link.environment_id.clone(),
        remote_project_id: link.remote_project_id.clone(),
        updated_at: link.updated_at_ms,
    }
}

pub(super) fn mcp_trust_from_row(row: AgentProjectMcpTrustRow) -> ProjectMcpTrust {
    ProjectMcpTrust {
        project_id: row.project_id,
        config_rel_path: row.config_rel_path,
        sha256_hex: row.sha256_hex,
        approved_at_ms: row.approved_at,
    }
}

pub(super) fn mcp_trust_to_row(tr: &ProjectMcpTrust) -> AgentProjectMcpTrustRow {
    AgentProjectMcpTrustRow {
        project_id: tr.project_id.clone(),
        config_rel_path: tr.config_rel_path.clone(),
        sha256_hex: tr.sha256_hex.clone(),
        approved_at: tr.approved_at_ms,
    }
}

pub(super) fn approval_from_row(row: AgentApprovalRow) -> AgentApproval {
    AgentApproval {
        id: row.id,
        run_id: row.run_id,
        thread_id: row.thread_id,
        call_id: row.call_id,
        tool_name: row.tool_name,
        source: row
            .source
            .parse::<ToolSource>()
            .unwrap_or(ToolSource::Builtin),
        risk: row
            .risk
            .parse::<ApprovalRisk>()
            .unwrap_or(ApprovalRisk::ShellExec),
        summary: row.summary,
        arguments_json: row.arguments_json,
        can_allow_thread: row.can_allow_thread,
        decision: row
            .decision
            .parse::<ApprovalDecision>()
            .unwrap_or(ApprovalDecision::Pending),
        created_at_ms: row.created_at,
        resolved_at_ms: row.resolved_at,
    }
}

pub(super) fn approval_to_row(a: &AgentApproval) -> AgentApprovalRow {
    AgentApprovalRow {
        id: a.id.clone(),
        run_id: a.run_id.clone(),
        thread_id: a.thread_id.clone(),
        call_id: a.call_id.clone(),
        tool_name: a.tool_name.clone(),
        source: a.source.as_str().to_owned(),
        risk: a.risk.as_str().to_owned(),
        summary: a.summary.clone(),
        arguments_json: a.arguments_json.clone(),
        can_allow_thread: a.can_allow_thread,
        decision: a.decision.as_str().to_owned(),
        created_at: a.created_at_ms,
        resolved_at: a.resolved_at_ms,
    }
}

pub(super) fn automation_from_row(row: AgentAutomationRow) -> Option<AgentAutomation> {
    let schedule: ScheduleKind = serde_json::from_str(&row.schedule_json).ok()?;
    let driver = row
        .driver
        .parse::<DriverKind>()
        .unwrap_or(DriverKind::Native);
    let approval_policy = row
        .approval_policy
        .parse::<ApprovalPolicy>()
        .unwrap_or(ApprovalPolicy::WorkspaceAuto);
    let miss_policy = row
        .miss_policy
        .parse::<MissPolicy>()
        .unwrap_or(MissPolicy::Skip);
    Some(AgentAutomation {
        id: row.id,
        project_id: row.project_id,
        name: row.name,
        prompt: row.prompt,
        driver,
        model: row.model,
        approval_policy,
        schedule,
        miss_policy,
        enabled: row.enabled,
        next_run_at_ms: row.next_run_at,
        last_run_at_ms: row.last_run_at,
        last_thread_id: (!row.last_thread_id.is_empty()).then_some(row.last_thread_id),
        created_at_ms: row.created_at,
        updated_at_ms: row.updated_at,
    })
}

pub(super) fn automation_to_row(a: &AgentAutomation) -> Result<AgentAutomationRow, Error> {
    let schedule_json = serde_json::to_string(&a.schedule).map_err(|_| Error::Internal {
        message: "serializing agent automation schedule".to_owned(),
    })?;
    Ok(AgentAutomationRow {
        id: a.id.clone(),
        project_id: a.project_id.clone(),
        name: a.name.clone(),
        prompt: a.prompt.clone(),
        driver: a.driver.as_str().to_owned(),
        model: a.model.clone(),
        approval_policy: a.approval_policy.as_str().to_owned(),
        schedule_kind: a.schedule.kind_str().to_owned(),
        schedule_json,
        miss_policy: a.miss_policy.as_str().to_owned(),
        enabled: a.enabled,
        next_run_at: a.next_run_at_ms,
        last_run_at: a.last_run_at_ms,
        last_thread_id: a.last_thread_id.clone().unwrap_or_default(),
        created_at: a.created_at_ms,
        updated_at: a.updated_at_ms,
    })
}

pub(super) fn event_to_row(
    run_id: &str,
    thread_id: &str,
    seq: i64,
    event: &AgentEvent,
    created_at: i64,
) -> Option<AgentEventRow> {
    let payload_json = serde_json::to_string(event).ok()?;
    Some(AgentEventRow {
        id: 0,
        run_id: run_id.to_owned(),
        thread_id: thread_id.to_owned(),
        seq,
        kind: event.kind().to_owned(),
        payload_json,
        created_at,
    })
}

pub(super) fn map_agent_err(err: &AgentError) -> Error {
    match err {
        AgentError::InvalidInput(_)
        | AgentError::PolicyDenied { .. }
        | AgentError::PathViolation { .. } => Error::InvalidArgument {
            what: "agent request",
        },
        AgentError::WorktreeDirty => Error::InvalidArgument {
            what: "worktree has uncommitted changes",
        },
        AgentError::GitNotFound => Error::NotFound { what: "git" },
        AgentError::SizeLimitExceeded { what, .. } => Error::InvalidArgument { what },
        AgentError::GitFailed { context, .. } => Error::Internal {
            message: format!("git failed while {context}"),
        },
        AgentError::Serialization(_) => Error::InvalidArgument {
            what: "agent payload",
        },
        AgentError::Io { context, source } => Error::Io {
            context,
            source: std::io::Error::new(source.kind(), source.to_string()),
        },
    }
}

pub(super) fn require_str<'a>(val: &'a JsonValue, field: &'static str) -> Result<&'a str, Error> {
    val.get(field)
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(Error::InvalidArgument { what: field })
}

pub(super) fn opt_str<'a>(val: &'a JsonValue, field: &str) -> Option<&'a str> {
    val.get(field)
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn parse_run_extras(val: &JsonValue) -> Result<(Vec<AgentAttachment>, String), Error> {
    let attachments: Vec<AgentAttachment> = match val.get("attachments") {
        Some(raw) if !raw.is_null() => {
            serde_json::from_value(raw.clone()).map_err(|_| Error::InvalidArgument {
                what: "attachments",
            })?
        }
        _ => Vec::new(),
    };
    validate_attachments(&attachments).map_err(|e| map_agent_err(&e))?;
    let diff_comments: Vec<InlineDiffComment> = match val.get("diff_comments") {
        Some(raw) if !raw.is_null() => {
            serde_json::from_value(raw.clone()).map_err(|_| Error::InvalidArgument {
                what: "diff_comments",
            })?
        }
        _ => Vec::new(),
    };
    let comments_block =
        format_diff_comments_block(&diff_comments).map_err(|e| map_agent_err(&e))?;
    Ok((attachments, comments_block))
}

pub(super) fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::Internal {
        message: "serializing agents json".to_owned(),
    })
}

pub(super) fn truncate_title(raw: &str) -> String {
    let first_line = raw.lines().next().unwrap_or(raw).trim();
    let mut out: String = first_line.chars().take(64).collect();
    if first_line.chars().count() > 64 {
        out.push('…');
    }
    if out.is_empty() {
        "New Thread".to_owned()
    } else {
        out
    }
}
