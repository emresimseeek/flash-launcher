//! Bounded, symlink-safe developer cache scanner and root-confined cleaner.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::error::Error;
use crate::search::Shared;
use crate::sync::lock;

/// Reproducible developer build and dependency cache folder names recognized by the scanner.
pub const DEV_CACHE_DIRS: [&str; 10] = [
    "node_modules",
    "target",
    ".gradle",
    "DerivedData",
    "__pycache__",
    ".venv",
    "dist",
    "build",
    ".next",
    ".turbo",
];

const MAX_SCAN_DEPTH: usize = 6;
const MAX_VISITED_ENTRIES: usize = 200_000;
const MAX_CACHE_RESULTS: usize = 200;

/// One discovered developer cache directory with measured byte size and file count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    /// Absolute canonical path of the cache directory.
    pub path: PathBuf,
    /// Matched cache folder name (from [`DEV_CACHE_DIRS`]).
    pub kind: &'static str,
    /// Parent project directory name for readable display.
    pub project_name: String,
    /// Total size of regular files inside this cache directory in bytes.
    pub bytes: u64,
    /// Number of regular files counted inside this cache directory.
    pub file_count: u64,
}

/// Formats a byte count into a compact human-readable string (`B`, `KB`, `MB`, `GB`).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes >= GB {
        let whole = bytes / GB;
        let tenths = ((bytes % GB) * 10) / GB;
        format!("{whole}.{tenths} GB")
    } else if bytes >= MB {
        let whole = bytes / MB;
        let tenths = ((bytes % MB) * 10) / MB;
        format!("{whole}.{tenths} MB")
    } else if bytes >= KB {
        let whole = bytes / KB;
        let tenths = ((bytes % KB) * 10) / KB;
        format!("{whole}.{tenths} KB")
    } else {
        format!("{bytes} B")
    }
}

/// Returns `true` when `path` is a filesystem root or an OS system directory that must never be
/// scanned or cleaned.
#[must_use]
pub fn is_forbidden_system_root(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    let normalized = path.to_string_lossy().replace('\\', "/");
    let lower = normalized.trim_end_matches('/').to_ascii_lowercase();
    if lower.is_empty() || lower == "/" || (lower.len() == 2 && lower.ends_with(':')) {
        return true;
    }
    let forbidden_prefixes = [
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
    if forbidden_prefixes.iter().any(|prefix| {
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

/// Cache names that users also give their own folders (a hand-made `build` or `dist`), each with
/// the project files one of which must sit beside the folder before it counts as a cache: deleting
/// by name alone would throw away a real folder that only shares the name. A `build` folder counts
/// only beside the files of tools that own it as pure output: in a package.json project it often
/// holds hand-made files nothing regenerates (electron-builder's icons and entitlements, the Vue
/// CLI 2 template's build scripts), and no file beside it tells those apart from bundler output.
const MARKED_CACHE_DIRS: [(&str, &[&str]); 5] = [
    ("node_modules", &["package.json"]),
    ("target", &["Cargo.toml", "pom.xml"]),
    ("dist", &["package.json"]),
    (
        "build",
        &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            "CMakeLists.txt",
            "setup.py",
            "pyproject.toml",
        ],
    ),
    (
        ".venv",
        &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
            "Pipfile",
        ],
    ),
];

fn match_cache_dir_name(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    DEV_CACHE_DIRS.iter().copied().find(|&k| k == name)
}

/// The cache kind of `path` when its name is a cache name and, for a name users also pick for
/// their own folders, a matching project file sits in its parent folder.
fn cache_kind(path: &Path) -> Option<&'static str> {
    let kind = match_cache_dir_name(path)?;
    let Some((_, markers)) = MARKED_CACHE_DIRS.iter().find(|(name, _)| *name == kind) else {
        return Some(kind);
    };
    let parent = path.parent()?;
    markers
        .iter()
        .any(|marker| is_regular_file(&parent.join(marker)))
        .then_some(kind)
}

// A symlinked marker can point anywhere, so only a real file beside the folder counts.
fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

/// Folders of installed packages. Every package inside carries its own project file, so a
/// `dist` or `__pycache__` below one belongs to that package, never to the user's project.
const DEPENDENCY_DIRS: [&str; 2] = ["node_modules", ".venv"];

fn is_dependency_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| DEPENDENCY_DIRS.contains(&name))
}

fn is_inside_dependency_dir(path: &Path) -> bool {
    path.ancestors().skip(1).any(is_dependency_dir)
}

/// Verifies that `target` is a real (non-symlink) directory whose name is in [`DEV_CACHE_DIRS`]
/// (with its project file beside it for the names users also pick for their own folders) and
/// whose canonical path lives strictly inside one of the non-system `allowed_roots`.
#[must_use]
pub fn is_safe_cache_target(target: &Path, allowed_roots: &[PathBuf]) -> bool {
    if cache_kind(target).is_none() {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(target) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    let Ok(canon_target) = fs::canonicalize(target) else {
        return false;
    };
    // The marker is checked again where the folder really lives, so a path spelled through `..`
    // cannot borrow a project file from somewhere else.
    if cache_kind(&canon_target).is_none()
        || is_inside_dependency_dir(&canon_target)
        || is_forbidden_system_root(&canon_target)
    {
        return false;
    }
    allowed_roots.iter().any(|root| {
        let Ok(canon_root) = fs::canonicalize(root) else {
            return false;
        };
        !is_forbidden_system_root(&canon_root)
            && canon_target.starts_with(&canon_root)
            && canon_target != canon_root
    })
}

/// Scans `roots` for recognized dev cache directories, returning them sorted largest-first, or
/// `None` once `is_cancelled` answers true (checked before every directory entry).
#[must_use]
pub fn scan_roots(roots: &[PathBuf], is_cancelled: &dyn Fn() -> bool) -> Option<Vec<CacheEntry>> {
    let mut walk = CacheWalk::new(is_cancelled);
    for root in roots {
        let Ok(canon_root) = fs::canonicalize(root) else {
            continue;
        };
        if is_forbidden_system_root(&canon_root) {
            continue;
        }
        walk.walk_for_caches(&canon_root, 0);
        if walk.should_stop() {
            break;
        }
    }
    if walk.was_cancelled {
        return None;
    }
    let mut found = walk.found;
    found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    found.truncate(MAX_CACHE_RESULTS);
    Some(found)
}

/// One scan's shared state: the entries it may still visit, what it found, and its stop signal.
struct CacheWalk<'c> {
    visited: usize,
    found: Vec<CacheEntry>,
    is_cancelled: &'c dyn Fn() -> bool,
    was_cancelled: bool,
}

impl<'c> CacheWalk<'c> {
    fn new(is_cancelled: &'c dyn Fn() -> bool) -> Self {
        Self {
            visited: 0,
            found: Vec::new(),
            is_cancelled,
            was_cancelled: false,
        }
    }

    /// True when the walk must end: a cap is reached or the caller gave up.
    fn should_stop(&mut self) -> bool {
        if self.was_cancelled
            || self.visited >= MAX_VISITED_ENTRIES
            || self.found.len() >= MAX_CACHE_RESULTS
        {
            return true;
        }
        if (self.is_cancelled)() {
            self.was_cancelled = true;
            return true;
        }
        false
    }

    fn walk_for_caches(&mut self, dir: &Path, depth: usize) {
        if depth > MAX_SCAN_DEPTH || self.should_stop() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if self.should_stop() {
                return;
            }
            self.visited += 1;
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            if let Some(kind) = cache_kind(&path) {
                let (bytes, file_count) = self.measure_dir(&path);
                let project_name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("root")
                    .to_owned();
                self.found.push(CacheEntry {
                    path,
                    kind,
                    project_name,
                    bytes,
                    file_count,
                });
                // Do not descend into nested caches inside an already matched cache folder.
                continue;
            }
            // Skip hidden VCS/OS metadata folders other than recognized dot-caches above.
            if let Some(name) = path.file_name().and_then(|n| n.to_str())
                && matches!(name, ".git" | ".hg" | ".svn" | "Library" | "AppData")
            {
                continue;
            }
            // An unmarked package folder is still never entered: what it holds is packages.
            if is_dependency_dir(&path) {
                continue;
            }
            self.walk_for_caches(&path, depth + 1);
        }
    }

    fn measure_dir(&mut self, root: &Path) -> (u64, u64) {
        let mut stack = vec![root.to_path_buf()];
        let mut total_bytes = 0u64;
        let mut total_files = 0u64;
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if self.should_stop() {
                    return (total_bytes, total_files);
                }
                self.visited += 1;
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() {
                    stack.push(entry.path());
                } else if ft.is_file()
                    && let Ok(meta) = entry.metadata()
                {
                    total_bytes = total_bytes.saturating_add(meta.len());
                    total_files = total_files.saturating_add(1);
                }
            }
        }
        (total_bytes, total_files)
    }
}

/// Safely removes `target` if and only if [`is_safe_cache_target`] passes, returning freed bytes.
pub fn safe_remove_cache_dir(target: &Path, allowed_roots: &[PathBuf]) -> Result<u64, Error> {
    if !is_safe_cache_target(target, allowed_roots) {
        return Err(Error::PermissionDenied {
            context: "removing path outside allowed dev cache roots",
        });
    }
    let (bytes, _) = CacheWalk::new(&|| false).measure_dir(target);
    fs::remove_dir_all(target).map_err(|source| Error::Io {
        context: "removing dev cache directory",
        source,
    })?;
    Ok(bytes)
}

#[derive(Debug)]
struct DiskCacheInner {
    roots: Vec<PathBuf>,
    entries: Option<Vec<CacheEntry>>,
}

/// Shared state for the Disk Space Map & Dev Cache Hunter plugin.
pub struct DiskCacheState {
    search: Arc<Shared>,
    inner: Mutex<DiskCacheInner>,
}

impl std::fmt::Debug for DiskCacheState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = lock(&self.inner);
        f.debug_struct("DiskCacheState")
            .field("roots", &inner.roots.len())
            .field("cached", &inner.entries.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

impl DiskCacheState {
    /// Creates state initialized with `roots`.
    #[must_use]
    pub(crate) fn new(roots: Vec<PathBuf>, search: Arc<Shared>) -> Self {
        Self {
            search,
            inner: Mutex::new(DiskCacheInner {
                roots,
                entries: None,
            }),
        }
    }

    /// Replaces the scan roots and invalidates any cached scan.
    pub fn set_roots(&self, roots: Vec<PathBuf>) {
        let mut inner = lock(&self.inner);
        inner.roots = roots;
        inner.entries = None;
        drop(inner);
        self.search.mark_stale();
    }

    /// Returns cached entries, running a fresh scan on first access; `None` when `is_cancelled`
    /// stopped that scan, which is then not kept so the next query scans again.
    #[must_use]
    pub fn entries(&self, is_cancelled: &dyn Fn() -> bool) -> Option<Vec<CacheEntry>> {
        let roots = {
            let inner = lock(&self.inner);
            if let Some(cached) = &inner.entries {
                return Some(cached.clone());
            }
            inner.roots.clone()
        };
        let scanned = scan_roots(&roots, is_cancelled)?;
        let mut inner = lock(&self.inner);
        inner.entries = Some(scanned.clone());
        Some(scanned)
    }

    /// Forces a fresh scan of the configured roots. It runs for a user's explicit pick, so only the
    /// scan caps bound it.
    #[must_use]
    pub fn rescan(&self) -> Vec<CacheEntry> {
        let roots = lock(&self.inner).roots.clone();
        let scanned = scan_roots(&roots, &|| false).unwrap_or_default();
        lock(&self.inner).entries = Some(scanned.clone());
        self.search.mark_stale();
        scanned
    }

    /// Removes the cache directory at `path` after verifying root confinement.
    pub fn clean_path(&self, path: &Path) -> Result<u64, Error> {
        let roots = lock(&self.inner).roots.clone();
        let freed = safe_remove_cache_dir(path, &roots)?;
        let mut inner = lock(&self.inner);
        if let Some(entries) = &mut inner.entries {
            entries.retain(|e| e.path != path);
        }
        drop(inner);
        self.search.mark_stale();
        Ok(freed)
    }
}
