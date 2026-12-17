//! Layered instruction composition, bounded project memory persistence, and deterministic
//! mid-thread driver handoff context generation.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::model::DriverKind;
use crate::policy::PathConfine;
use crate::workspace::diff::DiffSummary;
use crate::{AgentError, truncate_utf8_bytes, validate_safe_segment};

/// Maximum total byte budget across all composed instruction layers (48 KiB).
pub const MAX_TOTAL_INSTRUCTIONS_BYTES: usize = 48 * 1024;

/// Maximum persisted size of `<data_dir>/agents/projects/<project_id>/MEMORY.md` (16 KiB).
pub const MAX_PROJECT_MEMORY_BYTES: usize = 16 * 1024;

/// Maximum size of a generated driver handoff prompt (16 KiB).
pub const MAX_HANDOFF_CONTEXT_BYTES: usize = 16 * 1024;

/// Repo-relative instruction files read in order.
const REPO_INSTRUCTION_FILES: &[&str] = &["AGENTS.md", "CLAUDE.md", ".flash/instructions.md"];

/// Identifies which layered instruction sources contributed to [`ComposedInstructions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstructionLayer {
    /// Caller-provided global AI memories.
    GlobalMemories,
    /// `<data_dir>/agents/MEMORY.md`.
    AgentsGlobalMemory,
    /// Repository instruction files (`AGENTS.md`, `CLAUDE.md`, `.flash/instructions.md`).
    RepoInstructions,
    /// `<data_dir>/agents/projects/<project_id>/MEMORY.md`.
    ProjectMemory,
}

/// Result of composing all active instruction layers under the 48 KiB budget.
#[derive(Clone, PartialEq, Eq)]
pub struct ComposedInstructions {
    /// Final concatenated instruction prompt (redacted in `Debug`).
    pub text: String,
    /// Exact UTF-8 byte length of `text`.
    pub total_bytes: usize,
    /// True when one or more layers had to be truncated to stay within 48 KiB.
    pub truncated: bool,
    /// Ordered list of layers that contributed non-empty content.
    pub layers_included: Vec<InstructionLayer>,
}

redacted_debug!(ComposedInstructions {
    total_bytes, truncated, layers_included ; text
});

/// Composes layered instructions in deterministic precedence order, capped at 48 KiB:
///
/// 1. Optional global memories (`global_memories`)
/// 2. `<data_dir>/agents/MEMORY.md`
/// 3. Repo `AGENTS.md`, `CLAUDE.md`, `.flash/instructions.md`
/// 4. `<data_dir>/agents/projects/<project_id>/MEMORY.md`
pub fn compose_instructions(
    data_dir: &Path,
    project_id: &str,
    repo_root: &Path,
    global_memories: &[String],
) -> Result<ComposedInstructions, AgentError> {
    validate_safe_segment("project_id", project_id)?;

    let mut sections: Vec<(InstructionLayer, String)> = Vec::new();

    // Layer 1: Optional global memories.
    let non_empty_global: Vec<&str> = global_memories
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if !non_empty_global.is_empty() {
        let mut block = String::from("## Global Memories\n");
        for item in non_empty_global {
            let _ = writeln!(block, "- {item}");
        }
        sections.push((InstructionLayer::GlobalMemories, block));
    }

    let data_confine = data_dir
        .is_dir()
        .then(|| PathConfine::new(data_dir))
        .transpose()?;
    let repo_confine = repo_root
        .is_dir()
        .then(|| PathConfine::new(repo_root))
        .transpose()?;

    // Layer 2: `<data_dir>/agents/MEMORY.md`.
    if let Some(confine) = data_confine.as_ref()
        && let Some(body) = read_confined_optional_markdown(
            confine,
            Path::new("agents/MEMORY.md"),
            MAX_TOTAL_INSTRUCTIONS_BYTES,
        )?
    {
        sections.push((
            InstructionLayer::AgentsGlobalMemory,
            format!("## Agents Memory\n{body}\n"),
        ));
    }

    // Layer 3: Repository instruction files.
    let mut repo_combined = String::new();
    if let Some(confine) = repo_confine.as_ref() {
        for rel in REPO_INSTRUCTION_FILES {
            if let Some(body) = read_confined_optional_markdown(
                confine,
                Path::new(rel),
                MAX_TOTAL_INSTRUCTIONS_BYTES,
            )? {
                if !repo_combined.is_empty() {
                    repo_combined.push('\n');
                }
                let _ = writeln!(repo_combined, "### {rel}\n{body}");
            }
        }
    }
    if !repo_combined.is_empty() {
        sections.push((
            InstructionLayer::RepoInstructions,
            format!("## Repository Instructions\n{repo_combined}"),
        ));
    }

    // Layer 4: `<data_dir>/agents/projects/<project_id>/MEMORY.md`.
    let project_rel = PathBuf::from("agents")
        .join("projects")
        .join(project_id)
        .join("MEMORY.md");
    if let Some(confine) = data_confine.as_ref()
        && let Some(body) =
            read_confined_optional_markdown(confine, &project_rel, MAX_PROJECT_MEMORY_BYTES)?
    {
        sections.push((
            InstructionLayer::ProjectMemory,
            format!("## Project Memory\n{body}\n"),
        ));
    }

    let mut out = String::new();
    let mut truncated = false;
    let mut layers_included = Vec::new();

    for (layer, section) in sections {
        let separator = if out.is_empty() { "" } else { "\n" };
        let remaining = MAX_TOTAL_INSTRUCTIONS_BYTES.saturating_sub(out.len());
        if remaining <= separator.len() {
            truncated = true;
            break;
        }
        let budget = remaining - separator.len();
        let (chunk, was_cut) = truncate_utf8_bytes(&section, budget);
        if !chunk.is_empty() {
            out.push_str(separator);
            out.push_str(chunk);
            layers_included.push(layer);
        }
        if was_cut {
            truncated = true;
            break;
        }
    }

    let total_bytes = out.len();
    Ok(ComposedInstructions {
        text: out,
        total_bytes,
        truncated,
        layers_included,
    })
}

/// Returns the path to `<data_dir>/agents/projects/<project_id>/MEMORY.md`.
pub fn project_memory_file(data_dir: &Path, project_id: &str) -> Result<PathBuf, AgentError> {
    validate_safe_segment("project_id", project_id)?;
    Ok(data_dir
        .join("agents")
        .join("projects")
        .join(project_id)
        .join("MEMORY.md"))
}

/// Appends one memory note to `<data_dir>/agents/projects/<project_id>/MEMORY.md`, keeping
/// the file strictly bounded at `<= 16 KiB` by trimming oldest lines when needed.
///
/// Returns the resulting file size in bytes.
pub fn append_project_memory(
    data_dir: &Path,
    project_id: &str,
    entry: &str,
) -> Result<usize, AgentError> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return Err(AgentError::InvalidInput(
            "project memory entry cannot be empty".to_owned(),
        ));
    }

    let formatted = format!("- {trimmed}\n");
    if formatted.len() > MAX_PROJECT_MEMORY_BYTES {
        return Err(AgentError::SizeLimitExceeded {
            what: "project memory entry",
            limit_bytes: MAX_PROJECT_MEMORY_BYTES,
        });
    }

    let path = project_memory_file(data_dir, project_id)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| AgentError::Io {
            context: "creating project memory directory",
            source,
        })?;
    }

    let data_confine = PathConfine::new(data_dir)?;
    let resolved_write = data_confine.resolve_write(&path)?;
    let existing =
        read_bounded_utf8_file(&resolved_write, MAX_PROJECT_MEMORY_BYTES.saturating_mul(2))?
            .unwrap_or_default();

    let mut combined = String::with_capacity(existing.len().saturating_add(formatted.len()) + 1);
    combined.push_str(&existing);
    if !combined.is_empty() && !combined.ends_with('\n') {
        combined.push('\n');
    }
    combined.push_str(&formatted);

    let bounded = trim_oldest_lines_to_cap(&combined, MAX_PROJECT_MEMORY_BYTES);
    std::fs::write(&resolved_write, bounded.as_bytes()).map_err(|source| AgentError::Io {
        context: "writing project memory",
        source,
    })?;

    Ok(bounded.len())
}

/// One prior conversation turn summarized in a mid-thread driver handoff.
#[derive(Clone, PartialEq, Eq)]
pub struct HandoffTurn {
    /// Turn role (for example `"user"` or `"assistant"`).
    pub role: String,
    /// Turn message text (redacted in `Debug`).
    pub content: String,
}

redacted_debug!(HandoffTurn { role ; content });

/// Inputs used to construct a compact, deterministic handoff prompt when switching drivers
/// or models mid-thread.
pub struct HandoffContextInput<'a> {
    /// Thread title.
    pub thread_title: &'a str,
    /// Previous execution driver.
    pub from_driver: DriverKind,
    /// Target execution driver taking over the thread.
    pub to_driver: DriverKind,
    /// Target model identifier (empty for default).
    pub to_model: &'a str,
    /// Active git branch name, if any.
    pub branch_name: Option<&'a str>,
    /// Current workspace diff summary, if available.
    pub diff_summary: Option<&'a DiffSummary>,
    /// Recent conversation turns (ordered oldest to newest).
    pub recent_turns: &'a [HandoffTurn],
    /// Optional explicit note or pending instruction for the new driver.
    pub pending_note: Option<&'a str>,
}

/// Builds a deterministic, bounded (`<= 16 KiB`) Markdown handoff context enabling seamless
/// mid-thread driver/model switching without leaking unrelated workspace state.
#[must_use]
pub fn build_driver_handoff_context(input: &HandoffContextInput<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Thread Driver Handoff");
    let _ = writeln!(
        out,
        "- Transition: `{}` -> `{}`{}",
        input.from_driver.as_str(),
        input.to_driver.as_str(),
        if input.to_model.trim().is_empty() {
            String::new()
        } else {
            format!(" (model: `{}`)", input.to_model.trim())
        }
    );
    if !input.thread_title.trim().is_empty() {
        let _ = writeln!(out, "- Thread: {}", input.thread_title.trim());
    }
    if let Some(branch) = input.branch_name.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = writeln!(out, "- Branch: `{branch}`");
    }

    if let Some(diff) = input.diff_summary {
        let _ = writeln!(
            out,
            "\n## Workspace Diff ({} file{}, +{} / -{})",
            diff.files.len(),
            if diff.files.len() == 1 { "" } else { "s" },
            diff.total_insertions,
            diff.total_deletions
        );
        for file in diff.files.iter().take(40) {
            let _ = writeln!(
                out,
                "- `{}` (+{} / -{})",
                file.path, file.insertions, file.deletions
            );
        }
        if diff.files.len() > 40 {
            let _ = writeln!(out, "- ... and {} more files", diff.files.len() - 40);
        }
    }

    if let Some(note) = input.pending_note.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = writeln!(out, "\n## Current Objective\n{note}");
    }

    if !input.recent_turns.is_empty() {
        let _ = writeln!(out, "\n## Recent Conversation Context");
        // Keep the most recent turns (up to 12) with per-turn cap so the handoff stays compact.
        let start = input.recent_turns.len().saturating_sub(12);
        for turn in &input.recent_turns[start..] {
            let role = turn.role.trim();
            let (snippet, cut) = truncate_utf8_bytes(turn.content.trim(), 1024);
            let suffix = if cut { "..." } else { "" };
            let _ = writeln!(out, "- **{role}**: {snippet}{suffix}");
        }
    }

    let (bounded, _) = truncate_utf8_bytes(&out, MAX_HANDOFF_CONTEXT_BYTES);
    bounded.to_owned()
}

fn read_confined_optional_markdown(
    confine: &PathConfine,
    rel_path: &Path,
    max_bytes: usize,
) -> Result<Option<String>, AgentError> {
    let resolved = match confine.resolve_read(rel_path) {
        Ok(path) => path,
        Err(AgentError::PathViolation { .. }) => return Ok(None),
        Err(AgentError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    let Some(text) = read_bounded_utf8_file(&resolved, max_bytes.saturating_add(1))? else {
        return Ok(None);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

fn read_bounded_utf8_file(path: &Path, max_bytes: usize) -> Result<Option<String>, AgentError> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(AgentError::Io {
                context: "inspecting instruction markdown",
                source,
            });
        }
    };
    if !meta.is_file() {
        return Ok(None);
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(AgentError::Io {
                context: "opening instruction markdown",
                source,
            });
        }
    };
    let mut buf = Vec::new();
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|source| AgentError::Io {
            context: "reading instruction markdown",
            source,
        })?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn trim_oldest_lines_to_cap(text: &str, cap_bytes: usize) -> String {
    if text.len() <= cap_bytes {
        return text.to_owned();
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut kept_bytes = 0usize;
    let mut start_idx = lines.len();
    for (idx, line) in lines.iter().enumerate().rev() {
        if kept_bytes.saturating_add(line.len()) > cap_bytes {
            break;
        }
        kept_bytes += line.len();
        start_idx = idx;
    }
    lines[start_idx..].concat()
}
