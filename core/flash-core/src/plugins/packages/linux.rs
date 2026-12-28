//! Linux `pacman` package manager provider (with optional `paru`/`yay` AUR helper support).
//!
//! Read-only queries (`pacman -Sl`, `-Q`, `-Qm`, `-Qu`, `-Qi`, `-Si`) run bounded in the
//! background without root privileges. Install, remove, and upgrade operations never run silently
//! as root: they build a strictly validated, single-quoted command string for the user's terminal.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flash_plugin_host::{Capture, RunOutcome, RunSpec, RunStop};

use super::parse::{InstalledFact, OutdatedFact};
use crate::program_runs::ProgramRunner;

/// Snapshot loaded from read-only `pacman -Sl`, `-Qm`, `-Q`, and `-Qu` calls.
pub(super) struct PacmanCatalogLoad {
    pub(super) repo_names: Vec<String>,
    pub(super) foreign_names: Vec<String>,
    pub(super) installed: Vec<InstalledFact>,
    pub(super) outdated: Vec<OutdatedFact>,
    pub(super) gap: Option<String>,
}

/// Runs read-only `pacman` queries to populate the catalog without root privileges.
pub(super) fn load_pacman_catalog(
    pacman: &Path,
    runner: &Arc<dyn ProgramRunner>,
    stop: &Arc<RunStop>,
) -> Option<PacmanCatalogLoad> {
    let mut gap: Option<String> = None;
    let deadline = Duration::from_secs(30);
    let spec = |args: &[&str], cap: usize, purpose: &'static str| RunSpec {
        program: pacman.to_path_buf(),
        args: args.iter().map(OsString::from).collect(),
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline,
        capture: Some(Capture::plain(cap, false)),
        purpose,
        is_secret: false,
    };

    let sl_res = runner.execute(&spec(&["-Sl"], PACMAN_SL_CAP, "pacman_sl"), stop);
    if stop.is_stopped() {
        return None;
    }
    let repo_names = if sl_res.outcome == RunOutcome::Exited(0) {
        parse_pacman_sl(&sl_res.output)
            .into_iter()
            .map(|e| e.name)
            .collect()
    } else {
        gap = Some("Could not read pacman sync catalog".to_owned());
        Vec::new()
    };

    let fm_res = runner.execute(&spec(&["-Qm"], PACMAN_QUERY_CAP, "pacman_qm"), stop);
    if stop.is_stopped() {
        return None;
    }
    let foreign = if fm_res.outcome == RunOutcome::Exited(0) {
        parse_pacman_foreign_set(&fm_res.output)
    } else {
        HashSet::new()
    };

    let installed_res = runner.execute(&spec(&["-Q"], PACMAN_QUERY_CAP, "pacman_q"), stop);
    if stop.is_stopped() {
        return None;
    }
    let installed = if installed_res.outcome == RunOutcome::Exited(0) {
        parse_pacman_q(&installed_res.output, &foreign)
    } else {
        gap.get_or_insert_with(|| "Could not read installed packages".to_owned());
        Vec::new()
    };

    let upgrades_res = runner.execute(&spec(&["-Qu"], PACMAN_OUTDATED_CAP, "pacman_qu"), stop);
    if stop.is_stopped() {
        return None;
    }
    // `pacman -Qu` exits 1 when no updates are available.
    let outdated = if upgrades_res.outcome == RunOutcome::Exited(0) {
        parse_pacman_qu(&upgrades_res.output, &foreign)
    } else {
        Vec::new()
    };

    Some(PacmanCatalogLoad {
        repo_names,
        foreign_names: foreign.into_iter().collect(),
        installed,
        outdated,
        gap,
    })
}

/// Maximum UTF-8 byte length accepted for a pacman/AUR package name.
pub const MAX_PACMAN_NAME_BYTES: usize = 256;

/// Output cap for `pacman -Sl` (~40x a typical Arch sync listing).
pub const PACMAN_SL_CAP: usize = 16 * 1024 * 1024;
/// Output cap for `pacman -Q` / `-Qm`.
pub const PACMAN_QUERY_CAP: usize = 8 * 1024 * 1024;
/// Output cap for `pacman -Qu`.
pub const PACMAN_OUTDATED_CAP: usize = 4 * 1024 * 1024;
/// Output cap for `pacman -Qi` / `-Si`.
pub const PACMAN_INFO_CAP: usize = 256 * 1024;

/// Optional AUR helper detected on `PATH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AurHelper {
    /// `paru` AUR helper.
    Paru,
    /// `yay` AUR helper.
    Yay,
}

impl AurHelper {
    /// Executable name of this helper.
    #[must_use]
    pub const fn binary(self) -> &'static str {
        match self {
            Self::Paru => "paru",
            Self::Yay => "yay",
        }
    }
}

/// Outcome of activating one Linux package row.
pub(super) enum LinuxActivate {
    Terminal(String),
    Details(String),
}

pub(super) fn activate_linux_item(
    name: &str,
    installed: bool,
    outdated: bool,
    pick: crate::abi::Pick,
) -> Result<LinuxActivate, crate::error::Error> {
    let helper = find_aur_helper().map(|(h, _)| h);
    let op = if pick == crate::abi::Pick::Alternate {
        if installed {
            PacmanOp::Remove
        } else {
            return Ok(LinuxActivate::Details(name.to_owned()));
        }
    } else if outdated {
        PacmanOp::Upgrade
    } else if !installed {
        PacmanOp::Install
    } else {
        return Ok(LinuxActivate::Details(name.to_owned()));
    };
    let cmd = build_terminal_command(helper, op, Some(name))
        .map_err(|_| crate::error::Error::InvalidArgument { what: "package" })?;
    Ok(LinuxActivate::Terminal(cmd))
}

/// Interactive package operation opened in the user's terminal (never silent root).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacmanOp {
    /// Install a package (`-S`).
    Install,
    /// Remove a package and unused dependencies (`-Rns`).
    Remove,
    /// Upgrade one package (`-S`).
    Upgrade,
    /// Full system upgrade (`-Syu`).
    UpgradeAll,
}

/// Validates an Arch/pacman/AUR package name strictly:
/// non-empty, <= 256 bytes, does not start with `-` or `.`, and contains only
/// `[A-Za-z0-9@._+-]` so neither flag injection nor shell interpolation is possible.
#[must_use]
pub fn is_valid_pacman_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > MAX_PACMAN_NAME_BYTES
        || name.starts_with('-')
        || name.starts_with('.')
    {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'_' | b'+' | b'-'))
}

/// Validates a pacman/AUR search query string: strips control characters and rejects empty text.
#[must_use]
pub fn sanitize_search_query(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PACMAN_NAME_BYTES {
        return None;
    }
    if trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Finds `pacman` in `/usr/bin/pacman` or `PATH`.
#[must_use]
pub fn find_pacman() -> Option<PathBuf> {
    let fixed = Path::new("/usr/bin/pacman");
    if fixed.is_file() {
        return Some(fixed.to_path_buf());
    }
    find_in_path("pacman")
}

/// Finds an installed AUR helper (`paru` preferred over `yay`).
#[must_use]
pub fn find_aur_helper() -> Option<(AurHelper, PathBuf)> {
    if let Some(p) = find_in_path("paru") {
        return Some((AurHelper::Paru, p));
    }
    if let Some(p) = find_in_path("yay") {
        return Some((AurHelper::Yay, p));
    }
    None
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// POSIX single-quote escaping (`'` -> `'\''`) for safe terminal command display/execution.
#[must_use]
pub fn shell_quote(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Builds the exact terminal command for `op`, validating and single-quoting `pkg`.
///
/// Uses `paru`/`yay` directly when present (they invoke privilege escalation themselves only
/// when needed), otherwise `sudo pacman`. Never runs silently as root.
pub fn build_terminal_command(
    helper: Option<AurHelper>,
    op: PacmanOp,
    pkg: Option<&str>,
) -> Result<String, &'static str> {
    let prefix = match helper {
        Some(h) => h.binary().to_owned(),
        None => "sudo pacman".to_owned(),
    };
    match op {
        PacmanOp::UpgradeAll => Ok(format!("{prefix} -Syu")),
        PacmanOp::Install | PacmanOp::Upgrade => {
            let name = pkg.ok_or("missing package name")?;
            if !is_valid_pacman_name(name) {
                return Err("invalid package name");
            }
            Ok(format!("{prefix} -S -- {}", shell_quote(name)))
        }
        PacmanOp::Remove => {
            let name = pkg.ok_or("missing package name")?;
            if !is_valid_pacman_name(name) {
                return Err("invalid package name");
            }
            Ok(format!("{prefix} -Rns -- {}", shell_quote(name)))
        }
    }
}

/// One entry parsed from `pacman -Sl` (`<repo> <name> <version> [installed]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncEntry {
    /// Sync repository name (e.g. `core`, `extra`).
    pub repo: String,
    /// Package name.
    pub name: String,
    /// Available version string.
    pub version: String,
    /// Whether the package is currently installed.
    pub installed: bool,
}

/// Parses `pacman -Sl` output into validated sync-repository entries.
#[must_use]
pub fn parse_pacman_sl(bytes: &[u8]) -> Vec<SyncEntry> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(repo), Some(name), Some(version)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if !is_valid_pacman_name(name) {
            continue;
        }
        let rest = parts.next().unwrap_or("");
        let installed = rest.starts_with("[installed");
        out.push(SyncEntry {
            repo: repo.to_owned(),
            name: name.to_owned(),
            version: version.to_owned(),
            installed,
        });
    }
    out
}

/// Parses `pacman -Q` or `pacman -Qm` output (`<name> <version>`) into [`InstalledFact`] rows.
/// Packages listed in `foreign_names` are tagged as `is_cask = true` (AUR / foreign).
#[must_use]
pub fn parse_pacman_q<S: std::hash::BuildHasher>(
    bytes: &[u8],
    foreign_names: &HashSet<String, S>,
) -> Vec<InstalledFact> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(version)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !is_valid_pacman_name(name) {
            continue;
        }
        let is_aur = foreign_names.contains(name);
        out.push(InstalledFact {
            is_cask: is_aur,
            name: name.to_owned(),
            full_name: name.to_owned(),
            desc: if is_aur {
                "AUR / foreign package".to_owned()
            } else {
                String::new()
            },
            version: version.to_owned(),
            outdated: false,
            pinned: false,
        });
    }
    out
}

/// Parses `pacman -Qm` into a set of foreign/AUR package names.
#[must_use]
pub fn parse_pacman_foreign_set(bytes: &[u8]) -> HashSet<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut set = HashSet::new();
    for line in text.lines() {
        if let Some(name) = line.split_whitespace().next()
            && is_valid_pacman_name(name)
        {
            set.insert(name.to_owned());
        }
    }
    set
}

/// Parses `pacman -Qu` output (`<name> <old> -> <new>`) into [`OutdatedFact`] rows.
#[must_use]
pub fn parse_pacman_qu<S: std::hash::BuildHasher>(
    bytes: &[u8],
    foreign_names: &HashSet<String, S>,
) -> Vec<OutdatedFact> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(old_ver), Some(arrow), Some(new_ver)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if arrow != "->" || !is_valid_pacman_name(name) {
            continue;
        }
        out.push(OutdatedFact {
            is_cask: foreign_names.contains(name),
            name: name.to_owned(),
            installed_version: old_ver.to_owned(),
            current_version: new_ver.to_owned(),
            pinned: false,
        });
    }
    out
}

/// One search hit parsed from `pacman -Ss` / `paru -Ss` / `yay -Ss`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// Repository name (e.g. `extra`, `aur`).
    pub repo: String,
    /// Package name.
    pub name: String,
    /// Package version string.
    pub version: String,
    /// Short one-line package description.
    pub description: String,
    /// Whether the package is currently installed.
    pub installed: bool,
}

/// Parses `pacman -Ss` / `paru -Ss` / `yay -Ss` two-line records.
#[must_use]
pub fn parse_pacman_ss(bytes: &[u8]) -> Vec<SearchHit> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(header) = lines.next() {
        if header.starts_with(' ') || header.starts_with('\t') || header.trim().is_empty() {
            continue;
        }
        let mut parts = header.split_whitespace();
        let (Some(repo_name), Some(version)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some((repo, name)) = repo_name.split_once('/') else {
            continue;
        };
        if !is_valid_pacman_name(name) {
            continue;
        }
        let installed = header.contains("[installed");
        let description = if lines
            .peek()
            .is_some_and(|next| next.starts_with(' ') || next.starts_with('\t'))
        {
            lines.next().unwrap_or("").trim().to_owned()
        } else {
            String::new()
        };
        out.push(SearchHit {
            repo: repo.to_owned(),
            name: name.to_owned(),
            version: version.to_owned(),
            description,
            installed,
        });
    }
    out
}

/// Parses `pacman -Qi <pkg>` or `pacman -Si <pkg>` into ordered `(Key, Value)` pairs.
#[must_use]
pub fn parse_pacman_info(bytes: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(bytes);
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with(' ')
            && let Some((_, last_val)) = fields.last_mut()
        {
            let cont = line.trim();
            if !cont.is_empty() {
                last_val.push(' ');
                last_val.push_str(cont);
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                fields.push((key.to_owned(), val.to_owned()));
            }
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pacman_names_and_rejects_injection() {
        assert!(is_valid_pacman_name("ripgrep"));
        assert!(is_valid_pacman_name("lib32-mesa"));
        assert!(is_valid_pacman_name("python-gobject"));
        assert!(is_valid_pacman_name("ttf-jetbrains-mono-nerd"));
        assert!(is_valid_pacman_name("gtk+3"));
        assert!(!is_valid_pacman_name(""));
        assert!(!is_valid_pacman_name("-Syu"));
        assert!(!is_valid_pacman_name(".hidden"));
        assert!(!is_valid_pacman_name("foo; rm -rf /"));
        assert!(!is_valid_pacman_name("foo bar"));
        assert!(!is_valid_pacman_name("foo/bar"));
        assert!(!is_valid_pacman_name("foo'bar"));
    }

    #[test]
    fn builds_quoted_terminal_commands_for_pacman_and_aur_helpers() {
        assert_eq!(
            build_terminal_command(None, PacmanOp::Install, Some("ripgrep")),
            Ok("sudo pacman -S -- 'ripgrep'".to_owned())
        );
        assert_eq!(
            build_terminal_command(Some(AurHelper::Paru), PacmanOp::Remove, Some("yay-bin")),
            Ok("paru -Rns -- 'yay-bin'".to_owned())
        );
        assert_eq!(
            build_terminal_command(Some(AurHelper::Yay), PacmanOp::UpgradeAll, None),
            Ok("yay -Syu".to_owned())
        );
        assert_eq!(
            build_terminal_command(None, PacmanOp::UpgradeAll, None),
            Ok("sudo pacman -Syu".to_owned())
        );
        assert!(build_terminal_command(None, PacmanOp::Install, Some("foo;id")).is_err());
        assert!(build_terminal_command(None, PacmanOp::Remove, Some("-Rs")).is_err());
    }

    #[test]
    fn parses_pacman_outputs_accurately() {
        let foreign = parse_pacman_foreign_set(b"paru-bin 2.0.4-1\n");
        assert!(foreign.contains("paru-bin"));

        let sl = parse_pacman_sl(
            b"core bash 5.2.037-1 [installed]\nextra ripgrep 14.1.1-1\nextra bad;name 1.0\n",
        );
        assert_eq!(sl.len(), 2);
        assert!(sl[0].installed);
        assert_eq!(sl[1].name, "ripgrep");
        assert!(!sl[1].installed);

        let q = parse_pacman_q(b"bash 5.2.037-1\nparu-bin 2.0.4-1\n", &foreign);
        assert_eq!(q.len(), 2);
        assert!(!q[0].is_cask);
        assert!(q[1].is_cask);

        let qu = parse_pacman_qu(b"bash 5.2.037-1 -> 5.2.038-1\n", &foreign);
        assert_eq!(qu.len(), 1);
        assert_eq!(qu[0].installed_version, "5.2.037-1");
        assert_eq!(qu[0].current_version, "5.2.038-1");

        let ss = parse_pacman_ss(
            b"extra/ripgrep 14.1.1-1 [installed]\n    A search tool\naur/yay-bin 12.4.2-1 (+100 1.2)\n    AUR helper\n",
        );
        assert_eq!(ss.len(), 2);
        assert_eq!(ss[0].description, "A search tool");
        assert_eq!(ss[1].repo, "aur");
        assert!(!ss[1].installed);

        let info = parse_pacman_info(
            b"Name            : ripgrep\nVersion         : 14.1.1-1\nDescription     : Line-oriented\n                  search tool\n",
        );
        assert_eq!(info.len(), 3);
        assert_eq!(info[2].1, "Line-oriented search tool");
    }
}
