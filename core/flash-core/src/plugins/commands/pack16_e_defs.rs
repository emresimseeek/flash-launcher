//! Shared command constants for Pack-16E (App Shortcut Cheatsheet and 2FA / OTP) appended to the
//! OS command tables.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const SHORTCUT_CHEATSHEET: Command = grouped(
    "navigation.shortcut_cheatsheet",
    "App Shortcuts",
    &[
        "Shortcut Cheatsheet",
        "Keyboard Shortcuts",
        "Cheatsheet",
        "Hotkeys",
    ],
    CommandAction::ShowList("shortcut_cheatsheet"),
    "Show App Shortcuts",
    CommandGroup::Pack16E,
);

pub(super) const OTP_CODES: Command = grouped(
    "security.otp",
    "2FA & OTP Codes",
    &[
        "2FA",
        "OTP",
        "TOTP",
        "Authenticator",
        "Verification Code",
        "One-Time Password",
    ],
    CommandAction::ShowList("otp"),
    "Open 2FA & OTP",
    CommandGroup::Pack16E,
);
