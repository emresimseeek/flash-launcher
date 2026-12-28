//! RAM-only multi-file buffer state and last-batch-rename undo store.
//!
//! Holds user-selected file and folder paths strictly in memory (nothing written to `flash.db` or
//! disk). Enforces existence checks, deduplication, macOS `SF_DATALESS` cloud-placeholder refusal,
//! and system-root guards so neither the buffer nor batch rename can touch OS roots or trigger
//! unwanted iCloud downloads.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::search::Shared;
use crate::sync::lock;

/// Maximum number of paths held in the RAM-only file buffer at once.
pub const FILE_BUFFER_MAX_ITEMS: usize = 2_000;

/// `SF_DATALESS` from `<sys/stat.h>` on macOS: data lives only in the cloud.
#[cfg(target_os = "macos")]
const SF_DATALESS: u32 = 0x4000_0000;

/// Result of attempting to add one path to the buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferAddOutcome {
    /// Path was added to the buffer.
    Added,
    /// Path was already present in the buffer.
    Duplicate,
    /// Path was skipped because it does not exist on disk.
    Missing,
    /// Path was refused because it is a dataless cloud placeholder.
    Dataless,
    /// Path was refused because it is invalid or a protected system path.
    Protected,
    /// Buffer reached [`FILE_BUFFER_MAX_ITEMS`].
    Full,
}

/// Summary of adding a batch of paths (for example from Finder / Explorer Selection).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BufferAddBatch {
    /// Newly added paths.
    pub added: usize,
    /// Paths already in the buffer.
    pub duplicates: usize,
    /// Paths skipped (missing, dataless, protected, or over capacity).
    pub skipped: usize,
    /// Total items in the buffer after the batch.
    pub total: usize,
}

/// Outcome of toggling one path in the buffer from a file row action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferToggleOutcome {
    /// Added to the buffer; carries the new total count.
    Added(usize),
    /// Removed from the buffer; carries the new total count.
    Removed(usize),
    /// Refused or skipped; carries the reason.
    Skipped(BufferAddOutcome),
}

#[derive(Default)]
struct BufferInner {
    items: Vec<PathBuf>,
    /// Reverse `(new_path, old_path)` pairs from the most recent batch rename.
    last_rename: Option<Vec<(PathBuf, PathBuf)>>,
}

/// Thread-safe RAM-only multi-file buffer shared across file plugins, `FileBufferPlugin`, and
/// `BatchRenamePlugin`.
pub struct FileBufferState {
    inner: Mutex<BufferInner>,
    notices: Option<Arc<Shared>>,
}

impl Default for FileBufferState {
    fn default() -> Self {
        Self::new(None)
    }
}

impl std::fmt::Debug for FileBufferState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let len = self.len();
        f.debug_struct("FileBufferState")
            .field("len", &len)
            .finish_non_exhaustive()
    }
}

impl FileBufferState {
    /// Creates an empty RAM-only buffer state.
    #[must_use]
    pub(crate) fn new(notices: Option<Arc<Shared>>) -> Self {
        Self {
            inner: Mutex::new(BufferInner::default()),
            notices,
        }
    }

    /// Number of currently buffered items.
    #[must_use]
    pub fn len(&self) -> usize {
        lock(&self.inner).items.len()
    }

    /// True when the buffer holds no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True when `path` is currently present in the buffer.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        let key = normalized_key(path);
        let guard = lock(&self.inner);
        guard.items.iter().any(|p| normalized_key(p) == key)
    }

    /// Returns a cloned snapshot of buffered paths in insertion order.
    #[must_use]
    pub fn snapshot(&self) -> Vec<PathBuf> {
        lock(&self.inner).items.clone()
    }

    /// Attempts to add a single path after checking safety, existence, datalessness, and dedup.
    pub fn add_path(&self, path: &Path) -> BufferAddOutcome {
        let cleaned = clean_path(path);
        if let Some(reason) = validate_buffer_candidate(&cleaned) {
            return reason;
        }
        let key = normalized_key(&cleaned);
        let mut guard = lock(&self.inner);
        if guard.items.iter().any(|p| normalized_key(p) == key) {
            return BufferAddOutcome::Duplicate;
        }
        if guard.items.len() >= FILE_BUFFER_MAX_ITEMS {
            return BufferAddOutcome::Full;
        }
        guard.items.push(cleaned);
        drop(guard);
        self.notify_stale();
        BufferAddOutcome::Added
    }

    /// Attempts to add every path in `paths`, deduplicating and skipping unsafe/missing entries.
    pub fn add_many(&self, paths: &[PathBuf]) -> BufferAddBatch {
        let mut summary = BufferAddBatch::default();
        let mut changed = false;
        let mut guard = lock(&self.inner);
        for raw in paths {
            let cleaned = clean_path(raw);
            if validate_buffer_candidate(&cleaned).is_some() {
                summary.skipped += 1;
                continue;
            }
            let key = normalized_key(&cleaned);
            if guard.items.iter().any(|p| normalized_key(p) == key) {
                summary.duplicates += 1;
                continue;
            }
            if guard.items.len() >= FILE_BUFFER_MAX_ITEMS {
                summary.skipped += 1;
                continue;
            }
            guard.items.push(cleaned);
            summary.added += 1;
            changed = true;
        }
        summary.total = guard.items.len();
        drop(guard);
        if changed {
            self.notify_stale();
        }
        summary
    }

    /// Removes `path` from the buffer if present; returns `true` when removed.
    pub fn remove_path(&self, path: &Path) -> bool {
        let key = normalized_key(path);
        let mut guard = lock(&self.inner);
        let before = guard.items.len();
        guard.items.retain(|p| normalized_key(p) != key);
        let removed = guard.items.len() != before;
        drop(guard);
        if removed {
            self.notify_stale();
        }
        removed
    }

    /// Adds `path` if absent or removes it if already present.
    pub fn toggle_path(&self, path: &Path) -> BufferToggleOutcome {
        let cleaned = clean_path(path);
        let key = normalized_key(&cleaned);
        let mut guard = lock(&self.inner);
        if let Some(pos) = guard.items.iter().position(|p| normalized_key(p) == key) {
            guard.items.remove(pos);
            let total = guard.items.len();
            drop(guard);
            self.notify_stale();
            return BufferToggleOutcome::Removed(total);
        }
        drop(guard);
        match self.add_path(&cleaned) {
            BufferAddOutcome::Added => BufferToggleOutcome::Added(self.len()),
            other => BufferToggleOutcome::Skipped(other),
        }
    }

    /// Empties all buffered items and returns how many were cleared.
    pub fn clear(&self) -> usize {
        let mut guard = lock(&self.inner);
        let count = guard.items.len();
        guard.items.clear();
        drop(guard);
        if count > 0 {
            self.notify_stale();
        }
        count
    }

    /// Replaces buffered paths according to `(old_path, new_path)` moves without touching undo.
    pub fn update_moved_paths(&self, moves: &[(PathBuf, PathBuf)]) {
        if moves.is_empty() {
            return;
        }
        let mut guard = lock(&self.inner);
        for item in &mut guard.items {
            let key = normalized_key(item);
            if let Some((_, dst)) = moves.iter().find(|(src, _)| normalized_key(src) == key) {
                *item = clean_path(dst);
            }
        }
        drop(guard);
        self.notify_stale();
    }

    /// Updates buffered paths after a batch rename and records the reverse mapping for Undo.
    pub fn record_batch_rename(&self, moves: &[(PathBuf, PathBuf)]) {
        if moves.is_empty() {
            return;
        }
        let reverse: Vec<(PathBuf, PathBuf)> = moves
            .iter()
            .map(|(src, dst)| (clean_path(dst), clean_path(src)))
            .collect();
        let mut guard = lock(&self.inner);
        for item in &mut guard.items {
            let key = normalized_key(item);
            if let Some((_, dst)) = moves.iter().find(|(src, _)| normalized_key(src) == key) {
                *item = clean_path(dst);
            }
        }
        guard.last_rename = Some(reverse);
        drop(guard);
        self.notify_stale();
    }

    /// Number of file renames available to undo, or `0` if none.
    #[must_use]
    pub fn undo_count(&self) -> usize {
        lock(&self.inner).last_rename.as_ref().map_or(0, Vec::len)
    }

    /// Returns a clone of the stored reverse `(current_path, original_path)` rename pairs.
    #[must_use]
    pub fn peek_undo(&self) -> Option<Vec<(PathBuf, PathBuf)>> {
        lock(&self.inner).last_rename.clone()
    }

    /// Applies an undo result to buffered paths and clears the stored undo map.
    pub fn commit_undo(&self, restored: &[(PathBuf, PathBuf)]) {
        let mut guard = lock(&self.inner);
        for item in &mut guard.items {
            let key = normalized_key(item);
            if let Some((_, old)) = restored.iter().find(|(cur, _)| normalized_key(cur) == key) {
                *item = clean_path(old);
            }
        }
        guard.last_rename = None;
        drop(guard);
        self.notify_stale();
    }

    fn notify_stale(&self) {
        if let Some(shared) = &self.notices {
            shared.mark_stale();
        }
    }
}

/// True when `meta` carries the macOS `SF_DATALESS` cloud-placeholder flag.
#[must_use]
pub fn is_dataless(meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        meta.st_flags() & SF_DATALESS != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = meta;
        false
    }
}

/// Strips redundant trailing separators while preserving filesystem roots (`/` or `C:\`).
#[must_use]
pub fn clean_path(path: &Path) -> PathBuf {
    let Some(s) = path.to_str() else {
        return path.to_path_buf();
    };
    if s.is_empty() || s == "/" || s == "\\" {
        return path.to_path_buf();
    }
    if cfg!(windows) {
        let bytes = s.as_bytes();
        if bytes.len() == 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return path.to_path_buf();
        }
    }
    let trimmed = s.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        PathBuf::from("/")
    } else if cfg!(windows)
        && trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        PathBuf::from(format!("{trimmed}\\"))
    } else {
        PathBuf::from(trimmed)
    }
}

/// Platform-aware path comparison key (case-insensitive on macOS and Windows).
#[must_use]
pub fn normalized_key(path: &Path) -> String {
    let cleaned = clean_path(path);
    let raw = cleaned.to_string_lossy();
    if cfg!(target_os = "windows") {
        raw.replace('/', "\\").to_lowercase()
    } else if cfg!(target_os = "macos") {
        raw.to_lowercase()
    } else {
        raw.into_owned()
    }
}

/// Platform-aware single-filename comparison key for sibling collision detection.
#[must_use]
pub fn normalized_filename_key(name: &str) -> String {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

/// Returns `true` for OS roots and protected system directories that must never be buffered,
/// renamed, or moved as a target.
#[must_use]
pub fn is_protected_system_path(path: &Path) -> bool {
    let Some(raw) = path.to_str() else {
        return true;
    };
    if raw.is_empty() || raw.as_bytes().contains(&0) || !path.is_absolute() {
        return true;
    }
    if path.parent().is_none() {
        return true;
    }
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return true;
    }

    // Unix system subtrees (the subtree itself and everything inside it).
    for subtree in [
        "/System",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/private/etc",
        "/dev",
        "/cores",
    ] {
        if unix_path_is_or_under(trimmed, subtree) {
            return true;
        }
    }
    // Unix exact top-level directories (cannot buffer `/Users` or `/tmp` itself, though files inside
    // `/Users/...` or `/tmp/...` are normal user/test files).
    for exact in [
        "/Library",
        "/Applications",
        "/Volumes",
        "/Users",
        "/var",
        "/private",
        "/private/var",
        "/tmp",
        "/private/tmp",
    ] {
        if trimmed.eq_ignore_ascii_case(exact) {
            return true;
        }
    }
    #[cfg(target_os = "linux")]
    {
        for subtree in [
            "/lib", "/lib64", "/boot", "/efi", "/proc", "/sys", "/run", "/root", "/srv", "/opt",
        ] {
            // Removable drives are mounted for the user below `/run/media`.
            if unix_path_is_or_under(trimmed, subtree)
                && !(subtree == "/run" && trimmed.starts_with("/run/media/"))
            {
                return true;
            }
        }
        for exact in ["/home", "/mnt", "/media"] {
            if trimmed == exact {
                return true;
            }
        }
    }

    // Windows drive roots and system subtrees.
    let lower = trimmed.replace('/', "\\").to_ascii_lowercase();
    if lower.len() == 2 && lower.as_bytes()[0].is_ascii_alphabetic() && lower.as_bytes()[1] == b':'
    {
        return true;
    }
    for win_sub in [
        "c:\\windows",
        "c:\\program files",
        "c:\\program files (x86)",
    ] {
        if lower == win_sub || lower.starts_with(&format!("{win_sub}\\")) {
            return true;
        }
    }
    for win_exact in ["c:\\users", "c:\\programdata"] {
        if lower == win_exact {
            return true;
        }
    }
    false
}

fn unix_path_is_or_under(trimmed: &str, prefix: &str) -> bool {
    if trimmed.eq_ignore_ascii_case(prefix) {
        return true;
    }
    trimmed.len() > prefix.len()
        && trimmed.is_char_boundary(prefix.len())
        && trimmed[..prefix.len()].eq_ignore_ascii_case(prefix)
        && trimmed.as_bytes()[prefix.len()] == b'/'
}

/// Validates a candidate path before adding it to the buffer or acting on it.
///
/// Returns `None` when the path is safe, exists on disk, and is not a dataless cloud placeholder.
#[must_use]
pub fn validate_buffer_candidate(path: &Path) -> Option<BufferAddOutcome> {
    if is_protected_system_path(path) {
        return Some(BufferAddOutcome::Protected);
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Some(BufferAddOutcome::Missing);
    };
    if is_dataless(&meta) {
        return Some(BufferAddOutcome::Dataless);
    }
    None
}
