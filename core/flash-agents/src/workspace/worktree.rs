//! Isolated git worktree management under `<data_dir>/agent-worktrees/<project_id>/<thread_id>`.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use flash_plugin_host::program::{RunOutcome, RunStop};
use flash_types::redacted_debug;
use tracing::debug;

use crate::workspace::{GIT_META_CAP_BYTES, push_os, require_git_ok, run_git, str_args};
use crate::{AgentError, validate_safe_segment};

/// Maximum accepted patch size for [`check_apply_patch`] (4 MiB).
const MAX_CHECK_PATCH_BYTES: usize = 4 * 1024 * 1024;

/// Metadata returned when creating an isolated agent worktree.
#[derive(Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    /// Absolute filesystem path to the created worktree (redacted in `Debug`).
    pub worktree_path: PathBuf,
    /// Dedicated git branch created for the thread.
    pub branch_name: String,
    /// Full 40-char commit SHA from which the worktree was branched.
    pub base_commit: String,
}

redacted_debug!(WorktreeInfo { branch_name, base_commit ; worktree_path });

/// Computes the deterministic isolated worktree path for `(project_id, thread_id)`.
///
/// Path layout: `<data_dir>/agent-worktrees/<project_id>/<thread_id>`.
pub fn worktree_dir(
    data_dir: &Path,
    project_id: &str,
    thread_id: &str,
) -> Result<PathBuf, AgentError> {
    validate_safe_segment("project_id", project_id)?;
    validate_safe_segment("thread_id", thread_id)?;
    Ok(data_dir
        .join("agent-worktrees")
        .join(project_id)
        .join(thread_id))
}

/// Creates a dedicated git worktree and branch (`flash-agent/<thread_id>`) for an agent thread.
pub fn create_worktree(
    repo_root: &Path,
    data_dir: &Path,
    project_id: &str,
    thread_id: &str,
    base_ref: Option<&str>,
    stop: &RunStop,
) -> Result<WorktreeInfo, AgentError> {
    let target_dir = worktree_dir(data_dir, project_id, thread_id)?;
    if target_dir.exists() {
        return Err(AgentError::InvalidInput(
            "worktree directory already exists".to_owned(),
        ));
    }

    let ref_spec = base_ref
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HEAD");
    if ref_spec.starts_with('-') {
        return Err(AgentError::InvalidInput(
            "base_ref must not start with '-'".to_owned(),
        ));
    }

    let rev_args = str_args(&["rev-parse", "--verify", "--end-of-options", ref_spec]);
    let rev_out = require_git_ok(
        run_git(
            repo_root,
            &rev_args,
            GIT_META_CAP_BYTES,
            "agents.git.rev_parse",
            stop,
        )?,
        "resolving base commit",
    )?;
    let base_commit = String::from_utf8_lossy(&rev_out).trim().to_owned();
    if base_commit.is_empty() {
        return Err(AgentError::GitFailed {
            context: "resolving base commit",
            code: None,
        });
    }

    if let Some(parent) = target_dir.parent() {
        std::fs::create_dir_all(parent).map_err(|source| AgentError::Io {
            context: "creating agent worktree parent directory",
            source,
        })?;
    }

    let branch_name = format!("flash-agent/{thread_id}");
    let mut add_args = str_args(&["worktree", "add", "-b", &branch_name]);
    push_os(&mut add_args, target_dir.as_os_str());
    add_args.push(OsString::from(&base_commit));

    let _ = require_git_ok(
        run_git(
            repo_root,
            &add_args,
            GIT_META_CAP_BYTES,
            "agents.git.worktree_add",
            stop,
        )?,
        "creating git worktree",
    )?;

    debug!(
        target: "flash::agents",
        project_id,
        thread_id,
        "created isolated worktree"
    );

    Ok(WorktreeInfo {
        worktree_path: target_dir,
        branch_name,
        base_commit,
    })
}

/// Returns `true` when `worktree_path` has staged, unstaged, or untracked changes.
pub fn is_dirty(worktree_path: &Path, stop: &RunStop) -> Result<bool, AgentError> {
    let args = str_args(&[
        "-c",
        "core.quotepath=false",
        "status",
        "--porcelain=v1",
        "-uall",
    ]);
    let res = run_git(
        worktree_path,
        &args,
        GIT_META_CAP_BYTES,
        "agents.git.status",
        stop,
    )?;
    if res.outcome == RunOutcome::OutputCapped {
        return Ok(true);
    }
    let out = require_git_ok(res, "checking worktree cleanliness")?;
    Ok(!out.iter().all(u8::is_ascii_whitespace))
}

/// Removes an isolated worktree. Refuses dirty worktrees unless `force == true`.
pub fn remove_worktree(
    repo_root: &Path,
    worktree_path: &Path,
    force: bool,
    stop: &RunStop,
) -> Result<(), AgentError> {
    if !force && worktree_path.exists() && is_dirty(worktree_path, stop)? {
        return Err(AgentError::WorktreeDirty);
    }

    let mut args = str_args(&["worktree", "remove"]);
    if force {
        args.push(OsString::from("--force"));
    }
    args.push(OsString::from("--"));
    push_os(&mut args, worktree_path.as_os_str());

    let res = run_git(
        repo_root,
        &args,
        GIT_META_CAP_BYTES,
        "agents.git.worktree_remove",
        stop,
    )?;

    if res.outcome != RunOutcome::Exited(0) {
        if !force {
            return Err(match res.outcome {
                RunOutcome::Exited(code) => AgentError::GitFailed {
                    context: "removing git worktree",
                    code: Some(code),
                },
                _ => AgentError::GitFailed {
                    context: "removing git worktree",
                    code: None,
                },
            });
        }
        // Forced fallback: remove leftover directory and prune git worktree metadata.
        if worktree_path.exists() {
            std::fs::remove_dir_all(worktree_path).map_err(|source| AgentError::Io {
                context: "removing leftover worktree directory",
                source,
            })?;
        }
    }

    let prune_args = str_args(&["worktree", "prune"]);
    let _ = run_git(
        repo_root,
        &prune_args,
        GIT_META_CAP_BYTES,
        "agents.git.worktree_prune",
        stop,
    )?;

    if force && worktree_path.exists() {
        std::fs::remove_dir_all(worktree_path).map_err(|source| AgentError::Io {
            context: "cleaning removed worktree directory",
            source,
        })?;
    }

    Ok(())
}

/// Checks whether a unified diff `patch` applies cleanly to `repo_root` without mutating files.
pub fn check_apply_patch(
    repo_root: &Path,
    patch: &str,
    stop: &RunStop,
) -> Result<bool, AgentError> {
    if patch.len() > MAX_CHECK_PATCH_BYTES {
        return Err(AgentError::SizeLimitExceeded {
            what: "patch",
            limit_bytes: MAX_CHECK_PATCH_BYTES,
        });
    }
    if patch.trim().is_empty() {
        return Ok(true);
    }

    let temp_patch = TempPatchFile::create(patch)?;
    let mut args = str_args(&["apply", "--check", "--"]);
    push_os(&mut args, temp_patch.path.as_os_str());

    let res = run_git(
        repo_root,
        &args,
        GIT_META_CAP_BYTES,
        "agents.git.apply_check",
        stop,
    )?;

    match res.outcome {
        RunOutcome::Exited(0) => Ok(true),
        RunOutcome::Exited(1) => Ok(false),
        RunOutcome::Exited(code) => Err(AgentError::GitFailed {
            context: "checking patch applicability",
            code: Some(code),
        }),
        _ => Err(AgentError::GitFailed {
            context: "checking patch applicability",
            code: None,
        }),
    }
}

/// Atomically verifies (`git apply --check`) and applies a bounded unified patch (`<= 4 MiB`)
/// inside `repo_root` without invoking any shell.
pub fn apply_patch(repo_root: &Path, patch: &str, stop: &RunStop) -> Result<(), AgentError> {
    if patch.len() > MAX_CHECK_PATCH_BYTES {
        return Err(AgentError::SizeLimitExceeded {
            what: "patch",
            limit_bytes: MAX_CHECK_PATCH_BYTES,
        });
    }
    if patch.trim().is_empty() {
        return Ok(());
    }
    if !check_apply_patch(repo_root, patch, stop)? {
        return Err(AgentError::InvalidInput(
            "patch bundle does not apply cleanly to target worktree".to_owned(),
        ));
    }
    let temp_patch = TempPatchFile::create(patch)?;
    let mut args = str_args(&["apply", "--whitespace=nowarn", "--"]);
    push_os(&mut args, temp_patch.path.as_os_str());
    let _ = require_git_ok(
        run_git(
            repo_root,
            &args,
            GIT_META_CAP_BYTES,
            "agents.git.apply",
            stop,
        )?,
        "applying patch bundle",
    )?;
    Ok(())
}

struct TempPatchFile {
    path: PathBuf,
}

impl TempPatchFile {
    fn create(patch: &str) -> Result<Self, AgentError> {
        let dir = std::env::temp_dir();
        for _ in 0..8 {
            let mut raw = [0u8; 16];
            getrandom::fill(&mut raw).map_err(|_| AgentError::Io {
                context: "generating temporary patch filename",
                source: std::io::Error::other("OS random generator failed"),
            })?;
            let mut hex = String::with_capacity(32);
            for byte in raw {
                let _ = write!(hex, "{byte:02x}");
            }
            let file_path = dir.join(format!("flash-agent-patch-{hex}.diff"));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&file_path) {
                Ok(mut file) => {
                    if let Err(source) = file.write_all(patch.as_bytes()) {
                        let _ = std::fs::remove_file(&file_path);
                        return Err(AgentError::Io {
                            context: "writing temporary patch file",
                            source,
                        });
                    }
                    return Ok(Self { path: file_path });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => {
                    return Err(AgentError::Io {
                        context: "creating temporary patch file",
                        source,
                    });
                }
            }
        }
        Err(AgentError::Io {
            context: "creating temporary patch file",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "failed to allocate unique temporary patch file",
            ),
        })
    }
}

impl Drop for TempPatchFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
