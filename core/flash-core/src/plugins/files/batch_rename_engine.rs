//! Pure-Rust batch rename rule parser, conflict verifier, and two-phase atomic rename engine.
//!
//! Safe Rust only (`#![forbid(unsafe_code)]`). Supports:
//! - Template substitution (`{name}`, `{ext}`, `{n}`, `{n:03}`, `{n:03+10}`, `{lower}`, `{upper}`, `{parent}`)
//! - Find & Replace (`s/old/new/[gi1]`)
//! - Linear-time Thompson NFA Regex Replace (`r/pat/repl/[gi1]` or `/pat/repl/[gi1]`)
//! - All-or-nothing conflict preflight (invalid filenames, case-insensitive duplicates, external disk collisions)
//! - Two-phase atomic temp-name rename with full rollback on partial failure (supports swaps & case-only renames)
//! - No rename ever replaces a file: a target taken by any other file refuses the batch

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use self::entry_identity::is_same_entry;
use super::buffer_plugin::file_name_of;
use super::buffer_state::{
    is_dataless, is_protected_system_path, normalized_filename_key, normalized_key,
};
use crate::plugins::dev_tester::regex_nfa::{CompiledRegex, RegexFlags};
use crate::plugins::no_clobber::rename_no_clobber;

mod entry_identity;
#[cfg(test)]
mod tests;

const MAX_FILENAME_BYTES: usize = 255;

static TEMP_RENAME_SEQ: AtomicU64 = AtomicU64::new(1);

/// Parsed batch-rename rule from the query string.
#[derive(Debug, Clone)]
pub enum RenameRule {
    /// Template substitution using `{name}`, `{ext}`, `{n}`, `{n:03}`, etc.
    Template(String),
    /// Literal substring find and replace (`s/find/repl/[gi1]`).
    FindReplace {
        /// Needle to search for.
        find: String,
        /// Replacement text.
        replace: String,
        /// Replace all matches instead of only the first.
        global: bool,
        /// ASCII case-insensitive substring matching.
        case_insensitive: bool,
    },
    /// Linear-time Thompson NFA regex replacement (`r/pat/repl/[gi1]` or `/pat/repl/[gi1]`).
    RegexReplace {
        /// Compiled NFA regex.
        regex: CompiledRegex,
        /// Replacement template supporting `$0..=$16` and `$$`.
        replace: String,
    },
}

/// Preview entry for a single buffered file under a [`RenameRule`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamePreviewItem {
    /// Original path on disk.
    pub src: PathBuf,
    /// Original file name.
    pub old_name: String,
    /// Computed destination name.
    pub new_name: String,
    /// Computed destination path in the same parent directory.
    pub dst: PathBuf,
    /// Whether this item's name actually changes (`src != dst`, including case-only changes).
    pub changes: bool,
    /// Conflict reason blocking apply, if any.
    pub conflict: Option<String>,
}

/// Verified batch rename plan over a snapshot of buffered paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamePlan {
    /// One preview entry per buffered path, in buffer order.
    pub items: Vec<RenamePreviewItem>,
    /// Number of items that would change.
    pub change_count: usize,
    /// First blocking conflict reason across the whole batch, if any.
    pub first_conflict: Option<String>,
}

/// Parses a batch-rename rule from user input (`s/.../.../`, `r/.../.../`, `/.../.../`, or template).
///
/// # Errors
/// Returns a human-readable diagnostic when the rule syntax or regex pattern is invalid.
pub fn parse_rename_rule(raw: &str) -> Result<RenameRule, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("rule cannot be empty".to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("s/") {
        let (find, replace, flags) = split_delimited_rule(rest)?;
        if find.is_empty() {
            return Err("search text in s/old/new/ cannot be empty".to_owned());
        }
        let (global, case_insensitive) = parse_replace_flags(&flags)?;
        return Ok(RenameRule::FindReplace {
            find,
            replace,
            global,
            case_insensitive,
        });
    }
    if let Some(rest) = trimmed
        .strip_prefix("r/")
        .or_else(|| trimmed.strip_prefix('/'))
    {
        let (pattern, replace, flags) = split_delimited_rule(rest)?;
        if pattern.is_empty() {
            return Err("regex pattern cannot be empty".to_owned());
        }
        let (global, case_insensitive) = parse_replace_flags(&flags)?;
        let regex =
            CompiledRegex::compile(&pattern, RegexFlags::from_parts(global, case_insensitive))
                .map_err(|e| format!("regex error at {}: {}", e.pos, e.message))?;
        return Ok(RenameRule::RegexReplace { regex, replace });
    }
    Ok(RenameRule::Template(trimmed.to_owned()))
}

fn split_delimited_rule(rest: &str) -> Result<(String, String, String), String> {
    let mut parts = Vec::with_capacity(3);
    let mut cur = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if parts.len() < 2 {
            if escaped {
                if ch == '/' {
                    cur.push('/');
                } else {
                    cur.push('\\');
                    cur.push(ch);
                }
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '/' {
                parts.push(std::mem::take(&mut cur));
            } else {
                cur.push(ch);
            }
        } else {
            cur.push(ch);
        }
    }
    if escaped {
        cur.push('\\');
    }
    parts.push(cur);
    if parts.len() < 2 {
        return Err("expected pattern/replacement/".to_owned());
    }
    let first = parts.remove(0);
    let second = parts.remove(0);
    let flags = if parts.is_empty() {
        String::new()
    } else {
        parts.remove(0)
    };
    Ok((first, second, flags))
}

fn parse_replace_flags(raw: &str) -> Result<(bool, bool), String> {
    let mut global = true;
    let mut case_insensitive = false;
    for ch in raw.chars() {
        match ch {
            'g' => global = true,
            '1' => global = false,
            'i' => case_insensitive = true,
            _ => return Err(format!("unknown flag '{ch}' (supported: g, i, 1)")),
        }
    }
    Ok((global, case_insensitive))
}

/// Computes a live preview and full conflict verification for `items` under `rule`.
#[must_use]
pub fn plan_batch_rename(items: &[PathBuf], rule: &RenameRule) -> RenamePlan {
    let mut preview = Vec::with_capacity(items.len());
    for (idx, src) in items.iter().enumerate() {
        let old_name = file_name_of(src);
        let parent = src.parent().unwrap_or_else(|| Path::new(""));
        let is_dir = fs::symlink_metadata(src).is_ok_and(|m| m.is_dir());
        let new_name = apply_rule_to_name(&old_name, parent, is_dir, idx, rule);
        let dst = parent.join(&new_name);
        let changes = old_name != new_name;
        let mut conflict = None;
        if is_protected_system_path(src) {
            conflict = Some(format!("'{old_name}' is a protected system path"));
        } else {
            match fs::symlink_metadata(src) {
                Ok(meta) if is_dataless(&meta) => {
                    conflict = Some(format!("'{old_name}' is a cloud-only file"));
                }
                Err(_) => {
                    conflict = Some(format!("'{old_name}' no longer exists"));
                }
                Ok(_) => {}
            }
        }
        if conflict.is_none()
            && let Err(reason) = validate_target_filename(&new_name)
        {
            conflict = Some(reason);
        }
        preview.push(RenamePreviewItem {
            src: src.clone(),
            old_name,
            new_name,
            dst,
            changes,
            conflict,
        });
    }

    let moving_sources = MovingSources::new(
        preview
            .iter()
            .filter(|item| item.changes)
            .map(|item| item.src.as_path()),
    );

    let mut target_counts: HashMap<String, usize> = HashMap::with_capacity(preview.len());
    for item in &preview {
        let key = normalized_key(&item.dst);
        *target_counts.entry(key).or_insert(0) += 1;
    }

    for item in &mut preview {
        if item.conflict.is_some() {
            continue;
        }
        let dst_key = normalized_key(&item.dst);
        if target_counts.get(&dst_key).copied().unwrap_or(0) > 1 {
            item.conflict = Some(format!("duplicate target name '{}'", item.new_name));
            continue;
        }
        if item.changes {
            item.conflict = occupied_target_conflict(&item.dst, &moving_sources);
        }
    }

    let change_count = preview.iter().filter(|item| item.changes).count();
    let first_conflict = preview.iter().find_map(|item| item.conflict.clone());
    RenamePlan {
        items: preview,
        change_count,
        first_conflict,
    }
}

/// The paths a batch renames away, found by the platform's name key and confirmed by file
/// identity. The key folds case on macOS and Windows even on a case-sensitive volume, where
/// `A.txt` beside `a.txt` is another file, so the key alone would let a rename replace it.
struct MovingSources {
    by_key: HashMap<String, Vec<PathBuf>>,
}

impl MovingSources {
    fn new<'a>(sources: impl Iterator<Item = &'a Path>) -> Self {
        let mut by_key: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for src in sources {
            by_key
                .entry(normalized_key(src))
                .or_default()
                .push(src.to_path_buf());
        }
        Self { by_key }
    }

    /// Whether the file at `dst` is one this batch renames away first: the same path, or a
    /// case variant of it on a case-insensitive volume. An error means no source matched and
    /// at least one could not be compared.
    fn holds(&self, dst: &Path) -> io::Result<bool> {
        let Some(sources) = self.by_key.get(&normalized_key(dst)) else {
            return Ok(false);
        };
        let mut failure = None;
        for src in sources {
            if src == dst {
                return Ok(true);
            }
            match is_same_entry(src, dst) {
                Ok(true) => return Ok(true),
                Ok(false) => {}
                Err(err) => failure = Some(err),
            }
        }
        failure.map_or(Ok(false), Err)
    }
}

/// The refusal for a rename target that something other than a moving source occupies.
fn occupied_target_conflict(dst: &Path, moving: &MovingSources) -> Option<String> {
    let name = file_name_of(dst);
    let is_held = match fs::symlink_metadata(dst) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Ok(_) => moving.holds(dst),
        Err(err) => Err(err),
    };
    match is_held {
        Ok(true) => None,
        Ok(false) => Some(format!("target '{name}' already exists")),
        Err(_) => Some(format!("target '{name}' cannot be checked")),
    }
}

/// Refuses a target outside the source's own folder: a rename never moves a file elsewhere.
fn check_same_folder(src: &Path, dst: &Path) -> Result<(), String> {
    if src.parent().is_some() && src.parent() == dst.parent() {
        Ok(())
    } else {
        Err(format!(
            "target '{}' is outside the folder of '{}'",
            file_name_of(dst),
            file_name_of(src)
        ))
    }
}

/// Applies `rule` to one filename (`idx` is 0-based; `{n}` renders as 1-based `idx + 1`).
#[must_use]
pub fn apply_rule_to_name(
    old_name: &str,
    parent: &Path,
    is_dir: bool,
    idx: usize,
    rule: &RenameRule,
) -> String {
    match rule {
        RenameRule::Template(tpl) => render_template(tpl, old_name, parent, is_dir, idx),
        RenameRule::FindReplace {
            find,
            replace,
            global,
            case_insensitive,
        } => replace_substring(old_name, find, replace, *global, *case_insensitive),
        RenameRule::RegexReplace { regex, replace } => replace_regex(old_name, regex, replace),
    }
}

fn render_template(tpl: &str, old_name: &str, parent: &Path, is_dir: bool, idx: usize) -> String {
    let (stem, ext) = split_name_ext(old_name, is_dir);
    let parent_name = parent
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut out = String::with_capacity(tpl.len() + old_name.len());
    let bytes = tpl.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'{'
            && let Some(close_rel) = tpl[i + 1..].find('}')
        {
            let token = &tpl[i + 1..i + 1 + close_rel];
            if let Some(rendered) = resolve_token(token, stem, ext, &parent_name, idx) {
                if token == "ext" && ext.is_empty() && out.ends_with('.') {
                    out.pop();
                }
                out.push_str(&rendered);
                i += close_rel + 2;
                continue;
            }
        }
        if let Some(ch) = tpl[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn resolve_token(
    token: &str,
    stem: &str,
    ext: &str,
    parent_name: &str,
    idx: usize,
) -> Option<String> {
    match token {
        "name" => Some(stem.to_owned()),
        "ext" => Some(ext.to_owned()),
        "lower" => Some(stem.to_lowercase()),
        "upper" => Some(stem.to_uppercase()),
        "parent" => Some(parent_name.to_owned()),
        "n" => Some((idx + 1).to_string()),
        _ => parse_counter_token(token, idx),
    }
}

fn parse_counter_token(token: &str, idx: usize) -> Option<String> {
    let rest = token.strip_prefix('n')?;
    let (width, start) = if let Some(after_colon) = rest.strip_prefix(':') {
        if let Some((w_str, s_str)) = after_colon.split_once('+') {
            (w_str.parse::<usize>().ok()?, s_str.parse::<usize>().ok()?)
        } else {
            (after_colon.parse::<usize>().ok()?, 1)
        }
    } else {
        let s_str = rest.strip_prefix('+')?;
        (0, s_str.parse::<usize>().ok()?)
    };
    if width > 12 {
        return None;
    }
    let val = start.saturating_add(idx);
    if width == 0 {
        Some(val.to_string())
    } else {
        Some(format!("{val:0width$}"))
    }
}

fn split_name_ext(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

fn replace_substring(
    haystack: &str,
    find: &str,
    replace: &str,
    global: bool,
    case_insensitive: bool,
) -> String {
    if find.is_empty() {
        return haystack.to_owned();
    }
    if !case_insensitive {
        return if global {
            haystack.replace(find, replace)
        } else {
            haystack.replacen(find, replace, 1)
        };
    }
    let hay_lower = haystack.to_ascii_lowercase();
    let find_lower = find.to_ascii_lowercase();
    if hay_lower.len() != haystack.len() {
        return haystack.to_owned();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0_usize;
    let mut replaced = 0_usize;
    while cursor <= hay_lower.len() {
        let Some(rel) = hay_lower[cursor..].find(&find_lower) else {
            out.push_str(&haystack[cursor..]);
            break;
        };
        let match_start = cursor + rel;
        let match_end = match_start + find_lower.len();
        out.push_str(&haystack[cursor..match_start]);
        out.push_str(replace);
        cursor = match_end;
        replaced += 1;
        if !global && replaced >= 1 {
            out.push_str(&haystack[cursor..]);
            break;
        }
    }
    out
}

fn replace_regex(haystack: &str, regex: &CompiledRegex, replace: &str) -> String {
    let matches = regex.find_matches(haystack);
    if matches.is_empty() {
        return haystack.to_owned();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut last_end = 0_usize;
    for m in matches {
        if m.start < last_end || m.end > haystack.len() {
            continue;
        }
        out.push_str(&haystack[last_end..m.start]);
        expand_regex_replacement(replace, &haystack[m.start..m.end], &m.groups, &mut out);
        last_end = m.end;
    }
    out.push_str(&haystack[last_end..]);
    out
}

fn expand_regex_replacement(tpl: &str, whole: &str, groups: &[Option<String>], out: &mut String) {
    let bytes = tpl.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'$' {
                out.push('$');
                i += 2;
                continue;
            }
            if next.is_ascii_digit() {
                let mut end = i + 2;
                if end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if let Ok(idx) = tpl[i + 1..end].parse::<usize>() {
                    if idx == 0 {
                        out.push_str(whole);
                        i = end;
                        continue;
                    }
                    if let Some(group) = groups.get(idx - 1) {
                        if let Some(text) = group {
                            out.push_str(text);
                        }
                        i = end;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = tpl[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
}

/// Validates a single destination filename (not a path).
///
/// # Errors
/// Returns a human-readable conflict description when the filename is unsafe or invalid.
pub fn validate_target_filename(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("target filename cannot be empty".to_owned());
    }
    if name == "." || name == ".." {
        return Err(format!("invalid filename '{name}'"));
    }
    if name.len() > MAX_FILENAME_BYTES {
        return Err("target filename exceeds 255 bytes".to_owned());
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(format!("filename '{name}' contains a path separator"));
    }
    #[cfg(target_os = "windows")]
    {
        // A colon names a drive or an alternate data stream, so the rename would leave the
        // folder or write into another file's stream.
        if name.contains(':') {
            return Err(format!("filename '{name}' contains ':'"));
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return Err(format!("filename '{name}' cannot end with dot or space"));
        }
        let stem = name.split('.').next().unwrap_or(name);
        if is_windows_reserved_name(stem) {
            return Err(format!("filename '{name}' is reserved on Windows"));
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn is_windows_reserved_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Verifies an explicit list of `(src, dst)` rename pairs (used by Undo).
pub(super) fn verify_rename_pairs(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    if pairs.is_empty() {
        return Err("nothing to rename".to_owned());
    }
    let moving_sources = MovingSources::new(pairs.iter().map(|(s, _)| s.as_path()));
    let mut seen_targets: HashSet<String> = HashSet::with_capacity(pairs.len());
    for (src, dst) in pairs {
        if is_protected_system_path(src) || is_protected_system_path(dst) {
            return Err("protected system path".to_owned());
        }
        let meta = fs::symlink_metadata(src)
            .map_err(|_| format!("'{}' no longer exists", file_name_of(src)))?;
        if is_dataless(&meta) {
            return Err(format!("'{}' is a cloud-only file", file_name_of(src)));
        }
        let dst_name = file_name_of(dst);
        validate_target_filename(&dst_name)?;
        check_same_folder(src, dst)?;
        if !seen_targets.insert(normalized_key(dst)) {
            return Err(format!("duplicate target '{dst_name}'"));
        }
        if let Some(conflict) = occupied_target_conflict(dst, &moving_sources) {
            return Err(conflict);
        }
    }
    Ok(())
}

/// Two-phase atomic rename via unique sibling temporary names with full rollback on error.
///
/// # Errors
/// Returns an error string after rolling back all previously completed steps if any OS rename fails.
pub fn execute_two_phase_rename(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    flash_index::qos::with_materialization_off(|| execute_two_phase_rename_inner(pairs))
}

fn execute_two_phase_rename_inner(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    check_targets_before_staging(pairs)?;
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
    let mut used_temps: HashSet<String> = HashSet::with_capacity(pairs.len());

    for (idx, (src, dst)) in pairs.iter().enumerate() {
        let parent = src
            .parent()
            .ok_or_else(|| "source has no parent directory".to_owned())?;
        let tmp = allocate_sibling_temp(parent, idx, &mut used_temps);
        if let Err(err) = rename_no_clobber(src, &tmp) {
            let stranded = roll_back(&staged, 0);
            return Err(with_stranded(
                format!("stage rename failed for '{}': {err}", file_name_of(src)),
                stranded,
            ));
        }
        staged.push((src.clone(), tmp, dst.clone()));
    }

    for (idx, (_, tmp, dst)) in staged.iter().enumerate() {
        // Every source sits under its temporary name now, so anything at the target is a file
        // outside this batch that appeared since the checks: it is never replaced.
        if let Err(err) = rename_no_clobber(tmp, dst) {
            let stranded = roll_back(&staged, idx);
            let reason = if err.kind() == io::ErrorKind::AlreadyExists {
                format!("target '{}' already exists", file_name_of(dst))
            } else {
                format!("final rename failed for '{}': {err}", file_name_of(dst))
            };
            return Err(with_stranded(reason, stranded));
        }
    }
    Ok(())
}

/// Refuses the batch before any file moves when a target leaves its source's folder or another
/// file already holds it.
fn check_targets_before_staging(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let moving_sources = MovingSources::new(pairs.iter().map(|(s, _)| s.as_path()));
    for (src, dst) in pairs {
        check_same_folder(src, dst)?;
        validate_target_filename(&file_name_of(dst))?;
        if let Some(conflict) = occupied_target_conflict(dst, &moving_sources) {
            return Err(conflict);
        }
    }
    Ok(())
}

/// Puts staged files back: the first `renamed` of them from their target to their temporary name,
/// then all of them to their original name. A name some other file took meanwhile is never
/// replaced; that file stays under its temporary name. Returns how many stayed.
fn roll_back(staged: &[(PathBuf, PathBuf, PathBuf)], renamed: usize) -> usize {
    let mut stranded = 0usize;
    for (_, tmp, dst) in staged[..renamed].iter().rev() {
        if rename_no_clobber(dst, tmp).is_err() {
            stranded += 1;
        }
    }
    for (src, tmp, _) in staged.iter().rev() {
        if fs::symlink_metadata(tmp).is_ok() && rename_no_clobber(tmp, src).is_err() {
            stranded += 1;
        }
    }
    stranded
}

fn with_stranded(reason: String, stranded: usize) -> String {
    if stranded == 0 {
        reason
    } else {
        format!("{reason}; {stranded} item(s) could not be put back under their old names")
    }
}

fn allocate_sibling_temp(parent: &Path, idx: usize, used: &mut HashSet<String>) -> PathBuf {
    let pid = std::process::id();
    loop {
        let seq = TEMP_RENAME_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!(".flash-rename-{pid}-{seq}-{idx}.tmp");
        let key = normalized_filename_key(&name);
        let candidate = parent.join(&name);
        if !used.contains(&key) && fs::symlink_metadata(&candidate).is_err() {
            used.insert(key);
            return candidate;
        }
    }
}
