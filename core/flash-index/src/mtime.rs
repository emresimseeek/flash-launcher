//! Companion modification-timestamp storage (`files.mtime`) for [`crate::Base`].
//!
//! Keeping modification times in a separate memory-mapped sibling file leaves the `files.idx`
//! v1 record layout (12 bytes) and header intact while adding zero heap allocation on open.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use memmap2::Mmap;

use crate::u64_column;

/// Companion timestamp file name inside the index folder.
pub const MTIME_FILE: &str = "files.mtime";
/// Temporary companion timestamp file written before renaming over [`MTIME_FILE`].
pub const TEMP_MTIME_FILE: &str = "files.mtime.tmp";

const MAGIC: [u8; 8] = *b"FLASHMTM";

/// Where the companion modification-timestamp file of `dir` lives.
#[must_use]
pub fn mtime_path(dir: &Path) -> PathBuf {
    dir.join(MTIME_FILE)
}

/// Where a companion modification-timestamp file is written before replacing [`mtime_path`].
#[must_use]
pub fn temp_mtime_path(dir: &Path) -> PathBuf {
    dir.join(TEMP_MTIME_FILE)
}

/// Converts a filesystem `SystemTime` to signed Unix nanoseconds (`0` when unavailable).
#[must_use]
pub fn system_time_to_ns(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => {
            let neg = i64::try_from(e.duration().as_nanos()).unwrap_or(i64::MAX);
            neg.saturating_neg()
        }
    }
}

/// Streams `generation` and `mtimes` directly into `out` without an intermediate column buffer.
pub(crate) fn write_to<W: Write>(generation: u64, mtimes: &[i64], out: &mut W) -> io::Result<()> {
    u64_column::write_to(MAGIC, generation, mtimes, out)
}

/// Encodes `generation` and `mtimes` into the complete bytes of a `files.mtime` file.
#[cfg(test)]
#[must_use]
pub(crate) fn encode(generation: u64, mtimes: &[i64]) -> Vec<u8> {
    u64_column::encode(MAGIC, generation, mtimes)
}

/// Maps and verifies the sibling `files.mtime` of `base_path` for `generation` and `entry_count`.
/// Returns `None` when absent, from another generation, or corrupted.
pub(crate) fn open_for_base(base_path: &Path, generation: u64, entry_count: u32) -> Option<Mmap> {
    u64_column::open_for_base::<i64>(base_path, MTIME_FILE, MAGIC, generation, entry_count)
}

/// Reads entry `id`'s timestamp in nanoseconds from a verified `files.mtime` mapping, or `0`.
#[must_use]
pub(crate) fn get(map: &Mmap, id: u32) -> i64 {
    u64_column::get(map, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_and_open_round_trips_and_rejects_mismatch() {
        let dir = flash_testkit::Scratch::new("flash-index-mtime", "roundtrip");
        let base_file = dir.path().join("files.idx");
        let data = encode(7, &[0, 1_500_000_000, -42]);
        std::fs::write(mtime_path(dir.path()), data).unwrap();

        let map = open_for_base(&base_file, 7, 3).unwrap();
        assert_eq!(get(&map, 0), 0);
        assert_eq!(get(&map, 1), 1_500_000_000);
        assert_eq!(get(&map, 2), -42);
        assert_eq!(get(&map, 99), 0);

        assert!(open_for_base(&base_file, 8, 3).is_none());
        assert!(open_for_base(&base_file, 7, 4).is_none());
    }
}
