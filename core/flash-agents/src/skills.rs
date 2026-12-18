//! Agent skill discovery (`SKILL.md`), pure-Rust frontmatter parsing, compact index rendering,
//! and lazy bounded body loading.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flash_types::redacted_debug;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

use crate::policy::PathConfine;
use crate::{AgentError, truncate_utf8_bytes};

/// Maximum bytes read from a single `SKILL.md` file (frontmatter + body budget: 48 KiB).
const MAX_SKILL_FILE_READ_BYTES: usize = MAX_SKILL_BODY_BYTES + 16 * 1024;

/// Maximum number of skills included in the formatted system-prompt index.
pub const MAX_SKILLS_IN_INDEX: usize = 50;

/// Maximum total byte size of the formatted skills index (4 KiB).
pub const MAX_SKILLS_INDEX_BYTES: usize = 4 * 1024;

/// Maximum byte size returned when lazily loading a skill body (32 KiB).
pub const MAX_SKILL_BODY_BYTES: usize = 32 * 1024;

/// Precedence scope where a skill was discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    /// `<project_root>/.flash/skills/*/SKILL.md` (highest precedence).
    ProjectFlash,
    /// `<project_root>/.agents/skills/*/SKILL.md`.
    ProjectAgents,
    /// `<data_dir>/agents/skills/*/SKILL.md` (lowest precedence).
    UserGlobal,
}

/// Lightweight metadata discovered from a skill's `SKILL.md` without holding its full body.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSummary {
    /// Stable normalized identifier (directory name or frontmatter slug).
    pub id: String,
    /// Human-readable skill name.
    pub name: String,
    /// Concise summary describing when the skill applies (redacted in `Debug`).
    pub description: String,
    /// Optional trigger phrases or slash aliases.
    pub triggers: Vec<String>,
    /// Optional allowlisted tool names declared by the skill.
    pub allowed_tools: Vec<String>,
    /// Scope from which the skill was loaded.
    pub scope: SkillScope,
    /// Absolute path to the `SKILL.md` file (redacted in `Debug`).
    pub path: PathBuf,
}

redacted_debug!(SkillSummary {
    id, name, triggers, allowed_tools, scope ; description, path
});

/// Lazily loaded full Markdown document for one skill.
#[derive(Clone, PartialEq, Eq)]
pub struct SkillDocument {
    /// Skill metadata summary.
    pub summary: SkillSummary,
    /// Skill Markdown body with leading frontmatter stripped, capped at 32 KiB (redacted).
    pub body: String,
    /// True when the body was truncated to fit [`MAX_SKILL_BODY_BYTES`].
    pub truncated: bool,
}

redacted_debug!(SkillDocument { summary, truncated ; body });

#[derive(Default)]
struct Frontmatter {
    name: Option<String>,
    description: Option<String>,
    triggers: Vec<String>,
    allowed_tools: Vec<String>,
}

/// Discovers skills across project and user directories in precedence order:
///
/// 1. `<project_root>/.flash/skills/*/SKILL.md`
/// 2. `<project_root>/.agents/skills/*/SKILL.md`
/// 3. `<data_dir>/agents/skills/*/SKILL.md`
///
/// Higher-precedence scopes win when two skills share the same case-insensitive `id`.
pub fn discover_skills(
    project_root: &Path,
    data_dir: &Path,
) -> Result<Vec<SkillSummary>, AgentError> {
    let project_confine = project_root
        .is_dir()
        .then(|| PathConfine::new(project_root))
        .transpose()?;
    let data_confine = data_dir
        .is_dir()
        .then(|| PathConfine::new(data_dir))
        .transpose()?;

    let roots: [(SkillScope, Option<&PathConfine>, &Path); 3] = [
        (
            SkillScope::ProjectFlash,
            project_confine.as_ref(),
            Path::new(".flash/skills"),
        ),
        (
            SkillScope::ProjectAgents,
            project_confine.as_ref(),
            Path::new(".agents/skills"),
        ),
        (
            SkillScope::UserGlobal,
            data_confine.as_ref(),
            Path::new("agents/skills"),
        ),
    ];

    let mut by_key: BTreeMap<String, SkillSummary> = BTreeMap::new();

    for (scope, confine_opt, rel_root) in roots {
        let Some(confine) = confine_opt else {
            continue;
        };
        let Ok(root_dir) = confine.resolve_read(rel_root) else {
            continue;
        };
        if !root_dir.is_dir() {
            continue;
        }
        let entries = std::fs::read_dir(&root_dir).map_err(|source| AgentError::Io {
            context: "reading skills directory",
            source,
        })?;

        let mut dirs: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| AgentError::Io {
                context: "iterating skills directory",
                source,
            })?;
            let rel_dir = rel_root.join(entry.file_name());
            let Ok(resolved_dir) = confine.resolve_read(&rel_dir) else {
                continue;
            };
            if resolved_dir.is_dir() {
                dirs.push(rel_dir);
            }
        }
        dirs.sort();

        for dir in dirs {
            let candidate_file = dir.join("SKILL.md");
            let Ok(resolved_file) = confine.resolve_read(&candidate_file) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&resolved_file) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let dir_slug = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("skill")
                .to_owned();
            let raw = read_bounded_skill_file(&resolved_file)?;
            let summary = parse_skill_summary(&dir_slug, scope, resolved_file, &raw);
            let dedup_key = summary.id.to_ascii_lowercase();
            by_key.entry(dedup_key).or_insert(summary);
        }
    }

    let mut result: Vec<SkillSummary> = by_key.into_values().collect();
    result.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(result)
}

/// Formats a compact Markdown skills index capped at `<= 50` entries and `<= 4 KiB`.
#[must_use]
pub fn format_skills_index(skills: &[SkillSummary]) -> String {
    if skills.is_empty() {
        return String::new();
    }

    let mut out = String::from("## Available Skills\n");
    for skill in skills.iter().take(MAX_SKILLS_IN_INDEX) {
        let mut line = String::new();
        let _ = write!(line, "- **{}** (`{}`)", skill.name, skill.id);
        if !skill.description.is_empty() {
            let (desc, cut) = truncate_utf8_bytes(&skill.description, 160);
            let _ = write!(line, ": {desc}{}", if cut { "..." } else { "" });
        }
        if !skill.triggers.is_empty() {
            let _ = write!(line, " [triggers: {}]", skill.triggers.join(", "));
        }
        line.push('\n');

        if out.len().saturating_add(line.len()) > MAX_SKILLS_INDEX_BYTES {
            break;
        }
        out.push_str(&line);
    }

    out
}

/// Lazily reads and returns the Markdown body of `summary`, stripping frontmatter and capping
/// at [`MAX_SKILL_BODY_BYTES`] (32 KiB).
pub fn load_skill_body(summary: &SkillSummary) -> Result<SkillDocument, AgentError> {
    let link_meta = std::fs::symlink_metadata(&summary.path).map_err(|source| AgentError::Io {
        context: "inspecting skill body",
        source,
    })?;
    if link_meta.file_type().is_symlink() {
        return Err(AgentError::PathViolation {
            reason: "skill path must not be an uncanonicalized symlink".to_owned(),
        });
    }
    if !link_meta.is_file() {
        return Err(AgentError::InvalidInput(
            "skill path is not a regular file".to_owned(),
        ));
    }
    let raw = read_bounded_skill_file(&summary.path)?;
    let (_, body_slice) = split_frontmatter(&raw);
    let trimmed = body_slice.trim();
    let (bounded, truncated) = truncate_utf8_bytes(trimmed, MAX_SKILL_BODY_BYTES);
    Ok(SkillDocument {
        summary: summary.clone(),
        body: bounded.to_owned(),
        truncated,
    })
}

fn read_bounded_skill_file(path: &Path) -> Result<String, AgentError> {
    let file = std::fs::File::open(path).map_err(|source| AgentError::Io {
        context: "opening SKILL.md",
        source,
    })?;
    let mut buf = Vec::new();
    let limit = u64::try_from(MAX_SKILL_FILE_READ_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|source| AgentError::Io {
            context: "reading SKILL.md",
            source,
        })?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn parse_skill_summary(
    dir_slug: &str,
    scope: SkillScope,
    path: PathBuf,
    raw: &str,
) -> SkillSummary {
    let (fm_block, body) = split_frontmatter(raw);
    let fm = fm_block.map_or_default(parse_frontmatter);

    let (heading, first_para) = extract_markdown_fallback(body);

    let name = fm
        .name
        .filter(|s| !s.is_empty())
        .or(heading)
        .unwrap_or_else(|| dir_slug.to_owned());

    let description = fm
        .description
        .filter(|s| !s.is_empty())
        .or(first_para)
        .unwrap_or_default();

    SkillSummary {
        id: dir_slug.to_owned(),
        name,
        description,
        triggers: fm.triggers,
        allowed_tools: fm.allowed_tools,
        scope,
        path,
    }
}

/// Splits an optional leading `--- ... ---` frontmatter block from the Markdown body.
fn split_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let rest = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Some(after_open) = rest
        .strip_prefix("---\n")
        .or_else(|| rest.strip_prefix("---\r\n"))
    else {
        return (None, rest);
    };

    let mut offset = 0usize;
    for line in after_open.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']).trim();
        if trimmed == "---" {
            let fm = &after_open[..offset];
            let body = &after_open[offset + line.len()..];
            return (Some(fm), body);
        }
        offset += line.len();
    }

    (None, rest)
}

/// Pure-Rust parser for flat `key: value` and list frontmatter fields without a YAML crate.
fn parse_frontmatter(block: &str) -> Frontmatter {
    let mut fm = Frontmatter::default();
    let mut active_list: Option<&'static str> = None;

    for raw_line in block.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if let Some(item) = trimmed.strip_prefix("- ") {
            let cleaned = unquote(item.trim());
            if !cleaned.is_empty() {
                match active_list {
                    Some("triggers") => fm.triggers.push(cleaned),
                    Some("allowed_tools") => fm.allowed_tools.push(cleaned),
                    _ => {}
                }
            }
            continue;
        }

        active_list = None;
        let Some((key_raw, val_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();

        match key.as_str() {
            "name" => {
                let parsed = unquote(val);
                if !parsed.is_empty() {
                    fm.name = Some(parsed);
                }
            }
            "description" => {
                let parsed = unquote(val);
                if !parsed.is_empty() {
                    fm.description = Some(parsed);
                }
            }
            "triggers" => {
                if val.is_empty() {
                    active_list = Some("triggers");
                } else {
                    fm.triggers.extend(parse_inline_list(val));
                }
            }
            "allowed_tools" | "allowed-tools" => {
                if val.is_empty() {
                    active_list = Some("allowed_tools");
                } else {
                    fm.allowed_tools.extend(parse_inline_list(val));
                }
            }
            _ => {}
        }
    }

    fm
}

fn parse_inline_list(raw: &str) -> Vec<String> {
    let inner = raw
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw);
    inner
        .split(',')
        .map(|item| unquote(item.trim()))
        .filter(|s| !s.is_empty())
        .collect()
}

fn unquote(raw: &str) -> String {
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        raw[1..raw.len() - 1].trim().to_owned()
    } else {
        raw.trim().to_owned()
    }
}

/// Uses `pulldown-cmark` to extract the first heading and first body paragraph as fallbacks
/// when frontmatter omits `name` or `description`.
fn extract_markdown_fallback(body: &str) -> (Option<String>, Option<String>) {
    let parser = Parser::new(body);
    let mut in_heading = false;
    let mut in_paragraph = false;
    let mut heading = String::new();
    let mut paragraph = String::new();
    let mut got_heading = false;
    let mut got_paragraph = false;

    for event in parser {
        match event {
            Event::Start(Tag::Heading { .. }) if !got_heading => {
                in_heading = true;
            }
            Event::End(TagEnd::Heading(_)) if in_heading => {
                in_heading = false;
                if !heading.trim().is_empty() {
                    got_heading = true;
                }
            }
            Event::Start(Tag::Paragraph) if !got_paragraph => {
                in_paragraph = true;
            }
            Event::End(TagEnd::Paragraph) if in_paragraph => {
                in_paragraph = false;
                if !paragraph.trim().is_empty() {
                    got_paragraph = true;
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if in_heading {
                    heading.push_str(&text);
                } else if in_paragraph {
                    paragraph.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak if in_paragraph => {
                paragraph.push(' ');
            }
            _ => {}
        }
        if got_heading && got_paragraph {
            break;
        }
    }

    let heading_opt = got_heading.then(|| collapse_whitespace(&heading));
    let para_opt = got_paragraph.then(|| {
        let collapsed = collapse_whitespace(&paragraph);
        let (short, _) = truncate_utf8_bytes(&collapsed, 200);
        short.to_owned()
    });
    (heading_opt, para_opt)
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}
