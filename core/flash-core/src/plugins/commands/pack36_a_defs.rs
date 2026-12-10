//! Shared command constants for Pack-36 Batch 1 (`PACK36_A`):
//! Disk Space Map & Dev Cache Hunter and File Integrity & Hash Verifier.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const DISK_CACHE_HUNTER: Command = grouped(
    "files.disk_cache",
    "Dev Cache Hunter",
    &["disk space", "node_modules", "Clean Caches", "Disk Map"],
    CommandAction::ShowList("disk_cache"),
    "Scan Dev Caches",
    CommandGroup::Pack36A,
);

pub(super) const FILE_HASH: Command = grouped(
    "files.hash",
    "Verify File Hash",
    &["sha256", "blake3", "checksum", "File Integrity"],
    CommandAction::ShowList("file_hash"),
    "Verify File Hash",
    CommandGroup::Pack36A,
);
