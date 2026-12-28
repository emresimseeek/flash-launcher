//! Bounded screenshot folder scanner feeding `core.set_screenshots` and `screenshots_latest`.
//! Privacy rule: never logs paths or filenames.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flash_core::plugins::screenshots::{MAX_SCREENSHOTS, ScreenshotInput};
use flash_core::{Action, Core};

/// Default folder list checked on Linux when `[screenshots] folders` is empty.
pub fn default_screenshot_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if seen.insert(p.clone()) && p.is_dir() {
            dirs.push(p);
        }
    };
    if let Some(pic) = gtk4::glib::user_special_dir(gtk4::glib::UserDirectory::Pictures) {
        push(pic.join("Screenshots"));
        push(pic);
    }
    if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        let h = PathBuf::from(home);
        push(h.join("Pictures").join("Screenshots"));
        push(h.join("Pictures"));
    }
    dirs
}

struct FoundShot {
    created_ms: i64,
    size_bytes: u64,
    path: String,
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        })
}

fn scan_dirs(dirs: &[PathBuf]) -> Vec<FoundShot> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_supported_image(&path) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.file_type().is_file() {
                continue;
            }
            let Some(path_str) = path.to_str() else {
                continue;
            };
            if path_str.contains('\n') || path_str.contains('\0') {
                continue;
            }
            if !seen.insert(path_str.to_owned()) {
                continue;
            }
            let created_ms = meta
                .created()
                .or_else(|_| meta.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64);
            found.push(FoundShot {
                created_ms,
                size_bytes: meta.len(),
                path: path_str.to_owned(),
            });
            if found.len() >= MAX_SCREENSHOTS * 2 {
                break;
            }
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.created_ms));
    found.truncate(MAX_SCREENSHOTS);
    found
}

fn configured_dirs(core: &Core) -> Vec<PathBuf> {
    if let Ok(raw) = core.setting_get("screenshots.folders")
        && let Some(list) = crate::settings::toml_frag::decode_string_list(&raw)
        && !list.is_empty()
    {
        return list.into_iter().map(PathBuf::from).collect();
    }
    default_screenshot_dirs()
}

/// Scans screenshot directories and feeds the core's RAM-only screenshots scope.
pub fn sync_core(core: &Core) -> Result<(), String> {
    let dirs = configured_dirs(core);
    let found = scan_dirs(&dirs);
    let inputs: Vec<ScreenshotInput<'_>> = found
        .iter()
        .map(|f| ScreenshotInput {
            created_ms: f.created_ms,
            size_bytes: f.size_bytes,
            path: f.path.as_str(),
        })
        .collect();
    core.set_screenshots(&inputs)
        .map_err(|e| format!("Could not update screenshots list: {e}"))
}

/// Resolves the newest valid screenshot into `Action::PasteImage` or `Action::CopyImage`.
pub fn resolve_latest(core: &Core, arg: &str) -> Result<Action, String> {
    let dirs = configured_dirs(core);
    let found = scan_dirs(&dirs);
    let inputs: Vec<ScreenshotInput<'_>> = found
        .iter()
        .map(|f| ScreenshotInput {
            created_ms: f.created_ms,
            size_bytes: f.size_bytes,
            path: f.path.as_str(),
        })
        .collect();
    core.screenshots_latest(&inputs, arg)
        .map_err(|e| format!("Could not find latest screenshot: {e}"))
}

/// Extracts the file path from an `Action::PasteImage` / `Action::CopyImage` payload (`"<fmt>\n<path>"`).
pub fn path_from_image_payload(payload: &str) -> &str {
    payload.split_once('\n').map_or(payload, |(_, p)| p)
}
