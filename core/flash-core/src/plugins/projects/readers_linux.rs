//! Linux XDG editor source readers for VS Code family, Zed, and `JetBrains` IDEs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use flash_index::Blocked;

use super::readers::RawProject;
#[cfg(target_os = "linux")]
use super::readers::{
    SkipReason, is_blocked_path, parse_jetbrains_xml, read_bounded_utf8, read_zed_db_at,
    try_read_vscode_db,
};
use super::sources::{SourceFamily, SourceSpec};

/// Resolves the OS per-user config/support directory for editor state files.
#[must_use]
pub(super) fn default_app_support_dir(home: &Path) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from)
    }
    #[cfg(not(target_os = "linux"))]
    {
        home.join("Library").join("Application Support")
    }
}

/// Reads raw projects for one editor source across macOS, Linux, and Windows conventions.
pub(super) fn load_source_entries<S: std::hash::BuildHasher>(
    spec: SourceSpec,
    launch: &str,
    pending_xcode: Option<&[String]>,
    home: &Path,
    app_support: &Path,
    seen_dbs: &mut HashSet<PathBuf, S>,
    blocked: &Blocked,
) -> Option<Vec<RawProject>> {
    match spec.family {
        SourceFamily::VsCode => {
            #[cfg(target_os = "linux")]
            let res = {
                let _ = launch;
                read_vscode_linux_source(spec.app_id, app_support, seen_dbs, blocked)
            };
            #[cfg(not(target_os = "linux"))]
            let res = {
                let bundle = PathBuf::from(launch);
                let _ = spec;
                super::readers::read_vscode_source(&bundle, home, app_support, seen_dbs, blocked)
            };
            res.ok()
        }
        SourceFamily::Zed { channel } => {
            #[cfg(target_os = "linux")]
            let res = {
                let data_dir = std::env::var_os("XDG_DATA_HOME")
                    .filter(|v| !v.is_empty())
                    .map_or_else(|| home.join(".local/share"), PathBuf::from);
                read_zed_linux_source(channel, &data_dir, blocked)
            };
            #[cfg(not(target_os = "linux"))]
            let res = super::readers::read_zed_source(channel, app_support, blocked);
            res.ok()
        }
        SourceFamily::JetBrains { recent_file } => {
            #[cfg(target_os = "linux")]
            let res =
                read_jetbrains_linux_source(spec.app_id, recent_file, home, app_support, blocked);
            #[cfg(not(target_os = "linux"))]
            let res = {
                let bundle = PathBuf::from(launch);
                super::readers::read_jetbrains_source(
                    &bundle,
                    recent_file,
                    home,
                    app_support,
                    blocked,
                )
            };
            res.ok()
        }
        SourceFamily::Xcode => Some(match pending_xcode {
            Some(paths) => super::readers::filter_xcode_paths(paths),
            None => Vec::new(),
        }),
    }
}

#[cfg(target_os = "linux")]
fn linux_vscode_dir_name(app_id: &str) -> Option<&'static str> {
    match app_id {
        "code.desktop" | "visual-studio-code.desktop" => Some("Code"),
        "codium.desktop" | "vscodium.desktop" => Some("VSCodium"),
        "cursor.desktop" => Some("Cursor"),
        "windsurf.desktop" => Some("Windsurf"),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn linux_jetbrains_prefix(app_id: &str) -> Option<&'static str> {
    match app_id {
        "jetbrains-idea.desktop" => Some("IntelliJIdea"),
        "jetbrains-pycharm.desktop" => Some("PyCharm"),
        "jetbrains-webstorm.desktop" => Some("WebStorm"),
        "jetbrains-clion.desktop" => Some("CLion"),
        "jetbrains-rustrover.desktop" => Some("RustRover"),
        "jetbrains-goland.desktop" => Some("GoLand"),
        "jetbrains-rider.desktop" => Some("Rider"),
        "jetbrains-phpstorm.desktop" => Some("PhpStorm"),
        "jetbrains-rubymine.desktop" => Some("RubyMine"),
        "jetbrains-datagrip.desktop" => Some("DataGrip"),
        _ => None,
    }
}

/// Reads recent projects from a Linux VS Code-family SQLite database under `config_dir`.
#[cfg(target_os = "linux")]
pub fn read_vscode_linux_source<S: std::hash::BuildHasher>(
    app_id: &str,
    config_dir: &Path,
    seen_dbs: &mut HashSet<PathBuf, S>,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    let dir_name = linux_vscode_dir_name(app_id).ok_or(SkipReason::MissingOrUnreadable)?;
    let db = config_dir
        .join(dir_name)
        .join("User")
        .join("globalStorage")
        .join("state.vscdb");
    Ok(try_read_vscode_db(&db, seen_dbs, blocked)?.unwrap_or_default())
}

/// Reads recent projects from a Linux `JetBrains` IDE options XML under `config_dir`.
#[cfg(target_os = "linux")]
pub fn read_jetbrains_linux_source(
    app_id: &str,
    recent_file: &str,
    home: &Path,
    config_dir: &Path,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    let prefix = linux_jetbrains_prefix(app_id).ok_or(SkipReason::MissingOrUnreadable)?;
    let jb_root = config_dir.join("JetBrains");
    if is_blocked_path(&jb_root, blocked) {
        return Err(SkipReason::Blocked);
    }
    let Ok(rd) = std::fs::read_dir(&jb_root) else {
        return Err(SkipReason::MissingOrUnreadable);
    };
    let mut best_xml: Option<PathBuf> = None;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with(prefix) {
            continue;
        }
        let xml = entry.path().join("options").join(recent_file);
        if xml.is_file() {
            match &best_xml {
                Some(prev) if prev.file_name() >= Some(&name) => {}
                _ => best_xml = Some(xml),
            }
        }
    }
    let xml_path = best_xml.ok_or(SkipReason::MissingOrUnreadable)?;
    let xml_text = read_bounded_utf8(&xml_path, blocked)?;
    let require_component = recent_file == "recentProjects.xml";
    parse_jetbrains_xml(&xml_text, home, require_component)
}

/// Reads recent local workspaces for a Linux Zed channel (`0-stable` or `0-preview`) from `data_dir`.
#[cfg(target_os = "linux")]
pub fn read_zed_linux_source(
    channel: &str,
    data_dir: &Path,
    blocked: &Blocked,
) -> Result<Vec<RawProject>, SkipReason> {
    let db_path = data_dir
        .join("zed")
        .join("db")
        .join(channel)
        .join("db.sqlite");
    read_zed_db_at(&db_path, blocked)
}
