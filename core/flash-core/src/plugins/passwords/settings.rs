//! Settings schemas for `[onepassword]` and `[bitwarden]`.

use crate::abi::SettingKind;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};

/// Default seconds before a copied password or code is cleared from the clipboard.
pub const DEFAULT_CLEAR_AFTER_S: u32 = 90;
/// Minimum non-zero auto-clear timeout in seconds.
pub const MIN_CLEAR_AFTER_S: i64 = 10;
/// Maximum auto-clear timeout in seconds.
pub const MAX_CLEAR_AFTER_S: i64 = 600;
/// Default idle minutes before Flash locks Bitwarden.
pub const DEFAULT_LOCK_AFTER_MIN: u32 = 15;
/// Minimum Bitwarden idle lock timeout in minutes.
pub const MIN_LOCK_AFTER_MIN: i64 = 1;
/// Maximum Bitwarden idle lock timeout in minutes.
pub const MAX_LOCK_AFTER_MIN: i64 = 480;

fn check_clear_after_s(value: &Value) -> Result<(), &'static str> {
    let Some(n) = value.as_integer() else {
        return Err("expected an integer");
    };
    if n == 0 || (MIN_CLEAR_AFTER_S..=MAX_CLEAR_AFTER_S).contains(&n) {
        Ok(())
    } else {
        Err("must be 0 (never) or between 10 and 600 seconds")
    }
}

fn check_lock_after_min(value: &Value) -> Result<(), &'static str> {
    let Some(n) = value.as_integer() else {
        return Err("expected an integer");
    };
    if (MIN_LOCK_AFTER_MIN..=MAX_LOCK_AFTER_MIN).contains(&n) {
        Ok(())
    } else {
        Err("must be between 1 and 480 minutes")
    }
}

/// Schema for `[onepassword]`.
pub static ONEPASSWORD_SCHEMA: Schema = Schema {
    section: "onepassword",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Show 1Password in Flash. Needs the 1Password CLI and Integrate with 1Password CLI turned on in 1Password.",
            check: None,
            sync: SyncRule::Offer,
        },
        SettingDescriptor {
            key: "clear_after_s",
            kind: SettingKind::Integer,
            default: "90",
            doc: "Seconds before Flash clears a password or code it copied from 1Password, if you copied nothing else since. 0 never clears.",
            check: Some(check_clear_after_s),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// Schema for `[bitwarden]`.
pub static BITWARDEN_SCHEMA: Schema = Schema {
    section: "bitwarden",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Show Bitwarden in Flash. Needs the Bitwarden CLI, signed in once with bw login.",
            check: None,
            sync: SyncRule::Offer,
        },
        SettingDescriptor {
            key: "clear_after_s",
            kind: SettingKind::Integer,
            default: "90",
            doc: "Seconds before Flash clears a password or code it copied from Bitwarden, if you copied nothing else since. 0 never clears.",
            check: Some(check_clear_after_s),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "lock_after_min",
            kind: SettingKind::Integer,
            default: "15",
            doc: "Minutes without use before Flash locks Bitwarden again. It also locks on sleep, when the display sleeps, on a user switch and when Flash quits.",
            check: Some(check_lock_after_min),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

pub(crate) fn read_enabled(table: &Table) -> bool {
    table
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub(crate) fn read_clear_after_s(table: &Table) -> u32 {
    table
        .get("clear_after_s")
        .and_then(Value::as_integer)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n == 0 || (MIN_CLEAR_AFTER_S..=MAX_CLEAR_AFTER_S).contains(&i64::from(n)))
        .unwrap_or(DEFAULT_CLEAR_AFTER_S)
}

pub(crate) fn read_lock_after_min(table: &Table) -> u32 {
    table
        .get("lock_after_min")
        .and_then(Value::as_integer)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| (MIN_LOCK_AFTER_MIN..=MAX_LOCK_AFTER_MIN).contains(&i64::from(n)))
        .unwrap_or(DEFAULT_LOCK_AFTER_MIN)
}
