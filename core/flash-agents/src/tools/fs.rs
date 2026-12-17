//! Built-in filesystem and project-memory tools, strictly confined via [`PathConfine`].

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::Path;

use serde_json::Value;

use crate::runtime::{ToolExecutionContext, ToolOutput};
use crate::workspace::memory::append_project_memory;

/// Maximum bytes read by `read_file` or loaded by `edit_file` (512 KiB).
const MAX_READ_FILE_BYTES: usize = 512 * 1024;
/// Maximum bytes written by `write_file` (1 MiB).
const MAX_WRITE_FILE_BYTES: usize = 1024 * 1024;
/// Default max lines returned by `read_file`.
const DEFAULT_MAX_LINES: usize = 250;
/// Hard max lines returned by `read_file`.
const HARD_MAX_LINES: usize = 1_000;
/// Default max entries returned by `list_dir`.
const DEFAULT_MAX_ENTRIES: usize = 200;

/// Executes `read_file(path, start_line?, max_lines?)`.
pub(crate) fn exec_read_file(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(rel) = args.get("path").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `path`".to_owned());
    };
    if rel.is_empty() {
        return ToolOutput::err("`path` must not be empty".to_owned());
    }

    let resolved = match ctx.confine.resolve_read(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("cannot read path: {err}")),
    };
    let meta = match std::fs::metadata(&resolved) {
        Ok(m) => m,
        Err(err) => return ToolOutput::err(format!("cannot inspect file: {err}")),
    };
    if !meta.is_file() {
        return ToolOutput::err("target path is not a regular file".to_owned());
    }

    let (bytes, file_truncated) = match read_capped(&resolved, MAX_READ_FILE_BYTES) {
        Ok(res) => res,
        Err(msg) => return ToolOutput::err(msg),
    };
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return ToolOutput::err("target file appears to be binary".to_owned());
    }

    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start_line = args
        .get("start_line")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(1)
        .max(1);
    let max_lines = args
        .get("max_lines")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(DEFAULT_MAX_LINES)
        .clamp(1, HARD_MAX_LINES);

    let start_idx = start_line.saturating_sub(1).min(lines.len());
    let end_idx = start_idx.saturating_add(max_lines).min(lines.len());

    let mut out = String::new();
    let _ = writeln!(
        out,
        "Showing lines {}-{} of {}{}:",
        if start_idx < end_idx {
            start_idx + 1
        } else {
            0
        },
        end_idx,
        lines.len(),
        if file_truncated {
            " (file capped at 512 KiB)"
        } else {
            ""
        }
    );
    for (idx, line) in lines[start_idx..end_idx].iter().enumerate() {
        let line_no = start_idx + idx + 1;
        let _ = writeln!(out, "{line_no:>5} | {line}");
    }
    ToolOutput::ok(out)
}

/// Executes `list_dir(path?, max_entries?)`.
pub(crate) fn exec_list_dir(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let rel = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let max_entries = args
        .get("max_entries")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(DEFAULT_MAX_ENTRIES)
        .clamp(1, 500);

    let resolved = match ctx.confine.resolve_read(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("cannot access directory: {err}")),
    };
    if !resolved.is_dir() {
        return ToolOutput::err("target path is not a directory".to_owned());
    }

    let entries = match std::fs::read_dir(&resolved) {
        Ok(rd) => rd,
        Err(err) => return ToolOutput::err(format!("cannot list directory: {err}")),
    };

    let mut names: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let suffix = match entry.file_type() {
            Ok(ft) if ft.is_symlink() => "@",
            Ok(ft) if ft.is_dir() => "/",
            _ => "",
        };
        names.push(format!("{file_name}{suffix}"));
    }
    names.sort();

    let total = names.len();
    let shown = total.min(max_entries);
    let mut out = names[..shown].join("\n");
    if total > shown {
        let _ = write!(out, "\n... ({} more entries omitted)", total - shown);
    }
    ToolOutput::ok(out)
}

/// Executes `edit_file(path, old_text, new_text, replace_all?)`.
pub(crate) fn exec_edit_file(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(rel) = args.get("path").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `path`".to_owned());
    };
    let Some(old_text) = args.get("old_text").and_then(Value::as_str) else {
        return ToolOutput::err("missing required string argument `old_text`".to_owned());
    };
    let Some(new_text) = args.get("new_text").and_then(Value::as_str) else {
        return ToolOutput::err("missing required string argument `new_text`".to_owned());
    };
    if old_text.is_empty() {
        return ToolOutput::err("`old_text` must not be empty".to_owned());
    }
    let replace_all = args
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let resolved = match ctx.confine.resolve_write(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("cannot edit path: {err}")),
    };
    let meta = match std::fs::metadata(&resolved) {
        Ok(m) => m,
        Err(err) => return ToolOutput::err(format!("cannot inspect target file: {err}")),
    };
    if !meta.is_file() {
        return ToolOutput::err("target path is not a regular file".to_owned());
    }

    let (bytes, truncated) = match read_capped(&resolved, MAX_READ_FILE_BYTES) {
        Ok(res) => res,
        Err(msg) => return ToolOutput::err(msg),
    };
    if truncated {
        return ToolOutput::err("target file exceeds 512 KiB edit limit".to_owned());
    }
    let Ok(existing) = String::from_utf8(bytes) else {
        return ToolOutput::err("target file is not valid UTF-8".to_owned());
    };

    let matches = existing.matches(old_text).count();
    if matches == 0 {
        return ToolOutput::err("`old_text` was not found in target file".to_owned());
    }
    if matches > 1 && !replace_all {
        return ToolOutput::err(format!(
            "`old_text` matched {matches} occurrences; provide more surrounding context or set `replace_all: true`"
        ));
    }

    let updated = if replace_all {
        existing.replace(old_text, new_text)
    } else {
        existing.replacen(old_text, new_text, 1)
    };
    if updated.len() > MAX_WRITE_FILE_BYTES {
        return ToolOutput::err("resulting file exceeds 1 MiB write limit".to_owned());
    }
    if let Err(err) = std::fs::write(&resolved, updated.as_bytes()) {
        return ToolOutput::err(format!("failed writing edited file: {err}"));
    }

    let replaced = if replace_all { matches } else { 1 };
    ToolOutput::ok_mutated(format!(
        "Updated {rel} ({replaced} replacement{}, {} bytes).",
        if replaced == 1 { "" } else { "s" },
        updated.len()
    ))
}

/// Executes `write_file(path, content)`.
pub(crate) fn exec_write_file(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(rel) = args.get("path").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `path`".to_owned());
    };
    let Some(content) = args.get("content").and_then(Value::as_str) else {
        return ToolOutput::err("missing required string argument `content`".to_owned());
    };
    if content.len() > MAX_WRITE_FILE_BYTES {
        return ToolOutput::err("`content` exceeds 1 MiB write limit".to_owned());
    }

    let resolved = match ctx.confine.resolve_write(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("cannot write path: {err}")),
    };
    if let Some(parent) = resolved.parent()
        && !parent.exists()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        return ToolOutput::err(format!("failed creating parent directories: {err}"));
    }
    // Re-validate after creating missing parent directories to catch any race/symlink swap.
    let final_path = match ctx.confine.resolve_write(Path::new(rel)) {
        Ok(p) => p,
        Err(err) => return ToolOutput::err(format!("write path validation failed: {err}")),
    };
    if let Err(err) = std::fs::write(&final_path, content.as_bytes()) {
        return ToolOutput::err(format!("failed writing file: {err}"));
    }

    ToolOutput::ok_mutated(format!("Wrote {rel} ({} bytes).", content.len()))
}

/// Executes `save_project_memory(entry)`.
pub(crate) fn exec_save_project_memory(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(entry) = args.get("entry").and_then(Value::as_str) else {
        return ToolOutput::err("missing required string argument `entry`".to_owned());
    };
    match append_project_memory(ctx.data_dir, ctx.project_id, entry) {
        Ok(size) => ToolOutput::ok(format!("Saved project memory ({size} bytes total).")),
        Err(err) => ToolOutput::err(format!("failed saving project memory: {err}")),
    }
}

fn read_capped(path: &Path, max_bytes: usize) -> Result<(Vec<u8>, bool), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("failed opening file: {e}"))?;
    let mut buf = Vec::new();
    let limit = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    std::io::Read::take(file, limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed reading file: {e}"))?;
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    Ok((buf, truncated))
}
