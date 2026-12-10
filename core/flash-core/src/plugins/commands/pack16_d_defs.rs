//! Shared command constants for Pack-16D Workspaces appended to the OS command tables.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const WORKSPACES: Command = grouped(
    "workspaces.open",
    "Workspaces",
    &[
        "workspace",
        "scene",
        "scenes",
        "Workspaces",
        "Scene Launcher",
    ],
    CommandAction::ShowList("workspaces"),
    "Open Workspaces",
    CommandGroup::Pack16D,
);
