//! Pure read-only directory comparison engine with streaming BLAKE3 content verification.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Hard cap on files scanned per side to keep comparisons bounded and responsive.
pub const MAX_FILES_PER_SIDE: usize = 10_000;

/// Hard cap on directory entries of any kind looked at per side: a tree with many entries but
/// few files, or one huge folder, must still end.
pub const MAX_ENTRIES_PER_SIDE: usize = 100_000;

/// Hard cap on bytes hashed across both sides of one comparison (4 GiB); past it the comparison
/// leaves the remaining same-size pairs out rather than call them identical unhashed.
pub const MAX_HASHED_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// The caps of one comparison; each is clamped to its `MAX_*` constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompareLimits {
    /// Most files taken from each side.
    pub max_files_per_side: usize,
    /// Most directory entries looked at on each side.
    pub max_entries_per_side: usize,
    /// Most bytes hashed across both sides.
    pub max_hashed_bytes: u64,
}

impl CompareLimits {
    /// The caps every real comparison uses.
    pub const DEFAULT: Self = Self {
        max_files_per_side: MAX_FILES_PER_SIDE,
        max_entries_per_side: MAX_ENTRIES_PER_SIDE,
        max_hashed_bytes: MAX_HASHED_BYTES,
    };
}

/// Maximum directory recursion depth.
const MAX_SCAN_DEPTH: usize = 32;

/// Streaming buffer size (64 KiB) for BLAKE3 hashing.
const HASH_BUF_LEN: usize = 64 * 1024;

/// Directories always skipped during comparison.
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target"];

/// `SF_DATALESS` from `<sys/stat.h>` on macOS: data lives only in the cloud.
#[cfg(target_os = "macos")]
const SF_DATALESS: u32 = 0x4000_0000;

/// Classification of a relative file path across the two compared folders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiffKind {
    /// File exists in both folders with different size or BLAKE3 content hash.
    Modified,
    /// File exists only in the left folder.
    OnlyLeft,
    /// File exists only in the right folder.
    OnlyRight,
    /// File exists in both folders with identical size and BLAKE3 content hash.
    Identical,
}

impl DiffKind {
    /// Short human-readable badge for list rows and reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Modified => "Modified",
            Self::OnlyLeft => "Only in Left",
            Self::OnlyRight => "Only in Right",
            Self::Identical => "Identical",
        }
    }

    /// Sort priority placing differences above identical entries.
    #[must_use]
    pub const fn sort_rank(self) -> u8 {
        match self {
            Self::Modified => 0,
            Self::OnlyLeft => 1,
            Self::OnlyRight => 2,
            Self::Identical => 3,
        }
    }
}

/// One compared relative file entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffEntry {
    /// Forward-slash normalized relative path.
    pub rel_path: String,
    /// Classification across left and right roots.
    pub kind: DiffKind,
    /// Byte size in left folder when present.
    pub left_size: Option<u64>,
    /// Byte size in right folder when present.
    pub right_size: Option<u64>,
    /// Full path in left folder when present.
    pub left_path: Option<PathBuf>,
    /// Full path in right folder when present.
    pub right_path: Option<PathBuf>,
}

impl DiffEntry {
    /// Signed byte delta (`right - left`).
    #[must_use]
    pub fn byte_delta(&self) -> i64 {
        let left = i64::try_from(self.left_size.unwrap_or(0)).unwrap_or(i64::MAX);
        let right = i64::try_from(self.right_size.unwrap_or(0)).unwrap_or(i64::MAX);
        right.saturating_sub(left)
    }
}

/// Complete result of comparing two local directories.
#[derive(Clone, Debug)]
pub struct CompareReport {
    /// Left root directory.
    pub left_root: PathBuf,
    /// Right root directory.
    pub right_root: PathBuf,
    /// All classified entries, sorted by difference priority then relative path.
    pub entries: Vec<DiffEntry>,
    /// Count of `OnlyLeft` files.
    pub only_left_count: usize,
    /// Count of `OnlyRight` files.
    pub only_right_count: usize,
    /// Count of `Modified` files.
    pub modified_count: usize,
    /// Count of `Identical` files.
    pub identical_count: usize,
    /// Total bytes across left files.
    pub left_total_bytes: u64,
    /// Total bytes across right files.
    pub right_total_bytes: u64,
    /// True if either side hit `MAX_FILES_PER_SIDE`.
    pub truncated: bool,
}

impl CompareReport {
    /// Signed total byte difference (`right - left`).
    #[must_use]
    pub fn total_byte_delta(&self) -> i64 {
        let left = i64::try_from(self.left_total_bytes).unwrap_or(i64::MAX);
        let right = i64::try_from(self.right_total_bytes).unwrap_or(i64::MAX);
        right.saturating_sub(left)
    }
}

#[derive(Clone, Debug)]
struct ScannedFile {
    path: PathBuf,
    size: u64,
}

/// Parses a `left | right` query into two trimmed non-empty directory paths.
#[must_use]
pub fn parse_pair_query(query: &str) -> Option<(PathBuf, PathBuf)> {
    let (left_raw, right_raw) = query.split_once('|')?;
    let left = trim_quotes(left_raw.trim());
    let right = trim_quotes(right_raw.trim());
    if left.is_empty() || right.is_empty() {
        return None;
    }
    Some((PathBuf::from(left), PathBuf::from(right)))
}

fn trim_quotes(s: &str) -> &str {
    s.trim_matches('"').trim_matches('\'')
}

/// Compares `left_root` and `right_root` strictly read-only with streaming BLAKE3 verification,
/// within `limits`. `is_cancelled` is asked before every directory entry, compared pair and hashed
/// chunk; `Ok(None)` means it stopped the comparison. A comparison stopped by a cap returns the
/// pairs it finished with `truncated` set, and never calls an unhashed pair identical.
///
/// # Errors
/// Returns an error string when either root does not exist or is not a directory.
pub fn compare_directories(
    left_root: &Path,
    right_root: &Path,
    limits: CompareLimits,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Option<CompareReport>, String> {
    validate_dir(left_root, "Left")?;
    validate_dir(right_root, "Right")?;

    let Some((left_files, left_trunc)) = scan_tree(left_root, limits, is_cancelled) else {
        return Ok(None);
    };
    let Some((right_files, right_trunc)) = scan_tree(right_root, limits, is_cancelled) else {
        return Ok(None);
    };
    let mut budget = HashBudget {
        remaining_bytes: limits.max_hashed_bytes.min(MAX_HASHED_BYTES),
        is_cancelled,
    };
    let Some((entries, hash_trunc)) = classify_trees(&left_files, &right_files, &mut budget) else {
        return Ok(None);
    };
    let count = |kind: DiffKind| entries.iter().filter(|e| e.kind == kind).count();
    Ok(Some(CompareReport {
        left_root: left_root.to_path_buf(),
        right_root: right_root.to_path_buf(),
        only_left_count: count(DiffKind::OnlyLeft),
        only_right_count: count(DiffKind::OnlyRight),
        modified_count: count(DiffKind::Modified),
        identical_count: count(DiffKind::Identical),
        left_total_bytes: total_bytes(&left_files),
        right_total_bytes: total_bytes(&right_files),
        entries,
        truncated: left_trunc || right_trunc || hash_trunc,
    }))
}

fn total_bytes(files: &BTreeMap<String, ScannedFile>) -> u64 {
    files
        .values()
        .fold(0u64, |acc, file| acc.saturating_add(file.size))
}

/// Classifies every relative path, sorted by difference priority then path. `None` when
/// cancelled; the flag is true when the hashing cap left same-size pairs out unverified.
fn classify_trees(
    left_files: &BTreeMap<String, ScannedFile>,
    right_files: &BTreeMap<String, ScannedFile>,
    budget: &mut HashBudget<'_>,
) -> Option<(Vec<DiffEntry>, bool)> {
    let mut entries = Vec::with_capacity(left_files.len().max(right_files.len()));
    let mut hash_trunc = false;
    for (rel, left) in left_files {
        if (budget.is_cancelled)() {
            return None;
        }
        let right = right_files.get(rel);
        let kind = match right {
            None => DiffKind::OnlyLeft,
            Some(right) => match classify_pair(left, right, budget) {
                Ok(kind) => kind,
                Err(CompareStop::OverBudget) => {
                    hash_trunc = true;
                    continue;
                }
                Err(CompareStop::Cancelled) => return None,
            },
        };
        entries.push(DiffEntry {
            rel_path: rel.clone(),
            kind,
            left_size: Some(left.size),
            right_size: right.map(|r| r.size),
            left_path: Some(left.path.clone()),
            right_path: right.map(|r| r.path.clone()),
        });
    }

    for (rel, right) in right_files {
        if !left_files.contains_key(rel) {
            entries.push(DiffEntry {
                rel_path: rel.clone(),
                kind: DiffKind::OnlyRight,
                left_size: None,
                right_size: Some(right.size),
                left_path: None,
                right_path: Some(right.path.clone()),
            });
        }
    }

    entries.sort_by(|a, b| {
        a.kind
            .sort_rank()
            .cmp(&b.kind.sort_rank())
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    Some((entries, hash_trunc))
}

fn validate_dir(path: &Path, side: &str) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| format!("{side} folder not found: {}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "{side} folder cannot be a symlink: {}",
            path.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!("{side} path is not a folder: {}", path.display()));
    }
    Ok(())
}

/// Why a pair was left unclassified.
enum CompareStop {
    /// Hashing both files would overrun the hashing cap.
    OverBudget,
    /// The caller gave up.
    Cancelled,
}

/// Bytes the comparison may still hash, and the caller's stop signal.
struct HashBudget<'c> {
    remaining_bytes: u64,
    is_cancelled: &'c dyn Fn() -> bool,
}

fn classify_pair(
    left: &ScannedFile,
    right: &ScannedFile,
    budget: &mut HashBudget<'_>,
) -> Result<DiffKind, CompareStop> {
    if left.size != right.size {
        return Ok(DiffKind::Modified);
    }
    let pair_bytes = left.size.saturating_mul(2);
    if pair_bytes > budget.remaining_bytes {
        return Err(CompareStop::OverBudget);
    }
    budget.remaining_bytes -= pair_bytes;
    let hash = |file: &ScannedFile| match blake3_file(&file.path, file.size, budget.is_cancelled) {
        Ok(Some(digest)) => Ok(Some(digest)),
        Ok(None) => Err(CompareStop::Cancelled),
        Err(_) => Ok(None),
    };
    match (hash(left)?, hash(right)?) {
        (Some(h_left), Some(h_right)) if h_left == h_right => Ok(DiffKind::Identical),
        _ => Ok(DiffKind::Modified),
    }
}

/// Streams the first `size` bytes of a regular file through BLAKE3, asking `is_cancelled` before
/// every chunk; `Ok(None)` means it was cancelled. A file whose length changed since the scan is
/// an error, so it is never called identical.
fn blake3_file(
    path: &Path,
    size: u64,
    is_cancelled: &dyn Fn() -> bool,
) -> std::io::Result<Option<blake3::Hash>> {
    // One byte past `size` is enough to see that the file grew.
    let mut file = File::open(path)?.take(size.saturating_add(1));
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; HASH_BUF_LEN];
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
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    Ok(Some(hasher.finalize()))
}

/// One side's walk: the files found, the entries it may still look at, and its stop signal.
struct TreeScan<'c> {
    files: BTreeMap<String, ScannedFile>,
    entries_seen: usize,
    truncated: bool,
    was_cancelled: bool,
    limits: CompareLimits,
    is_cancelled: &'c dyn Fn() -> bool,
}

impl TreeScan<'_> {
    /// True once the caller gave up; asked again only until it first says so.
    fn cancel_requested(&mut self) -> bool {
        if !self.was_cancelled && (self.is_cancelled)() {
            self.was_cancelled = true;
        }
        self.was_cancelled
    }

    fn scan_dir(&mut self, dir: &Path, prefix: &str, depth: usize) {
        if depth > MAX_SCAN_DEPTH || self.cancel_requested() {
            return;
        }
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        // The listing is sorted before use, so it is read first, but each entry still counts
        // against the entry cap and the stop signal as it arrives.
        let mut entries = Vec::new();
        for entry in read_dir.flatten() {
            if self.cancel_requested() {
                return;
            }
            if self.entries_seen >= self.limits.max_entries_per_side {
                self.truncated = true;
                break;
            }
            self.entries_seen += 1;
            entries.push(entry);
        }
        entries.sort_by_key(fs::DirEntry::file_name);

        for entry in entries {
            if self.cancel_requested() {
                return;
            }
            if self.files.len() >= self.limits.max_files_per_side {
                self.truncated = true;
                return;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || is_dataless(&meta) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if meta.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    self.scan_dir(&path, &rel, depth + 1);
                }
            } else if meta.is_file() {
                self.files.insert(
                    rel,
                    ScannedFile {
                        path,
                        size: meta.len(),
                    },
                );
            }
        }
    }
}

/// Walks one side. `None` when cancelled; the flag is true when a cap ended the walk.
fn scan_tree(
    root: &Path,
    limits: CompareLimits,
    is_cancelled: &dyn Fn() -> bool,
) -> Option<(BTreeMap<String, ScannedFile>, bool)> {
    let mut scan = TreeScan {
        files: BTreeMap::new(),
        entries_seen: 0,
        truncated: false,
        was_cancelled: false,
        limits: CompareLimits {
            max_files_per_side: limits.max_files_per_side.min(MAX_FILES_PER_SIDE),
            max_entries_per_side: limits.max_entries_per_side.min(MAX_ENTRIES_PER_SIDE),
            max_hashed_bytes: limits.max_hashed_bytes.min(MAX_HASHED_BYTES),
        },
        is_cancelled,
    };
    scan.scan_dir(root, "", 0);
    if scan.was_cancelled {
        return None;
    }
    Some((scan.files, scan.truncated))
}

#[cfg(target_os = "macos")]
fn is_dataless(meta: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn is_dataless(_meta: &fs::Metadata) -> bool {
    false
}

/// Formats a byte count into compact units (`B`, `KB`, `MB`, `GB`).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes >= GB {
        let tenths = bytes.saturating_mul(10) / GB;
        format!("{}.{} GB", tenths / 10, tenths % 10)
    } else if bytes >= MB {
        let tenths = bytes.saturating_mul(10) / MB;
        format!("{}.{} MB", tenths / 10, tenths % 10)
    } else if bytes >= KB {
        let tenths = bytes.saturating_mul(10) / KB;
        format!("{}.{} KB", tenths / 10, tenths % 10)
    } else {
        format!("{bytes} B")
    }
}

/// Formats a signed byte delta with explicit `+`/`-` prefix.
#[must_use]
pub fn format_signed_bytes(delta: i64) -> String {
    if delta == 0 {
        return "0 B".to_string();
    }
    let sign = if delta > 0 { "+" } else { "-" };
    let mag = delta.unsigned_abs();
    format!("{sign}{}", format_bytes(mag))
}

/// Builds a complete plain-text Folder Diff Report for clipboard export.
#[must_use]
pub fn format_diff_report(report: &CompareReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Flash Folder Diff Report");
    let _ = writeln!(out, "Left:  {}", report.left_root.display());
    let _ = writeln!(out, "Right: {}", report.right_root.display());
    let _ = writeln!(
        out,
        "Summary: {} modified, {} only in left, {} only in right, {} identical (delta {})",
        report.modified_count,
        report.only_left_count,
        report.only_right_count,
        report.identical_count,
        format_signed_bytes(report.total_byte_delta()),
    );
    if report.truncated {
        let _ = writeln!(
            out,
            "Note: the comparison stopped at a safety limit ({MAX_FILES_PER_SIDE} files or {MAX_ENTRIES_PER_SIDE} folder entries per side, or {} hashed); the list is partial.",
            format_bytes(MAX_HASHED_BYTES)
        );
    }
    let _ = writeln!(out);
    for entry in &report.entries {
        let left_s = entry
            .left_size
            .map_or_else(|| "-".to_string(), format_bytes);
        let right_s = entry
            .right_size
            .map_or_else(|| "-".to_string(), format_bytes);
        let _ = writeln!(
            out,
            "[{}] {} (left: {}, right: {}, delta: {})",
            entry.kind.label(),
            entry.rel_path,
            left_s,
            right_s,
            format_signed_bytes(entry.byte_delta()),
        );
    }
    out
}
