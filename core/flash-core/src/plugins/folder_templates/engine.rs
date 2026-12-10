//! Safe project folder template loader, dry-run planner, and non-overwriting scaffolder.

use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::error::Error;

/// Custom templates JSON file name stored inside Flash's `data_dir`.
pub const CUSTOM_TEMPLATES_FILE: &str = "folder_templates.json";

/// One starter file inside a project template.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TemplateFile {
    /// Relative file path inside the new project directory.
    pub path: String,
    /// Starter file contents supporting `{name}` and `{date}` placeholders.
    pub content: String,
}

/// One project folder template definition.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FolderTemplate {
    /// Stable template identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Short description.
    pub description: String,
    /// Relative subdirectories to create.
    pub folders: Vec<String>,
    /// Starter files to create.
    #[serde(default)]
    pub files: Vec<TemplateFile>,
}

/// Dry-run plan for scaffolding a project directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldPlan {
    /// Template name.
    pub template_name: String,
    /// Sanitized project folder name.
    pub project_name: String,
    /// Target directory that will be created (`<root>/<project_name>`).
    pub project_dir: PathBuf,
    /// Validated relative folders to create.
    pub folders: Vec<PathBuf>,
    /// Validated relative files and rendered contents.
    pub files: Vec<(PathBuf, String)>,
    /// True if `project_dir` already exists (scaffolding will refuse to overwrite).
    pub target_exists: bool,
}

/// Result of a completed scaffold operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldResult {
    /// Newly created project directory.
    pub project_dir: PathBuf,
    /// Number of folders created.
    pub folders_created: usize,
    /// Number of files created.
    pub files_created: usize,
}

/// Returns the 5 built-in project folder templates.
#[must_use]
pub fn builtin_templates() -> Vec<FolderTemplate> {
    vec![
        FolderTemplate {
            id: "client-project".to_owned(),
            name: "Client Project".to_owned(),
            description: "Brief, assets, deliverables, invoices, and starter README".to_owned(),
            folders: vec![
                "01-brief".to_owned(),
                "02-assets".to_owned(),
                "03-deliverables".to_owned(),
                "04-invoices".to_owned(),
            ],
            files: vec![
                TemplateFile {
                    path: "README.md".to_owned(),
                    content: "# {name}\n\nCreated: {date}\n\n## Scope\n- Client brief in `01-brief/`\n- Final deliverables in `03-deliverables/`\n".to_owned(),
                },
                TemplateFile {
                    path: ".gitignore".to_owned(),
                    content: ".DS_Store\nThumbs.db\n*.tmp\n".to_owned(),
                },
            ],
        },
        FolderTemplate {
            id: "design-sprint".to_owned(),
            name: "Design Sprint".to_owned(),
            description: "Research, wireframes, prototypes, and exported assets".to_owned(),
            folders: vec![
                "01-research".to_owned(),
                "02-wireframes".to_owned(),
                "03-prototypes".to_owned(),
                "04-exports".to_owned(),
            ],
            files: vec![TemplateFile {
                path: "README.md".to_owned(),
                content: "# {name} - Design Sprint\n\nDate: {date}\n".to_owned(),
            }],
        },
        FolderTemplate {
            id: "video-production".to_owned(),
            name: "Video Production".to_owned(),
            description: "Footage, audio, project edits, and final renders".to_owned(),
            folders: vec![
                "01-footage".to_owned(),
                "02-audio".to_owned(),
                "03-edits".to_owned(),
                "04-renders".to_owned(),
            ],
            files: vec![TemplateFile {
                path: "README.md".to_owned(),
                content: "# {name} - Video Production\n\nDate: {date}\n".to_owned(),
            }],
        },
        FolderTemplate {
            id: "research-paper".to_owned(),
            name: "Research Paper".to_owned(),
            description: "Literature, datasets, figures, and manuscript drafts".to_owned(),
            folders: vec![
                "01-literature".to_owned(),
                "02-data".to_owned(),
                "03-figures".to_owned(),
                "04-drafts".to_owned(),
            ],
            files: vec![TemplateFile {
                path: "README.md".to_owned(),
                content: "# {name}\n\nStarted: {date}\n".to_owned(),
            }],
        },
        FolderTemplate {
            id: "minimal-cli".to_owned(),
            name: "Minimal CLI".to_owned(),
            description: "Source, tests, docs, README, and .gitignore".to_owned(),
            folders: vec!["src".to_owned(), "tests".to_owned(), "docs".to_owned()],
            files: vec![
                TemplateFile {
                    path: "README.md".to_owned(),
                    content: "# {name}\n\nInitialized on {date}.\n".to_owned(),
                },
                TemplateFile {
                    path: ".gitignore".to_owned(),
                    content: "target/\nnode_modules/\n.DS_Store\n".to_owned(),
                },
            ],
        },
    ]
}

/// Loads built-in templates plus any valid custom templates from `<data_dir>/folder_templates.json`.
#[must_use]
pub fn load_all_templates(data_dir: &Path) -> Vec<FolderTemplate> {
    let mut out = builtin_templates();
    let custom_path = data_dir.join(CUSTOM_TEMPLATES_FILE);
    if let Ok(raw) = fs::read_to_string(custom_path)
        && let Ok(custom) = serde_json::from_str::<Vec<FolderTemplate>>(&raw)
    {
        for tpl in custom {
            if !tpl.id.trim().is_empty() && !tpl.name.trim().is_empty() {
                out.push(tpl);
            }
        }
    }
    out
}

/// Validates and sanitizes a user-provided project folder name.
pub fn sanitize_project_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("project name cannot be empty".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("NUL byte in project name is forbidden".to_owned());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err("path separators and '..' are forbidden in project name".to_owned());
    }
    if trimmed.contains(':') {
        return Err("colon is forbidden in project name".to_owned());
    }
    if trimmed == "." || trimmed.chars().any(char::is_control) {
        return Err("invalid characters in project name".to_owned());
    }
    Ok(trimmed.to_owned())
}

/// Strictly validates a relative template path against traversal, absolute roots, drive prefixes, and NUL bytes.
pub fn validate_relative_template_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() {
        return Err("empty template path".to_owned());
    }
    if raw.contains('\0') {
        return Err("NUL byte in template path".to_owned());
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err("absolute template path is forbidden".to_owned());
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("drive letter prefix is forbidden".to_owned());
    }
    if raw.contains(':') {
        return Err("colon in template path is forbidden".to_owned());
    }
    let mut clean = PathBuf::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("path traversal ('..') in template is forbidden".to_owned());
        }
        clean.push(seg);
    }
    if clean.as_os_str().is_empty() {
        return Err("template path resolves to empty".to_owned());
    }
    for c in clean.components() {
        if !matches!(c, Component::Normal(_)) {
            return Err("non-normal component in template path".to_owned());
        }
    }
    Ok(clean)
}

/// Builds a validated dry-run scaffold plan for `template` inside `target_root`.
pub fn plan_scaffold(
    template: &FolderTemplate,
    target_root: &Path,
    raw_project_name: &str,
    date_str: &str,
) -> Result<ScaffoldPlan, String> {
    let project_name = sanitize_project_name(raw_project_name)?;
    let project_dir = target_root.join(&project_name);

    let mut folders = Vec::with_capacity(template.folders.len());
    for raw_folder in &template.folders {
        let expanded = apply_placeholders(raw_folder, &project_name, date_str);
        folders.push(validate_relative_template_path(&expanded)?);
    }

    let mut files = Vec::with_capacity(template.files.len());
    for file in &template.files {
        let expanded_path = apply_placeholders(&file.path, &project_name, date_str);
        let rel = validate_relative_template_path(&expanded_path)?;
        let content = apply_placeholders(&file.content, &project_name, date_str);
        files.push((rel, content));
    }

    let target_exists = project_dir.exists();
    Ok(ScaffoldPlan {
        template_name: template.name.clone(),
        project_name,
        project_dir,
        folders,
        files,
        target_exists,
    })
}

/// Creates the planned project directory without ever overwriting an existing folder.
pub fn apply_scaffold(plan: &ScaffoldPlan) -> Result<ScaffoldResult, Error> {
    if plan.project_dir.exists() {
        return Err(Error::InvalidArgument {
            what: "target_exists",
        });
    }
    fs::create_dir_all(&plan.project_dir).map_err(|_| Error::InvalidArgument {
        what: "create_project_dir",
    })?;

    let mut folders_created = 0usize;
    for rel in &plan.folders {
        let safe = validate_relative_template_path(&rel.to_string_lossy()).map_err(|_| {
            Error::InvalidArgument {
                what: "unsafe_template_path",
            }
        })?;
        fs::create_dir_all(plan.project_dir.join(safe)).map_err(|_| Error::InvalidArgument {
            what: "create_subfolder",
        })?;
        folders_created += 1;
    }

    let mut files_created = 0usize;
    for (rel, content) in &plan.files {
        let safe = validate_relative_template_path(&rel.to_string_lossy()).map_err(|_| {
            Error::InvalidArgument {
                what: "unsafe_template_path",
            }
        })?;
        let dest = plan.project_dir.join(safe);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|_| Error::InvalidArgument {
                what: "create_file_parent",
            })?;
        }
        fs::write(&dest, content.as_bytes()).map_err(|_| Error::InvalidArgument {
            what: "write_template_file",
        })?;
        files_created += 1;
    }

    Ok(ScaffoldResult {
        project_dir: plan.project_dir.clone(),
        folders_created,
        files_created,
    })
}

/// Formats a plain-text dry-run preview for `Copy Structure Preview`.
#[must_use]
pub fn format_structure_preview(plan: &ScaffoldPlan) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Flash Project Scaffold Preview: {} ({})",
        plan.project_name, plan.template_name
    );
    let _ = writeln!(out, "Target: {}", plan.project_dir.display());
    if plan.target_exists {
        let _ = writeln!(
            out,
            "WARNING: Target folder already exists (will not overwrite)"
        );
    }
    for folder in &plan.folders {
        let _ = writeln!(out, "  [DIR]  {}/", folder.display());
    }
    for (file, _) in &plan.files {
        let _ = writeln!(out, "  [FILE] {}", file.display());
    }
    out
}

/// Default target root directory (`~/Projects` or `~/Desktop` fallback).
#[must_use]
pub fn default_target_root() -> PathBuf {
    #[cfg(target_os = "windows")]
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    #[cfg(not(target_os = "windows"))]
    let home = std::env::var_os("HOME").map(PathBuf::from);

    if let Some(h) = home {
        let projects = h.join("Projects");
        if projects.is_dir() {
            return projects;
        }
        return h.join("Desktop");
    }
    PathBuf::from(".")
}

/// Returns today's UTC date formatted as `YYYY-MM-DD`.
#[must_use]
pub fn today_utc_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}

fn apply_placeholders(raw: &str, name: &str, date: &str) -> String {
    raw.replace("{name}", name).replace("{date}", date)
}
