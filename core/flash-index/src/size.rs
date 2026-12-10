//! Companion byte-size storage (`files.size`) for a base index.
//!
//! Kept in a sibling file so the base layout (`Record` / header format version 1) stays untouched
//! while large-file hunters can read exact `u64` byte sizes directly from a memory map without disk
//! probes or heap allocations.
//!
//! Layout: `b"FLASHSIZ"` (8 bytes), `version u32` (1), `entry_count u32`, `generation u64`,
//! header checksum `u64` (of the 24 bytes before it), then `entry_count` little-endian `u64`
//! byte sizes (0 when unknown or for directories).

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use memmap2::Mmap;

use crate::u64_column;

/// The size file's name inside the index folder.
pub const SIZE_FILE: &str = "files.size";
/// The temp file a size file is written to before the atomic rename.
pub const TEMP_SIZE_FILE: &str = "files.size.tmp";

const MAGIC: [u8; 8] = *b"FLASHSIZ";

/// Where the size file of `dir` lives.
#[must_use]
pub fn size_path(dir: &Path) -> PathBuf {
    dir.join(SIZE_FILE)
}

/// Where the size file is written before it replaces [`size_path`].
#[must_use]
pub fn temp_size_path(dir: &Path) -> PathBuf {
    dir.join(TEMP_SIZE_FILE)
}

/// Streams `generation` and `sizes` directly into `out` without an intermediate column buffer.
pub(crate) fn write_to<W: Write>(generation: u64, sizes: &[u64], out: &mut W) -> io::Result<()> {
    u64_column::write_to(MAGIC, generation, sizes, out)
}

/// Encodes `sizes` (one per base entry, matching base order) for base `generation`.
#[must_use]
pub fn encode(generation: u64, sizes: &[u64]) -> Vec<u8> {
    u64_column::encode(MAGIC, generation, sizes)
}

/// Maps and verifies the sibling `files.size` of `base_path` for `generation` and `entry_count`.
/// Returns `None` when absent, from another generation, or corrupted.
pub(crate) fn open_for_base(base_path: &Path, generation: u64, entry_count: u32) -> Option<Mmap> {
    u64_column::open_for_base::<u64>(base_path, SIZE_FILE, MAGIC, generation, entry_count)
}

/// Reads entry `id`'s byte size from a verified `files.size` mapping, or `0`.
#[must_use]
pub(crate) fn get(map: &Mmap, id: u32) -> u64 {
    u64_column::get(map, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_and_open_round_trips_and_rejects_mismatch() {
        let dir = flash_testkit::Scratch::new("flash-index-size", "roundtrip");
        let base_file = dir.path().join("files.idx");
        let data = encode(7, &[0, 1_500_000_000, 42]);
        std::fs::write(size_path(dir.path()), data).unwrap();

        let map = open_for_base(&base_file, 7, 3).unwrap();
        assert_eq!(get(&map, 0), 0);
        assert_eq!(get(&map, 1), 1_500_000_000);
        assert_eq!(get(&map, 2), 42);
        assert_eq!(get(&map, 99), 0);

        assert!(open_for_base(&base_file, 8, 3).is_none());
        assert!(open_for_base(&base_file, 7, 4).is_none());
    }
}
