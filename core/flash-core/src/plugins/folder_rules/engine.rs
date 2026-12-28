//! Persistent rule store, dry-run planner, safe executor, and undo journal for Mini Hazel.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugins::json_store::JsonStoreFile;
use crate::plugins::no_clobber;
use crate::search::Shared;
use crate::sync::lock;

#[cfg(test)]
mod tests;

/// Maximum persisted folder automation rules.
pub const MAX_FOLDER_RULES: usize = 100;

const STORE_FILE_NAME: &str = "folder_rules.json";
const UNDO_FILE_NAME: &str = "folder_rules_undo.json";
const STORE_VERSION: u32 = 1;
const MAX_PLANNED_OPS: usize = 500;

/// What a matching folder rule does to a matched file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuleAction {
    /// Move the file into `dest_dir` preserving its file name.
    MoveTo {
        /// Destination directory path.
        dest_dir: PathBuf,
    },
    /// Copy the file into `dest_dir` preserving its file name.
    CopyTo {
        /// Destination directory path.
        dest_dir: PathBuf,
    },
    /// Rename the file in place by prepending `prefix` to its file name.
    RenamePrefix {
        /// Safe filename prefix (no path separators).
        prefix: String,
    },
}

impl RuleAction {
    /// Short human-readable verb for preview rows.
    #[must_use]
    pub const fn verb(&self) -> &'static str {
        match self {
            Self::MoveTo { .. } => "Move",
            Self::CopyTo { .. } => "Copy",
            Self::RenamePrefix { .. } => "Rename",
        }
    }
}

/// One persisted folder organization rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderRule {
    /// Stable rule identifier (`rule-1`, ...).
    pub id: String,
    /// Human-readable rule name.
    pub name: String,
    /// Source directory to scan (non-recursive, regular non-symlink files).
    pub source_dir: PathBuf,
    /// Optional lowercase file extensions without leading dot (empty matches all).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Optional case-insensitive substring that the file name must contain.
    #[serde(default)]
    pub name_contains: Option<String>,
    /// Optional minimum file size in bytes (inclusive).
    #[serde(default)]
    pub min_bytes: Option<u64>,
    /// Optional maximum file size in bytes (inclusive).
    #[serde(default)]
    pub max_bytes: Option<u64>,
    /// Optional minimum age since last modification in seconds.
    #[serde(default)]
    pub min_age_secs: Option<u64>,
    /// Action to perform on matching files.
    pub action: RuleAction,
    /// Whether this rule participates in `preview_all` and `execute_all`.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

const fn default_true() -> bool {
    true
}

/// One dry-run planned operation computed from a [`FolderRule`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedOp {
    /// Owning rule id.
    pub rule_id: String,
    /// Owning rule name.
    pub rule_name: String,
    /// Short verb (`Move`, `Copy`, `Rename`).
    pub verb: &'static str,
    /// Source regular file path.
    pub src: PathBuf,
    /// Planned destination file path.
    pub dst: PathBuf,
    /// Whether this is a copy (undo deletes `dst`) vs move/rename (undo moves `dst` -> `src`).
    pub is_copy: bool,
}

/// Summary of executing planned folder rule operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionSummary {
    /// Number of operations completed.
    pub applied: usize,
    /// Number of operations skipped (e.g. destination already existed).
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UndoOp {
    src: PathBuf,
    dst: PathBuf,
    is_copy: bool,
    /// What a copy looked like right after it was made. Undo deletes a copy only while it still
    /// looks the same, so a file the user saved or edited at that path later is never deleted;
    /// entries without it (older journals) are never deleted either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy_stamp: Option<CopyStamp>,
}

impl UndoOp {
    fn of(op: &PlannedOp) -> Self {
        Self {
            src: op.src.clone(),
            dst: op.dst.clone(),
            is_copy: op.is_copy,
            copy_stamp: None,
        }
    }
}

/// Length and modified time of a regular file. Stored as plain integers because a modified time
/// before 1970 cannot be written by serde's `SystemTime` encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct CopyStamp {
    len_bytes: u64,
    modified_unix_ns: u64,
}

impl CopyStamp {
    /// The stamp of the regular file at `path`, read without following a symlink. `None` when
    /// it is not a regular file or its time cannot be stored.
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let since_epoch = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            len_bytes: meta.len(),
            modified_unix_ns: u64::try_from(since_epoch.as_nanos()).ok()?,
        })
    }
}

/// The undo journal on disk: the ops of the latest run that changed files, in run order.
#[derive(Debug, Serialize, Deserialize)]
struct UndoJournalFile {
    version: u32,
    ops: Vec<UndoOp>,
}

/// The undo entries of the run in progress, next to the previous run's entries, which stay the
/// undo target until this run changes a file.
struct UndoBatch {
    ops: Vec<UndoOp>,
    previous: Vec<UndoOp>,
}

impl UndoBatch {
    fn current(&self) -> &[UndoOp] {
        if self.ops.is_empty() {
            &self.previous
        } else {
            &self.ops
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FolderRulesFile {
    version: u32,
    next_id: u64,
    rules: Vec<FolderRule>,
}

impl Default for FolderRulesFile {
    fn default() -> Self {
        Self {
            version: STORE_VERSION,
            next_id: 1,
            rules: Vec::new(),
        }
    }
}

/// Returns `true` when `path` is a filesystem root or OS system directory that rules may never
/// read from or write to.
#[must_use]
pub fn is_forbidden_system_dir(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    let normalized = path.to_string_lossy().replace('\\', "/");
    let lower = normalized.trim_end_matches('/').to_ascii_lowercase();
    if lower.is_empty() || lower == "/" || (lower.len() == 2 && lower.ends_with(':')) {
        return true;
    }
    let forbidden = [
        "/system",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/var",
        "/proc",
        "/sys",
        "/dev",
        "/library",
        "c:/windows",
        "c:/program files",
        "c:/program files (x86)",
        "c:/programdata",
    ];
    if forbidden.iter().any(|prefix| {
        lower == *prefix
            || lower
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    }) {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        let linux_prefixes = [
            "/lib", "/lib64", "/boot", "/efi", "/root", "/run", "/srv", "/opt",
        ];
        if linux_prefixes.iter().any(|prefix| {
            let under = lower == *prefix
                || lower
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'));
            // Removable drives are mounted for the user below `/run/media`.
            under && !(*prefix == "/run" && lower.starts_with("/run/media/"))
        }) {
            return true;
        }
    }
    false
}

/// Validates that a rule directory path is absolute, contains no `..` traversal, and is not a
/// forbidden OS system directory.
pub fn validate_rule_dir(path: &Path) -> Result<PathBuf, Error> {
    if !path.is_absolute()
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || is_forbidden_system_dir(path)
    {
        return Err(Error::InvalidArgument {
            what: "folder_rule_dir",
        });
    }
    Ok(path.to_path_buf())
}

fn validate_action(action: &RuleAction) -> Result<(), Error> {
    match action {
        RuleAction::MoveTo { dest_dir } | RuleAction::CopyTo { dest_dir } => {
            validate_rule_dir(dest_dir)?;
            Ok(())
        }
        RuleAction::RenamePrefix { prefix } => {
            if prefix.is_empty()
                || prefix.len() > 64
                || prefix.contains(['/', '\\', '\0'])
                || prefix.contains("..")
            {
                return Err(Error::InvalidArgument {
                    what: "folder_rule_prefix",
                });
            }
            Ok(())
        }
    }
}

#[derive(Debug)]
struct InnerState {
    file: FolderRulesFile,
    last_undo: Vec<UndoOp>,
}

/// Shared persistent state for rule-based folder automation.
pub struct FolderRulesState {
    store: JsonStoreFile,
    undo_path: PathBuf,
    clock: Arc<CoreClock>,
    search: Arc<Shared>,
    inner: Mutex<InnerState>,
}

impl std::fmt::Debug for FolderRulesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = lock(&self.inner);
        f.debug_struct("FolderRulesState")
            .field("path", &self.store.path())
            .field("rules", &inner.file.rules.len())
            .field("undo_len", &inner.last_undo.len())
            .finish_non_exhaustive()
    }
}

impl FolderRulesState {
    /// Creates or loads `<data_dir>/folder_rules.json`.
    #[must_use]
    pub(crate) fn new(data_dir: &Path, clock: Arc<CoreClock>, search: Arc<Shared>) -> Self {
        let store = JsonStoreFile::new(data_dir.join(STORE_FILE_NAME), "folder_rules");
        let file = store
            .load::<FolderRulesFile>()
            .map_or_default(sanitize_store);
        let undo_path = data_dir.join(UNDO_FILE_NAME);
        let last_undo = load_undo_journal(&undo_path);
        Self {
            store,
            undo_path,
            clock,
            search,
            inner: Mutex::new(InnerState { file, last_undo }),
        }
    }

    /// Checked before any change in memory: a rules file that could neither be read nor moved
    /// aside still holds the user's rules, and saving would replace them.
    fn ensure_store_writable(&self) -> Result<(), Error> {
        if !self.store.is_save_blocked() {
            return Ok(());
        }
        Err(Error::Io {
            context: "saving folder rules over a rules file that could not be read",
            source: io::Error::other("the rules file could not be read or moved aside"),
        })
    }

    fn save_rules(&self, snapshot: &FolderRulesFile) -> Result<(), Error> {
        let json = serde_json::to_vec_pretty(snapshot).map_err(|e| Error::Internal {
            message: format!("serializing folder rules: {e}"),
        })?;
        self.store.replace(&json).map_err(|source| Error::Io {
            context: "replacing folder rules file",
            source,
        })
    }

    /// Makes `ops` the undo target in memory and on disk. Memory is set first so it matches the
    /// disk even when the write fails.
    fn store_undo(&self, ops: &[UndoOp]) -> Result<(), Error> {
        lock(&self.inner).last_undo = ops.to_vec();
        let journal = UndoJournalFile {
            version: STORE_VERSION,
            ops: ops.to_vec(),
        };
        write_json_atomic(&self.undo_path, &journal)
    }

    /// Returns all persisted rules.
    #[must_use]
    pub fn list_rules(&self) -> Vec<FolderRule> {
        lock(&self.inner).file.rules.clone()
    }

    /// Number of operations recorded in the most recent undo batch.
    #[must_use]
    pub fn undo_count(&self) -> usize {
        lock(&self.inner).last_undo.len()
    }

    /// Adds a validated rule and persists it.
    pub fn add_rule(&self, mut rule: FolderRule) -> Result<FolderRule, Error> {
        self.ensure_store_writable()?;
        let trimmed = rule.name.trim().to_owned();
        if trimmed.is_empty() {
            return Err(Error::InvalidArgument {
                what: "folder_rule_name",
            });
        }
        rule.name = trimmed;
        validate_rule_dir(&rule.source_dir)?;
        validate_action(&rule.action)?;
        rule.extensions = rule
            .extensions
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();

        let (snapshot, created) = {
            let mut inner = lock(&self.inner);
            if inner.file.rules.len() >= MAX_FOLDER_RULES {
                return Err(Error::InvalidArgument {
                    what: "folder_rules_limit",
                });
            }
            let id = format!("rule-{}", inner.file.next_id);
            inner.file.next_id = inner.file.next_id.saturating_add(1);
            rule.id = id;
            inner.file.rules.push(rule.clone());
            (inner.file.clone(), rule)
        };
        self.save_rules(&snapshot)?;
        self.search.mark_stale();
        Ok(created)
    }

    /// Toggles `enabled` for `id`, returning the new state.
    pub fn toggle_rule(&self, id: &str) -> Result<bool, Error> {
        self.ensure_store_writable()?;
        let (snapshot, enabled) = {
            let mut inner = lock(&self.inner);
            let Some(rule) = inner.file.rules.iter_mut().find(|r| r.id == id) else {
                return Err(Error::NotFound {
                    what: "folder_rule",
                });
            };
            rule.enabled = !rule.enabled;
            let enabled = rule.enabled;
            (inner.file.clone(), enabled)
        };
        self.save_rules(&snapshot)?;
        self.search.mark_stale();
        Ok(enabled)
    }

    /// Removes the rule with `id`.
    pub fn remove_rule(&self, id: &str) -> Result<(), Error> {
        self.ensure_store_writable()?;
        let snapshot = {
            let mut inner = lock(&self.inner);
            let before = inner.file.rules.len();
            inner.file.rules.retain(|r| r.id != id);
            if inner.file.rules.len() == before {
                return Err(Error::NotFound {
                    what: "folder_rule",
                });
            }
            inner.file.clone()
        };
        self.save_rules(&snapshot)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Computes a non-destructive dry-run plan across all enabled rules.
    #[must_use]
    pub fn preview_all(&self) -> Vec<PlannedOp> {
        let rules = lock(&self.inner).file.rules.clone();
        let now_ms = self.clock.now_ms();
        let mut planned = Vec::new();
        for rule in &rules {
            if !rule.enabled {
                continue;
            }
            plan_rule(rule, now_ms, &mut planned);
            if planned.len() >= MAX_PLANNED_OPS {
                break;
            }
        }
        planned.truncate(MAX_PLANNED_OPS);
        planned
    }

    /// Computes a non-destructive dry-run plan for a single rule by `id`.
    pub fn preview_rule(&self, id: &str) -> Result<Vec<PlannedOp>, Error> {
        let rule = lock(&self.inner)
            .file
            .rules
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or(Error::NotFound {
                what: "folder_rule",
            })?;
        let mut planned = Vec::new();
        plan_rule(&rule, self.clock.now_ms(), &mut planned);
        planned.truncate(MAX_PLANNED_OPS);
        Ok(planned)
    }

    /// Executes all planned operations across enabled rules and records an undo batch.
    pub fn execute_all(&self) -> Result<ExecutionSummary, Error> {
        let planned = self.preview_all();
        self.apply_planned(&planned)
    }

    /// Executes one rule by `id` and records an undo batch.
    pub fn execute_rule(&self, id: &str) -> Result<ExecutionSummary, Error> {
        let planned = self.preview_rule(id)?;
        self.apply_planned(&planned)
    }

    fn apply_planned(&self, planned: &[PlannedOp]) -> Result<ExecutionSummary, Error> {
        let mut summary = ExecutionSummary {
            applied: 0,
            skipped: 0,
        };
        let outcome = self.apply_each(planned, &mut summary);
        // Files that moved before an error changed what the rows show.
        if summary.applied > 0 {
            self.search.mark_stale();
        }
        outcome.map(|()| summary)
    }

    fn apply_each(
        &self,
        planned: &[PlannedOp],
        summary: &mut ExecutionSummary,
    ) -> Result<(), Error> {
        let mut batch = UndoBatch {
            ops: Vec::new(),
            previous: lock(&self.inner).last_undo.clone(),
        };
        for op in planned {
            if op.dst.exists() {
                summary.skipped += 1;
                continue;
            }
            if let Some(parent) = op.dst.parent() {
                if is_forbidden_system_dir(parent) {
                    summary.skipped += 1;
                    continue;
                }
                fs::create_dir_all(parent).map_err(|source| Error::Io {
                    context: "creating folder rule destination",
                    source,
                })?;
            }
            if self.apply_one(op, &mut batch)? {
                summary.applied += 1;
            } else {
                summary.skipped += 1;
            }
        }
        Ok(())
    }

    /// Runs one planned op with the undo journal kept in step with the disk, so a run that stops
    /// halfway can still be undone. Returns `false` when a file appeared at the target since
    /// planning: nothing is ever replaced.
    fn apply_one(&self, op: &PlannedOp, batch: &mut UndoBatch) -> Result<bool, Error> {
        if op.is_copy {
            // A copy is journaled only once it exists: undoing a copy deletes its target, so an
            // entry for a copy that never happened could delete someone else's file.
            return match no_clobber::copy_no_clobber(&op.src, &op.dst) {
                Ok(_) => {
                    batch.ops.push(UndoOp {
                        copy_stamp: CopyStamp::of(&op.dst),
                        ..UndoOp::of(op)
                    });
                    self.store_undo(batch.current())?;
                    Ok(true)
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(false),
                Err(source) => Err(Error::Io {
                    context: "copying file for folder rule",
                    source,
                }),
            };
        }
        // A move is journaled before it happens, so a crash right after it still leaves it
        // undoable; an entry whose move never happened is skipped by undo.
        batch.ops.push(UndoOp::of(op));
        self.store_undo(batch.current())?;
        let Err(err) = no_clobber::move_file_no_clobber(&op.src, &op.dst) else {
            return Ok(true);
        };
        batch.ops.pop();
        // The move error is the one to report; a journal left with this entry is still safe.
        let _ = self.store_undo(batch.current());
        if err.kind() == io::ErrorKind::AlreadyExists {
            return Ok(false);
        }
        Err(Error::Io {
            context: "moving file for folder rule",
            source: err,
        })
    }

    /// Reverses the most recent executed batch (moves files back / removes copies).
    pub fn undo_last(&self) -> Result<usize, Error> {
        let mut ops = lock(&self.inner).last_undo.clone();
        if ops.is_empty() {
            return Err(Error::NotFound {
                what: "folder_rule_undo",
            });
        }
        let mut undone = 0usize;
        let outcome = self.undo_ops(&mut ops, &mut undone);
        self.search.mark_stale();
        outcome.map(|()| undone)
    }

    /// Undoes `ops` newest first, shrinking the journal after each one so an undo that stops
    /// halfway keeps exactly the entries it has not reversed yet.
    fn undo_ops(&self, ops: &mut Vec<UndoOp>, undone: &mut usize) -> Result<(), Error> {
        while let Some(op) = ops.last() {
            if undo_one(op)? {
                *undone += 1;
            }
            ops.pop();
            self.store_undo(ops)?;
        }
        Ok(())
    }
}

/// Reverses one journaled op; `false` when there was nothing left to reverse.
fn undo_one(op: &UndoOp) -> Result<bool, Error> {
    if op.is_copy {
        // The journal outlives restarts, so the file at `dst` may since have been edited or
        // replaced by the user; only the untouched copy is deleted, and anything else is kept.
        if op.copy_stamp.is_none() || CopyStamp::of(&op.dst) != op.copy_stamp {
            return Ok(false);
        }
        fs::remove_file(&op.dst).map_err(|source| Error::Io {
            context: "undoing folder rule copy",
            source,
        })?;
        return Ok(true);
    }
    if !op.dst.exists() || op.src.exists() {
        return Ok(false);
    }
    no_clobber::move_file_no_clobber(&op.dst, &op.src).map_err(|source| Error::Io {
        context: "undoing folder rule move",
        source,
    })?;
    Ok(true)
}

fn plan_rule(rule: &FolderRule, now_ms: i64, out: &mut Vec<PlannedOp>) {
    if validate_rule_dir(&rule.source_dir).is_err() || validate_action(&rule.action).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(&rule.source_dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            (!ft.is_symlink() && ft.is_file()).then(|| e.path())
        })
        .collect();
    files.sort();

    for src in files {
        if out.len() >= MAX_PLANNED_OPS {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&src) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        if !matches_rule(rule, &src, &meta, now_ms) {
            continue;
        }
        let Some(file_name) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let (dst, is_copy) = match &rule.action {
            RuleAction::MoveTo { dest_dir } => (dest_dir.join(file_name), false),
            RuleAction::CopyTo { dest_dir } => (dest_dir.join(file_name), true),
            RuleAction::RenamePrefix { prefix } => {
                if file_name.starts_with(prefix) {
                    continue;
                }
                (rule.source_dir.join(format!("{prefix}{file_name}")), false)
            }
        };
        if dst == src {
            continue;
        }
        out.push(PlannedOp {
            rule_id: rule.id.clone(),
            rule_name: rule.name.clone(),
            verb: rule.action.verb(),
            src,
            dst,
            is_copy,
        });
    }
}

fn matches_rule(rule: &FolderRule, path: &Path, meta: &fs::Metadata, now_ms: i64) -> bool {
    if !rule.extensions.is_empty() {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !ext.is_some_and(|e| rule.extensions.contains(&e)) {
            return false;
        }
    }
    if let Some(needle) = &rule.name_contains
        && !needle.is_empty()
    {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !name.contains(&needle.to_ascii_lowercase()) {
            return false;
        }
    }
    let len = meta.len();
    if rule.min_bytes.is_some_and(|min| len < min) {
        return false;
    }
    if rule.max_bytes.is_some_and(|max| len > max) {
        return false;
    }
    if let Some(min_age_secs) = rule.min_age_secs {
        let Ok(modified) = meta.modified() else {
            return false;
        };
        let now_sys = if now_ms > 0 {
            UNIX_EPOCH + Duration::from_millis(u64::try_from(now_ms).unwrap_or(0))
        } else {
            SystemTime::now()
        };
        let age_secs = now_sys.duration_since(modified).map_or(0, |d| d.as_secs());
        if age_secs < min_age_secs {
            return false;
        }
    }
    true
}

fn sanitize_store(mut parsed: FolderRulesFile) -> FolderRulesFile {
    parsed.rules.retain(|r| {
        !r.id.is_empty()
            && !r.name.trim().is_empty()
            && validate_rule_dir(&r.source_dir).is_ok()
            && validate_action(&r.action).is_ok()
    });
    if parsed.rules.len() > MAX_FOLDER_RULES {
        parsed.rules.truncate(MAX_FOLDER_RULES);
    }
    if parsed.next_id == 0 {
        parsed.next_id = parsed.rules.len() as u64 + 1;
    }
    parsed.version = STORE_VERSION;
    parsed
}

/// Reads the undo journal of the last run. A journal that cannot be read only costs the undo, so
/// it starts empty; entries that point into a system folder are dropped like rules that do.
fn load_undo_journal(path: &Path) -> Vec<UndoOp> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            warn!(target: "flash::core", kind = ?err.kind(), "folder rules undo journal unreadable");
            return Vec::new();
        }
    };
    let Ok(journal) = serde_json::from_slice::<UndoJournalFile>(&bytes) else {
        warn!(target: "flash::core", "folder rules undo journal could not be parsed");
        return Vec::new();
    };
    let mut ops = journal.ops;
    ops.retain(|op| [&op.src, &op.dst].iter().all(|p| is_safe_journal_path(p)));
    ops
}

fn is_safe_journal_path(path: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| validate_rule_dir(parent).is_ok())
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            context: "creating folder rules directory",
            source,
        })?;
    }
    let json = serde_json::to_vec_pretty(value).map_err(|e| Error::Internal {
        message: format!("serializing folder rules: {e}"),
    })?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|source| Error::Io {
        context: "writing folder rules temp file",
        source,
    })?;
    fs::rename(&tmp, path).map_err(|source| Error::Io {
        context: "replacing folder rules file",
        source,
    })?;
    Ok(())
}
