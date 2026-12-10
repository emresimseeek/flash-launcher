//! Shared command constants for Pack-16B file tools appended to the OS command tables.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const FILE_BUFFER: Command = grouped(
    "files.buffer",
    "File Buffer",
    &["buffer", "basket", "File Basket", "Multi-File Basket"],
    CommandAction::ShowList("file_buffer"),
    "Open File Buffer",
    CommandGroup::Pack16B,
);

pub(super) const BATCH_RENAME: Command = grouped(
    "files.batch_rename",
    "Batch Rename",
    &["rename", "Bulk Rename", "Multi Rename", "Rename Files"],
    CommandAction::ShowList("batch_rename"),
    "Open Batch Rename",
    CommandGroup::Pack16B,
);
