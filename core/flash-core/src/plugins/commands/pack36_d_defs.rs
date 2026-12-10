//! Shared command constants for Pack-36 Batch 4 (`PACK36_D`):
//! Startup & Background Services Inspector and Universal Archive Inspector & Safe Extractor.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const STARTUP_SERVICES: Command = grouped(
    "system.startup_services",
    "Startup Services Inspector",
    &["launch agents", "autostart", "daemons"],
    CommandAction::ShowList("startup_services"),
    "Inspect Startup Services",
    CommandGroup::Pack36D,
);

pub(super) const ARCHIVE_INSPECTOR: Command = grouped(
    "files.archive_inspector",
    "Archive Inspector",
    &["inspect zip", "inspect tar", "extract archive", "unzip"],
    CommandAction::ShowList("archive_inspector"),
    "Inspect Archive",
    CommandGroup::Pack36D,
);
