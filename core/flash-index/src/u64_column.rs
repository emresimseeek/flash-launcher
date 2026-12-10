//! Shared 32-byte-header + 8-byte-value memory-mapped column container used by `files.mtime`
//! (`i64`) and `files.size` (`u64`).

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use bytemuck::Pod;
use memmap2::Mmap;

use crate::hash::hash;
use crate::le::{u32_at, u64_at};

const VERSION: u32 = 1;
const HEADER_LEN: usize = 32;
const CHECKSUMMED_LEN: usize = 24;

fn build_header(magic: [u8; 8], generation: u64, len: usize) -> [u8; HEADER_LEN] {
    let count = u32::try_from(len).unwrap_or(u32::MAX);
    let mut header = [0_u8; HEADER_LEN];
    header[0..8].copy_from_slice(&magic);
    header[8..12].copy_from_slice(&VERSION.to_le_bytes());
    header[12..16].copy_from_slice(&count.to_le_bytes());
    header[16..24].copy_from_slice(&generation.to_le_bytes());
    let sum = hash(&header[..CHECKSUMMED_LEN]);
    header[24..32].copy_from_slice(&sum.to_le_bytes());
    header
}

/// Streams a 32-byte verified header followed by the raw little-endian bytes of `values` into
/// `out`, allocating no intermediate column buffer.
pub(crate) fn write_to<T: Pod, W: Write>(
    magic: [u8; 8],
    generation: u64,
    values: &[T],
    out: &mut W,
) -> io::Result<()> {
    debug_assert_eq!(std::mem::size_of::<T>(), 8);
    let header = build_header(magic, generation, values.len());
    out.write_all(&header)?;
    out.write_all(bytemuck::cast_slice(values))
}

/// Encodes `values` into a single `Vec<u8>`.
#[must_use]
pub(crate) fn encode<T: Pod>(magic: [u8; 8], generation: u64, values: &[T]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + std::mem::size_of_val(values));
    let _ = write_to(magic, generation, values, &mut out);
    out
}

/// Maps and verifies the sibling `file_name` next to `base_path` for `magic`, `generation`, and
/// `entry_count`. Returns `None` when absent, from another generation, or corrupted.
pub(crate) fn open_for_base<T: Pod>(
    base_path: &Path,
    file_name: &str,
    magic: [u8; 8],
    generation: u64,
    entry_count: u32,
) -> Option<Mmap> {
    debug_assert_eq!(std::mem::size_of::<T>(), 8);
    let path = base_path.with_file_name(file_name);
    let file = File::open(path).ok()?;
    let expected_len = HEADER_LEN.checked_add((entry_count as usize).checked_mul(8)?)?;
    // SAFETY: sibling column files are written only via temp-file write + atomic rename, matching
    // `Base`.
    let map = unsafe { Mmap::map(&file).ok()? };
    if map.len() != expected_len || map.len() < HEADER_LEN {
        return None;
    }
    if map[0..8] != magic
        || u32_at(&map, 8) != Some(VERSION)
        || u32_at(&map, 12) != Some(entry_count)
        || u64_at(&map, 16) != Some(generation)
        || u64_at(&map, 24) != Some(hash(&map[..CHECKSUMMED_LEN]))
    {
        return None;
    }
    let _ = bytemuck::try_cast_slice::<u8, T>(&map[HEADER_LEN..]).ok()?;
    Some(map)
}

/// Reads entry `id`'s value from a verified column mapping, or `T::zeroed()`.
#[must_use]
pub(crate) fn get<T: Pod>(map: &Mmap, id: u32) -> T {
    let Some(bytes) = map.get(HEADER_LEN..) else {
        return T::zeroed();
    };
    bytemuck::try_cast_slice::<u8, T>(bytes)
        .ok()
        .and_then(|slice| slice.get(id as usize).copied())
        .unwrap_or_else(T::zeroed)
}

#[cfg(test)]
mod tests {
    use std::io::BufWriter;

    use super::*;

    #[test]
    fn stream_write_matches_encode_and_round_trips() {
        let dir = flash_testkit::Scratch::new("flash-index-u64col", "stream");
        let base = dir.path().join("files.idx");
        let values = [0_u64, 42, u64::MAX];
        let magic = *b"FLASHTST";
        let path = dir.path().join("files.tst");
        {
            let mut w = BufWriter::new(File::create(&path).unwrap());
            write_to(magic, 11, &values, &mut w).unwrap();
            w.flush().unwrap();
        }
        assert_eq!(
            std::fs::read(&path).unwrap(),
            encode(magic, 11, &values),
            "streaming write_to must produce byte-identical output to encode"
        );
        let map = open_for_base::<u64>(&base, "files.tst", magic, 11, 3).unwrap();
        assert_eq!(get::<u64>(&map, 0), 0);
        assert_eq!(get::<u64>(&map, 1), 42);
        assert_eq!(get::<u64>(&map, 2), u64::MAX);
        assert_eq!(get::<u64>(&map, 3), 0);
    }
}
