//! State-file readers for VS Code family, Zed, `JetBrains` IDEs, and Xcode.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flash_index::Blocked;
use flash_store::{ForeignDbError, read_vscode_recent_json, read_zed_workspaces};
use serde::Deserialize;

use super::limits::{MAX_DB_VALUE_BYTES, MAX_ENTRIES_PER_SOURCE, MAX_STATE_FILE_BYTES};
use super::uri::decode_file_uri;
use super::xml::{self, Element};

/// One raw project entry read from an editor's state file before normalization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawProject {
    /// One or more absolute paths (multi-folder workspaces hold >1 path).
    pub paths: Vec<String>,
    /// Optional explicit display title from the editor (VS Code `label`, `JetBrains` `displayName`,
    /// or parent folder name for `Package.swift`).
    pub display_name: Option<String>,
}

/// Non-fatal reason a source contributed no rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Manifest or state file is missing or unreadable.
    MissingOrUnreadable,
    /// File exceeded the byte limit or was not valid UTF-8.
    TooLargeOrEncoding,
    /// File or database was malformed or had an unknown schema.
    Malformed,
    /// State file was under a blocked path and not opened.
    Blocked,
    /// Database was already read by an earlier source in table order.
    DuplicateDb,
}

pub(super) fn is_blocked_path(path: &Path, blocked: &Blocked) -> bool {
    !blocked.is_empty() && path.to_str().is_some_and(|p| blocked.covers(p))
}

/// Reads a UTF-8 text file up to `MAX_STATE_FILE_BYTES` using a bounded reader.
pub fn read_bounded_utf8(path: &Path, blocked: &Blocked) -> Result<String, SkipReason> {
    if is_blocked_path(path, blocked) {
        return Err(SkipReason::Blocked);
    }
    let file = File::open(path).map_err(|_| SkipReason::MissingOrUnreadable)?;
    let limit = u64::try_from(MAX_STATE_FILE_BYTES).unwrap_or(u64::MAX);
    let mut buf = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| SkipReason::MissingOrUnreadable)?;
    if buf.len() > MAX_STATE_FILE_BYTES {
        return Err(SkipReason::TooLargeOrEncoding);
    }
    String::from_utf8(buf).map_err(|_| SkipReason::TooLargeOrEncoding)
}

#[derive(Deserialize)]
struct VsCodeProductJson {
    #[serde(rename = "nameShort")]
    name_short: Option<String>,
    #[serde(rename = "sharedDataFolderName")]
    shared_data_folder_name: Option<String>,
}

#[derive(Deserialize)]
struct VsCodeRecentList {
    #[serde(default)]
    entries: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct VsCodeWorkspaceObj {
    #[serde(rename = "configPath")]
    config_path: Option<String>,
}

#[derive(Deserialize)]
struct VsCodeRecentEntry {
    #[serde(rename = "folderUri")]
    folder_uri: Option<String>,
    workspace: Option<VsCodeWorkspaceObj>,
    label: Option<String>,
    #[serde(rename = "remoteAuthority")]
    remote_authority: Option<String>,
}

fn validate_vscode_json(bytes: &[u8]) -> bool {
    serde_json::from_slice::<VsCodeRecentList>(bytes).is_ok()
}

/// Parses a VS Code-family `history.recentlyOpenedPathsList` JSON payload.
#[must_use]
pub fn parse_vscode_recent_json(bytes: &[u8]) -> Option<Vec<RawProject>> {
    let parsed: VsCodeRecentList = serde_json::from_slice(bytes).ok()?;
    let mut out = Vec::new();
    for val in parsed.entries {
        if out.len() >= MAX_ENTRIES_PER_SOURCE {
            break;
        }
        let Ok(entry) = serde_json::from_value::<VsCodeRecentEntry>(val) else {
            continue;
        };
        if entry.remote_authority.is_some() {
            continue;
        }
        let uri = entry
            .folder_uri
            .or_else(|| entry.workspace.and_then(|w| w.config_path));
        let Some(uri) = uri else {
            continue;
        };
        let Some(path) = decode_file_uri(&uri) else {
            continue;
        };
        let display_name = entry
            .label
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty());
        out.push(RawProject {
            paths: vec![path],
            display_name,
        });
    }
    Some(out)
}

pub(super) fn try_read_vscode_db<S: std::hash::BuildHasher>(
    db_path: &Path,
    seen_dbs: &mut HashSet<PathBuf, S>,
    blocked: &Blocked,
) -> Result<Option<Vec<RawProject>>, SkipReason> {
    if is_blocked_path(db_path, blocked) {
        return Err(SkipReason::Blocked);
    }
    if std::fs::symlink_metadata(db_path).is_err() {
        return Ok(None);
    }
    if !seen_dbs.insert(db_path.to_path_buf()) {
        return Err(SkipReason::DuplicateDb);
    }
    match read_vscode_recent_json(db_path, MAX_DB_VALUE_BYTES, validate_vscode_json) {
        Ok(Some(bytes)) => Ok(parse_vscode_recent_json(&bytes)),
        Ok(None) => Ok(None),
        Err(ForeignDbError::TooLarge) => Err(SkipReason::TooLargeOrEncoding),
        Err(_) => Err(SkipReason::Malformed),
    }
}

/// Reads recent projects for a VS Code-family bundle (`product.json` -> shared DB -> classic DB).
pub fn read_vscode_source<S: std::hash::BuildHasher>(
    bundle_path: &Path,
    home: &Path,
    app_support: &Path,
    seen_dbs: &mut HashSet<PathBuf, S>,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    let manifest_path = bundle_path
        .join("Contents")
        .join("Resources")
        .join("app")
        .join("product.json");
    let manifest_text = read_bounded_utf8(&manifest_path, blocked)?;
    let product: VsCodeProductJson =
        serde_json::from_str(&manifest_text).map_err(|_| SkipReason::Malformed)?;

    if let Some(shared_name) = product
        .shared_data_folder_name
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        let shared_db = home
            .join(shared_name)
            .join("sharedStorage")
            .join("state.vscdb");
        match try_read_vscode_db(&shared_db, seen_dbs, blocked) {
            Ok(Some(entries)) => return Ok(entries),
            Err(SkipReason::DuplicateDb) => return Err(SkipReason::DuplicateDb),
            Ok(None) | Err(_) => {}
        }
    }

    let Some(name_short) = product.name_short.as_deref().filter(|s| !s.is_empty()) else {
        return Err(SkipReason::Malformed);
    };
    let classic_db = app_support
        .join(name_short)
        .join("User")
        .join("globalStorage")
        .join("state.vscdb");
    match try_read_vscode_db(&classic_db, seen_dbs, blocked)? {
        Some(entries) => Ok(entries),
        None => Ok(Vec::new()),
    }
}

/// Reorders Zed's newline-separated workspace paths using `paths_order` when valid.
#[must_use]
pub fn reorder_zed_paths(raw_paths: &str, paths_order: Option<&str>) -> Vec<String> {
    let lines: Vec<String> = raw_paths
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    if lines.len() <= 1 {
        return lines;
    }
    let Some(order_str) = paths_order else {
        return lines;
    };
    let indices: Option<Vec<usize>> = order_str
        .split(',')
        .map(|s| s.trim().parse::<usize>().ok())
        .collect();
    let Some(indices) = indices else {
        return lines;
    };
    if indices.len() != lines.len() {
        return lines;
    }
    let mut seen = vec![false; lines.len()];
    let mut ordered = Vec::with_capacity(lines.len());
    for idx in indices {
        if idx >= lines.len() || seen[idx] {
            return lines;
        }
        seen[idx] = true;
        ordered.push(lines[idx].clone());
    }
    ordered
}

/// Reads recent local workspaces for a Zed channel (`0-stable` or `0-preview`).
pub fn read_zed_source(
    channel: &str,
    app_support: &Path,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    let db_path = app_support
        .join("Zed")
        .join("db")
        .join(channel)
        .join("db.sqlite");
    read_zed_db_at(&db_path, blocked)
}

pub(super) fn read_zed_db_at(
    db_path: &Path,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    if is_blocked_path(db_path, blocked) {
        return Err(SkipReason::Blocked);
    }
    if std::fs::symlink_metadata(db_path).is_err() {
        return Err(SkipReason::MissingOrUnreadable);
    }
    let rows = read_zed_workspaces(db_path, MAX_ENTRIES_PER_SOURCE).map_err(|err| match err {
        ForeignDbError::UnknownSchema => SkipReason::Malformed,
        _ => SkipReason::MissingOrUnreadable,
    })?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let paths = reorder_zed_paths(&row.paths, row.paths_order.as_deref());
        if !paths.is_empty() {
            out.push(RawProject {
                paths,
                display_name: None,
            });
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct JetBrainsProductInfo {
    #[serde(rename = "dataDirectoryName")]
    data_directory_name: Option<String>,
}

fn find_jetbrains_additional_info(root: &Element, require_name: bool) -> Option<&Element> {
    for child in &root.children {
        if child.name != "component" {
            continue;
        }
        if require_name && child.attr("name") != Some("RecentProjectsManager") {
            continue;
        }
        for opt in &child.children {
            if opt.name == "option" && opt.attr("name") == Some("additionalInfo") {
                return Some(opt);
            }
        }
    }
    None
}

fn expand_user_home(raw: &str, home: &Path) -> String {
    let home_str = home.to_string_lossy();
    let expanded = if let Some(rest) = raw.strip_prefix("$USER_HOME$") {
        format!("{home_str}{rest}")
    } else {
        raw.to_owned()
    };
    if cfg!(windows) {
        expanded.replace('/', "\\")
    } else {
        expanded
    }
}

/// Parses a `JetBrains` `recentProjects.xml` or Rider `recentSolutions.xml` document.
pub fn parse_jetbrains_xml(
    xml_text: &str,
    home: &Path,
    require_recent_projects_component: bool,
) -> Result<Vec<RawProject>, SkipReason> {
    let root = xml::parse(xml_text).map_err(|_| SkipReason::Malformed)?;
    let Some(additional_info) =
        find_jetbrains_additional_info(&root, require_recent_projects_component)
    else {
        return Ok(Vec::new());
    };
    let Some(map) = additional_info.children.iter().find(|c| c.name == "map") else {
        return Ok(Vec::new());
    };

    let mut scored: Vec<(i64, usize, RawProject)> = Vec::new();
    for (idx, entry) in map.children.iter().enumerate() {
        if entry.name != "entry" {
            continue;
        }
        let Some(raw_key) = entry.attr("key").filter(|k| !k.is_empty()) else {
            continue;
        };
        let meta = entry
            .children
            .iter()
            .find(|c| c.name == "value")
            .and_then(|v| {
                v.children
                    .iter()
                    .find(|c| c.name == "RecentProjectMetaInfo")
            });

        let mut hidden = false;
        let mut display_name = None;
        let mut activation_ts: Option<i64> = None;
        let mut open_ts: Option<i64> = None;

        if let Some(meta) = meta {
            if meta
                .attr("hidden")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
            {
                hidden = true;
            }
            display_name = meta
                .attr("displayName")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            for opt in &meta.children {
                if opt.name != "option" {
                    continue;
                }
                let val = opt.attr("value").and_then(|v| v.parse::<i64>().ok());
                match opt.attr("name") {
                    Some("activationTimestamp") => activation_ts = val,
                    Some("projectOpenTimestamp") => open_ts = val,
                    _ => {}
                }
            }
        }
        if hidden {
            continue;
        }
        let ts = activation_ts.or(open_ts).unwrap_or(0);
        let path = expand_user_home(raw_key, home);
        scored.push((
            ts,
            idx,
            RawProject {
                paths: vec![path],
                display_name,
            },
        ));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Ok(scored
        .into_iter()
        .take(MAX_ENTRIES_PER_SOURCE)
        .map(|(_, _, p)| p)
        .collect())
}

/// Reads recent projects for a `JetBrains` IDE bundle.
pub fn read_jetbrains_source(
    bundle_path: &Path,
    recent_file: &str,
    home: &Path,
    app_support: &Path,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    let manifest_path = bundle_path
        .join("Contents")
        .join("Resources")
        .join("product-info.json");
    let manifest_text = read_bounded_utf8(&manifest_path, blocked)?;
    let info: JetBrainsProductInfo =
        serde_json::from_str(&manifest_text).map_err(|_| SkipReason::Malformed)?;
    let Some(data_dir) = info
        .data_directory_name
        .as_deref()
        .filter(|s| !s.is_empty())
    else {
        return Err(SkipReason::Malformed);
    };
    let xml_path = app_support
        .join("JetBrains")
        .join(data_dir)
        .join("options")
        .join(recent_file);
    let xml_text = read_bounded_utf8(&xml_path, blocked)?;
    let require_component = recent_file == "recentProjects.xml";
    parse_jetbrains_xml(&xml_text, home, require_component)
}

/// Filters and normalizes app-supplied Xcode recent paths.
///
/// Keeps `.xcodeproj`, `.xcworkspace`, `.playground`, and `Package.swift` (titled by its parent
/// folder). Replaces an `.xcworkspace` inside an `.xcodeproj` or `.playground` with its container.
#[must_use]
pub fn filter_xcode_paths(paths: &[String]) -> Vec<RawProject> {
    let mut out = Vec::new();
    for raw in paths {
        if out.len() >= MAX_ENTRIES_PER_SOURCE {
            break;
        }
        let path = Path::new(raw);
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name == "Package.swift" {
            let title = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            out.push(RawProject {
                paths: vec![raw.clone()],
                display_name: title,
            });
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("xcworkspace") {
            if let Some(parent) = path.parent() {
                let pext = parent.extension().and_then(|e| e.to_str()).unwrap_or("");
                if pext.eq_ignore_ascii_case("xcodeproj") || pext.eq_ignore_ascii_case("playground")
                {
                    if let Some(parent_str) = parent.to_str() {
                        out.push(RawProject {
                            paths: vec![parent_str.to_owned()],
                            display_name: None,
                        });
                    }
                    continue;
                }
            }
            out.push(RawProject {
                paths: vec![raw.clone()],
                display_name: None,
            });
        } else if ext.eq_ignore_ascii_case("xcodeproj") || ext.eq_ignore_ascii_case("playground") {
            out.push(RawProject {
                paths: vec![raw.clone()],
                display_name: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;
    use std::path::Path;

    use flash_index::Blocked;
    use flash_store::rusqlite::Connection;

    use super::{
        RawProject, SkipReason, filter_xcode_paths, parse_jetbrains_xml, parse_vscode_recent_json,
        read_jetbrains_source, read_vscode_source, read_zed_source, reorder_zed_paths,
    };

    fn write_vscode_db(path: &Path, key: &str, json: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let conn = Connection::open(path).unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ItemTable (key, value) VALUES (?1, ?2)",
            [key, json],
        )
        .unwrap();
    }

    fn write_vscode_bundle(
        root: &Path,
        name: &str,
        name_short: &str,
        shared: Option<&str>,
    ) -> std::path::PathBuf {
        let bundle = root.join(name);
        let app_dir = bundle.join("Contents/Resources/app");
        fs::create_dir_all(&app_dir).unwrap();
        let json = match shared {
            Some(s) => format!(r#"{{"nameShort":"{name_short}","sharedDataFolderName":"{s}"}}"#),
            None => format!(r#"{{"nameShort":"{name_short}"}}"#),
        };
        fs::write(app_dir.join("product.json"), json).unwrap();
        bundle
    }

    #[test]
    fn vscode_reads_the_shared_database_first() {
        let dir = flash_testkit::Scratch::new("flash-core", "vscode_shared_first");
        let home = dir.path().join("home");
        let app_support = home.join("Library/Application Support");
        let bundle = write_vscode_bundle(dir.path(), "VSCode.app", "Code", Some(".vscode-shared"));

        let shared_db = home.join(".vscode-shared/sharedStorage/state.vscdb");
        let classic_db = app_support.join("Code/User/globalStorage/state.vscdb");
        let shared_uri = if cfg!(windows) {
            "file:///C:/shared_proj"
        } else {
            "file:///tmp/shared_proj"
        };
        let classic_uri = if cfg!(windows) {
            "file:///C:/classic_proj"
        } else {
            "file:///tmp/classic_proj"
        };
        write_vscode_db(
            &shared_db,
            "history.recentlyOpenedPathsList",
            &format!(r#"{{"entries":[{{"folderUri":"{shared_uri}"}}]}}"#),
        );
        write_vscode_db(
            &classic_db,
            "history.recentlyOpenedPathsList",
            &format!(r#"{{"entries":[{{"folderUri":"{classic_uri}"}}]}}"#),
        );

        let mut seen = HashSet::new();
        let got = read_vscode_source(&bundle, &home, &app_support, &mut seen, &Blocked::default())
            .unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].paths[0].ends_with("shared_proj"));
    }

    #[test]
    fn vscode_falls_back_to_the_classic_database() {
        let dir = flash_testkit::Scratch::new("flash-core", "vscode_classic_fallback");
        let home = dir.path().join("home");
        let app_support = home.join("Library/Application Support");
        let bundle = write_vscode_bundle(dir.path(), "VSCode.app", "Code", Some(".vscode-shared"));

        let classic_db = app_support.join("Code/User/globalStorage/state.vscdb");
        let classic_uri = if cfg!(windows) {
            "file:///C:/classic_only"
        } else {
            "file:///tmp/classic_only"
        };
        write_vscode_db(
            &classic_db,
            "history.recentlyOpenedPathsList",
            &format!(r#"{{"entries":[{{"folderUri":"{classic_uri}"}}]}}"#),
        );

        let mut seen = HashSet::new();
        let got = read_vscode_source(&bundle, &home, &app_support, &mut seen, &Blocked::default())
            .unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].paths[0].ends_with("classic_only"));
    }

    #[test]
    fn vscode_reads_the_second_key() {
        let dir = flash_testkit::Scratch::new("flash-core", "vscode_second_key");
        let home = dir.path().join("home");
        let app_support = home.join("Library/Application Support");
        let bundle = write_vscode_bundle(dir.path(), "Cursor.app", "Cursor", None);

        let classic_db = app_support.join("Cursor/User/globalStorage/state.vscdb");
        let uri = if cfg!(windows) {
            "file:///C:/legacy_proj"
        } else {
            "file:///tmp/legacy_proj"
        };
        write_vscode_db(
            &classic_db,
            "recently.opened",
            &format!(r#"{{"entries":[{{"folderUri":"{uri}"}}]}}"#),
        );

        let mut seen = HashSet::new();
        let got = read_vscode_source(&bundle, &home, &app_support, &mut seen, &Blocked::default())
            .unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].paths[0].ends_with("legacy_proj"));
    }

    #[test]
    fn vscode_lists_folders_and_workspaces_in_order() {
        let f1 = if cfg!(windows) {
            "file:///C:/one"
        } else {
            "file:///tmp/one"
        };
        let ws = if cfg!(windows) {
            "file:///C:/two.code-workspace"
        } else {
            "file:///tmp/two.code-workspace"
        };
        let json = format!(
            r#"{{"entries":[{{"folderUri":"{f1}","label":"First"}},{{"workspace":{{"id":"1","configPath":"{ws}"}}}}]}}"#
        );
        let got = parse_vscode_recent_json(json.as_bytes()).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].display_name.as_deref(), Some("First"));
        assert!(got[1].paths[0].ends_with("two.code-workspace"));
    }

    #[test]
    fn vscode_skips_files_remote_and_bad_entries() {
        let f1 = if cfg!(windows) {
            "file:///C:/good"
        } else {
            "file:///tmp/good"
        };
        let json = format!(
            r#"{{"entries":[
                {{"fileUri":"{f1}/main.rs"}},
                {{"folderUri":"{f1}","remoteAuthority":"ssh-remote+box"}},
                {{"folderUri":"vscode-remote://wsl+ubuntu/home/u"}},
                "not-an-object",
                {{"folderUri":"{f1}"}}
            ]}}"#
        );
        let got = parse_vscode_recent_json(json.as_bytes()).unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].paths[0].ends_with("good"));
    }

    #[test]
    fn vscode_skips_a_manifest_it_cannot_read() {
        let dir = flash_testkit::Scratch::new("flash-core", "vscode_missing_manifest");
        let mut seen = HashSet::new();
        let err = read_vscode_source(
            &dir.path().join("Missing.app"),
            dir.path(),
            dir.path(),
            &mut seen,
            &Blocked::default(),
        );
        assert_eq!(err, Err(SkipReason::MissingOrUnreadable));
    }

    #[test]
    fn one_shared_database_is_read_once() {
        let dir = flash_testkit::Scratch::new("flash-core", "vscode_shared_once");
        let home = dir.path().join("home");
        let app_support = home.join("Library/Application Support");
        let b1 = write_vscode_bundle(dir.path(), "VSCode.app", "Code", Some(".vscode-shared"));
        let b2 = write_vscode_bundle(dir.path(), "VSCode2.app", "Code2", Some(".vscode-shared"));
        let shared_db = home.join(".vscode-shared/sharedStorage/state.vscdb");
        let uri = if cfg!(windows) {
            "file:///C:/one"
        } else {
            "file:///tmp/one"
        };
        write_vscode_db(
            &shared_db,
            "history.recentlyOpenedPathsList",
            &format!(r#"{{"entries":[{{"folderUri":"{uri}"}}]}}"#),
        );

        let mut seen = HashSet::new();
        let first =
            read_vscode_source(&b1, &home, &app_support, &mut seen, &Blocked::default()).unwrap();
        assert_eq!(first.len(), 1);
        let second = read_vscode_source(&b2, &home, &app_support, &mut seen, &Blocked::default());
        assert_eq!(second, Err(SkipReason::DuplicateDb));
    }

    #[test]
    fn zed_skips_an_unknown_schema() {
        let dir = flash_testkit::Scratch::new("flash-core", "zed_unknown_schema");
        let db = dir.path().join("Zed/db/0-stable/db.sqlite");
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        let conn = Connection::open(&db).unwrap();
        conn.execute("CREATE TABLE workspaces (workspace_location TEXT)", [])
            .unwrap();
        drop(conn);

        let err = read_zed_source("0-stable", dir.path(), &Blocked::default());
        assert_eq!(err, Err(SkipReason::Malformed));
    }

    #[test]
    fn zed_orders_by_timestamp_and_skips_remote() {
        let dir = flash_testkit::Scratch::new("flash-core", "zed_order_and_remote");
        let db = dir.path().join("Zed/db/0-stable/db.sqlite");
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        let conn = Connection::open(&db).unwrap();
        conn.execute(
            "CREATE TABLE workspaces (paths TEXT, paths_order TEXT, timestamp TEXT, remote_connection_id INTEGER)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces VALUES ('/tmp/older', '0', '2026-01-01 00:00:00', NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces VALUES ('/tmp/remote', '0', '2026-12-01 00:00:00', 42)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces VALUES ('/tmp/newer', '0', '2026-06-01 00:00:00', NULL)",
            [],
        )
        .unwrap();
        drop(conn);

        let got = read_zed_source("0-stable", dir.path(), &Blocked::default()).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].paths, vec!["/tmp/newer"]);
        assert_eq!(got[1].paths, vec!["/tmp/older"]);
    }

    #[test]
    fn zed_keeps_a_multi_folder_workspace_as_one_row() {
        let ordered = reorder_zed_paths("/tmp/first\n/tmp/second", Some("1,0"));
        assert_eq!(ordered, vec!["/tmp/second", "/tmp/first"]);
        let fallback = reorder_zed_paths("/tmp/first\n/tmp/second", Some("bad"));
        assert_eq!(fallback, vec!["/tmp/first", "/tmp/second"]);
    }

    #[test]
    fn jetbrains_expands_user_home_and_skips_hidden() {
        let xml = r#"<application>
          <component name="RecentProjectsManager">
            <option name="additionalInfo">
              <map>
                <entry key="$USER_HOME$/code/shown">
                  <value>
                    <RecentProjectMetaInfo displayName="Shown App">
                      <option name="activationTimestamp" value="200"/>
                    </RecentProjectMetaInfo>
                  </value>
                </entry>
                <entry key="$USER_HOME$/code/secret">
                  <value>
                    <RecentProjectMetaInfo hidden="true">
                      <option name="activationTimestamp" value="300"/>
                    </RecentProjectMetaInfo>
                  </value>
                </entry>
              </map>
            </option>
          </component>
        </application>"#;
        let home = if cfg!(windows) {
            Path::new(r"C:\Users\dev")
        } else {
            Path::new("/Users/dev")
        };
        let got = parse_jetbrains_xml(xml, home, true).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].display_name.as_deref(), Some("Shown App"));
        assert!(got[0].paths[0].ends_with("shown"));
        assert!(!got[0].paths[0].contains("$USER_HOME$"));
    }

    #[test]
    fn jetbrains_orders_by_activation() {
        let xml = r#"<application>
          <component name="RecentProjectsManager">
            <option name="additionalInfo">
              <map>
                <entry key="/tmp/old">
                  <value>
                    <RecentProjectMetaInfo>
                      <option name="projectOpenTimestamp" value="100"/>
                    </RecentProjectMetaInfo>
                  </value>
                </entry>
                <entry key="/tmp/active">
                  <value>
                    <RecentProjectMetaInfo>
                      <option name="activationTimestamp" value="500"/>
                      <option name="projectOpenTimestamp" value="50"/>
                    </RecentProjectMetaInfo>
                  </value>
                </entry>
              </map>
            </option>
          </component>
        </application>"#;
        let got = parse_jetbrains_xml(xml, Path::new("/tmp"), true).unwrap();
        assert_eq!(got.len(), 2);
        assert!(got[0].paths[0].ends_with("active"));
        assert!(got[1].paths[0].ends_with("old"));
    }

    #[test]
    fn rider_reads_recent_solutions() {
        let xml = r#"<application>
          <component name="RiderRecentProjectsManager">
            <option name="additionalInfo">
              <map>
                <entry key="/tmp/MySolution.sln">
                  <value>
                    <RecentProjectMetaInfo>
                      <option name="projectOpenTimestamp" value="900"/>
                    </RecentProjectMetaInfo>
                  </value>
                </entry>
              </map>
            </option>
          </component>
        </application>"#;
        let got = parse_jetbrains_xml(xml, Path::new("/tmp"), false).unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].paths[0].ends_with("MySolution.sln"));
    }

    #[test]
    fn jetbrains_reads_no_list_from_a_missing_file() {
        let dir = flash_testkit::Scratch::new("flash-core", "jb_missing");
        let bundle = dir.path().join("IDEA.app");
        let res = bundle.join("Contents/Resources");
        fs::create_dir_all(&res).unwrap();
        fs::write(
            res.join("product-info.json"),
            r#"{"dataDirectoryName":"IntelliJIdea2026.3"}"#,
        )
        .unwrap();
        let err = read_jetbrains_source(
            &bundle,
            "recentProjects.xml",
            dir.path(),
            dir.path(),
            &Blocked::default(),
        );
        assert_eq!(err, Err(SkipReason::MissingOrUnreadable));
    }

    #[test]
    fn xcode_filter_handles_packages_and_embedded_workspaces() {
        let got = filter_xcode_paths(&[
            "/tmp/App.xcodeproj/project.xcworkspace".to_owned(),
            "/tmp/MyPkg/Package.swift".to_owned(),
            "/tmp/readme.txt".to_owned(),
        ]);
        assert_eq!(
            got,
            vec![
                RawProject {
                    paths: vec!["/tmp/App.xcodeproj".to_owned()],
                    display_name: None,
                },
                RawProject {
                    paths: vec!["/tmp/MyPkg/Package.swift".to_owned()],
                    display_name: Some("MyPkg".to_owned()),
                },
            ]
        );
    }
}
