//! Shared command constants for Pack-30 Batch 1 (`PACK30_A`):
//! Duplicate File & Photo Finder and One-Click Desktop Tidy.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const DUPLICATE_FINDER: Command = grouped(
    "files.duplicate_finder",
    "Duplicate File Finder",
    &["duplicates", "dedup", "duplicate photos", "same files"],
    CommandAction::ShowList("duplicate_finder"),
    "Find Duplicate Files",
    CommandGroup::Pack30A,
);

pub(super) const DESKTOP_TIDY: Command = grouped(
    "files.desktop_tidy",
    "One-Click Desktop Tidy",
    &["tidy desktop", "clean desktop", "organize desktop"],
    CommandAction::ShowList("desktop_tidy"),
    "Tidy Desktop",
    CommandGroup::Pack30A,
);
