//! Git URL validation, hardened shallow clone, update check, and atomic folder swap.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flash_plugin_host::{
    Capture, GitDiscovery, GitFound, OnceProbe, RunOutcome, RunSpec, RunStop, run,
};
use flash_plugin_protocol::Limits;
use tracing::info;

use crate::error::Error;

/// Maximum byte length of a git repository URL.
pub const GIT_URL_BYTES: usize = 2048;
/// Wall-time deadline for `git clone`.
pub const GIT_CLONE_DEADLINE: Duration = Duration::from_secs(120);
/// Wall-time deadline for `git rev-parse --verify HEAD`.
pub const GIT_REV_PARSE_DEADLINE: Duration = Duration::from_secs(10);
/// Wall-time deadline for `git ls-remote <url> HEAD`.
pub const GIT_LS_REMOTE_DEADLINE: Duration = Duration::from_secs(30);
/// Maximum stderr bytes captured from a git command.
pub const GIT_ERROR_BYTES: usize = 16 * 1024;

/// Result of [`git_fetch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitFetchOutcome {
    /// Already installed at the same remote HEAD commit; no staging folder created.
    UpToDate,
    /// Cloned into a staging folder ready for `flash_plugin_review` and `flash_plugin_approve`.
    Staged {
        /// Absolute path to `<data>/plugins/git/staging/<16 hex>`.
        folder: PathBuf,
        /// The validated URL.
        url: String,
        /// Verified 40- or 64-hex HEAD commit.
        commit: String,
    },
}

/// Validates a production git repository URL (`https://` only, ASCII, no userinfo/query/fragment).
pub fn validate_git_url(url: &str) -> Result<(), Error> {
    if url.len() > GIT_URL_BYTES || !url.is_ascii() {
        return Err(Error::InvalidArgument { what: "git url" });
    }
    if url
        .bytes()
        .any(|b| b.is_ascii_control() || b == b' ' || b == b'\\')
    {
        return Err(Error::InvalidArgument { what: "git url" });
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(Error::InvalidArgument { what: "git url" });
    };
    if rest.contains('?') || rest.contains('#') {
        return Err(Error::InvalidArgument { what: "git url" });
    }
    let Some((authority, path)) = rest.split_once('/') else {
        return Err(Error::InvalidArgument { what: "git url" });
    };
    if authority.is_empty() || authority.contains('@') || path.is_empty() {
        return Err(Error::InvalidArgument { what: "git url" });
    }
    if !authority_ok(authority) {
        return Err(Error::InvalidArgument { what: "git url" });
    }
    Ok(())
}

fn authority_ok(authority: &str) -> bool {
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((ip, tail)) = rest.split_once(']') else {
            return false;
        };
        if ip.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        return tail.is_empty() || port_ok(tail);
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Some(p) = port
        && !port_digits_ok(p)
    {
        return false;
    }
    if host.is_empty() {
        return false;
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    host.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'!' | b'$' | b'&')
    })
}

fn port_ok(tail: &str) -> bool {
    tail.strip_prefix(':').is_some_and(port_digits_ok)
}

fn port_digits_ok(digits: &str) -> bool {
    !digits.is_empty() && digits.len() <= 5 && digits.parse::<u16>().is_ok()
}

/// Builds the exact hardened `git clone` argument vector.
#[must_use]
pub fn clone_argv(
    no_hooks_dir: &Path,
    url: &str,
    staging_dir: &Path,
    allow_file_protocol: bool,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-c"),
        OsString::from("protocol.allow=never"),
        OsString::from("-c"),
        OsString::from("protocol.https.allow=always"),
    ];
    if allow_file_protocol {
        args.push(OsString::from("-c"));
        args.push(OsString::from("protocol.file.allow=always"));
    }
    let mut hooks_arg = OsString::from("core.hooksPath=");
    hooks_arg.push(no_hooks_dir.as_os_str());
    args.extend([
        OsString::from("-c"),
        OsString::from("submodule.recurse=false"),
        OsString::from("-c"),
        OsString::from("core.symlinks=false"),
        OsString::from("-c"),
        hooks_arg,
        OsString::from("clone"),
        OsString::from("--depth"),
        OsString::from("1"),
        OsString::from("--no-tags"),
        OsString::from("--quiet"),
        OsString::from("--"),
        OsString::from(url),
        staging_dir.as_os_str().to_os_string(),
    ]);
    args
}

/// Builds the exact hardened `git ls-remote` argument vector.
#[must_use]
pub fn ls_remote_argv(url: &str, allow_file_protocol: bool) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-c"),
        OsString::from("protocol.allow=never"),
        OsString::from("-c"),
        OsString::from("protocol.https.allow=always"),
    ];
    if allow_file_protocol {
        args.push(OsString::from("-c"));
        args.push(OsString::from("protocol.file.allow=always"));
    }
    args.extend([
        OsString::from("ls-remote"),
        OsString::from(url),
        OsString::from("HEAD"),
    ]);
    args
}

/// Builds the exact `git rev-parse --verify HEAD` argument vector.
#[must_use]
pub fn rev_parse_argv(staging_dir: &Path) -> Vec<OsString> {
    vec![
        OsString::from("-C"),
        staging_dir.as_os_str().to_os_string(),
        OsString::from("rev-parse"),
        OsString::from("--verify"),
        OsString::from("HEAD"),
    ]
}

/// Validates a 40-hex (SHA-1) or 64-hex (SHA-256) commit hash.
#[must_use]
pub fn is_valid_commit(text: &str) -> bool {
    (text.len() == 40 || text.len() == 64)
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Resolves `git` through `discovery`, returning the binary path or `NotFound`.
pub fn resolve_git(discovery: &dyn GitDiscovery) -> Result<PathBuf, Error> {
    let probe = OnceProbe::new();
    match discovery.discover(&probe, &Limits::default()) {
        GitFound::Found(path) => Ok(path),
        GitFound::NotInstalled | GitFound::TooOld(_) => Err(Error::NotFound {
            what: "Git is not installed. Install it, then try again.",
        }),
    }
}

/// Parameters controlling a single git fetch (deadlines and test-only options).
pub struct GitFetchConfig {
    /// Deadline for `git clone`.
    pub clone_deadline: Duration,
    /// Deadline for `git ls-remote`.
    pub ls_remote_deadline: Duration,
    /// Deadline for `git rev-parse`.
    pub rev_parse_deadline: Duration,
    /// Extra environment variables (for example test-only `GIT_CONFIG_GLOBAL`).
    pub extra_env: Vec<(OsString, OsString)>,
    /// Test-only seam allowing `file://` URLs for offline local bare-repo tests.
    pub allow_file_protocol: bool,
}

impl Default for GitFetchConfig {
    fn default() -> Self {
        Self {
            clone_deadline: GIT_CLONE_DEADLINE,
            ls_remote_deadline: GIT_LS_REMOTE_DEADLINE,
            rev_parse_deadline: GIT_REV_PARSE_DEADLINE,
            extra_env: Vec::new(),
            allow_file_protocol: false,
        }
    }
}

/// Clones `url` into `<data>/plugins/git/staging/<16 hex>/`, or returns `UpToDate` if
/// `existing_commit` matches `ls-remote HEAD`.
pub fn fetch_repository(
    data_root: &Path,
    git_bin: &Path,
    url: &str,
    existing_commit: Option<&str>,
    stop: &Arc<RunStop>,
    cfg: &GitFetchConfig,
) -> Result<GitFetchOutcome, Error> {
    if !(cfg.allow_file_protocol && url.starts_with("file://")) {
        validate_git_url(url)?;
    }
    if let Some(current_commit) = existing_commit
        && let Some(remote_commit) = run_ls_remote(git_bin, url, stop, cfg)?
        && remote_commit == current_commit
    {
        return Ok(GitFetchOutcome::UpToDate);
    }

    let git_root = data_root.join("plugins").join("git");
    let no_hooks = git_root.join("no-hooks");
    let staging_root = git_root.join("staging");
    fs::create_dir_all(&no_hooks).map_err(|source| Error::Io {
        context: "creating git hooks folder",
        source,
    })?;
    fs::create_dir_all(&staging_root).map_err(|source| Error::Io {
        context: "creating git staging folder",
        source,
    })?;

    let staging_dir = staging_root.join(random_hex_16());
    let clone_args = clone_argv(&no_hooks, url, &staging_dir, cfg.allow_file_protocol);
    if let Err(err) = run_git_step(
        git_bin,
        clone_args,
        cfg.clone_deadline,
        "git.clone",
        stop,
        &cfg.extra_env,
        false,
    ) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let rev_args = rev_parse_argv(&staging_dir);
    let rev_out = match run_git_step(
        git_bin,
        rev_args,
        cfg.rev_parse_deadline,
        "git.rev_parse",
        stop,
        &cfg.extra_env,
        true,
    ) {
        Ok(out) => out,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };
    let commit = rev_out.trim().to_owned();
    if !is_valid_commit(&commit) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(Error::PluginRefused {
            reason: "Git could not verify the repository commit.".to_owned(),
        });
    }

    Ok(GitFetchOutcome::Staged {
        folder: staging_dir,
        url: url.to_owned(),
        commit,
    })
}

fn run_ls_remote(
    git_bin: &Path,
    url: &str,
    stop: &Arc<RunStop>,
    cfg: &GitFetchConfig,
) -> Result<Option<String>, Error> {
    let args = ls_remote_argv(url, cfg.allow_file_protocol);
    let out = run_git_step(
        git_bin,
        args,
        cfg.ls_remote_deadline,
        "git.ls_remote",
        stop,
        &cfg.extra_env,
        true,
    )?;
    let commit = out
        .lines()
        .next()
        .and_then(|line| line.split('\t').next())
        .map(str::trim)
        .filter(|s| is_valid_commit(s))
        .map(str::to_owned);
    Ok(commit)
}

fn run_git_step(
    git_bin: &Path,
    args: Vec<OsString>,
    deadline: Duration,
    purpose: &'static str,
    stop: &Arc<RunStop>,
    extra_env: &[(OsString, OsString)],
    capture_stdout: bool,
) -> Result<String, Error> {
    let mut env_add = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];
    env_add.extend(extra_env.iter().cloned());
    let spec = RunSpec {
        program: git_bin.to_path_buf(),
        args,
        cwd: None,
        env_add,
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline,
        capture: Some(Capture {
            cap_bytes: GIT_ERROR_BYTES,
            with_stderr: !capture_stdout,
            tail: true,
            on_chunk: None,
            secret: false,
            stderr_cap_bytes: capture_stdout.then_some(GIT_ERROR_BYTES),
        }),
        purpose,
        is_secret: false,
    };
    let started = Instant::now();
    let res = run(&spec, stop);
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let exit_code = match res.outcome {
        RunOutcome::Exited(code) => code,
        _ => -1,
    };
    let bytes = res.output.len();
    info!(
        target: "flash::core",
        purpose,
        outcome = ?res.outcome,
        exit_code,
        duration_ms,
        bytes,
        "git run finished"
    );
    match res.outcome {
        RunOutcome::Exited(0) => Ok(String::from_utf8_lossy(&res.output).into_owned()),
        RunOutcome::Cancelled => Err(Error::ShuttingDown),
        RunOutcome::TimedOut => Err(Error::Timeout {
            what: "Git timed out after 2 minutes.",
        }),
        RunOutcome::NotStarted => Err(Error::NotFound {
            what: "Git is not installed. Install it, then try again.",
        }),
        RunOutcome::Exited(code) => {
            let tail_src = if capture_stdout {
                String::from_utf8_lossy(res.stderr.as_bytes()).into_owned()
            } else {
                String::from_utf8_lossy(&res.output).into_owned()
            };
            let last_line = tail_src
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            let msg = if last_line.is_empty() {
                format!("Git could not clone it (exit {code}).")
            } else {
                format!("Git could not clone it (exit {code}): {last_line}")
            };
            Err(Error::Io {
                context: "running git",
                source: std::io::Error::other(msg),
            })
        }
        RunOutcome::Signalled(_) | RunOutcome::OutputCapped => Err(Error::Io {
            context: "running git",
            source: std::io::Error::other("Git could not reach the repository."),
        }),
    }
}

/// Result of moving a staged git folder into `<data>/plugins/git/<id_>/`.
/// Call [`SwappedGitFolder::commit`] once install succeeds, or [`SwappedGitFolder::rollback`] if
/// install fails so the previous version is restored intact.
#[derive(Debug)]
pub struct SwappedGitFolder {
    /// Installed destination folder `<data>/plugins/git/<id_>`.
    pub dest: PathBuf,
    /// Previous installation backup `<data>/plugins/git/<id_>.old`, if one existed.
    pub backup: Option<PathBuf>,
}

impl SwappedGitFolder {
    /// Deletes the `<id_>.old` backup folder after the new version is installed and pinned.
    pub fn commit(self) {
        if let Some(backup) = self.backup {
            let _ = fs::remove_dir_all(backup);
        }
    }

    /// Restores `<id_>.old` back to `dest` (removing the broken `dest` first) on install failure.
    pub fn rollback(self) {
        let _ = fs::remove_dir_all(&self.dest);
        if let Some(backup) = self.backup {
            let _ = fs::rename(backup, &self.dest);
        }
    }
}

/// Atomically moves `staging_folder` into `<data>/plugins/git/<id_>/`, swapping aside an existing
/// folder into `<id_>.old` without deleting it until the caller commits or rolls back.
pub fn swap_git_folder(
    data_root: &Path,
    plugin_id: &str,
    staging_folder: &Path,
    rename: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<SwappedGitFolder, Error> {
    let git_root = data_root.join("plugins").join("git");
    fs::create_dir_all(&git_root).map_err(|source| Error::Io {
        context: "creating git install directory",
        source,
    })?;
    let dest = git_root.join(plugin_id.replace('/', "_"));
    let backup = git_root.join(format!("{}.old", plugin_id.replace('/', "_")));
    let had_existing = dest.exists();
    if had_existing {
        let _ = fs::remove_dir_all(&backup);
        rename(&dest, &backup).map_err(|source| Error::Io {
            context: "moving previous git plugin aside",
            source,
        })?;
    }
    if let Err(source) = rename(staging_folder, &dest) {
        if had_existing {
            let _ = rename(&backup, &dest);
        }
        return Err(Error::Io {
            context: "moving git plugin into place",
            source,
        });
    }
    Ok(SwappedGitFolder {
        dest,
        backup: had_existing.then_some(backup),
    })
}

/// Returns true if `folder` is a strict direct child of `<data>/plugins/git/` (owned by Flash),
/// rejecting path traversal and reserved internal directories.
#[must_use]
pub fn is_flash_git_folder(data_root: &Path, folder: &Path) -> bool {
    if folder
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    let git_root = data_root.join("plugins").join("git");
    let Ok(rel) = folder.strip_prefix(&git_root) else {
        return false;
    };
    let mut comps = rel.components();
    let Some(std::path::Component::Normal(name)) = comps.next() else {
        return false;
    };
    if comps.next().is_some() {
        return false;
    }
    name != "staging" && name != "no-hooks"
}

/// Deletes leftover folders under `<data>/plugins/git/staging/`.
pub fn sweep_git_staging(data_root: &Path) {
    let staging_root = data_root.join("plugins").join("git").join("staging");
    let Ok(entries) = fs::read_dir(&staging_root) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = fs::remove_dir_all(entry.path());
    }
}

fn random_hex_16() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let mut hasher = blake3::Hasher::new();
    hasher.update(&std::process::id().to_le_bytes());
    hasher.update(&seq.to_le_bytes());
    hasher.update(&nanos.to_le_bytes());
    let hash = hasher.finalize();
    let mut out = String::with_capacity(16);
    for b in &hash.as_bytes()[..8] {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}
