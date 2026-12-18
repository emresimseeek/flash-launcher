//! Agent execution drivers (native autonomous loop, external BYOS CLIs, and ACP).

pub mod acp;
pub mod cli_agy;
pub mod cli_claude;
pub mod cli_codex;
pub mod cli_common;
pub mod native;

use std::path::PathBuf;

use flash_ai::{AiMessageInput, AiProviderConfig, AiProviderKind, ReasoningEffort};
use flash_types::redacted_debug;

use crate::model::{ApprovalPolicy, RunStatus};
use crate::sparks_types::{AgentAttachment, InteractionMode};

/// Default maximum autonomous tool-call turns per run.
pub const DEFAULT_MAX_STEPS: u32 = 24;

/// Hard upper bound on autonomous tool-call turns per run.
pub const HARD_MAX_STEPS: u32 = 64;

/// Inputs for executing one autonomous turn inside a project or isolated worktree.
#[derive(Clone)]
pub struct DriverRunRequest {
    /// Stable run identifier.
    pub run_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Owning project identifier.
    pub project_id: String,
    /// Active working directory (isolated worktree or in-place repo root; redacted in `Debug`).
    pub worktree_root: PathBuf,
    /// Flash data directory (redacted in `Debug`).
    pub data_dir: PathBuf,
    /// Optional base commit SHA for live diff reporting.
    pub base_commit: Option<String>,
    /// Thread approval policy.
    pub policy: ApprovalPolicy,
    /// Interaction mode (`Default` or hard-enforced read-only `Plan`).
    pub interaction_mode: InteractionMode,
    /// True when triggered by a scheduled automation (enforces no-`FullAccess` ceiling).
    pub is_automation: bool,
    /// Backing AI provider (local HTTP or BYOK cloud for `NativeDriver`).
    pub provider: AiProviderKind,
    /// Runtime provider connection config (base URL / Keychain API key; redacted in `Debug`).
    pub provider_config: AiProviderConfig,
    /// Model identifier.
    pub model: String,
    /// Sampling temperature (`0.0..=2.0`).
    pub temperature: f32,
    /// Reasoning effort preference.
    pub reasoning_effort: ReasoningEffort,
    /// New user prompt triggering this run (redacted in `Debug`).
    pub user_prompt: String,
    /// Optional multimodal image/text attachments for this turn (redacted in `Debug`).
    pub attachments: Vec<AgentAttachment>,
    /// Prior conversation turns (redacted in `Debug`).
    pub history: Vec<AiMessageInput>,
    /// Opt-in global user AI memories (redacted in `Debug`).
    pub global_memories: Vec<String>,
    /// Optional deterministic driver-switch handoff block (redacted in `Debug`).
    pub handoff_context: Option<String>,
    /// Maximum model/tool rounds (`0` uses [`DEFAULT_MAX_STEPS`], clamped to [`HARD_MAX_STEPS`]).
    pub max_steps: u32,
}

redacted_debug!(DriverRunRequest {
    run_id, thread_id, project_id, base_commit, policy, interaction_mode, is_automation, provider,
    model, temperature, reasoning_effort, max_steps ;
    worktree_root, data_dir, provider_config, user_prompt, attachments, history, global_memories,
    handoff_context
});

/// Terminal summary produced when a driver run finishes, fails, or is cancelled.
#[derive(Clone, PartialEq, Eq)]
pub struct DriverRunOutcome {
    /// Final run lifecycle status.
    pub status: RunStatus,
    /// Final assistant response text from the completing turn (redacted in `Debug`).
    pub final_text: String,
    /// Total model inference steps executed.
    pub steps_executed: u32,
    /// Cumulative input tokens reported across all steps.
    pub input_tokens: u64,
    /// Cumulative output tokens reported across all steps.
    pub output_tokens: u64,
    /// Optional sanitized error message when `status == RunStatus::Failed` (redacted in `Debug`).
    pub error_message: Option<String>,
}

redacted_debug!(DriverRunOutcome {
    status, steps_executed, input_tokens, output_tokens ; final_text, error_message
});
