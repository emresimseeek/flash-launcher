//! Pure presence aggregation for the Flash Agents status pill and badge surface.
//!
//! All rendered pill strings are guaranteed path-free, prompt-free, and secret-free.

use serde::{Deserialize, Serialize};

use crate::model::{AgentApproval, AgentThread, ApprovalDecision, ApprovalRisk, ThreadStatus};
use crate::sparks_types::{DEFAULT_ENVIRONMENT_ID, default_environment_id};

/// Global attention level ordered from lowest (`Idle`) to highest (`NeedsApproval`).
///
/// Priority invariant:
/// `NeedsApproval > FailedUnread > Running > CompletedUnread > Idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceAttention {
    /// No active runs and no unread results.
    Idle,
    /// At least one thread finished with unread results.
    CompletedUnread,
    /// At least one thread is currently executing.
    Running,
    /// At least one thread failed with unread errors.
    FailedUnread,
    /// At least one tool call is waiting on explicit user approval.
    NeedsApproval,
}

impl PresenceAttention {
    /// Numeric priority rank (`0` = lowest, `4` = highest).
    #[must_use]
    pub const fn priority(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::CompletedUnread => 1,
            Self::Running => 2,
            Self::FailedUnread => 3,
            Self::NeedsApproval => 4,
        }
    }
}

/// Safe, path-free preview of the most urgent pending tool approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceApprovalPreview {
    /// Pending approval identifier.
    pub approval_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Tool name requested (safe identifier, never raw arguments or paths).
    pub tool_name: String,
    /// Risk tier of the requested tool.
    pub risk: ApprovalRisk,
    /// Whether the user may select `AllowThread`.
    pub can_allow_thread: bool,
    /// Target execution environment (`"local"` or remote peer `env_*` ID).
    #[serde(default = "default_environment_id")]
    pub environment_id: String,
}

/// Aggregated presence state displayed in the global Flash Agents status pill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPresenceSummary {
    /// Highest-priority attention level across all active threads and pending approvals.
    pub attention: PresenceAttention,
    /// Number of threads currently running (including threads paused on approval).
    pub running_count: u32,
    /// Number of unresolved pending approval requests.
    pub pending_approval_count: u32,
    /// Number of non-archived threads with unread completed runs.
    pub completed_unread_count: u32,
    /// Number of non-archived threads with unread failed runs.
    pub failed_unread_count: u32,
    /// Thread to focus if the user clicks the status pill.
    pub primary_thread_id: Option<String>,
    /// Short, path-free and secret-free headline for the status pill.
    pub pill_title: String,
    /// Short, path-free and secret-free secondary line for the status pill.
    pub pill_subtitle: String,
    /// Most urgent pending approval preview when `attention == PresenceAttention::NeedsApproval`.
    pub pending_approval: Option<PresenceApprovalPreview>,
}

/// Computes the deterministic [`AgentPresenceSummary`] from active threads and approvals.
///
/// Archived threads are ignored when counting unread/running states. Output titles and
/// subtitles never include thread titles, file paths, prompts, or tool arguments.
#[must_use]
pub fn compute_presence(
    threads: &[AgentThread],
    approvals: &[AgentApproval],
) -> AgentPresenceSummary {
    let mut pending_list: Vec<&AgentApproval> = approvals
        .iter()
        .filter(|a| a.decision == ApprovalDecision::Pending)
        .collect();
    // Oldest pending approval surfaces first so requests are resolved in FIFO order.
    pending_list.sort_by(|a, b| {
        a.created_at_ms
            .cmp(&b.created_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    let active_threads: Vec<&AgentThread> = threads.iter().filter(|t| !t.archived).collect();

    let mut running_count: u32 = 0;
    let mut completed_unread_count: u32 = 0;
    let mut failed_unread_count: u32 = 0;

    let mut primary_waiting: Option<&AgentThread> = None;
    let mut primary_failed: Option<&AgentThread> = None;
    let mut primary_running: Option<&AgentThread> = None;
    let mut primary_completed: Option<&AgentThread> = None;

    for thread in active_threads {
        match thread.status {
            ThreadStatus::WaitingApproval => {
                running_count = running_count.saturating_add(1);
                pick_most_recent(&mut primary_waiting, thread);
                pick_most_recent(&mut primary_running, thread);
            }
            ThreadStatus::Running => {
                running_count = running_count.saturating_add(1);
                pick_most_recent(&mut primary_running, thread);
            }
            ThreadStatus::Failed => {
                if thread.unread {
                    failed_unread_count = failed_unread_count.saturating_add(1);
                    pick_most_recent(&mut primary_failed, thread);
                }
            }
            ThreadStatus::Completed => {
                if thread.unread {
                    completed_unread_count = completed_unread_count.saturating_add(1);
                    pick_most_recent(&mut primary_completed, thread);
                }
            }
            ThreadStatus::Idle => {}
        }
    }

    let pending_approval_count = u32::try_from(pending_list.len()).unwrap_or(u32::MAX);
    let first_pending = pending_list.first().copied();
    let pending_approval = first_pending.map(|a| {
        let env_id = threads.iter().find(|t| t.id == a.thread_id).map_or_else(
            || DEFAULT_ENVIRONMENT_ID.to_owned(),
            |t| t.environment_id.clone(),
        );
        PresenceApprovalPreview {
            approval_id: a.id.clone(),
            thread_id: a.thread_id.clone(),
            tool_name: sanitize_tool_label(&a.tool_name),
            risk: a.risk,
            can_allow_thread: a.can_allow_thread,
            environment_id: env_id,
        }
    });

    build_presence_summary(
        PresenceCounts {
            running: running_count,
            pending_approvals: pending_approval_count,
            completed_unread: completed_unread_count,
            failed_unread: failed_unread_count,
        },
        PrimaryThreads {
            waiting: primary_waiting,
            failed: primary_failed,
            running: primary_running,
            completed: primary_completed,
        },
        pending_approval,
    )
}

#[derive(Clone, Copy)]
struct PresenceCounts {
    running: u32,
    pending_approvals: u32,
    completed_unread: u32,
    failed_unread: u32,
}

#[derive(Clone, Copy)]
struct PrimaryThreads<'a> {
    waiting: Option<&'a AgentThread>,
    failed: Option<&'a AgentThread>,
    running: Option<&'a AgentThread>,
    completed: Option<&'a AgentThread>,
}

fn build_presence_summary(
    counts: PresenceCounts,
    primary: PrimaryThreads<'_>,
    pending_approval: Option<PresenceApprovalPreview>,
) -> AgentPresenceSummary {
    if counts.pending_approvals > 0 || primary.waiting.is_some() {
        return summary_with_attention(
            PresenceAttention::NeedsApproval,
            counts,
            pending_approval
                .as_ref()
                .map(|p| p.thread_id.clone())
                .or_else(|| primary.waiting.map(|t| t.id.clone())),
            plural_label(
                counts.pending_approvals.max(1),
                "Approval required",
                "approvals required",
            ),
            match &pending_approval {
                Some(preview) => format!("Review {}", preview.tool_name),
                None => "Review requested action".to_owned(),
            },
            pending_approval,
        );
    }

    if counts.failed_unread > 0 {
        let subtitle = if counts.running > 0 {
            format!("{} still running", counts.running)
        } else {
            "Open Agents to inspect".to_owned()
        };
        return summary_with_attention(
            PresenceAttention::FailedUnread,
            counts,
            primary.failed.map(|t| t.id.clone()),
            plural_label(counts.failed_unread, "Agent failed", "agents failed"),
            subtitle,
            None,
        );
    }

    if counts.running > 0 {
        let subtitle = if counts.completed_unread > 0 {
            format!("{} ready to review", counts.completed_unread)
        } else {
            "Working in background".to_owned()
        };
        return summary_with_attention(
            PresenceAttention::Running,
            counts,
            primary.running.map(|t| t.id.clone()),
            plural_label(counts.running, "1 agent running", "agents running"),
            subtitle,
            None,
        );
    }

    if counts.completed_unread > 0 {
        return summary_with_attention(
            PresenceAttention::CompletedUnread,
            counts,
            primary.completed.map(|t| t.id.clone()),
            plural_label(counts.completed_unread, "Agent finished", "agents finished"),
            "Ready to review".to_owned(),
            None,
        );
    }

    summary_with_attention(
        PresenceAttention::Idle,
        counts,
        None,
        "Agents idle".to_owned(),
        String::new(),
        None,
    )
}

fn summary_with_attention(
    attention: PresenceAttention,
    counts: PresenceCounts,
    primary_thread_id: Option<String>,
    pill_title: String,
    pill_subtitle: String,
    pending_approval: Option<PresenceApprovalPreview>,
) -> AgentPresenceSummary {
    AgentPresenceSummary {
        attention,
        running_count: counts.running,
        pending_approval_count: counts.pending_approvals,
        completed_unread_count: counts.completed_unread,
        failed_unread_count: counts.failed_unread,
        primary_thread_id,
        pill_title,
        pill_subtitle,
        pending_approval,
    }
}

fn plural_label(count: u32, singular: &str, plural_suffix: &str) -> String {
    if count <= 1 {
        singular.to_owned()
    } else {
        format!("{count} {plural_suffix}")
    }
}

fn pick_most_recent<'a>(slot: &mut Option<&'a AgentThread>, candidate: &'a AgentThread) {
    let replace = match slot {
        None => true,
        Some(existing) => {
            (candidate.updated_at_ms, candidate.id.as_str())
                > (existing.updated_at_ms, existing.id.as_str())
        }
    };
    if replace {
        *slot = Some(candidate);
    }
}

/// Ensures tool labels shown in the global pill never contain path separators or control chars.
fn sanitize_tool_label(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "tool".to_owned()
    } else {
        cleaned
    }
}
