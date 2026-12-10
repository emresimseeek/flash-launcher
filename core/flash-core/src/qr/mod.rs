//! Pure-Rust QR code encoder (ISO/IEC 18004, byte mode, Error Correction Level M, versions 1-40).

mod matrix;
mod rs;
pub mod tables;

use crate::error::Error;
use tables::{
    EC_CODEWORDS_PER_BLOCK_M, NUM_BLOCKS_M, byte_count_bits, data_codewords_m, grid_size,
    pick_version,
};
pub use tables::{MAX_QR_BYTES, MAX_VERSION};

/// One encoded QR code matrix, ready for `flash_qr_encode` and app rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrCode {
    /// Side length in modules (`21..=177`).
    pub size: u32,
    /// QR version (`1..=40`).
    pub version: u32,
    /// `size * size` ASCII `'0'`/`'1'` bytes, rows top to bottom (`'1'` is a dark module).
    pub modules: String,
}

/// Encodes `text` (UTF-8 bytes, at most [`MAX_QR_BYTES`]) into the smallest QR code at Error
/// Correction Level M.
pub fn encode(text: &str) -> Result<QrCode, Error> {
    let bytes = text.as_bytes();
    if bytes.len() > MAX_QR_BYTES {
        return Err(Error::InvalidArgument {
            what: "text too long for a QR code",
        });
    }
    let version = pick_version(bytes.len()).ok_or(Error::InvalidArgument {
        what: "text too long for a QR code",
    })?;
    let data = encode_data_codewords(version, bytes);
    let codewords = interleave_with_ec(version, &data);
    let bits = matrix::build_matrix(version, &codewords);
    let size = grid_size(version);
    let mut modules = String::with_capacity(size * size);
    for dark in bits {
        modules.push(if dark { '1' } else { '0' });
    }
    Ok(QrCode {
        size: u32::try_from(size).unwrap_or(0),
        version: u32::try_from(version).unwrap_or(0),
        modules,
    })
}

fn push_bits(out: &mut Vec<u8>, acc: &mut u32, acc_bits: &mut u32, val: u32, width: u32) {
    *acc = (*acc << width) | val;
    *acc_bits += width;
    while *acc_bits >= 8 {
        *acc_bits -= 8;
        out.push(((*acc >> *acc_bits) & 0xFF) as u8);
    }
}

fn encode_data_codewords(version: usize, bytes: &[u8]) -> Vec<u8> {
    let capacity = data_codewords_m(version);
    let mut out = Vec::with_capacity(capacity);
    let mut acc = 0_u32;
    let mut acc_bits = 0_u32;

    // Byte mode indicator (0100) + character count indicator + payload bytes.
    push_bits(&mut out, &mut acc, &mut acc_bits, 0b0100, 4);
    let cc_bits = u32::try_from(byte_count_bits(version)).unwrap_or(16);
    push_bits(
        &mut out,
        &mut acc,
        &mut acc_bits,
        u32::try_from(bytes.len()).unwrap_or(0),
        cc_bits,
    );
    for &b in bytes {
        push_bits(&mut out, &mut acc, &mut acc_bits, u32::from(b), 8);
    }

    // Terminator (up to 4 zero bits) and pad to byte boundary.
    let total_bits = capacity * 8;
    let used_bits = out.len() * 8 + acc_bits as usize;
    let term = (total_bits - used_bits).min(4);
    if term > 0 {
        push_bits(
            &mut out,
            &mut acc,
            &mut acc_bits,
            0,
            u32::try_from(term).unwrap_or(0),
        );
    }
    if acc_bits > 0 {
        let pad_bits = 8 - acc_bits;
        push_bits(&mut out, &mut acc, &mut acc_bits, 0, pad_bits);
    }

    // Alternating pad bytes 0xEC, 0x11.
    let mut pad = 0xEC_u8;
    while out.len() < capacity {
        out.push(pad);
        pad = if pad == 0xEC { 0x11 } else { 0xEC };
    }
    out
}

fn interleave_with_ec(version: usize, data: &[u8]) -> Vec<u8> {
    let num_blocks = NUM_BLOCKS_M[version - 1];
    let ec_len = EC_CODEWORDS_PER_BLOCK_M[version - 1];
    let total_cw = data.len() + num_blocks * ec_len;
    let short_data = data.len() / num_blocks;
    let num_long = data.len() % num_blocks;
    let num_short = num_blocks - num_long;

    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(num_blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(num_blocks);
    let mut pos = 0;
    for i in 0..num_blocks {
        let len = short_data + usize::from(i >= num_short);
        let block = &data[pos..pos + len];
        pos += len;
        ec_blocks.push(rs::remainder(block, ec_len));
        data_blocks.push(block);
    }

    let mut out = Vec::with_capacity(total_cw);
    let max_data = short_data + usize::from(num_long > 0);
    for col in 0..max_data {
        for block in &data_blocks {
            if let Some(&b) = block.get(col) {
                out.push(b);
            }
        }
    }
    for col in 0..ec_len {
        for block in &ec_blocks {
            out.push(block[col]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode;
    use super::matrix::{format_bits, version_bits};
    use super::rs;
    use super::tables::{MAX_QR_BYTES, byte_capacity_m, grid_size, pick_version};
    use crate::error::ErrorKind;

    #[test]
    fn reed_solomon_matches_worked_example() {
        // ISO/IEC 18004 Annex I / Thonky worked example: Version 1-M "HELLO WORLD" (16 data
        // codewords, 10 EC codewords).
        let data: [u8; 16] = [
            32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17,
        ];
        let expected: [u8; 10] = [196, 35, 39, 119, 235, 215, 231, 226, 93, 23];
        assert_eq!(rs::remainder(&data, 10), expected);
    }

    #[test]
    fn format_and_version_bch_words_match_standard() {
        // Level M (00) + mask 0..8: format_bits XOR 0x5412 must be divisible by 0x537.
        for mask in 0..8_u8 {
            let unmasked = format_bits(mask) ^ 0x5412;
            assert_eq!(unmasked >> 10, u32::from(mask));
            let mut rem = unmasked;
            for i in (0..5).rev() {
                if (rem >> (i + 10)) & 1 != 0 {
                    rem ^= 0x537 << i;
                }
            }
            assert_eq!(rem, 0);
        }
        // Version 7 -> 0x07C94 per ISO/IEC 18004 Annex D.
        assert_eq!(version_bits(7), 0x07C94);
        assert_eq!(version_bits(40), 0x28C69);
    }

    #[test]
    fn capacity_edges_match_iso_18004_level_m() {
        // Spot-check key ISO/IEC 18004 Table 7 Level M byte-mode capacities.
        let expected: &[(usize, usize)] = &[
            (1, 14),
            (2, 26),
            (3, 42),
            (4, 62),
            (5, 84),
            (6, 106),
            (7, 122),
            (10, 213),
            (14, 362),
            (20, 666),
            (40, 2331),
        ];
        for &(version, cap) in expected {
            assert_eq!(
                byte_capacity_m(version),
                cap,
                "version {version} byte capacity"
            );
            assert_eq!(pick_version(cap), Some(version));
            if version < 40 {
                assert_eq!(pick_version(cap + 1), Some(version + 1));
            }
        }
        assert_eq!(pick_version(MAX_QR_BYTES + 1), None);
    }

    #[test]
    fn rejects_over_capacity_and_is_deterministic() {
        let too_long = "a".repeat(MAX_QR_BYTES + 1);
        assert_eq!(
            encode(&too_long).unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
        let a = encode("https://example.com").unwrap();
        let b = encode("https://example.com").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.version, 2);
        assert_eq!(a.size as usize, grid_size(2));
        assert_eq!(a.modules.len(), (a.size * a.size) as usize);
    }
}
