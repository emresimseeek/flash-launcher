//! `[files]` settings schema, validation, path normalization and index fingerprinting.

use std::path::{Path, PathBuf, is_separator};

use flash_index::{Blocked, MAX_ROOTS, PACKAGE_EXTENSIONS, WalkRules};

use crate::abi::SettingKind;
use crate::plugins::files::MAX_CHANGE_PATH_BYTES;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};

/// Most folder names in `[files] skip`: keeps per-folder skip scans tiny.
pub(super) const MAX_SKIP_NAMES: usize = 256;
/// Most excluded paths in `[files] exclude`: read once per settings change into a set, so its size
/// never reaches the keystroke path, and 256 is far above a hand-kept list.
pub(crate) const MAX_EXCLUDED_PATHS: usize = 256;
/// Longest folder name in `[files] skip`, in bytes: matches standard filesystem component limits.
pub(super) const MAX_NAME_BYTES: usize = 255;

/// The files plugin's `[files]` section.
pub static FILES_SCHEMA: Schema = Schema {
    section: "files",
    settings: &[
        SettingDescriptor {
            key: "roots",
            kind: SettingKind::StringList,
            default: DEFAULT_ROOTS,
            doc: "Folders the file index covers; \"~\" is your home folder.",
            check: Some(check_roots),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "skip",
            kind: SettingKind::StringList,
            default: "[\"node_modules\", \".git\", \"target\", \"bin\", \"obj\", \"Caches\", \"Library\", \"AppData\", \".Trash\", \"$Recycle.Bin\"]",
            doc: "Folder names that are never entered (compared without case).",
            check: Some(check_skip),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "skip_hidden",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Skip folders whose name starts with a dot.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "exclude",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Files and folders the index never lists, as absolute paths (\"~\" is your home folder).",
            check: Some(check_exclude),
            sync: SyncRule::Never,
        },
    ],
    check: Some(check_section),
};

#[cfg(any(target_os = "windows", target_os = "linux"))]
const DEFAULT_ROOTS: &str = "[\"~\"]";
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const DEFAULT_ROOTS: &str = "[\"~\", \"/Applications\"]";

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().unwrap_or_default())
}

fn check_roots(value: &Value) -> Result<(), &'static str> {
    if value.as_array().map_or(0, <[Value]>::len) > MAX_ROOTS {
        return Err("more than 64 folders");
    }
    for root in strings(value) {
        if root.is_empty() || root.len() > MAX_CHANGE_PATH_BYTES {
            return Err("a folder is empty or longer than 4096 bytes");
        }
        let home =
            root == "~" || root.starts_with("~/") || (cfg!(windows) && root.starts_with("~\\"));
        if !home && !Path::new(root).is_absolute() {
            return Err("a folder is neither ~ nor an absolute path");
        }
    }
    Ok(())
}

fn check_skip(value: &Value) -> Result<(), &'static str> {
    if value.as_array().map_or(0, <[Value]>::len) > MAX_SKIP_NAMES {
        return Err("more than 256 names");
    }
    for name in strings(value) {
        if name.is_empty() || name.len() > MAX_NAME_BYTES {
            return Err("a name is empty or longer than 255 bytes");
        }
        if name.contains(is_separator) {
            return Err("a name holds a path separator");
        }
    }
    Ok(())
}

fn has_bad_component(path: &str) -> bool {
    let rest = if path == "~" {
        return false;
    } else if let Some(after) = path.strip_prefix("~/") {
        after
    } else if cfg!(windows)
        && let Some(after) = path.strip_prefix("~\\")
    {
        after
    } else if let Some(after) = path.strip_prefix('/') {
        after
    } else if cfg!(windows) {
        let bytes = path.as_bytes();
        if bytes.len() >= 3 && bytes[1] == b':' && is_separator(char::from(bytes[2])) {
            &path[3..]
        } else {
            return true;
        }
    } else {
        return true;
    };
    let trimmed = trim_end_separators(rest);
    if trimmed.is_empty() {
        return false;
    }
    trimmed
        .split(is_separator)
        .any(|part| part.is_empty() || part == "." || part == "..")
}

fn check_exclude(value: &Value) -> Result<(), &'static str> {
    let mut unique = Vec::new();
    for entry in strings(value) {
        if entry.is_empty() || entry.len() > MAX_CHANGE_PATH_BYTES {
            return Err("an excluded path is empty or longer than 4096 bytes");
        }
        let home =
            entry == "~" || entry.starts_with("~/") || (cfg!(windows) && entry.starts_with("~\\"));
        if !home && !Path::new(entry).is_absolute() {
            return Err("an excluded path is neither ~ nor an absolute path");
        }
        if has_bad_component(entry) {
            return Err("an excluded path holds an empty, . or .. component");
        }
        let key = same_folder_key(trim_end_separators(entry));
        if !unique.contains(&key) {
            unique.push(key);
            if unique.len() > MAX_EXCLUDED_PATHS {
                return Err("more than 256 excluded paths");
            }
        }
    }
    Ok(())
}

fn is_filesystem_root(path: &str) -> bool {
    let trimmed = trim_end_separators(path);
    if trimmed == "/" {
        return true;
    }
    let bytes = trimmed.as_bytes();
    cfg!(windows)
        && bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && is_separator(bytes[2] as char)
}

fn current_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn check_section(values: &Table) -> Result<(), (&'static str, &'static str)> {
    let Some(exclude_val) = values.get("exclude") else {
        return Ok(());
    };
    let Some(roots_val) = values.get("roots") else {
        return Ok(());
    };
    let home = current_home_dir();
    let normalize = |raw: &str| -> String {
        let expanded = expand_setting_path(raw, home.as_deref())
            .unwrap_or_else(|| trim_end_separators(raw).to_owned());
        same_folder_key(&expanded)
    };
    let roots: Vec<String> = strings(roots_val).map(&normalize).collect();
    if roots.is_empty() {
        return Ok(());
    }
    for entry in strings(exclude_val) {
        if is_filesystem_root(entry) {
            return Err((
                "exclude",
                "an excluded path cannot be at or above an indexed root",
            ));
        }
        let ex = normalize(entry);
        if roots.iter().any(|root| is_under(root, &ex)) {
            return Err((
                "exclude",
                "an excluded path cannot be at or above an indexed root",
            ));
        }
    }
    Ok(())
}

/// The effective `[files]` settings, expanded.
#[derive(Debug, Clone, Default)]
pub(crate) struct FilesSettings {
    /// Absolute roots, `~` expanded, duplicates and nested roots dropped.
    pub(crate) roots: Vec<String>,
    /// What walks and events skip.
    pub(crate) rules: WalkRules,
    /// The fingerprint stored in a base; a different one makes the index STALE.
    pub(crate) fingerprint: u64,
    /// `~` roots dropped because there was no home folder.
    pub(crate) homeless: usize,
    /// Roots dropped because another root holds them.
    pub(crate) nested: usize,
}

fn expand_setting_path(raw: &str, home: Option<&Path>) -> Option<String> {
    let path = if raw == "~" {
        home.map(Path::to_path_buf)
    } else if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        home.map(|h| h.join(rest))
    } else {
        Some(PathBuf::from(raw))
    }?;
    let path = lexical(&path);
    let text = path.to_str()?;
    #[cfg(windows)]
    let text = &backslashed(text);
    Some(trim_end_separators(text).to_owned())
}

impl FilesSettings {
    pub(crate) fn from_table(values: &Table, home: Option<&Path>) -> FilesSettings {
        let raw: Vec<&str> = values
            .get("roots")
            .map_or_else(Vec::new, |v| strings(v).collect());
        let mut homeless = 0;
        let mut expanded: Vec<(String, String)> = Vec::new();
        for root in raw {
            let Some(text) = expand_setting_path(root, home) else {
                homeless += 1;
                continue;
            };
            let key = same_folder_key(&text);
            if !expanded.iter().any(|(k, _)| *k == key) {
                expanded.push((key, text));
            }
        }
        // A root inside another would index the same files twice.
        let mut roots = Vec::new();
        let mut nested = 0;
        for (i, (key, r)) in expanded.iter().enumerate() {
            let inside = expanded
                .iter()
                .enumerate()
                .any(|(j, (other, _))| j != i && is_under(key, other));
            if inside {
                nested += 1;
            } else {
                roots.push(r.clone());
            }
        }
        let skip: Vec<String> = values
            .get("skip")
            .map_or_else(Vec::new, |v| strings(v).map(str::to_owned).collect());
        let skips_hidden = values
            .get("skip_hidden")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let excluded: Vec<String> = values.get("exclude").map_or_else(Vec::new, |v| {
            strings(v)
                .filter_map(|entry| expand_setting_path(entry, home))
                .collect()
        });
        let exclude = Blocked::new(excluded);
        let mut h = flash_index::hash::Hasher::new();
        for r in &roots {
            h = h.write(r.as_bytes()).write(&[0]);
        }
        h = h.write(&[1]);
        for s in &skip {
            h = h.write(s.to_ascii_lowercase().as_bytes()).write(&[0]);
        }
        h = h.write(&[u8::from(skips_hidden)]);
        // The walk reads the package list on every OS, so an index built with another list holds
        // other rows and must rescan once.
        for ext in PACKAGE_EXTENSIONS {
            h = h.write(ext.as_bytes()).write(&[0]);
        }
        // An empty exclude list writes nothing, so existing indexes keep their fingerprint.
        if !exclude.is_empty() {
            h = h.write(&[3]);
            for path in exclude.paths() {
                h = h.write(same_folder_key(path).as_bytes()).write(&[0]);
            }
        }
        FilesSettings {
            roots,
            rules: WalkRules {
                skip,
                skips_hidden,
                exclude,
                ..WalkRules::default()
            },
            fingerprint: h.finish(),
            homeless,
            nested,
        }
    }
}

// Windows events carry backslashes only, and both the plugin and the index match a path to its
// root by a byte-prefix compare, so a root typed "C:/Users/me/Docs" (or "~/a/b" joined onto a
// backslash home) would never match one. A Unix name may hold a backslash, so only Windows calls
// this. Changing the spelling changes the fingerprint: a Windows index of a slashed root is
// rebuilt once.
#[cfg(any(windows, test))]
pub(super) fn backslashed(path: &str) -> String {
    path.replace('/', "\\")
}

// A root folded to one spelling on its text alone, as the app folds it (`RootSpelling.expand`):
// empty and `.` components dropped, `..` taking off the name before it and never the root. The
// blocked list holds such spellings only, so `~/x/../Documents` must meet it as `~/Documents`. No
// link is resolved: that would read the disk, inside a folder that may be blocked.
fn lexical(path: &Path) -> PathBuf {
    if !path.is_absolute() {
        return path.to_path_buf();
    }
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn trim_end_separators(path: &str) -> &str {
    let mut p = path;
    // "/" itself (or "C:\") stays a root.
    while p.len() > 1 && p.ends_with(is_separator) && !p[..p.len() - 1].ends_with(':') {
        p = &p[..p.len() - 1];
    }
    p
}

// APFS and NTFS ignore case by default, and Windows takes both separators, so two spellings of
// one folder must compare equal before nesting is judged. The roots keep their spelling.
pub(crate) fn same_folder_key(path: &str) -> String {
    path.chars()
        .map(|c| if is_separator(c) { '/' } else { c })
        .collect::<String>()
        .to_lowercase()
}

/// True when `path` is `root` itself or lies under it.
pub(crate) fn is_under(path: &str, root: &str) -> bool {
    path.strip_prefix(root).is_some_and(|rest| {
        rest.is_empty() || root.ends_with(is_separator) || rest.starts_with(is_separator)
    })
}

/// The fingerprint a base built with `settings` and `blocked` carries. An empty list adds nothing,
/// so every index built before the list existed keeps its fingerprint and is not rebuilt.
pub(crate) fn fingerprint(settings: &FilesSettings, blocked: &Blocked) -> u64 {
    if blocked.is_empty() {
        return settings.fingerprint;
    }
    let mut h = flash_index::hash::Hasher::new()
        .write(&settings.fingerprint.to_le_bytes())
        .write(&[2]);
    for path in blocked.paths() {
        h = h.write(same_folder_key(path).as_bytes()).write(&[0]);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_with(roots: &[&str], exclude: &[&str]) -> Table {
        let mut t = Table::new();
        t.insert(
            "roots".to_owned(),
            Value::Array(
                roots
                    .iter()
                    .map(|s| Value::String((*s).to_owned()))
                    .collect(),
            ),
        );
        t.insert(
            "exclude".to_owned(),
            Value::Array(
                exclude
                    .iter()
                    .map(|s| Value::String((*s).to_owned()))
                    .collect(),
            ),
        );
        t
    }

    #[test]
    fn exclude_rejects_root_or_ancestor_of_tilde_root() {
        let fs_root = if cfg!(windows) { "C:\\" } else { "/" };
        let app_root = if cfg!(windows) {
            "C:\\Program Files"
        } else if cfg!(target_os = "linux") {
            "/usr"
        } else {
            "/Applications"
        };
        assert!(check_section(&table_with(&["~", app_root], &[fs_root])).is_err());
        assert!(check_section(&table_with(&["~", app_root], &["~"])).is_err());
        if let Some(home) = current_home_dir() {
            if let Some(home_str) = home.to_str() {
                assert!(check_section(&table_with(&["~", app_root], &[home_str])).is_err());
            }
            if let Some(parent) = home.parent().and_then(Path::to_str) {
                assert!(check_section(&table_with(&["~", app_root], &[parent])).is_err());
            }
            let child = home.join("ExcludedChild");
            if let Some(child_str) = child.to_str() {
                assert!(check_section(&table_with(&["~", app_root], &[child_str])).is_ok());
            }
        }
    }
}
