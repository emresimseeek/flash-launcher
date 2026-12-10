//! Browser profile discovery and path safety checks.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use flash_index::Blocked;
use serde::Deserialize;

use super::ini::parse_firefox_profiles_ini;
use super::limits::{MAX_PROFILES_PER_SOURCE, MAX_STATE_FILE_BYTES};
use super::sources::{BrowserFamily, BrowserSource};

/// Counted non-fatal skip reasons recorded during a browser load.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SkipCounts {
    /// Expected file was missing.
    pub missing: usize,
    /// File or directory could not be read.
    pub unreadable: usize,
    /// File exceeded its byte cap.
    pub too_large: usize,
    /// File or column was not valid UTF-8.
    pub not_utf8: usize,
    /// JSON, schema, or row content had an invalid shape.
    pub shape: usize,
    /// SQLite returned a non-busy error.
    pub sqlite: usize,
    /// SQLite returned BUSY or LOCKED even after retry.
    pub busy: usize,
    /// Private copy failed even after retry.
    pub copy_failed: usize,
    /// URL used a non-HTTP(S) scheme.
    pub scheme: usize,
    /// URL exceeded `MAX_URL_BYTES`.
    pub url_too_long: usize,
    /// Path was covered by the blocked-paths list.
    pub blocked: usize,
    /// Path resolved onto another volume or network share.
    pub other_volume: usize,
    /// Path targeted a macOS app container.
    pub container: usize,
    /// Item was dropped because a profile, depth, or total row cap was reached.
    pub cap: usize,
}

impl SkipCounts {
    /// Total skipped items across all reasons.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.missing
            + self.unreadable
            + self.too_large
            + self.not_utf8
            + self.shape
            + self.sqlite
            + self.busy
            + self.copy_failed
            + self.scheme
            + self.url_too_long
            + self.blocked
            + self.other_volume
            + self.container
            + self.cap
    }
}

/// One discovered profile directory of a browser source.
#[derive(Debug, Clone)]
pub struct DiscoveredProfile {
    /// Folder name (or profile leaf name) used in stable item keys.
    pub folder_key: String,
    /// Human-readable profile name shown when a source has two or more profiles.
    pub display_name: String,
    /// Absolute path to the profile directory.
    pub dir: PathBuf,
}

/// Returns true when `path` is covered by `blocked`.
#[must_use]
pub fn is_blocked_path(path: &Path, blocked: &Blocked) -> bool {
    !blocked.is_empty() && path.to_str().is_some_and(|p| blocked.covers(p))
}

/// Returns true when `path` textually targets macOS app containers (`Library/Containers` or
/// `Library/Group Containers`), which Flash never opens so macOS never raises container prompts.
/// Uses ASCII case-insensitive matching because macOS APFS ignores case by default.
#[must_use]
pub fn is_inside_container(path: &Path) -> bool {
    let mut prev_library = false;
    for comp in path.components() {
        let Component::Normal(os) = comp else {
            prev_library = false;
            continue;
        };
        if prev_library
            && (os.eq_ignore_ascii_case("Containers")
                || os.eq_ignore_ascii_case("Group Containers"))
        {
            return true;
        }
        prev_library = os.eq_ignore_ascii_case("Library");
    }
    false
}

/// Returns true when `path` points to another volume (macOS `/Volumes/...`; Windows UNC or a
/// different drive letter than `home`).
#[must_use]
pub fn is_other_volume(path: &Path, home: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = home;
        let mut comps = path.components();
        if matches!(comps.next(), Some(Component::RootDir))
            && let Some(Component::Normal(first)) = comps.next()
        {
            return first.eq_ignore_ascii_case("Volumes");
        }
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::path::Prefix;
        match path.components().next() {
            Some(Component::Prefix(p)) => match p.kind() {
                Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) => true,
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => match home.components().next() {
                    Some(Component::Prefix(hp)) => match hp.kind() {
                        Prefix::Disk(hd) | Prefix::VerbatimDisk(hd) => !d.eq_ignore_ascii_case(&hd),
                        _ => false,
                    },
                    _ => false,
                },
                _ => false,
            },
            _ => false,
        }
    }
}

/// Textually collapses `.` and `..` components without touching the filesystem.
#[must_use]
pub fn normalize_path_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                let popped = matches!(out.components().next_back(), Some(Component::Normal(_)));
                if popped {
                    let _ = out.pop();
                } else if !out.has_root() {
                    out.push(comp.as_os_str());
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                out.push(comp.as_os_str());
            }
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Checks path safety before any stat or open. Returns `false` and increments `skips` if unsafe.
pub fn check_path_allowed(
    path: &Path,
    home: &Path,
    blocked: &Blocked,
    skips: &mut SkipCounts,
) -> bool {
    let normalized = normalize_path_lexical(path);
    if is_inside_container(&normalized) {
        skips.container += 1;
        return false;
    }
    if is_blocked_path(&normalized, blocked) {
        skips.blocked += 1;
        return false;
    }
    if is_other_volume(&normalized, home) {
        skips.other_volume += 1;
        return false;
    }
    true
}

/// Reads a UTF-8 state file up to `MAX_STATE_FILE_BYTES`, recording exact skip reasons.
pub fn read_bounded_state_file(
    path: &Path,
    home: &Path,
    blocked: &Blocked,
    skips: &mut SkipCounts,
) -> Option<String> {
    if !check_path_allowed(path, home, blocked, skips) {
        return None;
    }
    let file = match File::open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            skips.missing += 1;
            return None;
        }
        Err(_) => {
            skips.unreadable += 1;
            return None;
        }
    };
    let limit = u64::try_from(MAX_STATE_FILE_BYTES).unwrap_or(u64::MAX);
    let mut buf = Vec::new();
    if file
        .take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .is_err()
    {
        skips.unreadable += 1;
        return None;
    }
    if buf.len() > MAX_STATE_FILE_BYTES {
        skips.too_large += 1;
        return None;
    }
    if let Ok(s) = String::from_utf8(buf) {
        Some(s)
    } else {
        skips.not_utf8 += 1;
        None
    }
}

#[derive(Deserialize)]
struct LocalState {
    profile: Option<LocalStateProfile>,
}

#[derive(Deserialize)]
struct LocalStateProfile {
    info_cache: Option<BTreeMap<String, LocalStateProfileEntry>>,
}

#[derive(Deserialize)]
struct LocalStateProfileEntry {
    name: Option<String>,
}

/// Discovers profiles inside `data_dir` for `source`, bounded by `MAX_PROFILES_PER_SOURCE`.
pub fn discover_profiles(
    source: &BrowserSource,
    data_dir: &Path,
    home: &Path,
    blocked: &Blocked,
    skips: &mut SkipCounts,
) -> Vec<DiscoveredProfile> {
    if !check_path_allowed(data_dir, home, blocked, skips) {
        return Vec::new();
    }
    if fs::symlink_metadata(data_dir).is_err() {
        return Vec::new();
    }
    match source.family {
        BrowserFamily::Chromium => discover_chromium_profiles(data_dir, home, blocked, skips),
        BrowserFamily::Firefox => discover_firefox_profiles(data_dir, home, blocked, skips),
        BrowserFamily::Safari => vec![DiscoveredProfile {
            folder_key: "default".to_owned(),
            display_name: "Default".to_owned(),
            dir: data_dir.to_path_buf(),
        }],
    }
}

fn discover_chromium_profiles(
    data_dir: &Path,
    home: &Path,
    blocked: &Blocked,
    skips: &mut SkipCounts,
) -> Vec<DiscoveredProfile> {
    let local_state_path = data_dir.join("Local State");
    let mut local_skips = SkipCounts::default();
    if let Some(text) = read_bounded_state_file(&local_state_path, home, blocked, &mut local_skips)
        && let Ok(parsed) = serde_json::from_str::<LocalState>(&text)
        && let Some(cache) = parsed.profile.and_then(|p| p.info_cache)
        && !cache.is_empty()
    {
        let mut out = Vec::new();
        for (folder, entry) in cache {
            if folder.contains('/')
                || folder.contains('\\')
                || folder == "."
                || folder == ".."
                || folder.is_empty()
            {
                continue;
            }
            if out.len() >= MAX_PROFILES_PER_SOURCE {
                skips.cap += 1;
                continue;
            }
            let dir = data_dir.join(&folder);
            if !check_path_allowed(&dir, home, blocked, skips) {
                continue;
            }
            let display_name = entry
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| folder.clone());
            out.push(DiscoveredProfile {
                folder_key: folder,
                display_name,
                dir,
            });
        }
        return out;
    }

    // Fallback: immediate subfolders containing a `History` or `Bookmarks` file.
    let Ok(entries) = fs::read_dir(data_dir) else {
        skips.unreadable += 1;
        return Vec::new();
    };
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir())
            && let Some(name) = entry.file_name().to_str()
        {
            folders.push((name.to_owned(), path));
        }
    }
    folders.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    for (folder, dir) in folders {
        if !check_path_allowed(&dir, home, blocked, skips) {
            continue;
        }
        let has_data = fs::symlink_metadata(dir.join("History")).is_ok()
            || fs::symlink_metadata(dir.join("Bookmarks")).is_ok();
        if !has_data {
            continue;
        }
        if out.len() >= MAX_PROFILES_PER_SOURCE {
            skips.cap += 1;
            continue;
        }
        out.push(DiscoveredProfile {
            display_name: folder.clone(),
            folder_key: folder,
            dir,
        });
    }
    out
}

fn discover_firefox_profiles(
    data_dir: &Path,
    home: &Path,
    blocked: &Blocked,
    skips: &mut SkipCounts,
) -> Vec<DiscoveredProfile> {
    let ini_path = data_dir.join("profiles.ini");
    let Some(text) = read_bounded_state_file(&ini_path, home, blocked, skips) else {
        return Vec::new();
    };
    let parsed = parse_firefox_profiles_ini(&text);
    let mut out = Vec::new();
    for entry in parsed {
        let raw_dir = if entry.is_relative {
            data_dir.join(&entry.path)
        } else {
            PathBuf::from(&entry.path)
        };
        let dir = normalize_path_lexical(&raw_dir);
        if !check_path_allowed(&dir, home, blocked, skips) {
            continue;
        }
        let places = dir.join("places.sqlite");
        if !check_path_allowed(&places, home, blocked, skips) {
            continue;
        }
        if fs::symlink_metadata(&places).is_err() {
            continue;
        }
        if out.len() >= MAX_PROFILES_PER_SOURCE {
            skips.cap += 1;
            continue;
        }
        let folder_key = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| entry.path.clone());
        let display_name = entry.name.unwrap_or_else(|| folder_key.clone());
        out.push(DiscoveredProfile {
            folder_key,
            display_name,
            dir,
        });
    }
    out
}
