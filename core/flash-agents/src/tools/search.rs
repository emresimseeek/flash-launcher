//! Confined pure-Rust workspace file search (`search_files`) and literal text search (`grep`).

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::runtime::{ToolExecutionContext, ToolOutput};

const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", ".next", "dist", "build"];
const MAX_WALK_VISITED: usize = 20_000;
const MAX_GREP_FILE_BYTES: usize = 512 * 1024;
const DEFAULT_MAX_RESULTS: usize = 100;
const HARD_MAX_RESULTS: usize = 300;

/// Executes `search_files(query, path?, max_results?)`.
pub(crate) fn exec_search_files(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(query) = args.get("query").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `query`".to_owned());
    };
    if query.is_empty() {
        return ToolOutput::err("`query` must not be empty".to_owned());
    }
    let rel = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let max_results = args
        .get("max_results")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(DEFAULT_MAX_RESULTS)
        .clamp(1, HARD_MAX_RESULTS);

    let start_dir = match ctx.confine.resolve_read(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("cannot search path: {err}")),
    };
    if !start_dir.is_dir() {
        return ToolOutput::err("search root must be a directory".to_owned());
    }

    let query_lower = query.to_ascii_lowercase();
    let mut matches = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![start_dir];

    while let Some(dir) = stack.pop() {
        if ctx.stop.is_stopped() || matches.len() >= max_results || visited >= MAX_WALK_VISITED {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            visited += 1;
            if visited > MAX_WALK_VISITED || matches.len() >= max_results {
                break;
            }
            let Ok(meta) = std::fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !SKIP_DIRS.contains(&name) {
                    stack.push(child);
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            if let Ok(rel_path) = child.strip_prefix(ctx.confine.active_root()) {
                let display = rel_path.to_string_lossy().replace('\\', "/");
                if matches_query(&display.to_ascii_lowercase(), &query_lower) {
                    matches.push(display);
                }
            }
        }
    }

    matches.sort();
    if matches.is_empty() {
        ToolOutput::ok("No matching files found.".to_owned())
    } else {
        ToolOutput::ok(matches.join("\n"))
    }
}

/// Executes `grep(pattern, path?, case_sensitive?, max_matches?)`.
pub(crate) fn exec_grep(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(pattern) = args.get("pattern").and_then(Value::as_str) else {
        return ToolOutput::err("missing required string argument `pattern`".to_owned());
    };
    if pattern.is_empty() {
        return ToolOutput::err("`pattern` must not be empty".to_owned());
    }
    let rel = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let case_sensitive = args
        .get("case_sensitive")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let max_matches = args
        .get("max_matches")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(DEFAULT_MAX_RESULTS)
        .clamp(1, HARD_MAX_RESULTS);

    let start = match ctx.confine.resolve_read(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("cannot search path: {err}")),
    };

    let needle_lower = (!case_sensitive).then(|| pattern.to_ascii_lowercase());
    let mut hits: Vec<String> = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![start];

    while let Some(path) = stack.pop() {
        if ctx.stop.is_stopped() || hits.len() >= max_matches || visited >= MAX_WALK_VISITED {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let Ok(rd) = std::fs::read_dir(&path) else {
                continue;
            };
            let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            children.sort();
            for child in children.into_iter().rev() {
                visited += 1;
                if visited > MAX_WALK_VISITED {
                    break;
                }
                let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if child.is_dir() && SKIP_DIRS.contains(&name) {
                    continue;
                }
                stack.push(child);
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        grep_single_file(
            ctx.confine.active_root(),
            &path,
            pattern,
            needle_lower.as_deref(),
            max_matches,
            &mut hits,
        );
    }

    if hits.is_empty() {
        ToolOutput::ok("No matches found.".to_owned())
    } else {
        ToolOutput::ok(hits.join("\n"))
    }
}

fn grep_single_file(
    root: &Path,
    path: &Path,
    pattern: &str,
    needle_lower: Option<&str>,
    max_matches: usize,
    hits: &mut Vec<String>,
) {
    let Ok(file) = std::fs::File::open(path) else {
        return;
    };
    let mut buf = Vec::new();
    let limit = u64::try_from(MAX_GREP_FILE_BYTES).unwrap_or(u64::MAX);
    if file.take(limit).read_to_end(&mut buf).is_err() {
        return;
    }
    if buf[..buf.len().min(8192)].contains(&0) {
        return;
    }
    let rel_display = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let text = String::from_utf8_lossy(&buf);
    for (idx, line) in text.lines().enumerate() {
        if hits.len() >= max_matches {
            break;
        }
        let matched = match needle_lower {
            Some(low) => line.to_ascii_lowercase().contains(low),
            None => line.contains(pattern),
        };
        if matched {
            let mut formatted = String::new();
            let trimmed = if line.len() > 240 {
                let (head, _) = crate::truncate_utf8_bytes(line, 240);
                head
            } else {
                line
            };
            let _ = write!(formatted, "{rel_display}:{}: {trimmed}", idx + 1);
            hits.push(formatted);
        }
    }
}

/// Supports simple `*` wildcard matching as well as plain substring matching.
fn matches_query(haystack: &str, pattern: &str) -> bool {
    if !pattern.contains('*') {
        return haystack.contains(pattern);
    }
    let mut rest = haystack;
    let parts: Vec<&str> = pattern.split('*').collect();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 && !pattern.starts_with('*') {
            if let Some(after) = rest.strip_prefix(part) {
                rest = after;
            } else {
                return false;
            }
        } else if i == parts.len() - 1 && !pattern.ends_with('*') {
            return rest.ends_with(part);
        } else if let Some(pos) = rest.find(part) {
            rest = &rest[pos + part.len()..];
        } else {
            return false;
        }
    }
    true
}
