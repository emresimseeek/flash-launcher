//! Release notes loader for the `whats_new` command, matching macOS `WhatsNew.swift`.
//! Reads packaged `WhatsNew.md` first, then falls back to `CHANGELOG.md` (runtime or embedded).

use std::path::{Path, PathBuf};

use flash_pages::markdown::compile_markdown;
use flash_pages::model::Document;

/// Exact placeholder shared with macOS when a build has no changelog section.
pub const PLACEHOLDER: &str = "No release notes for this build.";

/// Embedded repository changelog used when no packaged `WhatsNew.md` or `CHANGELOG.md` exists.
const EMBEDDED_CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// Extracts the `## <version> ...` section from a `CHANGELOG.md` string.
pub fn extract_version_section(changelog: &str, version: &str) -> Option<String> {
    let prefix = format!("## {version} ");
    let mut lines = Vec::new();
    let mut inside = false;
    for line in changelog.lines() {
        if line.starts_with("## ") {
            if inside {
                break;
            }
            if line.starts_with(&prefix) {
                inside = true;
            }
        }
        if inside {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

/// Extracts the newest `## <version> ...` section from a `CHANGELOG.md` string.
pub fn extract_latest_section(changelog: &str) -> Option<String> {
    let mut lines = Vec::new();
    let mut inside = false;
    for line in changelog.lines() {
        if line.starts_with("## ") {
            if inside {
                break;
            }
            inside = true;
        }
        if inside {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

/// Compacts raw GitHub PR and compare URLs into short Markdown links so lines wrap cleanly.
pub fn compact_github_links(text: &str) -> String {
    text.split_whitespace()
        .map(compact_token)
        .collect::<Vec<_>>()
        .join(" ")
}

fn compact_token(token: &str) -> String {
    let Some(rest) = token.strip_prefix("https://github.com/") else {
        return token.to_owned();
    };
    let parts: Vec<&str> = rest.splitn(4, '/').collect();
    if parts.len() < 4 {
        return token.to_owned();
    }
    match parts[2] {
        "pull" => {
            let num = parts[3].trim_end_matches(|c: char| !c.is_ascii_digit());
            if !num.is_empty() {
                let suffix = &parts[3][num.len()..];
                let url = &token[..token.len() - suffix.len()];
                return format!("[#{num}]({url}){suffix}");
            }
        }
        "compare" => {
            let label = parts[3].trim_end_matches([')', ',', '.']);
            if !label.is_empty() {
                let suffix = &parts[3][label.len()..];
                let url = &token[..token.len() - suffix.len()];
                return format!("[{label}]({url}){suffix}");
            }
        }
        _ => {}
    }
    token.to_owned()
}

fn format_notes_markdown(raw: &str) -> String {
    raw.lines()
        .map(compact_github_links)
        .collect::<Vec<_>>()
        .join("\n")
}

fn candidate_paths(exe_path: &Path) -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    let Some(dir) = exe_path.parent() else {
        return out;
    };
    // Tuple element is true when the file is already a single-version WhatsNew.md.
    out.push((dir.join("WhatsNew.md"), true));
    if let Some(parent) = dir.parent() {
        out.push((parent.join("share").join("flash").join("WhatsNew.md"), true));
        out.push((
            parent.join("share").join("flash").join("CHANGELOG.md"),
            false,
        ));
    }
    out
}

/// Loads release notes for the current build, matching macOS's `WhatsNew.md` / `CHANGELOG.md` source.
pub fn load_release_notes() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let canonical = std::fs::canonicalize(&exe).unwrap_or(exe);
        for (path, is_single) in candidate_paths(&canonical) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if is_single {
                return format_notes_markdown(trimmed);
            }
            if let Some(section) = extract_version_section(trimmed, env!("CARGO_PKG_VERSION"))
                .or_else(|| extract_latest_section(trimmed))
            {
                return format_notes_markdown(&section);
            }
        }
    }
    extract_version_section(EMBEDDED_CHANGELOG, env!("CARGO_PKG_VERSION"))
        .or_else(|| extract_latest_section(EMBEDDED_CHANGELOG))
        .map(|s| format_notes_markdown(&s))
        .unwrap_or_else(|| PLACEHOLDER.to_owned())
}

/// Compiles the release notes into a `flash_pages` document for the launcher `PageView`.
pub fn load_document() -> Document {
    let notes = load_release_notes();
    compile_markdown(&notes, Some("What's New in Flash"), &[], false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_matching_and_latest_changelog_sections() {
        let sample = "# Changelog\n\n## 0.4.0 — 2026-12-20\n\n- New thing\n\n## 0.3.3 — 2026-12-16\n\n- Older\n";
        assert_eq!(
            extract_version_section(sample, "0.4.0").as_deref(),
            Some("## 0.4.0 — 2026-12-20\n\n- New thing\n")
        );
        assert_eq!(extract_version_section(sample, "0.1.0"), None);
        assert_eq!(
            extract_latest_section(sample).as_deref(),
            Some("## 0.4.0 — 2026-12-20\n\n- New thing\n")
        );
    }

    #[test]
    fn compacts_github_pr_and_compare_urls() {
        let raw = "See https://github.com/org/repo/pull/42, and https://github.com/org/repo/compare/v0.3.0...v0.4.0.";
        assert_eq!(
            compact_github_links(raw),
            "See [#42](https://github.com/org/repo/pull/42), and [v0.3.0...v0.4.0](https://github.com/org/repo/compare/v0.3.0...v0.4.0)."
        );
    }
}
