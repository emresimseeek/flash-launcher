//! Shared command constants for Pack-16 Batch 2b (`PACK16_C`): Local Docker Control & Paste Stack.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const DOCKER_CONTAINERS: Command = grouped(
    "dev.docker",
    "Docker Containers",
    &["docker", "Containers", "Docker PS", "Docker Control"],
    CommandAction::ShowList("docker"),
    "Show Docker Containers",
    CommandGroup::Pack16C,
);

pub(super) const PASTE_STACK: Command = grouped(
    "clipboard.paste_stack",
    "Paste Stack",
    &["paste stack", "Paste Queue", "FIFO", "LIFO"],
    CommandAction::ShowList("paste_stack"),
    "Open Paste Stack",
    CommandGroup::Pack16C,
);

pub(super) const PASTE_STACK_NEXT: Command = grouped(
    "clipboard.paste_stack_next",
    "Paste Next from Stack",
    &["paste next", "Pop Paste Stack", "Next Stack Item"],
    CommandAction::PasteStackNext,
    "Paste Next from Stack",
    CommandGroup::Pack16C,
);
