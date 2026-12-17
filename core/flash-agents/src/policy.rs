//! Security policies, workspace path confinement, shell command classification,
//! and child-process environment scrubbing.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;

use flash_types::redacted_debug;
use serde::{Deserialize, Serialize};

use crate::AgentError;
pub use crate::command_guard::{CommandClass, CommandGuard};
use crate::model::{ApprovalPolicy, ApprovalRisk};

/// Result of evaluating a tool call against the active [`ApprovalPolicy`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum PolicyDecision {
    /// Tool call may proceed without prompting the user.
    Allow,
    /// Tool call must pause for user approval.
    RequireApproval {
        /// Whether the approval UI may offer "Allow for thread".
        /// Always `false` for [`ApprovalRisk::Destructive`].
        can_allow_thread: bool,
    },
    /// Tool call is forbidden outright under the current policy.
    Deny {
        /// Static, non-sensitive explanation.
        reason: String,
    },
}

/// Validates that `policy` is legal for a scheduled automation.
///
/// Hard security ceiling: automations may never run with [`ApprovalPolicy::FullAccess`].
pub fn validate_automation_policy(policy: ApprovalPolicy) -> Result<ApprovalPolicy, AgentError> {
    if policy == ApprovalPolicy::FullAccess {
        return Err(AgentError::PolicyDenied {
            reason: "automations cannot use full_access approval policy".to_owned(),
        });
    }
    Ok(policy)
}

/// Computes the effective approval policy after enforcing hard security ceilings.
///
/// For automations (`is_automation == true`), [`ApprovalPolicy::FullAccess`] is clamped down to
/// [`ApprovalPolicy::WorkspaceAuto`].
#[must_use]
pub const fn effective_policy(policy: ApprovalPolicy, is_automation: bool) -> ApprovalPolicy {
    if is_automation && matches!(policy, ApprovalPolicy::FullAccess) {
        ApprovalPolicy::WorkspaceAuto
    } else {
        policy
    }
}

/// Evaluates whether a tool call of `risk` may run under `policy`.
///
/// Hard invariants:
/// 1. Automations (`is_automation == true`) NEVER permit [`ApprovalPolicy::FullAccess`]
///    (clamped to [`ApprovalPolicy::WorkspaceAuto`]).
/// 2. [`ApprovalRisk::Destructive`] NEVER auto-allows and NEVER permits `AllowThread`
///    (`can_allow_thread: false`) regardless of policy (and is denied under `ReadOnly`).
#[must_use]
pub fn evaluate_tool_policy(
    policy: ApprovalPolicy,
    risk: ApprovalRisk,
    is_automation: bool,
) -> PolicyDecision {
    let effective = effective_policy(policy, is_automation);
    match (effective, risk) {
        (_, ApprovalRisk::Read)
        | (ApprovalPolicy::WorkspaceAuto, ApprovalRisk::WorkspaceWrite)
        | (
            ApprovalPolicy::FullAccess,
            ApprovalRisk::WorkspaceWrite | ApprovalRisk::ShellExec | ApprovalRisk::ExternalWrite,
        ) => PolicyDecision::Allow,
        (ApprovalPolicy::ReadOnly, _) => PolicyDecision::Deny {
            reason: "read_only policy forbids mutations and command execution".to_owned(),
        },
        (_, ApprovalRisk::Destructive) => PolicyDecision::RequireApproval {
            can_allow_thread: false,
        },
        (ApprovalPolicy::AskOnWrite, _)
        | (ApprovalPolicy::WorkspaceAuto, ApprovalRisk::ShellExec | ApprovalRisk::ExternalWrite) => {
            PolicyDecision::RequireApproval {
                can_allow_thread: true,
            }
        }
    }
}

/// Windows reserved device base names rejected on all platforms for portability and safety.
const WINDOWS_RESERVED_DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Workspace path confiner ensuring all reads and writes remain strictly inside `active_root`.
#[derive(Clone)]
pub struct PathConfine {
    active_root: PathBuf,
    root_handle: Arc<same_file::Handle>,
    allow_sensitive_writes: bool,
}

redacted_debug!(PathConfine { allow_sensitive_writes ; active_root, root_handle });

impl PathConfine {
    /// Creates a confiner anchored to the canonicalized `active_root` directory.
    pub fn new(active_root: &Path) -> Result<Self, AgentError> {
        let canonical = std::fs::canonicalize(active_root).map_err(|source| AgentError::Io {
            context: "canonicalizing workspace root",
            source,
        })?;
        if !canonical.is_dir() {
            return Err(AgentError::PathViolation {
                reason: "workspace root must be an existing directory".to_owned(),
            });
        }
        let root_handle =
            same_file::Handle::from_path(&canonical).map_err(|source| AgentError::Io {
                context: "capturing workspace root identity",
                source,
            })?;
        Ok(Self {
            active_root: canonical,
            root_handle: Arc::new(root_handle),
            allow_sensitive_writes: false,
        })
    }

    /// Returns a copy with explicit permission to write `.git/` internals or `.env*` files.
    #[must_use]
    pub const fn with_sensitive_writes(mut self, allow: bool) -> Self {
        self.allow_sensitive_writes = allow;
        self
    }

    /// Returns the canonical workspace root path.
    #[must_use]
    pub fn active_root(&self) -> &Path {
        &self.active_root
    }

    /// Validates and resolves `candidate` for read access within `active_root`.
    pub fn resolve_read(&self, candidate: &Path) -> Result<PathBuf, AgentError> {
        self.resolve_confined(candidate, false)
    }

    /// Validates and resolves `candidate` for write access within `active_root`.
    ///
    /// Unless [`Self::with_sensitive_writes`] was enabled, blocks writes to `.git/` internals
    /// and `.env*` files.
    pub fn resolve_write(&self, candidate: &Path) -> Result<PathBuf, AgentError> {
        let resolved = self.resolve_confined(candidate, true)?;
        if !self.allow_sensitive_writes {
            let rel = resolved.strip_prefix(&self.active_root).map_err(|_| {
                AgentError::PathViolation {
                    reason: "resolved path escaped workspace root".to_owned(),
                }
            })?;
            check_sensitive_write_target(rel)?;
        }
        Ok(resolved)
    }

    fn resolve_confined(
        &self,
        candidate: &Path,
        allow_nonexistent: bool,
    ) -> Result<PathBuf, AgentError> {
        validate_raw_candidate(candidate)?;

        let raw_joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.active_root.join(candidate)
        };
        // Strip trailing separators and `.` segments before any `lstat`/`exists` call so
        // `src/link/` or `src/link/.` cannot bypass `symlink_metadata` detection.
        let joined = normalize_without_symlinks(&raw_joined);

        // Guard against dangling symlinks whose target points outside `active_root`.
        if let Ok(meta) = std::fs::symlink_metadata(&joined)
            && meta.file_type().is_symlink()
        {
            let target = std::fs::canonicalize(&joined).map_err(|_| AgentError::PathViolation {
                reason: "dangling or unreadable symlink rejected".to_owned(),
            })?;
            self.verify_contained(&target)?;
            return Ok(target);
        }

        if joined.exists() {
            let canonical = std::fs::canonicalize(&joined).map_err(|source| AgentError::Io {
                context: "canonicalizing candidate path",
                source,
            })?;
            self.verify_contained(&canonical)?;
            return Ok(canonical);
        }

        if !allow_nonexistent {
            // Even when reading a missing path, ensure its existing ancestor is confined before
            // reporting NotFound, so callers cannot probe outside the workspace.
            let _ = self.resolve_missing_target(&joined)?;
            return Err(AgentError::Io {
                context: "reading candidate path",
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "path does not exist"),
            });
        }

        self.resolve_missing_target(&joined)
    }

    fn resolve_missing_target(&self, joined: &Path) -> Result<PathBuf, AgentError> {
        let mut tail_segments: Vec<OsString> = Vec::new();
        let mut cursor = joined.to_path_buf();
        while !cursor.exists() {
            // Check for a dangling symlink at an intermediate component.
            if let Ok(meta) = std::fs::symlink_metadata(&cursor)
                && meta.file_type().is_symlink()
            {
                return Err(AgentError::PathViolation {
                    reason: "dangling symlink in target path rejected".to_owned(),
                });
            }
            let Some(name) = cursor.file_name() else {
                return Err(AgentError::PathViolation {
                    reason: "candidate path has no existing ancestor inside workspace".to_owned(),
                });
            };
            tail_segments.push(name.to_os_string());
            if !cursor.pop() {
                return Err(AgentError::PathViolation {
                    reason: "candidate path escaped workspace root".to_owned(),
                });
            }
        }

        let canonical_ancestor =
            std::fs::canonicalize(&cursor).map_err(|source| AgentError::Io {
                context: "canonicalizing existing ancestor",
                source,
            })?;
        self.verify_contained(&canonical_ancestor)?;

        let mut resolved = canonical_ancestor;
        for seg in tail_segments.into_iter().rev() {
            resolved.push(seg);
        }
        if !resolved.starts_with(&self.active_root) {
            return Err(AgentError::PathViolation {
                reason: "resolved target escaped workspace root".to_owned(),
            });
        }
        if let Ok(meta) = std::fs::symlink_metadata(&resolved)
            && meta.file_type().is_symlink()
        {
            return Err(AgentError::PathViolation {
                reason: "reconstructed target is a symlink".to_owned(),
            });
        }
        Ok(resolved)
    }

    fn verify_contained(&self, canonical_target: &Path) -> Result<(), AgentError> {
        if !canonical_target.starts_with(&self.active_root) {
            return Err(AgentError::PathViolation {
                reason: "path escapes active workspace root".to_owned(),
            });
        }

        // Cross-check root identity against the handle captured at `PathConfine::new` so a
        // swapped or remounted workspace root cannot spoof prefix equality.
        let matched_root = canonical_target
            .ancestors()
            .find(|anc| *anc == self.active_root.as_path())
            .ok_or_else(|| AgentError::PathViolation {
                reason: "workspace root is not an ancestor of target".to_owned(),
            })?;

        let current_handle =
            same_file::Handle::from_path(matched_root).map_err(|source| AgentError::Io {
                context: "verifying workspace root identity",
                source,
            })?;
        if *self.root_handle != current_handle {
            return Err(AgentError::PathViolation {
                reason: "workspace root identity mismatch".to_owned(),
            });
        }
        Ok(())
    }
}

fn normalize_without_symlinks(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        path.to_path_buf()
    } else {
        out
    }
}

/// Validates a raw candidate path string/components before any filesystem resolution.
pub(crate) fn validate_raw_candidate(candidate: &Path) -> Result<(), AgentError> {
    let raw = candidate.as_os_str();
    if raw.is_empty() {
        return Err(AgentError::PathViolation {
            reason: "empty path is not allowed".to_owned(),
        });
    }
    if os_str_contains_nul(raw) {
        return Err(AgentError::PathViolation {
            reason: "NUL byte in path is forbidden".to_owned(),
        });
    }

    let lossy = raw.to_string_lossy();
    if lossy.starts_with(r"\\.\")
        || lossy.starts_with(r"\\?\")
        || lossy.starts_with("//./")
        || lossy.starts_with("//?/")
        || lossy.starts_with(r"\??\")
    {
        return Err(AgentError::PathViolation {
            reason: "Windows device or NT namespace prefix is forbidden".to_owned(),
        });
    }
    if lossy.starts_with(r"\\") || lossy.starts_with("//") {
        return Err(AgentError::PathViolation {
            reason: "UNC network paths are forbidden".to_owned(),
        });
    }

    let mut comps = candidate.components().peekable();
    while let Some(component) = comps.next() {
        match component {
            Component::ParentDir => {
                return Err(AgentError::PathViolation {
                    reason: "parent directory traversal ('..') is forbidden".to_owned(),
                });
            }
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {
                    if !matches!(comps.peek(), Some(Component::RootDir)) {
                        return Err(AgentError::PathViolation {
                            reason: "drive-relative Windows path is forbidden".to_owned(),
                        });
                    }
                }
                Prefix::UNC(_, _)
                | Prefix::VerbatimUNC(_, _)
                | Prefix::Verbatim(_)
                | Prefix::DeviceNS(_) => {
                    return Err(AgentError::PathViolation {
                        reason: "UNC, verbatim, or device namespace path is forbidden".to_owned(),
                    });
                }
            },
            Component::Normal(seg) => {
                let seg_str = seg.to_string_lossy();
                if seg_str.contains(':') {
                    return Err(AgentError::PathViolation {
                        reason: "colon in path segment (NTFS ADS or drive syntax) is forbidden"
                            .to_owned(),
                    });
                }
                if is_windows_reserved_device(&seg_str) {
                    return Err(AgentError::PathViolation {
                        reason: "Windows reserved device name is forbidden".to_owned(),
                    });
                }
            }
            Component::RootDir | Component::CurDir => {}
        }
    }
    Ok(())
}

fn os_str_contains_nul(value: &OsStr) -> bool {
    value.as_encoded_bytes().contains(&0)
}

fn normalize_segment_base(segment: &str) -> &str {
    segment
        .split(':')
        .next()
        .unwrap_or(segment)
        .trim_end_matches([' ', '.'])
}

fn is_windows_reserved_device(segment: &str) -> bool {
    let base = normalize_segment_base(segment);
    let stem = base.split('.').next().unwrap_or(base);
    WINDOWS_RESERVED_DEVICES
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
}

fn check_sensitive_write_target(relative: &Path) -> Result<(), AgentError> {
    for component in relative.components() {
        if let Component::Normal(seg) = component {
            let name = seg.to_string_lossy();
            let base = normalize_segment_base(&name);
            if base.eq_ignore_ascii_case(".git") {
                return Err(AgentError::PathViolation {
                    reason: "writes inside .git/ are forbidden by default".to_owned(),
                });
            }
        }
    }
    if let Some(file_name) = relative.file_name() {
        let name = file_name.to_string_lossy();
        let lower = normalize_segment_base(&name).to_ascii_lowercase();
        if lower == ".env" || lower.starts_with(".env.") || lower.starts_with(".env") {
            return Err(AgentError::PathViolation {
                reason: "writes to .env* files are forbidden by default".to_owned(),
            });
        }
    }
    Ok(())
}

/// Exact environment variable names always stripped before spawning agent child processes.
const SCRUBBED_EXACT_KEYS: &[&str] = &[
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
    "XAI_API_KEY",
    "DEEPSEEK_API_KEY",
    "GROQ_API_KEY",
    "MISTRAL_API_KEY",
    "COHERE_API_KEY",
    "HF_TOKEN",
    "HUGGING_FACE_HUB_TOKEN",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "GITHUB_TOKEN",
    "GH_TOKEN",
    "GITLAB_TOKEN",
    "NPM_TOKEN",
    "CARGO_REGISTRY_TOKEN",
    "PYPI_API_TOKEN",
    "DATABASE_URL",
    "REDIS_URL",
    "RESEND_API_KEY",
    "CLOUDFLARE_API_TOKEN",
    "STRIPE_SECRET_KEY",
    "FLASH_STORE_ROOT_KEY",
];

/// Suffixes that identify credential/secret environment variables.
const SCRUBBED_SUFFIXES: &[&str] = &[
    "_SECRET",
    "_SECRET_KEY",
    "_API_KEY",
    "_ACCESS_TOKEN",
    "_AUTH_TOKEN",
    "_PRIVATE_KEY",
    "_PASSWORD",
    "_PASSWD",
    "_CREDENTIALS",
    "_TOKEN",
];

/// Returns `true` when `key` carries a Flash secret, API key, token, or credential that must be
/// stripped before spawning a child process.
#[must_use]
pub fn is_scrubbed_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if SCRUBBED_EXACT_KEYS.contains(&upper.as_str()) {
        return true;
    }
    if upper.starts_with("FLASH_")
        && (upper.contains("SECRET")
            || upper.contains("TOKEN")
            || upper.contains("KEY")
            || upper.contains("PASSWORD")
            || upper.contains("AUTH")
            || upper.contains("CREDENTIAL")
            || upper.contains("SESSION")
            || upper.contains("COOKIE")
            || upper.contains("PRIVATE")
            || upper.starts_with("FLASH_CLOUD_")
            || upper.starts_with("FLASH_SYNC_"))
    {
        return true;
    }
    SCRUBBED_SUFFIXES
        .iter()
        .any(|suffix| upper.ends_with(suffix))
}

/// Filters out secret, token, and Flash credential environment variables from `env`.
#[must_use]
pub fn scrub_child_env<I, K, V>(env: I) -> Vec<(OsString, OsString)>
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<OsString>,
    V: Into<OsString>,
{
    env.into_iter()
        .filter_map(|(k, v)| {
            let key: OsString = k.into();
            let key_str = key.to_string_lossy();
            if is_scrubbed_env_key(&key_str) {
                None
            } else {
                Some((key, v.into()))
            }
        })
        .collect()
}

/// Returns every currently-set environment variable name that should be removed via
/// `RunSpec::env_remove` before launching a child process.
#[must_use]
pub fn scrubbed_env_keys_from_current() -> Vec<OsString> {
    std::env::vars_os()
        .filter_map(|(k, _)| {
            let key_str = k.to_string_lossy();
            is_scrubbed_env_key(&key_str).then_some(k)
        })
        .collect()
}
