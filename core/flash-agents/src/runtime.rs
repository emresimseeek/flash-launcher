//! Agent execution runtime primitives: event sink, thread-safe approval gate, MCP bridge
//! trait, and shared tool execution context.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use flash_plugin_host::program::RunStop;
use flash_types::redacted_debug;
use serde_json::Value;

use crate::AgentError;
use crate::model::{AgentEvent, ApprovalDecision, ApprovalPolicy, ApprovalRisk, ToolSource};
use crate::policy::PathConfine;
use crate::skills::SkillSummary;

const APPROVAL_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Sink receiving live [`AgentEvent`] milestones and deltas from an active driver run.
pub trait AgentEventSink: Send + Sync {
    /// Emits one unified agent event.
    fn emit(&self, event: AgentEvent);
}

/// No-op event sink used when callers only care about final run outcomes.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEventSink;

impl AgentEventSink for NoopEventSink {
    fn emit(&self, _event: AgentEvent) {}
}

/// In-memory thread-safe event collector useful for tests and buffered replay.
#[derive(Debug, Default)]
pub struct VecEventSink {
    events: Mutex<Vec<AgentEvent>>,
}

impl VecEventSink {
    /// Creates an empty collector.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a cloned snapshot of all collected events in emission order.
    #[must_use]
    pub fn snapshot(&self) -> Vec<AgentEvent> {
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl AgentEventSink for VecEventSink {
    fn emit(&self, event: AgentEvent) {
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event);
    }
}

#[derive(Default)]
struct ApprovalGateState {
    pending: HashMap<String, ApprovalDecision>,
    thread_allowed: HashSet<(ToolSource, String)>,
    cancelled: bool,
}

/// Thread-safe synchronization gate pausing an agent worker thread until a user resolves a
/// tool approval request or cancels the run.
///
/// Hard invariant: [`ApprovalRisk::Destructive`] NEVER reads from or writes to the per-thread
/// allow cache (`AllowThread` is never honored for destructive operations).
#[derive(Default)]
pub struct ApprovalGate {
    state: Mutex<ApprovalGateState>,
    cv: Condvar,
}

impl ApprovalGate {
    /// Creates a new open approval gate.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if `(source, tool_name)` was previously approved for the current thread
    /// and `risk` is not [`ApprovalRisk::Destructive`].
    #[must_use]
    pub fn is_allowed_for_thread(
        &self,
        source: ToolSource,
        tool_name: &str,
        risk: ApprovalRisk,
    ) -> bool {
        if risk == ApprovalRisk::Destructive {
            return false;
        }
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .thread_allowed
            .contains(&(source, tool_name.to_owned()))
    }

    /// Registers `approval_id` as pending BEFORE publishing `ApprovalRequested` to event sinks so
    /// synchronous or racing [`Self::resolve`] callers never miss the entry.
    pub fn register_pending(&self, approval_id: &str) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard.cancelled {
            guard
                .pending
                .entry(approval_id.to_owned())
                .or_insert(ApprovalDecision::Pending);
        }
    }

    /// Returns `true` after [`Self::cancel_all`] has been called on this gate.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cancelled
    }

    /// Blocks the current worker thread until `approval_id` is resolved via [`Self::resolve`],
    /// [`Self::cancel_all`] is invoked, or `stop.is_stopped()` becomes `true`.
    #[must_use]
    pub fn wait_for_decision(
        &self,
        approval_id: &str,
        source: ToolSource,
        tool_name: &str,
        risk: ApprovalRisk,
        stop: &RunStop,
    ) -> ApprovalDecision {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stop.is_stopped() || guard.cancelled {
            guard.pending.remove(approval_id);
            return ApprovalDecision::Cancelled;
        }
        guard
            .pending
            .entry(approval_id.to_owned())
            .or_insert(ApprovalDecision::Pending);

        loop {
            if stop.is_stopped() || guard.cancelled {
                guard.pending.remove(approval_id);
                return ApprovalDecision::Cancelled;
            }
            if let Some(&decision) = guard.pending.get(approval_id)
                && decision != ApprovalDecision::Pending
            {
                guard.pending.remove(approval_id);
                let normalized = if decision == ApprovalDecision::AllowThread
                    && risk == ApprovalRisk::Destructive
                {
                    // Hard ceiling: destructive actions never elevate to AllowThread.
                    ApprovalDecision::AllowOnce
                } else {
                    decision
                };
                if normalized == ApprovalDecision::AllowThread {
                    guard.thread_allowed.insert((source, tool_name.to_owned()));
                }
                return normalized;
            }
            let (next_guard, _) = self
                .cv
                .wait_timeout(guard, APPROVAL_POLL_INTERVAL)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard = next_guard;
        }
    }

    /// Resolves a pending `approval_id` and wakes the waiting worker thread.
    ///
    /// Returns `true` when `approval_id` was pending.
    pub fn resolve(&self, approval_id: &str, decision: ApprovalDecision) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(slot) = guard.pending.get_mut(approval_id)
            && *slot == ApprovalDecision::Pending
        {
            *slot = decision;
            self.cv.notify_all();
            return true;
        }
        false
    }

    /// Marks the gate cancelled and wakes all waiting approval threads immediately.
    pub fn cancel_all(&self) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.cancelled = true;
        for slot in guard.pending.values_mut() {
            if *slot == ApprovalDecision::Pending {
                *slot = ApprovalDecision::Cancelled;
            }
        }
        self.cv.notify_all();
    }

    /// Returns the IDs of all currently pending approval requests.
    #[must_use]
    pub fn pending_ids(&self) -> Vec<String> {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .pending
            .iter()
            .filter_map(|(id, dec)| (*dec == ApprovalDecision::Pending).then_some(id.clone()))
            .collect()
    }
}

/// One external or built-in `/s/flash` MCP tool exposed to an agent run.
#[derive(Clone, PartialEq, Eq)]
pub struct McpBridgeTool {
    /// Owning MCP server identifier (e.g. `"flash"` or a user-configured server id).
    pub server_id: String,
    /// Original tool name on that MCP server.
    pub tool_name: String,
    /// Wire-safe tool name exposed to the model (e.g. `mcp__flash__flash_notes_list`).
    pub wire_name: String,
    /// Concise tool description shown to the model.
    pub description: String,
    /// JSON Schema for tool arguments.
    pub input_schema: Value,
    /// True when the tool performs writes/mutations (requires [`ApprovalRisk::ExternalWrite`]).
    pub is_mutating: bool,
}

redacted_debug!(McpBridgeTool {
    server_id, tool_name, wire_name, is_mutating ; description, input_schema
});

/// Adapter trait decoupling `flash-agents` from `flash-core`'s `McpService`.
pub trait McpToolBridge: Send + Sync {
    /// Lists all ACL-permitted MCP tools visible to the current agent run.
    fn list_tools(&self) -> Vec<McpBridgeTool>;

    /// Executes one MCP tool call with JSON object arguments.
    fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: &Value,
        stop: &RunStop,
    ) -> Result<String, AgentError>;
}

/// Result returned by executing one agent tool call.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolOutput {
    /// Bounded textual output passed back to the model (redacted in `Debug`).
    pub content: String,
    /// True when the tool failed or was denied by policy/user.
    pub is_error: bool,
    /// True when the tool may have modified files or git state in the workspace.
    pub mutated_workspace: bool,
}

redacted_debug!(ToolOutput { is_error, mutated_workspace ; content });

impl ToolOutput {
    /// Constructs a successful non-mutating output.
    #[must_use]
    pub const fn ok(content: String) -> Self {
        Self {
            content,
            is_error: false,
            mutated_workspace: false,
        }
    }

    /// Constructs a successful workspace-mutating output.
    #[must_use]
    pub const fn ok_mutated(content: String) -> Self {
        Self {
            content,
            is_error: false,
            mutated_workspace: true,
        }
    }

    /// Constructs a non-mutating error output returned to the model.
    #[must_use]
    pub const fn err(content: String) -> Self {
        Self {
            content,
            is_error: true,
            mutated_workspace: false,
        }
    }
}

/// Shared execution environment passed into every built-in and bridged tool invocation.
pub struct ToolExecutionContext<'a> {
    /// Active working root (isolated worktree or project root).
    pub worktree_root: &'a Path,
    /// Flash data directory (for project memory and user skills).
    pub data_dir: &'a Path,
    /// Owning project identifier.
    pub project_id: &'a str,
    /// Owning thread identifier.
    pub thread_id: &'a str,
    /// Owning run identifier.
    pub run_id: &'a str,
    /// Workspace path confiner anchored at `worktree_root`.
    pub confine: &'a PathConfine,
    /// Configured approval policy for the thread.
    pub policy: ApprovalPolicy,
    /// True when triggered by a scheduled automation (enforces no-`FullAccess` ceiling).
    pub is_automation: bool,
    /// Optional base commit SHA for diff queries.
    pub base_commit: Option<&'a str>,
    /// Shared cancellation handle.
    pub stop: &'a RunStop,
    /// Approval gate pausing for user authorization when required.
    pub approval_gate: &'a ApprovalGate,
    /// Event sink receiving live tool/approval/diff milestones.
    pub sink: &'a dyn AgentEventSink,
    /// Discovered skills available for lazy `load_skill`.
    pub skills: &'a [SkillSummary],
    /// Optional dual-MCP tool bridge.
    pub mcp_bridge: Option<&'a dyn McpToolBridge>,
    /// Optional in-process Sparks host tool bridge (`html_render`, `preview_*`).
    pub host_bridge: Option<&'a dyn McpToolBridge>,
}

/// Allocates a collision-resistant identifier with `prefix` (e.g. `apr_<16 hex>`).
#[must_use]
pub fn allocate_id(prefix: &str) -> String {
    let mut raw = [0u8; 8];
    if getrandom::fill(&mut raw).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        let lo = u64::try_from(nanos & u128::from(u64::MAX)).unwrap_or(0);
        raw = lo.to_le_bytes();
    }
    let mut out = String::with_capacity(prefix.len() + 17);
    out.push_str(prefix);
    out.push('_');
    for b in raw {
        let _ = write!(out, "{b:02x}");
    }
    out
}
