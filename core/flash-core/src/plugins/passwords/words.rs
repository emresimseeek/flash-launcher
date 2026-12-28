//! Single home for user-facing status and error words of the password-manager plugins.
//!
//! Shown to the user and never logged. Timeout phrases are formatted from the deadline constants
//! so changing a deadline never leaves stale wording.

use std::time::Duration;

use crate::abi::SecretKind;

use super::Provider;

/// Maximum characters kept from the last stderr line shown in a generic failure message.
const MAX_STDERR_LINE_CHARS: usize = 160;

/// 1Password CLI install page opened when `op` is not found.
pub const OP_INSTALL_URL: &str = "https://www.1password.dev/cli/get-started/";
/// Bitwarden CLI install page opened when `bw` is not found.
pub const BW_INSTALL_URL: &str = "https://bitwarden.com/help/cli/";
/// macOS System Settings Privacy & Security pane URL.
pub const MAC_PRIVACY_URL: &str = "x-apple.systempreferences:com.apple.preference.security";
pub(crate) const CANCELLED: &str = "Cancelled.";

pub(crate) fn provider_off(provider: Provider) -> &'static str {
    match provider {
        Provider::OnePassword => "1Password is off. Turn it on in Settings, Integrations.",
        Provider::Bitwarden => "Bitwarden is off. Turn it on in Settings, Integrations.",
    }
}

pub(crate) fn cli_not_found(provider: Provider) -> &'static str {
    match provider {
        Provider::OnePassword => "Install the 1Password CLI to use it here.",
        Provider::Bitwarden => "Install the Bitwarden CLI to use it here.",
    }
}

pub(crate) fn loading(provider: Provider) -> &'static str {
    match provider {
        Provider::OnePassword => "Loading 1Password\u{2026}",
        Provider::Bitwarden => "Loading Bitwarden\u{2026}",
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) const OP_NO_ACCOUNTS: &str = "1Password found no accounts. In 1Password, turn on Settings, Developer, Integrate with 1Password CLI. On macOS 27, also allow Flash to use data shared by 1Password in Privacy & Security.";
#[cfg(target_os = "linux")]
pub(crate) const OP_NO_ACCOUNTS: &str = "1Password found no accounts. In 1Password, turn on Settings, Developer, Integrate with 1Password CLI.";
pub(crate) const OP_NOT_REACHABLE: &str =
    "Open 1Password and keep it in the menu bar, then try again.";
pub(crate) const OP_NOT_APPROVED: &str = "1Password did not approve. Try again.";

pub(crate) const BW_LOCKED: &str = "Bitwarden is locked. Press Enter to unlock.";
pub(crate) const BW_NOT_SIGNED_IN: &str = "Sign in once in Terminal: bw login";
pub(crate) const BW_WRONG_MASTER: &str = "That master password did not unlock Bitwarden.";
#[cfg(not(target_os = "linux"))]
pub(crate) const BW_SYNC_FAILED: &str = "Could not sync Bitwarden. Showing the copy on this Mac.";
#[cfg(target_os = "linux")]
pub(crate) const BW_SYNC_FAILED: &str =
    "Could not sync Bitwarden. Showing the copy on this computer.";
pub(crate) const BW_REPROMPT_SUBTITLE: &str = "Opens only in Bitwarden";
pub(crate) const BW_NO_PREMIUM: &str = "Bitwarden needs Premium for one-time codes.";

pub(crate) fn list_parse_failed(provider: Provider) -> &'static str {
    match provider {
        Provider::OnePassword => "Could not read 1Password's list. Press Enter to try again.",
        Provider::Bitwarden => "Could not read Bitwarden's list. Press Enter to try again.",
    }
}

pub(crate) fn list_capped(provider: Provider) -> &'static str {
    match provider {
        Provider::OnePassword => "1Password listed more than Flash can read (16 MiB per account).",
        Provider::Bitwarden => "Bitwarden listed more than Flash can read (64 MiB).",
    }
}

pub(crate) fn busy(provider: Provider) -> &'static str {
    match provider {
        Provider::OnePassword => "Flash is busy with 1Password. Try again.",
        Provider::Bitwarden => "Flash is busy with Bitwarden. Try again.",
    }
}

pub(crate) fn empty_secret(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => "This item has no password.",
        SecretKind::OneTimeCode => "This item has no one-time code.",
    }
}

pub(crate) fn non_utf8_secret(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => "This password is not text Flash can copy.",
        SecretKind::OneTimeCode => "This one-time code is not text Flash can copy.",
    }
}

pub(crate) fn timed_out(provider: Provider, deadline: Duration) -> String {
    let name = match provider {
        Provider::OnePassword => "1Password",
        Provider::Bitwarden => "Bitwarden",
    };
    let secs = deadline.as_secs();
    if secs >= 60 && secs.is_multiple_of(60) {
        let mins = secs / 60;
        let unit = if mins == 1 { "minute" } else { "minutes" };
        format!("{name} did not answer within {mins} {unit}.")
    } else {
        let unit = if secs == 1 { "second" } else { "seconds" };
        format!("{name} did not answer within {secs} {unit}.")
    }
}

pub(crate) fn list_failed(provider: Provider, stderr: &[u8]) -> String {
    let name = match provider {
        Provider::OnePassword => "1Password",
        Provider::Bitwarden => "Bitwarden",
    };
    let detail = cleaned_last_line(stderr);
    if detail.is_empty() {
        format!("Could not list {name}. Press Enter to try again.")
    } else {
        format!("Could not list {name}: {detail}. Press Enter to try again.")
    }
}

pub(crate) fn unlock_failed(stderr: &[u8]) -> String {
    let detail = cleaned_last_line(stderr);
    if detail.is_empty() {
        "Could not unlock Bitwarden.".to_owned()
    } else {
        format!("Could not unlock Bitwarden: {detail}")
    }
}

pub(crate) fn copy_failed(kind: SecretKind, stderr: &[u8]) -> String {
    let what = match kind {
        SecretKind::Password => "the password",
        SecretKind::OneTimeCode => "the one-time code",
    };
    let detail = cleaned_last_line(stderr);
    if detail.is_empty() {
        format!("Could not copy {what}.")
    } else {
        format!("Could not copy {what}: {detail}")
    }
}

/// Returns the last non-empty line of `stderr`, stripped of control characters and capped in length.
pub(crate) fn cleaned_last_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let Some(raw) = text.lines().rev().map(str::trim).find(|l| !l.is_empty()) else {
        return String::new();
    };
    let mut out = String::new();
    let mut count = 0usize;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if count >= MAX_STDERR_LINE_CHARS {
            out.push('\u{2026}');
            break;
        }
        out.push(ch);
        count += 1;
    }
    out
}
