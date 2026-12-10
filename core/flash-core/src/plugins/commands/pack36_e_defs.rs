//! Shared command constants for Pack-36 Batch 5 (`PACK36_E`):
//! App Leftover & Data Inspector and Local X.509 PEM/DER Certificate Inspector.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const APP_LEFTOVERS: Command = grouped(
    "files.app_leftovers",
    "App Leftover Inspector",
    &["orphaned app data", "leftover folders", "app caches"],
    CommandAction::ShowList("app_leftovers"),
    "Inspect App Leftovers",
    CommandGroup::Pack36E,
);

pub(super) const CERT_INSPECTOR: Command = grouped(
    "security.cert_inspector",
    "X.509 Certificate Inspector",
    &["inspect pem", "inspect der", "ssl cert", "tls cert"],
    CommandAction::ShowList("cert_inspector"),
    "Inspect Certificate",
    CommandGroup::Pack36E,
);
