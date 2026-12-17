//! Bounded workspace diff inspection via argv-only `git` commands and binary-sniffed
//! synthetic diffs for untracked text files.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;

use flash_plugin_host::program::{RunOutcome, RunStop};
use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::policy::{PathConfine, validate_raw_candidate};
use crate::workspace::{GIT_META_CAP_BYTES, require_git_ok, run_git, str_args};
use crate::{AgentError, truncate_utf8_bytes};

/// Maximum unified diff bytes returned for a single tracked file (512 KiB).
pub const MAX_FILE_DIFF_BYTES: usize = 512 * 1024;

/// Maximum bytes read from an untracked file to generate a synthetic unified diff (256 KiB).
pub const MAX_UNTRACKED_DIFF_BYTES: usize = 256 * 1024;

/// Change classification of a single file in a workspace diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffFileStatus {
    /// Existing tracked file was modified.
    Modified,
    /// New file staged or committed relative to base.
    Added,
    /// Tracked file was deleted.
    Deleted,
    /// Tracked file was renamed.
    Renamed,
    /// Tracked file was copied.
    Copied,
    /// New untracked file in the working tree.
    Untracked,
    /// File has merge conflicts.
    Unmerged,
}

/// Summary statistics for one changed file in a workspace diff.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffFileEntry {
    /// Workspace-relative path using forward slashes (redacted in `Debug`).
    pub path: String,
    /// Previous path when renamed or copied (redacted in `Debug`).
    pub old_path: Option<String>,
    /// File change classification.
    pub status: DiffFileStatus,
    /// Added line count (`0` for binary files).
    pub insertions: u32,
    /// Removed line count (`0` for binary files).
    pub deletions: u32,
    /// True when git or NUL-byte sniffing identified the file as binary.
    pub is_binary: bool,
}

redacted_debug!(DiffFileEntry {
    status, insertions, deletions, is_binary ; path, old_path
});

/// Aggregated diff summary across a workspace or isolated worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSummary {
    /// Base commit SHA used for comparison, if specified.
    pub base_commit: Option<String>,
    /// Deterministic sorted list of changed files.
    pub files: Vec<DiffFileEntry>,
    /// Total inserted lines across all non-binary files.
    pub total_insertions: u32,
    /// Total deleted lines across all non-binary files.
    pub total_deletions: u32,
}

/// Bounded unified diff payload for a single file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffFilePatch {
    /// Workspace-relative file path (redacted in `Debug`).
    pub path: String,
    /// File change classification.
    pub status: DiffFileStatus,
    /// Unified diff text (empty when binary; redacted in `Debug`).
    pub patch: String,
    /// True when the file is binary.
    pub is_binary: bool,
    /// True when the patch was truncated to enforce the byte cap.
    pub truncated: bool,
}

redacted_debug!(DiffFilePatch {
    status, is_binary, truncated ; path, patch
});

#[derive(Default)]
struct NumstatEntry {
    insertions: u32,
    deletions: u32,
    is_binary: bool,
}

/// Computes the file list and line statistics for `worktree_path` relative to `base_commit`
/// (or `HEAD` when `None`), including untracked files.
pub fn diff_summary(
    worktree_path: &Path,
    base_commit: Option<&str>,
    stop: &RunStop,
) -> Result<DiffSummary, AgentError> {
    let base_ref = validate_base_ref(base_commit)?;
    let confine = PathConfine::new(worktree_path)?;

    let mut entries: BTreeMap<String, DiffFileEntry> = BTreeMap::new();

    // 1. Collect status from `git status --porcelain=v1 -uall` (catches untracked, staged,
    //    unstaged, and unmerged working tree changes).
    let status_args = str_args(&[
        "-c",
        "core.quotepath=false",
        "status",
        "--porcelain=v1",
        "-uall",
    ]);
    let status_out = require_git_ok(
        run_git(
            worktree_path,
            &status_args,
            GIT_META_CAP_BYTES,
            "agents.git.diff_status",
            stop,
        )?,
        "reading git status",
    )?;
    let status_entries = parse_porcelain_v1(&String::from_utf8_lossy(&status_out));

    if let Some(base) = base_ref {
        // When comparing against `base_commit`, build tracked entries directly from
        // `git diff --name-status <base>` so net status against `base` is accurate (e.g.
        // added-then-edited stays `Added`, committed-then-reverted is omitted), then overlay
        // only `Untracked` and `Unmerged` working-tree entries from `git status`.
        let name_status_args = str_args(&[
            "-c",
            "core.quotepath=false",
            "diff",
            "--name-status",
            base,
            "--",
        ]);
        let ns_out = require_git_ok(
            run_git(
                worktree_path,
                &name_status_args,
                GIT_META_CAP_BYTES,
                "agents.git.diff_name_status",
                stop,
            )?,
            "reading git diff name-status",
        )?;
        for parsed in parse_name_status(&String::from_utf8_lossy(&ns_out)) {
            entries.insert(parsed.path.clone(), parsed);
        }
        for parsed in status_entries {
            match parsed.status {
                DiffFileStatus::Untracked => {
                    entries.entry(parsed.path.clone()).or_insert(parsed);
                }
                DiffFileStatus::Unmerged => {
                    entries.insert(parsed.path.clone(), parsed);
                }
                _ => {}
            }
        }
    } else {
        for parsed in status_entries {
            entries.insert(parsed.path.clone(), parsed);
        }
    }

    // 3. Collect `--numstat` against `base_commit` (or `HEAD`).
    let target_ref = base_ref.unwrap_or("HEAD");
    let numstat_args = str_args(&[
        "-c",
        "core.quotepath=false",
        "diff",
        "--numstat",
        target_ref,
    ]);
    let numstat_out = require_git_ok(
        run_git(
            worktree_path,
            &numstat_args,
            GIT_META_CAP_BYTES,
            "agents.git.diff_numstat",
            stop,
        )?,
        "reading git diff numstat",
    )?;
    let numstats = parse_numstat(&String::from_utf8_lossy(&numstat_out));

    // 4. Merge numstats and sniff untracked files for binary / line counts.
    let mut total_insertions: u32 = 0;
    let mut total_deletions: u32 = 0;

    for entry in entries.values_mut() {
        if entry.status == DiffFileStatus::Untracked {
            populate_untracked_stat(&confine, entry);
        } else if let Some(stat) = numstats.get(&entry.path) {
            entry.insertions = stat.insertions;
            entry.deletions = stat.deletions;
            entry.is_binary = stat.is_binary;
        }
        total_insertions = total_insertions.saturating_add(entry.insertions);
        total_deletions = total_deletions.saturating_add(entry.deletions);
    }

    Ok(DiffSummary {
        base_commit: base_ref.map(str::to_owned),
        files: entries.into_values().collect(),
        total_insertions,
        total_deletions,
    })
}

fn populate_untracked_stat(confine: &PathConfine, entry: &mut DiffFileEntry) {
    let rel = Path::new(&entry.path);
    if validate_raw_candidate(rel).is_err() {
        return;
    }
    let raw_path = confine.active_root().join(rel);
    let Ok(meta) = std::fs::symlink_metadata(&raw_path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        entry.insertions = 1;
        return;
    }
    if !meta.is_file() {
        return;
    }
    if let Ok(resolved) = confine.resolve_read(rel)
        && let Ok((bytes, _truncated)) = read_capped_bytes(&resolved, MAX_UNTRACKED_DIFF_BYTES)
    {
        if is_binary_bytes(&bytes) {
            entry.is_binary = true;
        } else {
            entry.insertions = count_text_lines(&bytes);
        }
    }
}

/// Returns a bounded unified diff patch (`<= 512 KiB` tracked, `<= 256 KiB` untracked synthetic)
/// for one workspace-relative file path.
pub fn diff_file(
    worktree_path: &Path,
    rel_path: &str,
    base_commit: Option<&str>,
    stop: &RunStop,
) -> Result<DiffFilePatch, AgentError> {
    validate_raw_candidate(Path::new(rel_path))?;
    if Path::new(rel_path).is_absolute() {
        return Err(AgentError::PathViolation {
            reason: "diff_file requires a workspace-relative path".to_owned(),
        });
    }
    let base_ref = validate_base_ref(base_commit)?;

    // Check working-tree status for this path to detect untracked files cleanly.
    let status_args = vec![
        OsString::from("-c"),
        OsString::from("core.quotepath=false"),
        OsString::from("status"),
        OsString::from("--porcelain=v1"),
        OsString::from("-uall"),
        OsString::from("--"),
        OsString::from(rel_path),
    ];
    let status_out = require_git_ok(
        run_git(
            worktree_path,
            &status_args,
            GIT_META_CAP_BYTES,
            "agents.git.file_status",
            stop,
        )?,
        "checking file git status",
    )?;
    let parsed_status = parse_porcelain_v1(&String::from_utf8_lossy(&status_out));
    let detected_status = parsed_status
        .first()
        .map_or(DiffFileStatus::Modified, |e| e.status);

    if detected_status == DiffFileStatus::Untracked {
        return build_untracked_patch(worktree_path, rel_path);
    }

    let target_ref = base_ref.unwrap_or("HEAD");
    let diff_args = vec![
        OsString::from("-c"),
        OsString::from("core.quotepath=false"),
        OsString::from("diff"),
        OsString::from(target_ref),
        OsString::from("--"),
        OsString::from(rel_path),
    ];
    let result = run_git(
        worktree_path,
        &diff_args,
        MAX_FILE_DIFF_BYTES.saturating_add(1),
        "agents.git.diff_file",
        stop,
    )?;

    let (raw_bytes, capped_by_runner) = match result.outcome {
        RunOutcome::Exited(0) => (result.output, false),
        RunOutcome::OutputCapped => (result.output, true),
        RunOutcome::Exited(code) => {
            return Err(AgentError::GitFailed {
                context: "reading file git diff",
                code: Some(code),
            });
        }
        _ => {
            return Err(AgentError::GitFailed {
                context: "reading file git diff",
                code: None,
            });
        }
    };

    let text = String::from_utf8_lossy(&raw_bytes);
    if is_binary_bytes(&raw_bytes)
        || text.lines().any(|l| {
            l == "GIT binary patch" || (l.starts_with("Binary files ") && l.ends_with(" differ"))
        })
    {
        return Ok(DiffFilePatch {
            path: rel_path.to_owned(),
            status: detected_status,
            patch: String::new(),
            is_binary: true,
            truncated: false,
        });
    }

    let (bounded, trimmed_here) = truncate_utf8_bytes(&text, MAX_FILE_DIFF_BYTES);
    Ok(DiffFilePatch {
        path: rel_path.to_owned(),
        status: detected_status,
        patch: bounded.to_owned(),
        is_binary: false,
        truncated: capped_by_runner || trimmed_here,
    })
}

fn build_untracked_patch(
    worktree_path: &Path,
    rel_path: &str,
) -> Result<DiffFilePatch, AgentError> {
    let confine = PathConfine::new(worktree_path)?;
    let raw_path = confine.active_root().join(rel_path);
    let meta = std::fs::symlink_metadata(&raw_path).map_err(|source| AgentError::Io {
        context: "inspecting untracked path",
        source,
    })?;
    if meta.file_type().is_symlink() {
        let link_target = std::fs::read_link(&raw_path).map_err(|source| AgentError::Io {
            context: "reading untracked symlink target",
            source,
        })?;
        let mut patch = String::new();
        patch.push_str("--- /dev/null\n");
        let _ = writeln!(patch, "+++ b/{rel_path}");
        let _ = writeln!(patch, "@@ -0,0 +1,1 @@");
        let _ = writeln!(patch, "+{}", link_target.to_string_lossy());
        let (bounded, patch_truncated) = truncate_utf8_bytes(&patch, MAX_FILE_DIFF_BYTES);
        return Ok(DiffFilePatch {
            path: rel_path.to_owned(),
            status: DiffFileStatus::Untracked,
            patch: bounded.to_owned(),
            is_binary: false,
            truncated: patch_truncated,
        });
    }
    if !meta.is_file() {
        return Err(AgentError::InvalidInput(
            "untracked path is not a regular file".to_owned(),
        ));
    }

    let resolved = confine.resolve_read(Path::new(rel_path))?;
    let (bytes, file_truncated) = read_capped_bytes(&resolved, MAX_UNTRACKED_DIFF_BYTES)?;

    if is_binary_bytes(&bytes) {
        return Ok(DiffFilePatch {
            path: rel_path.to_owned(),
            status: DiffFileStatus::Untracked,
            patch: String::new(),
            is_binary: true,
            truncated: false,
        });
    }

    let content = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = content.lines().collect();
    let mut patch = String::new();
    patch.push_str("--- /dev/null\n");
    let _ = writeln!(patch, "+++ b/{rel_path}");
    if !lines.is_empty() {
        let _ = writeln!(patch, "@@ -0,0 +1,{} @@", lines.len());
        for line in &lines {
            patch.push('+');
            patch.push_str(line);
            patch.push('\n');
        }
    }

    let (bounded, patch_truncated) = truncate_utf8_bytes(&patch, MAX_FILE_DIFF_BYTES);
    Ok(DiffFilePatch {
        path: rel_path.to_owned(),
        status: DiffFileStatus::Untracked,
        patch: bounded.to_owned(),
        is_binary: false,
        truncated: file_truncated || patch_truncated,
    })
}

fn validate_base_ref(base_commit: Option<&str>) -> Result<Option<&str>, AgentError> {
    let Some(raw) = base_commit.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if raw.starts_with('-') {
        return Err(AgentError::InvalidInput(
            "base_commit must not start with '-'".to_owned(),
        ));
    }
    Ok(Some(raw))
}

fn read_capped_bytes(path: &Path, max_bytes: usize) -> Result<(Vec<u8>, bool), AgentError> {
    let file = std::fs::File::open(path).map_err(|source| AgentError::Io {
        context: "opening untracked file for diff",
        source,
    })?;
    let mut buf = Vec::new();
    let limit = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|source| AgentError::Io {
            context: "reading untracked file for diff",
            source,
        })?;
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    Ok((buf, truncated))
}

fn is_binary_bytes(bytes: &[u8]) -> bool {
    let sniff_len = bytes.len().min(8192);
    bytes[..sniff_len].contains(&0)
}

fn count_text_lines(bytes: &[u8]) -> u32 {
    if bytes.is_empty() {
        return 0;
    }
    let trimmed = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let count = trimmed.split(|&b| b == b'\n').count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn parse_porcelain_v1(output: &str) -> Vec<DiffFileEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        if line.len() < 4 {
            continue;
        }
        let code = &line[..2];
        let rest = &line[3..];
        let (status, path, old_path) = match code {
            "??" => (DiffFileStatus::Untracked, rest.to_owned(), None),
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => {
                (DiffFileStatus::Unmerged, rest.to_owned(), None)
            }
            _ if code.contains('R') => {
                let (old, new) = split_rename_arrow(rest);
                (DiffFileStatus::Renamed, new, old)
            }
            _ if code.contains('C') => {
                let (old, new) = split_rename_arrow(rest);
                (DiffFileStatus::Copied, new, old)
            }
            _ if code.contains('A') => (DiffFileStatus::Added, rest.to_owned(), None),
            _ if code.contains('D') => (DiffFileStatus::Deleted, rest.to_owned(), None),
            _ => (DiffFileStatus::Modified, rest.to_owned(), None),
        };
        out.push(DiffFileEntry {
            path,
            old_path,
            status,
            insertions: 0,
            deletions: 0,
            is_binary: false,
        });
    }
    out
}

fn parse_name_status(output: &str) -> Vec<DiffFileEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let code = parts[0];
        let (status, path, old_path) = if code.starts_with('R') && parts.len() >= 3 {
            (
                DiffFileStatus::Renamed,
                parts[2].to_owned(),
                Some(parts[1].to_owned()),
            )
        } else if code.starts_with('C') && parts.len() >= 3 {
            (
                DiffFileStatus::Copied,
                parts[2].to_owned(),
                Some(parts[1].to_owned()),
            )
        } else if code.starts_with('A') {
            (DiffFileStatus::Added, parts[1].to_owned(), None)
        } else if code.starts_with('D') {
            (DiffFileStatus::Deleted, parts[1].to_owned(), None)
        } else {
            (DiffFileStatus::Modified, parts[1].to_owned(), None)
        };
        out.push(DiffFileEntry {
            path,
            old_path,
            status,
            insertions: 0,
            deletions: 0,
            is_binary: false,
        });
    }
    out
}

fn parse_numstat(output: &str) -> BTreeMap<String, NumstatEntry> {
    let mut map = BTreeMap::new();
    for line in output.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(ins), Some(del), Some(raw_path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let path = normalize_numstat_rename(raw_path);
        let entry = if ins == "-" || del == "-" {
            NumstatEntry {
                insertions: 0,
                deletions: 0,
                is_binary: true,
            }
        } else {
            NumstatEntry {
                insertions: ins.parse::<u32>().unwrap_or(0),
                deletions: del.parse::<u32>().unwrap_or(0),
                is_binary: false,
            }
        };
        map.insert(path, entry);
    }
    map
}

fn split_rename_arrow(raw: &str) -> (Option<String>, String) {
    if let Some((old, new)) = raw.split_once(" -> ") {
        (Some(old.to_owned()), new.to_owned())
    } else {
        (None, raw.to_owned())
    }
}

fn normalize_numstat_rename(raw: &str) -> String {
    // Handle `dir/{old.rs => new.rs}`, `{sub => }/file.rs`, or `old.rs => new.rs`.
    if let Some(open) = raw.find('{')
        && let Some(close) = raw[open..].find('}')
        && let Some((_, new_part)) = raw[open + 1..open + close].split_once(" => ")
    {
        let prefix = &raw[..open];
        let suffix = &raw[open + close + 1..];
        let joined = format!("{prefix}{new_part}{suffix}");
        return joined.replace("//", "/").trim_start_matches('/').to_owned();
    }
    if let Some((_, new_path)) = raw.split_once(" => ") {
        return new_path.trim_start_matches('/').to_owned();
    }
    raw.to_owned()
}
