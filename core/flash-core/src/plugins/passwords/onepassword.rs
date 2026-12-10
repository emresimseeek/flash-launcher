//! 1Password CLI (`op`) discovery, argv builders, JSON parsing, and stderr classification.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_plugin_host::{Capture, RunSpec};
use serde::Deserialize;

use super::{PASSWORD_STDERR_CAP, ParsedItem, SECRET_CAP};

/// Maximum accounts listed per 1Password load.
pub const MAX_OP_ACCOUNTS: usize = 8;
/// Capture cap for `op account list --format json`.
pub const OP_ACCOUNTS_CAP: usize = 64 * 1024;
/// Capture cap per account for `op item list --format json`.
pub const OP_LIST_CAP: usize = 16 * 1024 * 1024;
/// Deadline for quick 1Password commands (`account list`).
pub const OP_QUICK_DEADLINE: Duration = Duration::from_secs(30);
/// Deadline for 1Password commands that may wait for Touch ID / app approval.
pub const OP_APPROVAL_DEADLINE: Duration = Duration::from_secs(120);

const MAX_OP_ID_BYTES: usize = 64;

/// Fixed candidate paths for `op`, checked in order without PATH or shell probing.
pub(crate) fn find_op_cli() -> Option<PathBuf> {
    candidate_paths()
        .into_iter()
        .find(|path| std::fs::metadata(path).is_ok_and(|m| m.is_file()))
}

#[cfg(target_os = "macos")]
fn candidate_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/local/bin/op"),
        PathBuf::from("/opt/homebrew/bin/op"),
    ]
}

#[cfg(windows)]
fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        paths.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("op.exe"),
        );
    }
    if let Ok(prog) = std::env::var("ProgramFiles") {
        paths.push(PathBuf::from(prog).join("1Password CLI").join("op.exe"));
    }
    paths
}

#[cfg(all(unix, not(target_os = "macos")))]
fn candidate_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/local/bin/op"),
        PathBuf::from("/usr/bin/op"),
    ]
}

/// Validates a 1Password account, vault, or item id: 1..=64 ASCII alphanumeric characters.
#[must_use]
pub(crate) fn is_valid_op_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_OP_ID_BYTES && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn push_cache_flag(args: &mut Vec<OsString>) {
    // Disabling the Unix cache daemon ensures no background helper outlives a run.
    #[cfg(unix)]
    args.push(OsString::from("--cache=false"));
    #[cfg(not(unix))]
    let _ = args;
}

pub(crate) fn accounts_spec(program: &Path) -> RunSpec {
    let mut args = vec![
        OsString::from("account"),
        OsString::from("list"),
        OsString::from("--format"),
        OsString::from("json"),
    ];
    push_cache_flag(&mut args);
    RunSpec {
        program: program.to_path_buf(),
        args,
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline: OP_QUICK_DEADLINE,
        capture: Some(Capture::secret(OP_ACCOUNTS_CAP, PASSWORD_STDERR_CAP)),
        purpose: "onepassword.accounts",
        is_secret: true,
    }
}

pub(crate) fn list_spec(program: &Path, account_id: &str) -> RunSpec {
    let mut args = vec![
        OsString::from("item"),
        OsString::from("list"),
        OsString::from("--account"),
        OsString::from(account_id),
        OsString::from("--categories"),
        OsString::from("Login,Password"),
        OsString::from("--format"),
        OsString::from("json"),
    ];
    push_cache_flag(&mut args);
    RunSpec {
        program: program.to_path_buf(),
        args,
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline: OP_APPROVAL_DEADLINE,
        capture: Some(Capture::secret(OP_LIST_CAP, PASSWORD_STDERR_CAP)),
        purpose: "onepassword.list",
        is_secret: true,
    }
}

pub(crate) fn password_spec(
    program: &Path,
    account_id: &str,
    vault_id: &str,
    item_id: &str,
) -> RunSpec {
    let reference = format!("op://{vault_id}/{item_id}/password");
    let mut args = vec![
        OsString::from("read"),
        OsString::from("--no-newline"),
        OsString::from("--account"),
        OsString::from(account_id),
    ];
    push_cache_flag(&mut args);
    args.push(OsString::from(reference));
    RunSpec {
        program: program.to_path_buf(),
        args,
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline: OP_APPROVAL_DEADLINE,
        capture: Some(Capture::secret(SECRET_CAP, PASSWORD_STDERR_CAP)),
        purpose: "onepassword.secret",
        is_secret: true,
    }
}

pub(crate) fn otp_spec(program: &Path, account_id: &str, vault_id: &str, item_id: &str) -> RunSpec {
    let mut args = vec![
        OsString::from("item"),
        OsString::from("get"),
        OsString::from(item_id),
        OsString::from("--vault"),
        OsString::from(vault_id),
        OsString::from("--account"),
        OsString::from(account_id),
        OsString::from("--otp"),
    ];
    push_cache_flag(&mut args);
    RunSpec {
        program: program.to_path_buf(),
        args,
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: Vec::new(),
        deadline: OP_APPROVAL_DEADLINE,
        capture: Some(Capture::secret(SECRET_CAP, PASSWORD_STDERR_CAP)),
        purpose: "onepassword.secret",
        is_secret: true,
    }
}

#[derive(Deserialize)]
struct RawAccount {
    #[serde(default)]
    account_uuid: String,
}

#[derive(Deserialize)]
struct RawVault {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct RawItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    vault: Option<RawVault>,
    #[serde(default)]
    category: String,
    #[serde(default)]
    additional_information: String,
    #[serde(default)]
    favorite: bool,
}

/// Parses `op account list --format json` into validated account UUIDs (up to `MAX_OP_ACCOUNTS`).
pub(crate) fn parse_accounts(bytes: &[u8]) -> Result<(Vec<String>, usize), ()> {
    let raw: Vec<RawAccount> = serde_json::from_slice(bytes).map_err(|_| ())?;
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for entry in raw {
        if is_valid_op_id(&entry.account_uuid) {
            if out.len() < MAX_OP_ACCOUNTS {
                out.push(entry.account_uuid);
            }
        } else {
            skipped += 1;
        }
    }
    Ok((out, skipped))
}

/// Parses `op item list --format json` for one account; unknown JSON members are ignored.
pub(crate) fn parse_items(account_id: &str, bytes: &[u8]) -> Result<(Vec<ParsedItem>, usize), ()> {
    let raw: Vec<RawItem> = serde_json::from_slice(bytes).map_err(|_| ())?;
    let mut out = Vec::with_capacity(raw.len());
    let mut skipped = 0usize;
    for entry in raw {
        let Some(vault) = entry.vault else {
            skipped += 1;
            continue;
        };
        if !is_valid_op_id(&entry.id) || !is_valid_op_id(&vault.id) || entry.title.trim().is_empty()
        {
            skipped += 1;
            continue;
        }
        let is_login = entry.category.eq_ignore_ascii_case("LOGIN");
        out.push(ParsedItem {
            account_id: account_id.to_owned(),
            vault_id: vault.id,
            vault_name: vault.name,
            item_id: entry.id,
            title: entry.title,
            username: entry.additional_information,
            is_favourite: entry.favorite,
            has_code: is_login,
            asks_master_password: false,
        });
    }
    Ok((out, skipped))
}

/// Classified stderr error from `op`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpErrorKind {
    NoAccounts,
    NotReachable,
    NotApproved,
    NoOtp,
    Other,
}

const OP_PHRASES: &[(&str, OpErrorKind)] = &[
    ("no accounts configured", OpErrorKind::NoAccounts),
    ("lostconnectiontoapp", OpErrorKind::NotReachable),
    ("connectionreset", OpErrorKind::NotReachable),
    ("cannot connect to 1password app", OpErrorKind::NotReachable),
    ("1password app is not running", OpErrorKind::NotReachable),
    ("authorization", OpErrorKind::NotApproved),
    ("dismissed", OpErrorKind::NotApproved),
    ("user cancelled", OpErrorKind::NotApproved),
    ("user canceled", OpErrorKind::NotApproved),
    ("no one-time password", OpErrorKind::NoOtp),
    ("one-time password not found", OpErrorKind::NoOtp),
];

/// Classifies `op` stderr bytes against known phrases; falls back to `Other`.
#[must_use]
pub(crate) fn classify_op_error(stderr: &[u8]) -> OpErrorKind {
    let lower = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    for &(needle, kind) in OP_PHRASES {
        if lower.contains(needle) {
            return kind;
        }
    }
    OpErrorKind::Other
}
