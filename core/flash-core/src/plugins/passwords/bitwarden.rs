//! Bitwarden CLI (`bw`) discovery, argv builders, JSON parsing, and stderr classification.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_plugin_host::{Capture, RunSpec, SecretBytes};
use serde::Deserialize;
use serde::de::IgnoredAny;

use super::{PASSWORD_STDERR_CAP, ParsedItem, SECRET_CAP};

/// Capture cap for `bw list items --nointeraction` (64 MiB; reserved, never touched past len).
pub const BW_LIST_CAP: usize = 64 * 1024 * 1024;
/// Capture cap for `bw unlock --raw` session key output.
pub const BW_SESSION_CAP: usize = 4 * 1024;
/// Capture cap for `bw status --nointeraction`.
pub const BW_STATUS_CAP: usize = 16 * 1024;
/// Deadline for quick Bitwarden commands (`status`, `get`, `lock`).
pub const BW_QUICK_DEADLINE: Duration = Duration::from_secs(30);
/// Deadline for heavier Bitwarden commands (`unlock`, `sync`, `list`).
pub const BW_UNLOCK_DEADLINE: Duration = Duration::from_secs(60);
/// Maximum time `Core::shutdown` waits for `bw lock` before killing it.
pub const BW_QUIT_LOCK_WAIT: Duration = Duration::from_secs(1);
/// Maximum master password length accepted by `flash_passwords_unlock`.
pub const MAX_MASTER_PASSWORD_BYTES: usize = 1024;

const BW_LOGIN_ITEM_TYPE: u8 = 1;

/// Fixed candidate paths for `bw`, checked in order without PATH or shell probing.
pub(crate) fn find_bw_cli() -> Option<PathBuf> {
    candidate_paths()
        .into_iter()
        .find(|path| std::fs::metadata(path).is_ok_and(|m| m.is_file()))
}

#[cfg(target_os = "macos")]
fn candidate_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/opt/homebrew/bin/bw"),
        PathBuf::from("/usr/local/bin/bw"),
    ]
}

#[cfg(windows)]
fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(data) = std::env::var("ProgramData") {
        paths.push(
            PathBuf::from(data)
                .join("chocolatey")
                .join("bin")
                .join("bw.exe"),
        );
    }
    paths
}

#[cfg(all(unix, not(target_os = "macos")))]
fn candidate_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/local/bin/bw"),
        PathBuf::from("/usr/bin/bw"),
    ]
}

/// Validates a Bitwarden item UUID in 8-4-4-4-12 hex form.
#[must_use]
pub(crate) fn is_valid_bw_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// Prepends `program`'s parent folder to `PATH` so Homebrew's Node-based `bw` finds `node`.
fn bw_env_add(program: &Path) -> Vec<(OsString, OsString)> {
    let Some(dir) = program.parent() else {
        return Vec::new();
    };
    let mut entries = vec![dir.to_path_buf()];
    if let Some(existing) = std::env::var_os("PATH") {
        entries.extend(std::env::split_paths(&existing));
    }
    match std::env::join_paths(entries) {
        Ok(joined) => vec![(OsString::from("PATH"), joined)],
        Err(_) => Vec::new(),
    }
}

fn bw_env_remove() -> Vec<OsString> {
    vec![OsString::from("BW_SESSION")]
}

pub(crate) fn status_spec(program: &Path) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![OsString::from("status"), OsString::from("--nointeraction")],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: Vec::new(),
        env_remove: bw_env_remove(),
        deadline: BW_QUICK_DEADLINE,
        capture: Some(Capture::secret(BW_STATUS_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.status",
        is_secret: true,
    }
}

pub(crate) fn unlock_spec(program: &Path, master_password: SecretBytes) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![
            OsString::from("unlock"),
            OsString::from("--passwordenv"),
            OsString::from("BW_PASSWORD"),
            OsString::from("--raw"),
            OsString::from("--nointeraction"),
        ],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: vec![(OsString::from("BW_PASSWORD"), master_password)],
        env_remove: bw_env_remove(),
        deadline: BW_UNLOCK_DEADLINE,
        capture: Some(Capture::secret(BW_SESSION_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.unlock",
        is_secret: true,
    }
}

pub(crate) fn sync_spec(program: &Path, session: SecretBytes) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![OsString::from("sync"), OsString::from("--nointeraction")],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: vec![(OsString::from("BW_SESSION"), session)],
        env_remove: bw_env_remove(),
        deadline: BW_UNLOCK_DEADLINE,
        capture: Some(Capture::secret(BW_STATUS_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.sync",
        is_secret: true,
    }
}

pub(crate) fn list_spec(program: &Path, session: SecretBytes) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![
            OsString::from("list"),
            OsString::from("items"),
            OsString::from("--nointeraction"),
        ],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: vec![(OsString::from("BW_SESSION"), session)],
        env_remove: bw_env_remove(),
        deadline: BW_UNLOCK_DEADLINE,
        capture: Some(Capture::secret(BW_LIST_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.list",
        is_secret: true,
    }
}

pub(crate) fn password_spec(program: &Path, session: SecretBytes, item_id: &str) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![
            OsString::from("get"),
            OsString::from("password"),
            OsString::from(item_id),
            OsString::from("--nointeraction"),
        ],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: vec![(OsString::from("BW_SESSION"), session)],
        env_remove: bw_env_remove(),
        deadline: BW_QUICK_DEADLINE,
        capture: Some(Capture::secret(SECRET_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.secret",
        is_secret: true,
    }
}

pub(crate) fn otp_spec(program: &Path, session: SecretBytes, item_id: &str) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![
            OsString::from("get"),
            OsString::from("totp"),
            OsString::from(item_id),
            OsString::from("--nointeraction"),
        ],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: vec![(OsString::from("BW_SESSION"), session)],
        env_remove: bw_env_remove(),
        deadline: BW_QUICK_DEADLINE,
        capture: Some(Capture::secret(SECRET_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.secret",
        is_secret: true,
    }
}

pub(crate) fn lock_spec(program: &Path, deadline: Duration) -> RunSpec {
    RunSpec {
        program: program.to_path_buf(),
        args: vec![OsString::from("lock"), OsString::from("--nointeraction")],
        cwd: None,
        env_add: bw_env_add(program),
        env_secret: Vec::new(),
        env_remove: bw_env_remove(),
        deadline,
        capture: Some(Capture::secret(BW_STATUS_CAP, PASSWORD_STDERR_CAP)),
        purpose: "bitwarden.lock",
        is_secret: true,
    }
}

/// Vault status reported by `bw status --nointeraction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BwStatus {
    Unauthenticated,
    Locked,
    Unlocked,
}

#[derive(Deserialize)]
struct RawStatus {
    #[serde(default)]
    status: String,
}

pub(crate) fn parse_status(bytes: &[u8]) -> Result<BwStatus, ()> {
    let raw: RawStatus = serde_json::from_slice(bytes).map_err(|_| ())?;
    match raw.status.as_str() {
        "unauthenticated" => Ok(BwStatus::Unauthenticated),
        "locked" => Ok(BwStatus::Locked),
        "unlocked" => Ok(BwStatus::Unlocked),
        _ => Err(()),
    }
}

#[derive(Deserialize)]
struct RawLogin {
    #[serde(default)]
    username: Option<String>,
    // Presence indicates a one-time code exists; the seed itself is never retained.
    #[serde(default)]
    totp: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct RawBwItem {
    #[serde(default)]
    id: String,
    #[serde(rename = "type", default)]
    item_type: u8,
    #[serde(default)]
    name: String,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    reprompt: u8,
    #[serde(default)]
    login: Option<RawLogin>,
}

/// Parses `bw list items --nointeraction`: keeps Login items (`type == 1`) and discards every
/// secret field (password, TOTP seed, notes, cards, identities).
pub(crate) fn parse_items(bytes: &[u8]) -> Result<(Vec<ParsedItem>, usize), ()> {
    let raw: Vec<RawBwItem> = serde_json::from_slice(bytes).map_err(|_| ())?;
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for entry in raw {
        if entry.item_type != BW_LOGIN_ITEM_TYPE {
            skipped += 1;
            continue;
        }
        if !is_valid_bw_id(&entry.id) || entry.name.trim().is_empty() {
            skipped += 1;
            continue;
        }
        let (username, has_code) = match entry.login {
            Some(login) => (login.username.unwrap_or_default(), login.totp.is_some()),
            None => (String::new(), false),
        };
        out.push(ParsedItem {
            account_id: String::new(),
            vault_id: String::new(),
            vault_name: String::new(),
            item_id: entry.id,
            title: entry.name,
            username,
            is_favourite: entry.favorite,
            has_code,
            asks_master_password: entry.reprompt != 0,
        });
    }
    Ok((out, skipped))
}

/// Classified stderr error from `bw`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BwErrorKind {
    WrongMasterPassword,
    NotSignedIn,
    Locked,
    NoPremium,
    NotFound,
    Other,
}

const BW_PHRASES: &[(&str, BwErrorKind)] = &[
    ("invalid master password", BwErrorKind::WrongMasterPassword),
    ("you are not logged in", BwErrorKind::NotSignedIn),
    ("vault is locked", BwErrorKind::Locked),
    ("premium status is required", BwErrorKind::NoPremium),
    ("not found", BwErrorKind::NotFound),
];

/// Classifies `bw` stderr bytes against known phrases; falls back to `Other`.
#[must_use]
pub(crate) fn classify_bw_error(stderr: &[u8]) -> BwErrorKind {
    let lower = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    for &(needle, kind) in BW_PHRASES {
        if lower.contains(needle) {
            return kind;
        }
    }
    BwErrorKind::Other
}
