//! Shared command constants for Pack-30 Batch 2 (`PACK30_B`):
//! Project Folder Template Scaffolder and Offline Password Strength & Entropy Auditor.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const FOLDER_TEMPLATES: Command = grouped(
    "files.folder_templates",
    "Project Folder Scaffolder",
    &["folder templates", "scaffold project", "new project tree"],
    CommandAction::ShowList("folder_templates"),
    "Scaffold Project Folder",
    CommandGroup::Pack30B,
);

pub(super) const PASSWORD_AUDIT: Command = grouped(
    "security.password_audit",
    "Passphrase Entropy Auditor",
    &["entropy check", "passphrase strength", "crack time"],
    CommandAction::ShowList("password_audit"),
    "Audit Passphrase Strength",
    CommandGroup::Pack30B,
);
