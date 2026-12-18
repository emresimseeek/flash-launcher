//! Extended Flash Sparks domain types for interaction modes, reasoning effort, environment
//! targeting, subagent orchestration, secret delivery, PR watching, and project MCP scoping.

use std::fmt;
use std::str::FromStr;

use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::AgentError;

/// Maximum number of attachments permitted on a single user turn.
pub const MAX_ATTACHMENTS_PER_TURN: usize = 6;
/// Maximum decoded byte size for a single image attachment (8 MiB).
pub const MAX_IMAGE_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;
/// Maximum decoded byte size for a single text/document attachment (256 KiB).
pub const MAX_TEXT_ATTACHMENT_BYTES: usize = 256 * 1024;
/// Maximum number of inline diff comments attached to a single user turn.
pub const MAX_DIFF_COMMENTS_PER_TURN: usize = 32;
/// Maximum combined UTF-8 byte size for formatted inline diff comments (32 KiB).
pub const MAX_DIFF_COMMENTS_BYTES: usize = 32 * 1024;
/// Maximum UTF-8 byte size for one rendered HTML/SVG/Markdown artifact preview (512 KiB).
pub const MAX_ARTIFACT_HTML_BYTES: usize = 512 * 1024;
/// Maximum number of artifact previews retained in memory per thread.
pub const MAX_ARTIFACTS_PER_THREAD: usize = 32;
/// Maximum failed check names retained in [`PrStatusSnapshot`].
pub const MAX_PR_FAILED_CHECKS: usize = 16;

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
    /// GitHub mergeability state (`"MERGEABLE"`, `"CONFLICTING"`, `"UNKNOWN"`, or `""`).
    #[serde(default)]
    pub mergeable: String,
    /// Bounded list of failing check names (up to [`MAX_PR_FAILED_CHECKS`]).
    #[serde(default)]
    pub failed_checks: Vec<String>,
    /// Total review and PR comment count reported by `gh pr view`.
    #[serde(default)]
    pub review_comment_count: u32,
    /// Last poll timestamp (Unix ms).
    pub updated_at_ms: i64,
}

redacted_debug!(PrStatusSnapshot {
    state, checks_state, review_decision, checks_passed, checks_pending, checks_failed,
    mergeable, failed_checks, review_comment_count, updated_at_ms ; url, head_sha
});

/// Multimodal image or text attachment supplied on a single user turn.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAttachment {
    /// Stable attachment identifier.
    pub id: String,
    /// Display filename (sanitized before temp-file materialization; redacted in `Debug`).
    pub name: String,
    /// Allowlisted MIME type (e.g. `image/png`, `text/plain`, `text/markdown`, `application/json`).
    pub mime_type: String,
    /// Standard base64-encoded payload without a `data:` prefix (redacted in `Debug`).
    pub data_base64: String,
}

redacted_debug!(AgentAttachment { id, mime_type ; name, data_base64 });

impl AgentAttachment {
    /// Returns `true` when this attachment carries a supported image MIME type.
    #[must_use]
    pub fn is_image(&self) -> bool {
        matches!(
            self.mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        )
    }

    /// Returns `true` when this attachment carries a supported text MIME type.
    #[must_use]
    pub fn is_text(&self) -> bool {
        matches!(
            self.mime_type.as_str(),
            "text/plain" | "text/markdown" | "application/json"
        )
    }

    /// Returns the hard decoded byte cap for this attachment's MIME type.
    #[must_use]
    pub fn max_bytes(&self) -> Option<usize> {
        if self.is_image() {
            Some(MAX_IMAGE_ATTACHMENT_BYTES)
        } else if self.is_text() {
            Some(MAX_TEXT_ATTACHMENT_BYTES)
        } else {
            None
        }
    }

    /// Validates identifier, MIME allowlist, display name, and base64 payload bounds.
    pub fn validate(&self) -> Result<usize, AgentError> {
        crate::validate_safe_segment("attachment_id", &self.id)?;
        let cap = self.max_bytes().ok_or_else(|| {
            AgentError::InvalidInput("unsupported attachment mime_type".to_owned())
        })?;
        if self.name.chars().any(char::is_control) || self.name.len() > 256 {
            return Err(AgentError::InvalidInput(
                "invalid attachment name".to_owned(),
            ));
        }
        let bytes = decode_standard_base64_bounded(&self.data_base64, cap)?;
        if bytes.is_empty() {
            return Err(AgentError::InvalidInput(
                "attachment payload must not be empty".to_owned(),
            ));
        }
        Ok(bytes.len())
    }

    /// Decodes the base64 attachment payload while enforcing MIME size limits before allocating.
    pub fn decoded_bytes(&self) -> Result<Vec<u8>, AgentError> {
        let cap = self.max_bytes().ok_or_else(|| {
            AgentError::InvalidInput("unsupported attachment mime_type".to_owned())
        })?;
        let bytes = decode_standard_base64_bounded(&self.data_base64, cap)?;
        if bytes.is_empty() {
            return Err(AgentError::InvalidInput(
                "attachment payload must not be empty".to_owned(),
            ));
        }
        Ok(bytes)
    }

    /// Returns a safe single-segment ASCII filename suitable for ephemeral temp-dir materialization.
    #[must_use]
    pub fn sanitized_filename(&self) -> String {
        let stem_raw = self
            .name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("attachment")
            .trim();
        let cleaned: String = stem_raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            .take(64)
            .collect();
        let ext = match self.mime_type.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "text/markdown" => "md",
            "application/json" => "json",
            _ => "txt",
        };
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." || cleaned.starts_with('.') {
            format!("{}.{ext}", self.id)
        } else if cleaned.contains('.') {
            cleaned
        } else {
            format!("{cleaned}.{ext}")
        }
    }
}

/// Validates count, MIME allowlist, names, and payload caps across one turn's attachments.
pub fn validate_attachments(attachments: &[AgentAttachment]) -> Result<(), AgentError> {
    if attachments.len() > MAX_ATTACHMENTS_PER_TURN {
        return Err(AgentError::InvalidInput(format!(
            "at most {MAX_ATTACHMENTS_PER_TURN} attachments are allowed per turn"
        )));
    }
    for att in attachments {
        let _ = att.validate()?;
    }
    Ok(())
}

/// Formats text attachments into a bounded Markdown context block appended to a prompt.
#[must_use]
pub fn format_text_attachments_block(attachments: &[AgentAttachment]) -> String {
    let mut out = String::new();
    for att in attachments {
        if !att.is_text() {
            continue;
        }
        let Ok(bytes) = att.decoded_bytes() else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let safe_name = att.sanitized_filename();
        let _ = std::fmt::Write::write_fmt(
            &mut out,
            format_args!(
                "\n\n--- Attachment: {safe_name} ({}) ---\n{text}\n",
                att.mime_type
            ),
        );
    }
    out
}

/// One inline review comment attached to a specific file and line range in a diff.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineDiffComment {
    /// Workspace-relative file path (redacted in `Debug`).
    pub path: String,
    /// Diff side (`"old"`, `"new"`, or `"both"`).
    #[serde(default = "default_diff_side")]
    pub side: String,
    /// 1-based start line number.
    pub line_start: u32,
    /// 1-based inclusive end line number.
    #[serde(default)]
    pub line_end: u32,
    /// Reviewer comment text (redacted in `Debug`).
    pub body: String,
}

redacted_debug!(InlineDiffComment { side, line_start, line_end ; path, body });

fn default_diff_side() -> String {
    "new".to_owned()
}

/// Validates and formats inline diff comments into a bounded Markdown prompt context block.
pub fn format_diff_comments_block(comments: &[InlineDiffComment]) -> Result<String, AgentError> {
    if comments.is_empty() {
        return Ok(String::new());
    }
    if comments.len() > MAX_DIFF_COMMENTS_PER_TURN {
        return Err(AgentError::InvalidInput(format!(
            "at most {MAX_DIFF_COMMENTS_PER_TURN} diff comments are allowed per turn"
        )));
    }
    let mut out = String::from("\n\n## Inline Diff Comments\n");
    for c in comments {
        let path = c.path.trim();
        let body = c.body.trim();
        if path.is_empty()
            || path.len() > 512
            || path
                .chars()
                .any(|ch| ch.is_control() || ch == '\n' || ch == '\r')
        {
            return Err(AgentError::InvalidInput(
                "invalid diff comment path".to_owned(),
            ));
        }
        if body.is_empty() {
            return Err(AgentError::InvalidInput(
                "diff comment body must not be empty".to_owned(),
            ));
        }
        let side = match c.side.as_str() {
            "old" | "new" | "both" => c.side.as_str(),
            _ => "new",
        };
        let end = c.line_end.max(c.line_start);
        let range = if end > c.line_start {
            format!("{}-{}", c.line_start, end)
        } else {
            format!("{}", c.line_start)
        };
        let _ = std::fmt::Write::write_fmt(
            &mut out,
            format_args!("- `{path}` ({side}:{range}): {body}\n"),
        );
        if out.len() > MAX_DIFF_COMMENTS_BYTES {
            return Err(AgentError::SizeLimitExceeded {
                what: "diff comments",
                limit_bytes: MAX_DIFF_COMMENTS_BYTES,
            });
        }
    }
    Ok(out)
}

/// Content kind for an inline `html_render` artifact preview card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    /// Self-contained sandboxed HTML document or fragment.
    #[default]
    Html,
    /// Inline SVG diagram or vector graphic.
    Svg,
    /// Markdown document rendered inside the preview tab.
    Markdown,
}

impl ArtifactKind {
    /// Stable snake-case wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Svg => "svg",
            Self::Markdown => "markdown",
        }
    }
}

impl FromStr for ArtifactKind {
    type Err = AgentError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "" | "html" => Ok(Self::Html),
            "svg" => Ok(Self::Svg),
            "markdown" | "md" => Ok(Self::Markdown),
            _ => Err(AgentError::InvalidInput(
                "unknown artifact kind (expected html, svg, or markdown)".to_owned(),
            )),
        }
    }
}

/// Sandboxed inline preview artifact generated by `html_render`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactPreviewRecord {
    /// Stable artifact identifier (`art_<hex>`).
    pub id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Owning run identifier (empty if emitted out-of-band).
    pub run_id: String,
    /// Short card headline (redacted in `Debug`).
    pub title: String,
    /// Artifact format (`html`, `svg`, or `markdown`).
    pub kind: ArtifactKind,
    /// Full HTML/SVG/Markdown body capped at [`MAX_ARTIFACT_HTML_BYTES`] (redacted in `Debug`).
    pub html: String,
    /// Creation timestamp (Unix ms).
    pub created_at_ms: i64,
}

redacted_debug!(ArtifactPreviewRecord {
    id, thread_id, run_id, kind, created_at_ms ; title, html
});

fn decode_standard_base64_bounded(input: &str, max_bytes: usize) -> Result<Vec<u8>, AgentError> {
    let mut clean: Vec<u8> =
        Vec::with_capacity(input.len().min(max_bytes.saturating_mul(4) / 3 + 4));
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        clean.push(b);
        let max_encoded = max_bytes.div_ceil(3).saturating_mul(4);
        if clean.len() > max_encoded {
            return Err(AgentError::SizeLimitExceeded {
                what: "attachment payload",
                limit_bytes: max_bytes,
            });
        }
    }
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return Err(AgentError::InvalidInput(
            "invalid base64 attachment length".to_owned(),
        ));
    }
    let val = |ch: u8| -> Result<u8, AgentError> {
        match ch {
            b'A'..=b'Z' => Ok(ch - b'A'),
            b'a'..=b'z' => Ok(ch - b'a' + 26),
            b'0'..=b'9' => Ok(ch - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(AgentError::InvalidInput(
                "invalid base64 attachment character".to_owned(),
            )),
        }
    };
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let last_chunk_idx = (clean.len() / 4) - 1;
    for (idx, chunk) in clean.as_chunks::<4>().0.iter().enumerate() {
        let p0 = val(chunk[0])?;
        let p1 = val(chunk[1])?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 || pad3) && idx != last_chunk_idx {
            return Err(AgentError::InvalidInput(
                "invalid base64 padding position".to_owned(),
            ));
        }
        if pad2 && !pad3 {
            return Err(AgentError::InvalidInput(
                "invalid base64 padding".to_owned(),
            ));
        }
        let p2 = if pad2 { 0 } else { val(chunk[2])? };
        let p3 = if pad3 { 0 } else { val(chunk[3])? };
        if pad2 && (p1 & 0x0f) != 0 {
            return Err(AgentError::InvalidInput(
                "non-canonical base64 trailing bits".to_owned(),
            ));
        }
        if !pad2 && pad3 && (p2 & 0x03) != 0 {
            return Err(AgentError::InvalidInput(
                "non-canonical base64 trailing bits".to_owned(),
            ));
        }
        out.push((p0 << 2) | (p1 >> 4));
        if !pad2 {
            out.push((p1 << 4) | (p2 >> 2));
        }
        if !pad3 {
            out.push((p2 << 6) | p3);
        }
        if out.len() > max_bytes {
            return Err(AgentError::SizeLimitExceeded {
                what: "attachment payload",
                limit_bytes: max_bytes,
            });
        }
    }
    Ok(out)
}

/// Returns [`DEFAULT_ENVIRONMENT_ID`] for serde `default` attributes.
#[must_use]
pub fn default_environment_id() -> String {
    DEFAULT_ENVIRONMENT_ID.to_owned()
}
