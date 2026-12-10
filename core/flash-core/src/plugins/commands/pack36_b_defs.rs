//! Shared command constants for Pack-36 Batch 2 (`PACK36_B`):
//! Rule-based Folder Automation (Mini Hazel) & One-Click LAN Drop + QR.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const FOLDER_RULES: Command = grouped(
    "files.folder_rules",
    "Folder Rules",
    &["hazel", "Mini Hazel", "Auto Organize", "Folder Automation"],
    CommandAction::ShowList("folder_rules"),
    "Open Folder Rules",
    CommandGroup::Pack36B,
);

pub(super) const LAN_DROP: Command = grouped(
    "network.lan_drop",
    "LAN Drop",
    &["local share", "Share File LAN", "HTTP Drop", "QR Share"],
    CommandAction::ShowList("lan_drop"),
    "Open LAN Drop",
    CommandGroup::Pack36B,
);
