//! Read-only app data and leftover folder scanner (bounded walk, zero silent deletion).

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum top-level app data folders reported per scan.
pub const MAX_LEFTOVER_ENTRIES: usize = 256;

/// Maximum filesystem entries walked per top-level folder to keep scans fast and bounded.
const MAX_WALK_NODES_PER_DIR: usize = 500;

/// Maximum recursion depth for bounded folder size calculation.
const MAX_WALK_DEPTH: usize = 4;

/// Injectable app-data root directory for deterministic cross-platform testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDataRoot {
    /// Directory containing per-application subfolders.
    pub path: PathBuf,
    /// Short display label (e.g. `"Application Support"` or `"LocalAppData"`).
    pub label: String,
}

/// Classification of a discovered application data folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppDataStatus {
    /// No matching installed application was found for this folder.
    OrphanedLeftover,
    /// Folder matches an installed application or protected OS vendor directory.
    ActiveAppData,
}

impl AppDataStatus {
    /// Short display badge.
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::OrphanedLeftover => "Orphaned Leftover",
            Self::ActiveAppData => "Active App Data",
        }
    }
}

/// One discovered top-level application data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDataEntry {
    /// Folder name.
    pub name: String,
    /// Full path to the folder.
    pub path: PathBuf,
    /// Originating root label.
    pub root_label: String,
    /// Bounded byte size of files inside the folder.
    pub size_bytes: u64,
    /// Orphaned vs active classification.
    pub status: AppDataStatus,
}

/// Aggregated read-only scan report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLeftoverReport {
    /// Roots that were inspected.
    pub roots: Vec<AppDataRoot>,
    /// Discovered folders sorted orphaned-first, then largest-first.
    pub entries: Vec<AppDataEntry>,
    /// Total bytes across orphaned leftover folders.
    pub orphaned_bytes: u64,
    /// Number of orphaned leftover folders.
    pub orphaned_count: usize,
}

/// Returns the default OS-appropriate per-app data roots.
#[must_use]
pub fn default_app_data_roots() -> Vec<AppDataRoot> {
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows")),
        expect(unused_mut, reason = "only macOS and Windows populate default roots")
    )]
    let mut roots = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let lib = PathBuf::from(home).join("Library");
        for sub in [
            "Application Support",
            "Caches",
            "Logs",
            "Saved Application State",
        ] {
            roots.push(AppDataRoot {
                path: lib.join(sub),
                label: sub.to_owned(),
            });
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            roots.push(AppDataRoot {
                path: PathBuf::from(local),
                label: "LocalAppData".to_owned(),
            });
        }
        if let Some(roaming) = std::env::var_os("APPDATA") {
            roots.push(AppDataRoot {
                path: PathBuf::from(roaming),
                label: "AppData\\Roaming".to_owned(),
            });
        }
    }
    roots
}

/// Discovers installed application names on the host OS (normalized lowercase).
#[must_use]
pub fn default_installed_app_names() -> HashSet<String> {
    let mut names = HashSet::new();
    for builtin in [
        "microsoft",
        "windows",
        "apple",
        "com.apple",
        "packages",
        "temp",
        "crashdumps",
        "programs",
        "flash",
    ] {
        names.insert(builtin.to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        let mut app_dirs = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            app_dirs.push(PathBuf::from(home).join("Applications"));
        }
        for dir in app_dirs {
            if let Ok(rd) = fs::read_dir(dir) {
                for item in rd.flatten() {
                    if let Some(stem) = item.path().file_stem().and_then(|s| s.to_str()) {
                        insert_normalized_tokens(&mut names, stem);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let mut app_dirs = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(env_key) {
                app_dirs.push(PathBuf::from(dir));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            app_dirs.push(PathBuf::from(local).join("Programs"));
        }
        for dir in app_dirs {
            if let Ok(rd) = fs::read_dir(dir) {
                for item in rd.flatten() {
                    if let Some(name) = item.file_name().to_str() {
                        insert_normalized_tokens(&mut names, name);
                    }
                }
            }
        }
    }

    names
}

/// Scans `roots` in read-only mode, classifying top-level folders against `installed_apps`.
#[must_use]
pub fn scan_app_leftovers<S: std::hash::BuildHasher>(
    roots: &[AppDataRoot],
    installed_apps: &HashSet<String, S>,
) -> AppLeftoverReport {
    let normalized_installed: HashSet<String> = installed_apps
        .iter()
        .map(|s| normalize_token(s))
        .filter(|s| !s.is_empty())
        .collect();

    let mut entries = Vec::new();
    for root in roots {
        if entries.len() >= MAX_LEFTOVER_ENTRIES {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&root.path) else {
            continue;
        };
        for item in read_dir.flatten() {
            if entries.len() >= MAX_LEFTOVER_ENTRIES {
                break;
            }
            let path = item.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            let Some(name) = item.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let size_bytes = bounded_dir_size(&path);
            let status = classify_folder(&name, &normalized_installed);
            entries.push(AppDataEntry {
                name,
                path,
                root_label: root.label.clone(),
                size_bytes,
                status,
            });
        }
    }

    entries.sort_by(|a, b| {
        let ord_status = (a.status != AppDataStatus::OrphanedLeftover)
            .cmp(&(b.status != AppDataStatus::OrphanedLeftover));
        ord_status
            .then_with(|| b.size_bytes.cmp(&a.size_bytes))
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });

    let orphaned_count = entries
        .iter()
        .filter(|e| e.status == AppDataStatus::OrphanedLeftover)
        .count();
    let orphaned_bytes = entries
        .iter()
        .filter(|e| e.status == AppDataStatus::OrphanedLeftover)
        .fold(0u64, |acc, e| acc.saturating_add(e.size_bytes));

    AppLeftoverReport {
        roots: roots.to_vec(),
        entries,
        orphaned_bytes,
        orphaned_count,
    }
}

/// Formats a plain-text report suitable for `Copy Leftover Report`.
#[must_use]
pub fn format_leftover_report(report: &AppLeftoverReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Flash App Leftover & Data Report ({} folders, {} orphaned, {} orphaned total)",
        report.entries.len(),
        report.orphaned_count,
        format_bytes(report.orphaned_bytes),
    );
    for entry in &report.entries {
        let _ = writeln!(
            out,
            "- [{}] {} ({}, {}) :: {}",
            entry.status.badge(),
            entry.name,
            format_bytes(entry.size_bytes),
            entry.root_label,
            entry.path.display(),
        );
    }
    out
}

/// Formats a byte count cleanly (`B`, `KB`, `MB`, `GB`).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "human-readable file size display"
)]
pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

fn classify_folder(folder_name: &str, installed: &HashSet<String>) -> AppDataStatus {
    let norm = normalize_token(folder_name);
    if norm.is_empty() || installed.contains(&norm) {
        return AppDataStatus::ActiveAppData;
    }
    // Check bundle-id style segments (e.g. `com.vendor.MyApp.savedState` -> `myapp`).
    for part in folder_name.split(['.', '-', '_', ' ']) {
        let tok = normalize_token(part);
        if tok.len() >= 3 && installed.contains(&tok) {
            return AppDataStatus::ActiveAppData;
        }
    }
    AppDataStatus::OrphanedLeftover
}

fn normalize_token(raw: &str) -> String {
    raw.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn insert_normalized_tokens(out: &mut HashSet<String>, raw: &str) {
    let full = normalize_token(raw);
    if !full.is_empty() {
        out.insert(full);
    }
    for part in raw.split(['.', '-', '_', ' ']) {
        let tok = normalize_token(part);
        if tok.len() >= 3 {
            out.insert(tok);
        }
    }
}

fn bounded_dir_size(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut visited = 0usize;
    let mut stack = vec![(root.to_path_buf(), 0usize)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for item in rd.flatten() {
            visited += 1;
            if visited > MAX_WALK_NODES_PER_DIR {
                return total;
            }
            let path = item.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() && depth < MAX_WALK_DEPTH {
                stack.push((path, depth + 1));
            }
        }
    }
    total
}
