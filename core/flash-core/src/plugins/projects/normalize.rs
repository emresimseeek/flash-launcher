//! Normalization, validation, existence checks, and interleaved merging for project entries.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use flash_index::Blocked;

use crate::shortcuts::MAX_ITEM_KEY_BYTES;

use super::limits::{MAX_ENTRIES_PER_SOURCE, MAX_MULTI_FOLDERS, MAX_PROJECT_ROWS};
use super::readers::RawProject;
use super::uri::{decode_multi_folder_suffix, encode_multi_folder_suffix};

/// A validated, normalized project row ready for the projects view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedProject {
    /// Stable id within the `projects` plugin (`<app_id>:<path>` or `<app_id>:folders/...`).
    pub stable_id: String,
    /// Display title.
    pub title: String,
    /// Subtitle (`<editor> · <parent with ~>` plus `" +N"` for multi-folder workspaces).
    pub subtitle: String,
    /// Absolute path of the primary project entry (for type icons and `COPY_PATH`).
    pub icon_key: String,
    /// Display name of the editor (used as an alt search key).
    pub editor_name: String,
}

/// Counts of skipped entries during normalization, logged without any names or paths.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NormalizeCounts {
    /// Entries skipped due to invalid path, control chars, or too many folders.
    pub invalid_path: usize,
    /// Entries skipped because their item key exceeded `MAX_ITEM_KEY_BYTES`.
    pub key_too_long: usize,
    /// Entries dropped because `symlink_metadata` reported missing.
    pub missing: usize,
    /// Entries dropped as duplicates within the same source.
    pub duplicate: usize,
    /// Entries dropped because a cap was reached.
    pub capped: usize,
}

/// True when `path` is an absolute path for the current OS with no control characters.
#[must_use]
pub fn is_valid_project_path(path: &str) -> bool {
    if path.is_empty() || path.chars().any(char::is_control) {
        return false;
    }
    Path::new(path).is_absolute()
}

/// True when `path` sits on another volume (macOS `/Volumes/...`, Linux `/mnt/...`, `/media/...`,
/// or `/run/media/...`, Windows UNC or another drive) and must not be statted because a dead
/// network share could hang.
#[must_use]
pub fn is_other_volume(path: &str, home: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = home;
        path == "/Volumes" || path.starts_with("/Volumes/")
    }
    #[cfg(target_os = "linux")]
    {
        let _ = home;
        matches!(path, "/mnt" | "/media" | "/run/media")
            || path.starts_with("/mnt/")
            || path.starts_with("/media/")
            || path.starts_with("/run/media/")
    }
    #[cfg(windows)]
    {
        if path.starts_with(r"\\") {
            return true;
        }
        let home_str = home.to_string_lossy();
        let home_drive = home_str.as_bytes().first().map(u8::to_ascii_uppercase);
        let path_drive = path.as_bytes().first().map(u8::to_ascii_uppercase);
        match (home_drive, path_drive) {
            (Some(h), Some(p)) if path.as_bytes().get(1) == Some(&b':') => h != p,
            _ => false,
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (path, home);
        false
    }
}

/// Builds the stable id (`<app_id>:<path>` or `<app_id>:folders/<enc>,...`) and validates its
/// total item-key length (`projects:<stable_id>` <= `MAX_ITEM_KEY_BYTES`).
#[must_use]
pub fn build_stable_id(app_id: &str, paths: &[String]) -> Option<String> {
    if app_id.is_empty() || app_id.contains(':') || app_id.chars().any(char::is_control) {
        return None;
    }
    if paths.is_empty() || paths.len() > MAX_MULTI_FOLDERS {
        return None;
    }
    if !paths.iter().all(|p| is_valid_project_path(p)) {
        return None;
    }
    let suffix = if paths.len() == 1 {
        paths[0].clone()
    } else {
        encode_multi_folder_suffix(paths)?
    };
    let stable_id = format!("{app_id}:{suffix}");
    if "projects:".len() + stable_id.len() > MAX_ITEM_KEY_BYTES {
        return None;
    }
    Some(stable_id)
}

/// Parses a `projects` plugin `stable_id` back into `(app_id, paths)`.
#[must_use]
pub fn parse_stable_id(stable_id: &str) -> Option<(&str, Vec<String>)> {
    let (app_id, rest) = stable_id.split_once(':')?;
    if app_id.is_empty() || app_id.chars().any(char::is_control) || rest.is_empty() {
        return None;
    }
    let paths = if rest.starts_with(super::uri::MULTI_FOLDER_PREFIX) {
        decode_multi_folder_suffix(rest)?
    } else {
        vec![rest.to_owned()]
    };
    if paths.is_empty() || paths.len() > MAX_MULTI_FOLDERS {
        return None;
    }
    if !paths.iter().all(|p| is_valid_project_path(p)) {
        return None;
    }
    Some((app_id, paths))
}

/// Strips known project/workspace suffixes from a file or folder name.
#[must_use]
pub fn project_title_from_path(path: &str) -> String {
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path);
    for suffix in [
        ".code-workspace",
        ".xcodeproj",
        ".xcworkspace",
        ".sln",
        ".playground",
    ] {
        if let Some(stripped) = strip_suffix_ignore_ascii_case(name, suffix)
            && !stripped.is_empty()
        {
            return stripped.to_owned();
        }
    }
    name.to_owned()
}

fn strip_suffix_ignore_ascii_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if s.len() < suffix.len() {
        return None;
    }
    let split = s.len() - suffix.len();
    if s.is_char_boundary(split) && s[split..].eq_ignore_ascii_case(suffix) {
        Some(&s[..split])
    } else {
        None
    }
}

/// Formats the parent folder of `path` with `home` abbreviated to `~`.
#[must_use]
pub fn display_parent(path: &str, home: &Path) -> String {
    let parent = Path::new(path).parent().unwrap_or_else(|| Path::new(path));
    if let Ok(rel) = parent.strip_prefix(home) {
        let rel_str = rel.to_string_lossy();
        if rel_str.is_empty() {
            return "~".to_owned();
        }
        let sep = std::path::MAIN_SEPARATOR;
        return format!("~{sep}{rel_str}");
    }
    parent.to_string_lossy().into_owned()
}

/// Normalizes one source's raw entries using `fs::symlink_metadata` for non-blocked local paths.
pub fn normalize_source(
    app_id: &str,
    editor_name: &str,
    raw: &[RawProject],
    home: &Path,
    blocked: &Blocked,
    counts: &mut NormalizeCounts,
) -> Vec<NormalizedProject> {
    normalize_source_with_stat(app_id, editor_name, raw, home, blocked, counts, |p| {
        fs::symlink_metadata(p).is_ok()
    })
}

/// Normalizes one source's raw entries with a custom existence check (used by tests to verify
/// blocked and other-volume paths are never statted).
pub fn normalize_source_with_stat(
    app_id: &str,
    editor_name: &str,
    raw: &[RawProject],
    home: &Path,
    blocked: &Blocked,
    counts: &mut NormalizeCounts,
    mut exists: impl FnMut(&str) -> bool,
) -> Vec<NormalizedProject> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    let capped_slice = if raw.len() > MAX_ENTRIES_PER_SOURCE {
        counts.capped += raw.len() - MAX_ENTRIES_PER_SOURCE;
        &raw[..MAX_ENTRIES_PER_SOURCE]
    } else {
        raw
    };

    for entry in capped_slice {
        if entry.paths.is_empty()
            || entry.paths.len() > MAX_MULTI_FOLDERS
            || !entry.paths.iter().all(|p| is_valid_project_path(p))
        {
            counts.invalid_path += 1;
            continue;
        }
        let Some(stable_id) = build_stable_id(app_id, &entry.paths) else {
            counts.key_too_long += 1;
            continue;
        };
        if !seen_ids.insert(stable_id.clone()) {
            counts.duplicate += 1;
            continue;
        }

        let primary = &entry.paths[0];
        let skip_stat =
            (!blocked.is_empty() && blocked.covers(primary)) || is_other_volume(primary, home);
        if !skip_stat && !exists(primary) {
            counts.missing += 1;
            continue;
        }

        let title = entry
            .display_name
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| project_title_from_path(primary));
        let parent = display_parent(primary, home);
        let subtitle = if entry.paths.len() > 1 {
            format!("{editor_name} · {parent} +{}", entry.paths.len() - 1)
        } else {
            format!("{editor_name} · {parent}")
        };
        out.push(NormalizedProject {
            stable_id,
            title,
            subtitle,
            icon_key: primary.clone(),
            editor_name: editor_name.to_owned(),
        });
    }
    out
}

/// Interleaves per-source normalized lists by position (0th from each source, then 1st, ...),
/// preserving source-table order on ties, capped at `MAX_PROJECT_ROWS`.
#[must_use]
pub fn interleave_sources(
    per_source: &[Vec<NormalizedProject>],
    counts: &mut NormalizeCounts,
) -> Vec<NormalizedProject> {
    let max_len = per_source.iter().map(Vec::len).max().unwrap_or(0);
    let total: usize = per_source.iter().map(Vec::len).sum();
    let mut merged = Vec::with_capacity(total.min(MAX_PROJECT_ROWS));
    for pos in 0..max_len {
        for list in per_source {
            if let Some(item) = list.get(pos) {
                if merged.len() >= MAX_PROJECT_ROWS {
                    counts.capped += 1;
                } else {
                    merged.push(item.clone());
                }
            }
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use flash_index::Blocked;

    use crate::shortcuts::MAX_ITEM_KEY_BYTES;

    use super::{
        NormalizeCounts, NormalizedProject, RawProject, interleave_sources,
        normalize_source_with_stat, parse_stable_id,
    };

    fn abs(name: &str) -> String {
        if cfg!(windows) {
            format!(r"C:\Users\dev\{name}")
        } else {
            format!("/Users/dev/{name}")
        }
    }

    fn home_path() -> &'static Path {
        if cfg!(windows) {
            Path::new(r"C:\Users\dev")
        } else {
            Path::new("/Users/dev")
        }
    }

    #[test]
    fn a_path_with_a_control_character_is_skipped() {
        let mut counts = NormalizeCounts::default();
        let raw = vec![RawProject {
            paths: vec![format!("{}\ninjected", abs("proj"))],
            display_name: None,
        }];
        let got = normalize_source_with_stat(
            "com.microsoft.VSCode",
            "VS Code",
            &raw,
            home_path(),
            &Blocked::default(),
            &mut counts,
            |_| true,
        );
        assert_eq!(got.len(), 0);
        assert_eq!(counts.invalid_path, 1);
    }

    #[test]
    fn an_item_key_past_the_limit_is_skipped() {
        let mut counts = NormalizeCounts::default();
        let long = format!("{}{}", abs("a/"), "x".repeat(MAX_ITEM_KEY_BYTES + 10));
        let raw = vec![RawProject {
            paths: vec![long],
            display_name: None,
        }];
        let got = normalize_source_with_stat(
            "com.microsoft.VSCode",
            "VS Code",
            &raw,
            home_path(),
            &Blocked::default(),
            &mut counts,
            |_| true,
        );
        assert_eq!(got.len(), 0);
        assert_eq!(counts.key_too_long, 1);
    }

    #[test]
    fn a_missing_project_is_dropped() {
        let mut counts = NormalizeCounts::default();
        let raw = vec![RawProject {
            paths: vec![abs("gone")],
            display_name: None,
        }];
        let got = normalize_source_with_stat(
            "com.microsoft.VSCode",
            "VS Code",
            &raw,
            home_path(),
            &Blocked::default(),
            &mut counts,
            |_| false,
        );
        assert_eq!(got.len(), 0);
        assert_eq!(counts.missing, 1);
    }

    #[test]
    fn a_blocked_project_is_kept_and_never_statted() {
        let mut counts = NormalizeCounts::default();
        let docs = abs("Documents");
        let blocked = Blocked::new(vec![docs.clone()]);
        let target = abs("Documents/secret_proj");
        let raw = vec![RawProject {
            paths: vec![target.clone()],
            display_name: None,
        }];
        let mut stat_calls = 0usize;
        let got = normalize_source_with_stat(
            "com.microsoft.VSCode",
            "VS Code",
            &raw,
            home_path(),
            &blocked,
            &mut counts,
            |_| {
                stat_calls += 1;
                false
            },
        );
        assert_eq!(stat_calls, 0);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].icon_key, target);
    }

    #[test]
    fn another_volume_is_never_statted() {
        let mut counts = NormalizeCounts::default();
        let remote = if cfg!(windows) {
            r"D:\External\proj".to_owned()
        } else if cfg!(target_os = "linux") {
            "/mnt/nas/proj".to_owned()
        } else {
            "/Volumes/NAS/proj".to_owned()
        };
        let raw = vec![RawProject {
            paths: vec![remote.clone()],
            display_name: None,
        }];
        let mut stat_calls = 0usize;
        let got = normalize_source_with_stat(
            "com.microsoft.VSCode",
            "VS Code",
            &raw,
            home_path(),
            &Blocked::default(),
            &mut counts,
            |_| {
                stat_calls += 1;
                false
            },
        );
        assert_eq!(stat_calls, 0);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].icon_key, remote);
    }

    #[test]
    fn the_empty_list_interleaves_sources() {
        let mk = |name: &str| NormalizedProject {
            stable_id: format!("id:{name}"),
            title: name.to_owned(),
            subtitle: String::new(),
            icon_key: abs(name),
            editor_name: "Ed".to_owned(),
        };
        let s1 = vec![mk("a1"), mk("a2")];
        let s2 = vec![mk("b1"), mk("b2"), mk("b3")];
        let mut counts = NormalizeCounts::default();
        let merged = interleave_sources(&[s1, s2], &mut counts);
        let titles: Vec<&str> = merged.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, vec!["a1", "b1", "a2", "b2", "b3"]);
    }

    #[test]
    fn multi_folder_stable_id_parses_back() {
        let mut counts = NormalizeCounts::default();
        let p1 = abs("w1");
        let p2 = abs("w2");
        let raw = vec![RawProject {
            paths: vec![p1.clone(), p2.clone()],
            display_name: None,
        }];
        let got = normalize_source_with_stat(
            "dev.zed.Zed",
            "Zed",
            &raw,
            home_path(),
            &Blocked::default(),
            &mut counts,
            |_| true,
        );
        assert_eq!(got.len(), 1);
        assert!(got[0].subtitle.ends_with(" +1"));
        let (app_id, paths) = parse_stable_id(&got[0].stable_id).unwrap();
        assert_eq!(app_id, "dev.zed.Zed");
        assert_eq!(paths, vec![p1, p2]);
    }
}
