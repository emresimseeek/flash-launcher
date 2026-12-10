//! Shared command constants for Pack-16 Batch 2e (`PACK16_F`): Hyper Key.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const HYPER_KEY: Command = grouped(
    "hyper.key",
    "Hyper Key",
    &[
        "hyperkey",
        "Caps Lock Hyper",
        "Hyper Bindings",
        "Hyper Chords",
    ],
    CommandAction::ShowList("hyper_key"),
    "Open Hyper Key",
    CommandGroup::Pack16F,
);
