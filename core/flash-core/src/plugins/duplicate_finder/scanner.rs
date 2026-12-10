//! Pure-Rust 3-stage BLAKE3 duplicate file scanner with strict safety bounds:
//! 1. Exact file size grouping (`>= 1` byte; unique sizes eliminated immediately), keeping one
//!    path per physical file so hard links and files reached twice are never their own copies.
//! 2. Partial BLAKE3 digest of first 8 KiB + last 8 KiB.
//! 3. Full streaming BLAKE3 digest for zero false positives.
//!
//! Skips symlinks, hidden dotfiles/dotdirs, `.git`/`node_modules`/`target`, and macOS
//! `SF_DATALESS` cloud placeholders. Never deletes the last remaining original copy.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::identity::FileIdentity;
use crate::error::Error;

/// Maximum files walked in one scan so huge trees stay bounded.
pub const MAX_SCAN_FILES: usize = 20_000;
/// Maximum directory entries of any kind looked at in one scan: a tree with many entries but few
/// qualifying files (a filesystem root typed as the folder) must still end.
pub const MAX_SCAN_ENTRIES: usize = 200_000;
/// Maximum bytes read for hashing in one scan (4 GiB); past it the scan reports only the groups
/// it fully verified.
pub const MAX_HASHED_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Maximum directory nesting depth from each root.
pub const MAX_SCAN_DEPTH: usize = 12;
/// Partial-hash chunk size at the start and end of each file (8 KiB).
const PARTIAL_CHUNK_BYTES: usize = 8 * 1024;
/// Streaming buffer size for full BLAKE3 hashing (64 KiB).
const STREAM_BUF_BYTES: usize = 64 * 1024;

/// Directory names skipped during recursive duplicate scans.
const SKIP_DIRS: [&str; 6] = [".git", "node_modules", "target", ".hg", ".svn", ".Trash"];

#[cfg(target_os = "macos")]
const SF_DATALESS: u32 = 0x4000_0000;

/// One file inside a verified duplicate group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFile {
    /// Absolute path on disk.
    pub path: PathBuf,
    /// Exact byte length.
    pub size: u64,
    /// Last-modified timestamp in whole Unix seconds (0 if unavailable).
    pub modified_secs: u64,
    /// True for the oldest surviving copy in the group (protected from deletion).
    pub is_original: bool,
}

/// Verified group of two or more byte-identical files sharing one BLAKE3 digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// Full 64-character lowercase hex BLAKE3 digest.
    pub hash_hex: String,
    /// Exact byte size of each file in the group.
    pub size: u64,
    /// Files sorted oldest-first; index 0 is `Original`, indices `1..` are `Duplicate`.
    pub files: Vec<DuplicateFile>,
    /// Bytes reclaimable by deleting all duplicates while keeping the original.
    pub reclaimable_bytes: u64,
}

/// Summary of one 3-stage duplicate scan across one or more root directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateScanReport {
    /// Directories scanned.
    pub roots: Vec<PathBuf>,
    /// Total candidate regular files visited.
    pub files_scanned: usize,
    /// True when the scan hit one of its [`ScanLimits`] and stopped early.
    pub truncated: bool,
    /// Verified duplicate groups sorted by reclaimable bytes descending.
    pub groups: Vec<DuplicateGroup>,
    /// Total number of removable duplicate files across all groups.
    pub total_duplicates: usize,
    /// Total bytes reclaimable across all groups.
    pub total_reclaimable_bytes: u64,
}

/// The caps of one scan; each is clamped to its `MAX_*` constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanLimits {
    /// Most regular files taken as candidates.
    pub max_files: usize,
    /// Most directory entries looked at while walking.
    pub max_entries: usize,
    /// Most bytes read for hashing.
    pub max_hashed_bytes: u64,
}

impl ScanLimits {
    /// The caps every real scan uses.
    pub const DEFAULT: Self = Self {
        max_files: MAX_SCAN_FILES,
        max_entries: MAX_SCAN_ENTRIES,
        max_hashed_bytes: MAX_HASHED_BYTES,
    };
}

#[derive(Clone)]
struct WalkCandidate {
    path: PathBuf,
    size: u64,
    modified_secs: u64,
}

/// One scan's spending against its caps, and the caller's stop signal.
struct ScanBudget<'c> {
    limits: ScanLimits,
    entries_seen: usize,
    hashed_bytes: u64,
    truncated: bool,
    is_cancelled: &'c dyn Fn() -> bool,
}

impl<'c> ScanBudget<'c> {
    fn new(limits: ScanLimits, is_cancelled: &'c dyn Fn() -> bool) -> Self {
        Self {
            limits: ScanLimits {
                max_files: limits.max_files.clamp(1, MAX_SCAN_FILES),
                max_entries: limits.max_entries.clamp(1, MAX_SCAN_ENTRIES),
                max_hashed_bytes: limits.max_hashed_bytes.min(MAX_HASHED_BYTES),
            },
            entries_seen: 0,
            hashed_bytes: 0,
            truncated: false,
            is_cancelled,
        }
    }

    /// `None` once the caller gave up, so `?` ends the scan with nothing to keep.
    fn proceed(&self) -> Option<()> {
        (!(self.is_cancelled)()).then_some(())
    }

    /// Takes `bytes` from the hashing cap; false, and the scan marked truncated, when it would
    /// overrun it.
    fn reserve_hash(&mut self, bytes: u64) -> bool {
        let next = self.hashed_bytes.saturating_add(bytes);
        if next > self.limits.max_hashed_bytes {
            self.truncated = true;
            return false;
        }
        self.hashed_bytes = next;
        true
    }
}

type PartialGroups = HashMap<(u64, [u8; 32]), Vec<WalkCandidate>>;
type FullGroups = HashMap<(u64, String), Vec<WalkCandidate>>;

/// Returns default user directories (`Downloads`, `Desktop`, `Pictures`) that currently exist.
#[must_use]
pub fn default_scan_roots() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    ["Downloads", "Desktop", "Pictures"]
        .into_iter()
        .map(|sub| home.join(sub))
        .filter(|p| p.is_dir())
        .collect()
}

/// Runs the 3-stage BLAKE3 duplicate scan across `roots` within `limits`. `is_cancelled` is asked
/// before every directory entry, file and hashed chunk; once it answers true the scan returns
/// `None`, while a scan stopped by a cap returns what it verified with `truncated` set.
#[must_use]
pub fn scan_duplicates(
    roots: &[PathBuf],
    limits: ScanLimits,
    is_cancelled: &dyn Fn() -> bool,
) -> Option<DuplicateScanReport> {
    let mut budget = ScanBudget::new(limits, is_cancelled);
    let candidates = collect_candidates(roots, &mut budget)?;
    let files_scanned = candidates.len();
    let by_size = distinct_files_by_size(candidates, &budget)?;
    let by_partial = group_by_partial(by_size, &mut budget)?;
    let by_full = group_by_full(by_partial, &mut budget)?;
    let groups = verified_groups(by_full);

    let total_duplicates: usize = groups.iter().map(|g| g.files.len().saturating_sub(1)).sum();
    let total_reclaimable_bytes: u64 = groups
        .iter()
        .fold(0u64, |acc, g| acc.saturating_add(g.reclaimable_bytes));
    Some(DuplicateScanReport {
        roots: roots.to_vec(),
        files_scanned,
        truncated: budget.truncated,
        groups,
        total_duplicates,
        total_reclaimable_bytes,
    })
}

// Oldest file first, tie-broken lexicographically by path for determinism.
fn oldest_first(a: &WalkCandidate, b: &WalkCandidate) -> Ordering {
    a.modified_secs
        .cmp(&b.modified_secs)
        .then_with(|| a.path.cmp(&b.path))
}

/// Stage 1: groups candidates by exact size and keeps the sizes that still hold two distinct
/// physical files.
fn distinct_files_by_size(
    candidates: Vec<WalkCandidate>,
    budget: &ScanBudget<'_>,
) -> Option<Vec<(u64, Vec<WalkCandidate>)>> {
    let mut by_size: HashMap<u64, Vec<WalkCandidate>> = HashMap::new();
    for item in candidates {
        by_size.entry(item.size).or_default().push(item);
    }
    let mut kept = Vec::new();
    for (size, bucket) in by_size {
        if bucket.len() < 2 {
            continue;
        }
        let distinct = distinct_files(bucket, budget)?;
        if distinct.len() >= 2 {
            kept.push((size, distinct));
        }
    }
    Some(kept)
}

/// Keeps one path per physical file, the oldest, so a hard link or a file reached through two
/// roots is never offered as a copy of itself. A file whose identity cannot be read is left out:
/// it cannot be told apart from the others. The identities, open handles on Windows, live only
/// while this one size group is checked.
fn distinct_files(
    mut bucket: Vec<WalkCandidate>,
    budget: &ScanBudget<'_>,
) -> Option<Vec<WalkCandidate>> {
    bucket.sort_by(oldest_first);
    let mut seen: HashSet<FileIdentity> = HashSet::with_capacity(bucket.len());
    let mut kept = Vec::with_capacity(bucket.len());
    for item in bucket {
        budget.proceed()?;
        let Ok(identity) = FileIdentity::of(&item.path) else {
            continue;
        };
        if seen.insert(identity) {
            kept.push(item);
        }
    }
    Some(kept)
}

/// Stage 2: partial BLAKE3 hash (first 8 KiB + last 8 KiB).
fn group_by_partial(
    by_size: Vec<(u64, Vec<WalkCandidate>)>,
    budget: &mut ScanBudget<'_>,
) -> Option<PartialGroups> {
    let partial_read_bytes = (PARTIAL_CHUNK_BYTES * 2) as u64;
    let mut by_partial = PartialGroups::new();
    for (size, bucket) in by_size {
        for item in bucket {
            budget.proceed()?;
            if !budget.reserve_hash(size.min(partial_read_bytes)) {
                continue;
            }
            if let Ok(partial) = partial_blake3(&item.path, size) {
                by_partial.entry((size, partial)).or_default().push(item);
            }
        }
    }
    Some(by_partial)
}

/// Stage 3: full streaming BLAKE3 digest for zero false positives. A file the hashing cap cannot
/// cover is skipped whole, never hashed in part.
fn group_by_full(by_partial: PartialGroups, budget: &mut ScanBudget<'_>) -> Option<FullGroups> {
    let mut by_full = FullGroups::new();
    for ((size, _), bucket) in by_partial {
        if bucket.len() < 2 {
            continue;
        }
        for item in bucket {
            budget.proceed()?;
            if !budget.reserve_hash(size) {
                continue;
            }
            match full_blake3(&item.path, size, budget.is_cancelled) {
                Ok(Some(hex)) => by_full.entry((size, hex)).or_default().push(item),
                Ok(None) => return None,
                Err(_) => {}
            }
        }
    }
    Some(by_full)
}

fn verified_groups(by_full: FullGroups) -> Vec<DuplicateGroup> {
    let mut groups: Vec<DuplicateGroup> = Vec::new();
    for ((size, hash_hex), mut bucket) in by_full {
        if bucket.len() < 2 {
            continue;
        }
        bucket.sort_by(oldest_first);
        let dup_count = bucket.len().saturating_sub(1);
        let reclaimable_bytes = size.saturating_mul(u64::try_from(dup_count).unwrap_or(u64::MAX));
        let files = bucket
            .into_iter()
            .enumerate()
            .map(|(idx, c)| DuplicateFile {
                path: c.path,
                size: c.size,
                modified_secs: c.modified_secs,
                is_original: idx == 0,
            })
            .collect();
        groups.push(DuplicateGroup {
            hash_hex,
            size,
            files,
            reclaimable_bytes,
        });
    }
    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| a.hash_hex.cmp(&b.hash_hex))
    });
    groups
}

/// Safely deletes one verified duplicate file from `group`.
///
/// Safety guarantees:
/// - Refuses to delete any file marked `is_original`.
/// - Re-verifies on disk that at least one OTHER physical file in `group` (not `target` reached
///   through another path or hard link) still exists with the exact same byte size and full
///   BLAKE3 hash before unlinking `target`.
/// - Never deletes the last surviving copy of a group.
pub fn delete_verified_duplicate(group: &DuplicateGroup, target: &Path) -> Result<u64, Error> {
    let Some(entry) = group.files.iter().find(|f| f.path == target) else {
        return Err(Error::NotFound {
            what: "duplicate_file",
        });
    };
    if entry.is_original {
        return Err(Error::InvalidArgument {
            what: "cannot_delete_original",
        });
    }

    let target_meta = fs::symlink_metadata(target).map_err(|_| Error::NotFound {
        what: "duplicate_file",
    })?;
    if target_meta.file_type().is_symlink() || !target_meta.is_file() || is_dataless(&target_meta) {
        return Err(Error::InvalidArgument {
            what: "duplicate_file",
        });
    }
    if target_meta.len() != group.size || !has_digest(target, group) {
        return Err(Error::InvalidArgument {
            what: "duplicate_changed",
        });
    }
    // Windows keeps the identity as an open handle, so it lives only inside this block and is
    // closed before the file is unlinked.
    let surviving_verified = {
        let target_identity = FileIdentity::of(target).map_err(|source| Error::Io {
            context: "identifying duplicate",
            source,
        })?;
        has_other_verified_copy(group, target, &target_identity)
    };
    if !surviving_verified {
        return Err(Error::InvalidArgument {
            what: "last_remaining_copy",
        });
    }

    fs::remove_file(target).map_err(|source| Error::Io {
        context: "deleting duplicate",
        source,
    })?;
    Ok(group.size)
}

fn has_digest(path: &Path, group: &DuplicateGroup) -> bool {
    matches!(
        full_blake3(path, group.size, &|| false),
        Ok(Some(hex)) if hex == group.hash_hex
    )
}

/// True when a file of `group` other than `target`, and not the same physical file, still holds
/// the group's exact bytes right now.
fn has_other_verified_copy(
    group: &DuplicateGroup,
    target: &Path,
    target_identity: &FileIdentity,
) -> bool {
    group.files.iter().any(|other| {
        if other.path == target {
            return false;
        }
        let Ok(meta) = fs::symlink_metadata(&other.path) else {
            return false;
        };
        if meta.file_type().is_symlink()
            || !meta.is_file()
            || is_dataless(&meta)
            || meta.len() != group.size
        {
            return false;
        }
        // Both identities stay alive for the comparison: Windows file indexes are only stable
        // while their handles are open.
        let Ok(other_identity) = FileIdentity::of(&other.path) else {
            return false;
        };
        other_identity != *target_identity && has_digest(&other.path, group)
    })
}

/// Formats a byte count into a compact human-readable string (`B`, `KB`, `MB`, `GB`).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "human-readable byte display tolerates f64 rounding"
)]
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Builds a plain-text summary report suitable for `Copy Duplicate Report`.
#[must_use]
pub fn format_duplicate_report(report: &DuplicateScanReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Duplicate File Report: {} groups, {} duplicates, {} reclaimable ({} files scanned{})",
        report.groups.len(),
        report.total_duplicates,
        format_bytes(report.total_reclaimable_bytes),
        report.files_scanned,
        if report.truncated {
            ", scan cap reached"
        } else {
            ""
        },
    );
    for (idx, group) in report.groups.iter().enumerate() {
        let short_hash: String = group.hash_hex.chars().take(12).collect();
        let _ = writeln!(
            out,
            "\nGroup {} ({} each, {} reclaimable, blake3:{short_hash})",
            idx + 1,
            format_bytes(group.size),
            format_bytes(group.reclaimable_bytes),
        );
        for file in &group.files {
            let role = if file.is_original {
                "Original "
            } else {
                "Duplicate"
            };
            let _ = writeln!(out, "  [{role}] {}", file.path.display());
        }
    }
    out
}

fn collect_candidates(
    roots: &[PathBuf],
    budget: &mut ScanBudget<'_>,
) -> Option<Vec<WalkCandidate>> {
    let mut candidates = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut stack: Vec<(PathBuf, usize)> = roots
        .iter()
        .filter(|root| root.is_dir())
        .map(|root| (root.clone(), 0))
        .collect();

    while let Some((dir, depth)) = stack.pop() {
        if candidates.len() >= budget.limits.max_files
            || budget.entries_seen >= budget.limits.max_entries
        {
            budget.truncated = true;
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            budget.proceed()?;
            if budget.entries_seen >= budget.limits.max_entries {
                budget.truncated = true;
                break;
            }
            budget.entries_seen += 1;
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let ft = meta.file_type();
            if ft.is_symlink() || is_dataless(&meta) {
                continue;
            }
            if ft.is_dir() {
                if depth < MAX_SCAN_DEPTH && !SKIP_DIRS.contains(&name.as_ref()) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !ft.is_file() || meta.len() == 0 || !seen_paths.insert(path.clone()) {
                continue;
            }
            candidates.push(WalkCandidate {
                path,
                size: meta.len(),
                modified_secs: modified_secs(&meta),
            });
            if candidates.len() >= budget.limits.max_files {
                budget.truncated = true;
                break;
            }
        }
    }
    Some(candidates)
}

fn modified_secs(meta: &Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn partial_blake3(path: &Path, size: u64) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());

    let two_chunks = (PARTIAL_CHUNK_BYTES * 2) as u64;
    if size <= two_chunks {
        let mut buf = [0u8; PARTIAL_CHUNK_BYTES * 2];
        let mut total = 0usize;
        while total < buf.len() {
            let n = file.read(&mut buf[total..])?;
            if n == 0 {
                break;
            }
            total += n;
        }
        hasher.update(&buf[..total]);
    } else {
        let mut head = [0u8; PARTIAL_CHUNK_BYTES];
        read_exact_or_eof(&mut file, &mut head)?;
        hasher.update(&head);

        let tail_offset = size.saturating_sub(PARTIAL_CHUNK_BYTES as u64);
        file.seek(SeekFrom::Start(tail_offset))?;
        let mut tail = [0u8; PARTIAL_CHUNK_BYTES];
        read_exact_or_eof(&mut file, &mut tail)?;
        hasher.update(&tail);
    }

    Ok(*hasher.finalize().as_bytes())
}

/// Streams the first `size` bytes of `path` through BLAKE3, asking `is_cancelled` before every
/// chunk. `Ok(None)` means it was cancelled; a file shorter than `size` is an error. Reading never
/// goes past `size`, so a file that keeps growing cannot keep the hash running.
fn full_blake3(
    path: &Path,
    size: u64,
    is_cancelled: &dyn Fn() -> bool,
) -> io::Result<Option<String>> {
    let mut file = File::open(path)?.take(size);
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; STREAM_BUF_BYTES];
    let mut total = 0u64;
    loop {
        if is_cancelled() {
            return Ok(None);
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    if total != size {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(Some(hasher.finalize().to_hex().to_string()))
}

fn read_exact_or_eof(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let n = file.read(&mut buf[offset..])?;
        if n == 0 {
            break;
        }
        offset += n;
    }
    Ok(offset)
}

#[cfg(target_os = "macos")]
fn is_dataless(meta: &Metadata) -> bool {
    use std::os::darwin::fs::MetadataExt;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn is_dataless(_meta: &Metadata) -> bool {
    false
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}
