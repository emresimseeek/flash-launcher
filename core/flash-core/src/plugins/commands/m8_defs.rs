//! Built-in command definitions for Milestone M8 (30-Second Full Migrator).

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const MIGRATOR_OPEN: Command = grouped(
    "migrator.open",
    "Migrate from Another Launcher",
    &[
        "30-Second Switch",
        "Import Launcher Archive",
        "Import Aliases Hotkeys Layouts",
    ],
    CommandAction::Flash("migrator_open"),
    "Open Migrator",
    CommandGroup::HostTools,
);
