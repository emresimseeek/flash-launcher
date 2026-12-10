//! ISO/IEC 18004 tables for Error Correction Level M (versions 1 to 40).

/// Maximum UTF-8 byte length that fits in a Version 40-M QR code in byte mode.
/// Maximum UTF-8 bytes encoded in a Level M QR code (Version 40 byte mode).
pub const MAX_QR_BYTES: usize = 2331;

/// Minimum and maximum QR versions.
pub const MIN_VERSION: usize = 1;
/// Maximum QR code version supported (1..=40).
pub const MAX_VERSION: usize = 40;

/// Error-correction codewords per block for Level M, indexed by `version - 1`.
pub const EC_CODEWORDS_PER_BLOCK_M: [usize; 40] = [
    10, 16, 26, 18, 24, 16, 18, 22, 22, 26, // 1..=10
    30, 22, 22, 24, 24, 28, 28, 26, 26, 26, // 11..=20
    26, 28, 28, 28, 28, 28, 28, 28, 28, 28, // 21..=30
    28, 28, 28, 28, 28, 28, 28, 28, 28, 28, // 31..=40
];

/// Number of error-correction blocks for Level M, indexed by `version - 1`.
pub const NUM_BLOCKS_M: [usize; 40] = [
    1, 1, 1, 2, 2, 4, 4, 4, 5, 5, // 1..=10
    5, 8, 9, 9, 10, 10, 11, 13, 14, 16, // 11..=20
    17, 17, 18, 20, 21, 23, 25, 26, 28, 29, // 21..=30
    31, 33, 35, 37, 38, 40, 43, 45, 47, 49, // 31..=40
];

/// Module side length (`17 + 4 * version`).
#[must_use]
pub const fn grid_size(version: usize) -> usize {
    17 + 4 * version
}

/// Alignment pattern center coordinates for `version` (empty for version 1).
#[must_use]
pub fn alignment_positions(version: usize) -> Vec<usize> {
    if version <= 1 {
        return Vec::new();
    }
    let count = version / 7 + 2;
    let last = grid_size(version) - 7;
    // Version 32 is the single ISO 18004 exception whose step is 26 rather than 28.
    let step = if version == 32 {
        26
    } else {
        let span = last - 6;
        let intervals = count - 1;
        (span.div_ceil(intervals) + 1) & !1
    };
    let mut pos = Vec::with_capacity(count);
    pos.push(6);
    let mut coords = Vec::with_capacity(count - 1);
    let mut cur = last;
    for _ in 0..(count - 1) {
        coords.push(cur);
        cur = cur.saturating_sub(step);
    }
    coords.reverse();
    pos.extend(coords);
    pos
}

/// Total raw data + EC bits available in `version`.
#[must_use]
pub const fn raw_capacity_bits(version: usize) -> usize {
    let size = grid_size(version);
    // All modules minus three 8x8 finder+separator corners minus 1 dark module minus 30 format bits.
    let mut bits = size * size - 3 * 64 - 31;
    // Two timing strips between the finder separators.
    bits -= 2 * (size - 16);
    if version >= 2 {
        let align_count = version / 7 + 2;
        // (align_count^2 - 3) alignment patterns of 25 modules each, minus the (align_count - 2)
        // patterns that sit on each timing line (5 overlapping modules each).
        bits -= (align_count * align_count - 3) * 25;
        bits += 2 * (align_count - 2) * 5;
    }
    if version >= 7 {
        // Two 3x6 version information blocks.
        bits -= 36;
    }
    bits
}

/// Total codewords (data + EC) for `version`.
#[must_use]
pub const fn total_codewords(version: usize) -> usize {
    raw_capacity_bits(version) / 8
}

/// Total data codewords for `version` at Error Correction Level M.
#[must_use]
pub const fn data_codewords_m(version: usize) -> usize {
    total_codewords(version) - EC_CODEWORDS_PER_BLOCK_M[version - 1] * NUM_BLOCKS_M[version - 1]
}

/// Character count indicator width in bits for byte mode.
#[must_use]
pub const fn byte_count_bits(version: usize) -> usize {
    if version <= 9 { 8 } else { 16 }
}

/// Maximum payload length in bytes for `version` in byte mode at Level M.
#[must_use]
pub const fn byte_capacity_m(version: usize) -> usize {
    let data_bits = data_codewords_m(version) * 8;
    let header_bits = 4 + byte_count_bits(version);
    (data_bits - header_bits) / 8
}

/// Smallest QR version (1..=40) that fits `byte_len` bytes at Level M, or `None` if too large.
#[must_use]
pub fn pick_version(byte_len: usize) -> Option<usize> {
    (MIN_VERSION..=MAX_VERSION).find(|&v| byte_len <= byte_capacity_m(v))
}
