//! Node discovery: the `[plugins] node` setting, then on macOS the login shell (a GUI app's PATH
//! does not hold nvm's Node), then PATH, then `node --version` against 24.12.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use flash_plugin_protocol::Limits;

use crate::api::{NodeDiscovery, NodeFound, ProbeRun};

/// The lowest Node.js the runner needs: type stripping is stable from 24.12.
pub const MIN_NODE: (u64, u64) = (24, 12);

/// The lowest Git version required for per-protocol `protocol.<name>.allow` hardening.
pub const GIT_MIN_VERSION: (u64, u64, u64) = (2, 12, 0);

/// macOS shim path that may trigger an unwanted developer-tools install prompt; always skipped.
pub const MACOS_GIT_SHIM: &str = "/usr/bin/git";

/// macOS developer-tools Git paths checked directly without invoking the shim.
pub const MACOS_GIT_FALLBACKS: &[&str] = &[
    "/Library/Developer/CommandLineTools/usr/bin/git",
    "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
];

/// Outcome of locating a usable `git` binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitFound {
    /// Git `>= 2.12.0` at this absolute path.
    Found(PathBuf),
    /// No usable Git binary was found.
    NotInstalled,
    /// Found Git, but its version is older than [`GIT_MIN_VERSION`].
    TooOld(String),
}

/// Finds `git` without triggering OS install shims; runs on the calling thread of a fetch.
pub trait GitDiscovery: Send + Sync {
    /// Locates `git`, using `probe` for any shell or `--version` check.
    fn discover(&self, probe: &dyn ProbeRun, limits: &Limits) -> GitFound;
}

/// Production Git discovery chain (macOS login shell, PATH, OS developer-tools paths).
#[derive(Debug, Clone)]
pub struct ChainGitDiscovery {
    /// The shell for the macOS probe; `None` means `$SHELL`, else `/bin/zsh`.
    pub shell: Option<PathBuf>,
    /// The PATH to search; `None` means the process's own.
    pub path: Option<OsString>,
    /// Extra fallback paths checked in order (defaults to OS developer-tools locations).
    pub fallbacks: Option<Vec<PathBuf>>,
    /// Predicate checking whether a candidate path is an executable file; injectable for tests.
    pub is_file: fn(&Path) -> bool,
}

impl Default for ChainGitDiscovery {
    fn default() -> Self {
        Self {
            shell: None,
            path: None,
            fallbacks: None,
            is_file: executable,
        }
    }
}

/// Parses `git version MAJOR.MINOR.PATCH...` from `git --version` output.
#[must_use]
pub fn parse_git_version(output: &str) -> Option<(u64, u64, u64)> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("git version "))?;
    let rest = line.strip_prefix("git version ")?.trim();
    let token = rest.split_whitespace().next()?;
    let mut parts = token.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next()?.parse().ok()?;
    let patch_part = parts.next().unwrap_or("0");
    let patch_digits: String = patch_part
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let patch: u64 = if patch_digits.is_empty() {
        0
    } else {
        patch_digits.parse().ok()?
    };
    Some((major, minor, patch))
}

fn is_macos_git_shim(path: &Path) -> bool {
    cfg!(target_os = "macos") && path == Path::new(MACOS_GIT_SHIM)
}

fn default_git_fallbacks() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        MACOS_GIT_FALLBACKS.iter().map(PathBuf::from).collect()
    } else if cfg!(windows) {
        std::env::var_os("ProgramFiles")
            .map(|pf| PathBuf::from(pf).join("Git").join("cmd").join("git.exe"))
            .into_iter()
            .collect()
    } else {
        Vec::new()
    }
}

impl ChainGitDiscovery {
    fn shell_probe(&self, probe: &dyn ProbeRun, limits: &Limits) -> Option<PathBuf> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let shell = self.shell.clone().unwrap_or_else(|| {
            std::env::var_os("SHELL")
                .map(PathBuf::from)
                .filter(|s| s.is_absolute())
                .unwrap_or_else(|| PathBuf::from("/bin/zsh"))
        });
        let output = probe.run(
            &shell,
            &["-i", "-l", "-c", "command -v git"],
            limits.probe,
            64 * 1024,
        )?;
        output
            .lines()
            .rev()
            .map(str::trim)
            .map(PathBuf::from)
            .find(|p| !is_macos_git_shim(p) && (self.is_file)(p))
    }

    fn on_path(&self) -> Option<PathBuf> {
        let owned;
        let path = if let Some(p) = self.path.as_deref() {
            p
        } else {
            owned = std::env::var_os("PATH")?;
            owned.as_os_str()
        };
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        std::env::split_paths(path)
            .map(|dir| dir.join(name))
            .find(|p| !is_macos_git_shim(p) && (self.is_file)(p))
    }

    fn find_in_fallbacks(&self) -> Option<PathBuf> {
        let list = self.fallbacks.clone().unwrap_or_else(default_git_fallbacks);
        list.into_iter()
            .find(|p| !is_macos_git_shim(p) && (self.is_file)(p))
    }
}

impl GitDiscovery for ChainGitDiscovery {
    fn discover(&self, probe: &dyn ProbeRun, limits: &Limits) -> GitFound {
        let found = self
            .shell_probe(probe, limits)
            .or_else(|| self.on_path())
            .or_else(|| self.find_in_fallbacks());
        let Some(git) = found else {
            return GitFound::NotInstalled;
        };
        let Some(output) = probe.run(&git, &["--version"], limits.version_check, 1024) else {
            return GitFound::NotInstalled;
        };
        match parse_git_version(&output) {
            Some(ver) if ver >= GIT_MIN_VERSION => GitFound::Found(git),
            Some(_) => GitFound::TooOld(output.trim().to_owned()),
            None => GitFound::NotInstalled,
        }
    }
}

/// The production chain.
#[derive(Debug, Clone, Default)]
pub struct ChainDiscovery {
    /// `[plugins] node`, absolute, when set; then nothing else is tried.
    pub setting: Option<PathBuf>,
    /// The shell for the macOS probe; `None` means `$SHELL`, else `/bin/zsh`.
    pub shell: Option<PathBuf>,
    /// The PATH to search; `None` means the app's own.
    pub path: Option<OsString>,
}

fn executable(path: &Path) -> bool {
    path.is_absolute() && std::fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// Reads `vMAJOR.MINOR.PATCH` from `node --version` output.
#[must_use]
pub fn parse_version(output: &str) -> Option<(u64, u64, u64)> {
    let line = output.lines().map(str::trim).find(|l| l.starts_with('v'))?;
    let mut parts = line[1..].split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.trim().parse().ok()?;
    Some((major, minor, patch))
}

/// The last output line that is an absolute path to an existing file.
#[must_use]
pub fn last_path_line(output: &str) -> Option<PathBuf> {
    output
        .lines()
        .rev()
        .map(str::trim)
        .map(PathBuf::from)
        .find(|p| executable(p))
}

/// Finds the first `node` executable on `path_env` (or the process's `PATH` when `None`).
#[must_use]
pub fn node_on_path(path_env: Option<&OsStr>) -> Option<PathBuf> {
    let owned;
    let path = if let Some(p) = path_env {
        p
    } else {
        owned = std::env::var_os("PATH")?;
        owned.as_os_str()
    };
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|p| executable(p))
}

impl ChainDiscovery {
    fn shell_probe(&self, probe: &dyn ProbeRun, limits: &Limits) -> Option<PathBuf> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let shell = self.shell.clone().unwrap_or_else(|| {
            std::env::var_os("SHELL")
                .map(PathBuf::from)
                .filter(|s| s.is_absolute())
                .unwrap_or_else(|| PathBuf::from("/bin/zsh"))
        });
        let output = probe.run(
            &shell,
            &["-i", "-l", "-c", "command -v node"],
            limits.probe,
            64 * 1024,
        )?;
        last_path_line(&output)
    }

    fn on_path(&self) -> Option<PathBuf> {
        node_on_path(self.path.as_deref())
    }
}

impl NodeDiscovery for ChainDiscovery {
    fn discover(&self, probe: &dyn ProbeRun, limits: &Limits) -> NodeFound {
        let found = match &self.setting {
            Some(setting) => executable(setting).then(|| setting.clone()),
            None => self.shell_probe(probe, limits).or_else(|| self.on_path()),
        };
        let Some(node) = found else {
            return NodeFound::NoNode;
        };
        let Some(output) = probe.run(&node, &["--version"], limits.version_check, 1024) else {
            return NodeFound::NoNode;
        };
        match parse_version(&output) {
            Some((major, minor, _)) if (major, minor) >= MIN_NODE => NodeFound::Found(node),
            Some(_) => NodeFound::OldNode(output.trim().to_owned()),
            None => NodeFound::NoNode,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(parse_version("v24.12.0\n"), Some((24, 12, 0)));
        assert_eq!(parse_version("noise\nv22.23.1"), Some((22, 23, 1)));
        assert_eq!(parse_version("24.12.0"), None);
        assert!((24, 12) >= MIN_NODE);
        assert!((24, 11) < MIN_NODE);
        assert!((23, 99) < MIN_NODE);
    }

    #[test]
    fn git_versions_and_discovery_skip_shim() {
        struct FakeProbe {
            shell_out: &'static str,
            version_out: &'static str,
        }
        impl ProbeRun for FakeProbe {
            fn run(
                &self,
                _program: &Path,
                args: &[&str],
                _timeout: std::time::Duration,
                _cap: usize,
            ) -> Option<String> {
                if args == ["--version"] {
                    Some(self.version_out.to_owned())
                } else {
                    Some(self.shell_out.to_owned())
                }
            }
        }
        fn always_file(p: &Path) -> bool {
            p.is_absolute()
        }

        assert_eq!(
            parse_git_version("git version 2.54.0 (Apple Git-157)\n"),
            Some((2, 54, 0))
        );
        assert_eq!(parse_git_version("git version 2.12.0"), Some((2, 12, 0)));
        assert_eq!(
            parse_git_version("git version 2.47.1.windows.1"),
            Some((2, 47, 1))
        );
        assert_eq!(parse_git_version("not git"), None);
        assert!((2, 11, 9) < GIT_MIN_VERSION);
        assert!((2, 12, 0) >= GIT_MIN_VERSION);

        let fallback = PathBuf::from(if cfg!(windows) {
            r"C:\Program Files\Git\cmd\git.exe"
        } else {
            "/Library/Developer/CommandLineTools/usr/bin/git"
        });
        let disc = ChainGitDiscovery {
            shell: Some(PathBuf::from("/bin/zsh")),
            path: Some(OsString::from(if cfg!(windows) { "" } else { "/usr/bin" })),
            fallbacks: Some(vec![fallback.clone()]),
            is_file: always_file,
        };
        let found = disc.discover(
            &FakeProbe {
                shell_out: "/usr/bin/git\n",
                version_out: "git version 2.54.0 (Apple Git-157)\n",
            },
            &Limits::default(),
        );
        let expected = if cfg!(target_os = "linux") {
            PathBuf::from("/usr/bin/git")
        } else {
            fallback.clone()
        };
        assert_eq!(found, GitFound::Found(expected));

        let too_old = disc.discover(
            &FakeProbe {
                shell_out: "/usr/bin/git\n",
                version_out: "git version 2.11.9\n",
            },
            &Limits::default(),
        );
        assert!(matches!(too_old, GitFound::TooOld(_)));

        let none_disc = ChainGitDiscovery {
            shell: Some(PathBuf::from("/bin/zsh")),
            path: Some(OsString::new()),
            fallbacks: Some(Vec::new()),
            is_file: |_| false,
        };
        assert_eq!(
            none_disc.discover(
                &FakeProbe {
                    shell_out: "",
                    version_out: ""
                },
                &Limits::default()
            ),
            GitFound::NotInstalled
        );
    }
}
