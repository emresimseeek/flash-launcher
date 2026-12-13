//! Compact pure-Rust RFC 1951 DEFLATE and RFC 1952 gzip decompressor with strict output caps
//! and IEEE CRC-32 verification (zero unsafe code, zero external crates).

use crate::error::Error;

const MAX_BITS: usize = 15;
const NUM_LIT_LEN: usize = 288;
const NUM_DIST: usize = 32;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Computes the standard IEEE 802.3 CRC-32 checksum over `bytes`.
#[must_use]
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Decompresses a raw RFC 1951 DEFLATE stream, aborting immediately if output exceeds `max_out`.
pub fn inflate_raw(input: &[u8], max_out: usize) -> Result<Vec<u8>, Error> {
    let mut reader = BitReader::new(input);
    let mut out = Vec::new();
    loop {
        let is_final = reader.read_bits(1)? != 0;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => decode_stored(&mut reader, &mut out, max_out)?,
            1 => {
                let (lit, dist) = fixed_tables()?;
                decode_huffman(&mut reader, &lit, &dist, &mut out, max_out)?;
            }
            2 => {
                let (lit, dist) = read_dynamic_tables(&mut reader)?;
                decode_huffman(&mut reader, &lit, &dist, &mut out, max_out)?;
            }
            _ => {
                return Err(Error::InvalidArgument {
                    what: "corrupt deflate block",
                });
            }
        }
        if is_final {
            break;
        }
    }
    Ok(out)
}

/// Decompresses an RFC 1952 gzip payload, verifying header magic, CRC-32, and ISIZE while
/// enforcing `max_out`.
pub fn gunzip(input: &[u8], max_out: usize) -> Result<Vec<u8>, Error> {
    if input.len() < 18 || input[0] != 0x1F || input[1] != 0x8B || input[2] != 8 {
        return Err(Error::InvalidArgument {
            what: "invalid gzip header",
        });
    }
    let flg = input[3];
    if (flg & 0xE0) != 0 {
        return Err(Error::InvalidArgument {
            what: "unsupported gzip flags",
        });
    }
    let mut pos = 10_usize;
    if (flg & 0x04) != 0 {
        // FEXTRA
        if pos + 2 > input.len() {
            return Err(Error::InvalidArgument {
                what: "truncated gzip extra field",
            });
        }
        let xlen = usize::from(u16::from_le_bytes([input[pos], input[pos + 1]]));
        pos = pos.saturating_add(2).saturating_add(xlen);
    }
    if (flg & 0x08) != 0 {
        // FNAME
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos = pos.saturating_add(1);
    }
    if (flg & 0x10) != 0 {
        // FCOMMENT
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos = pos.saturating_add(1);
    }
    if (flg & 0x02) != 0 {
        // FHCRC
        pos = pos.saturating_add(2);
    }
    if pos + 8 > input.len() {
        return Err(Error::InvalidArgument {
            what: "truncated gzip stream",
        });
    }
    let trailer = &input[input.len() - 8..];
    let expected_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let expected_isize = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    let compressed = &input[pos..input.len() - 8];
    let decompressed = inflate_raw(compressed, max_out)?;
    if crc32_ieee(&decompressed) != expected_crc {
        return Err(Error::InvalidArgument {
            what: "gzip crc mismatch",
        });
    }
    let actual_isize = u32::try_from(decompressed.len() & 0xFFFF_FFFF).unwrap_or(0);
    if actual_isize != expected_isize {
        return Err(Error::InvalidArgument {
            what: "gzip length mismatch",
        });
    }
    Ok(decompressed)
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_len: u8,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_len: 0,
        }
    }

    fn ensure(&mut self, count: u8) -> Result<(), Error> {
        while self.bit_len < count {
            let Some(&b) = self.data.get(self.pos) else {
                return Err(Error::InvalidArgument {
                    what: "unexpected end of deflate stream",
                });
            };
            self.pos += 1;
            self.bit_buf |= u64::from(b) << self.bit_len;
            self.bit_len += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, count: u8) -> Result<u32, Error> {
        if count == 0 {
            return Ok(0);
        }
        self.ensure(count)?;
        let mask = (1_u64 << count) - 1;
        let val = u32::try_from(self.bit_buf & mask).unwrap_or(0);
        self.bit_buf >>= count;
        self.bit_len -= count;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_len % 8;
        self.bit_buf >>= drop;
        self.bit_len -= drop;
    }

    fn read_u16_le_aligned(&mut self) -> Result<u16, Error> {
        self.align_byte();
        let lo = self.read_bits(8)?;
        let hi = self.read_bits(8)?;
        Ok(u16::try_from(lo | (hi << 8)).unwrap_or(0))
    }

    fn read_bytes_aligned(&mut self, len: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        self.align_byte();
        let mut remaining = len;
        while remaining > 0 && self.bit_len >= 8 {
            out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_len -= 8;
            remaining -= 1;
        }
        if remaining > 0 {
            let end = self
                .pos
                .checked_add(remaining)
                .filter(|&e| e <= self.data.len())
                .ok_or(Error::InvalidArgument {
                    what: "truncated stored deflate block",
                })?;
            out.extend_from_slice(&self.data[self.pos..end]);
            self.pos = end;
        }
        Ok(())
    }
}

struct HuffmanTable {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
    max_bits: usize,
}

impl HuffmanTable {
    fn build(lengths: &[u8]) -> Result<Self, Error> {
        let mut counts = [0_u16; MAX_BITS + 1];
        let mut max_bits = 0_usize;
        for &len in lengths {
            let l = usize::from(len);
            if l > MAX_BITS {
                return Err(Error::InvalidArgument {
                    what: "invalid huffman code length",
                });
            }
            if l > 0 {
                counts[l] = counts[l].saturating_add(1);
                if l > max_bits {
                    max_bits = l;
                }
            }
        }
        if max_bits == 0 {
            return Ok(Self {
                counts,
                symbols: Vec::new(),
                max_bits: 0,
            });
        }
        // Check oversubscribed tree.
        let mut left = 1_i32;
        for &c in &counts[1..=max_bits] {
            left = (left << 1) - i32::from(c);
            if left < 0 {
                return Err(Error::InvalidArgument {
                    what: "oversubscribed huffman tree",
                });
            }
        }
        let mut offsets = [0_usize; MAX_BITS + 1];
        let mut total = 0_usize;
        for bits in 1..=max_bits {
            offsets[bits] = total;
            total += usize::from(counts[bits]);
        }
        let mut symbols = vec![0_u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            let l = usize::from(len);
            if l > 0 {
                let idx = offsets[l];
                symbols[idx] = u16::try_from(sym).unwrap_or(0);
                offsets[l] += 1;
            }
        }
        Ok(Self {
            counts,
            symbols,
            max_bits,
        })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, Error> {
        if self.max_bits == 0 {
            return Err(Error::InvalidArgument {
                what: "empty huffman table",
            });
        }
        let mut code = 0_i32;
        let mut first = 0_i32;
        let mut index = 0_usize;
        for bits in 1..=self.max_bits {
            let bit = i32::try_from(reader.read_bits(1)?).unwrap_or(0);
            code = (code << 1) | bit;
            let count = i32::from(self.counts[bits]);
            if code - count < first {
                let offset = usize::try_from(code - first).unwrap_or(0);
                return self
                    .symbols
                    .get(index + offset)
                    .copied()
                    .ok_or(Error::InvalidArgument {
                        what: "invalid huffman symbol",
                    });
            }
            index += usize::from(self.counts[bits]);
            first = (first + count) << 1;
        }
        Err(Error::InvalidArgument {
            what: "invalid huffman code",
        })
    }
}

fn fixed_tables() -> Result<(HuffmanTable, HuffmanTable), Error> {
    let mut lit_lengths = [0_u8; NUM_LIT_LEN];
    for len in &mut lit_lengths[0..144] {
        *len = 8;
    }
    for len in &mut lit_lengths[144..256] {
        *len = 9;
    }
    for len in &mut lit_lengths[256..280] {
        *len = 7;
    }
    for len in &mut lit_lengths[280..288] {
        *len = 8;
    }
    let dist_lengths = [5_u8; NUM_DIST];
    Ok((
        HuffmanTable::build(&lit_lengths)?,
        HuffmanTable::build(&dist_lengths)?,
    ))
}

fn read_dynamic_tables(reader: &mut BitReader<'_>) -> Result<(HuffmanTable, HuffmanTable), Error> {
    let hlit = usize::try_from(reader.read_bits(5)?).unwrap_or(0) + 257;
    let hdist = usize::try_from(reader.read_bits(5)?).unwrap_or(0) + 1;
    let hclen = usize::try_from(reader.read_bits(4)?).unwrap_or(0) + 4;
    if hlit > NUM_LIT_LEN || hdist > NUM_DIST {
        return Err(Error::InvalidArgument {
            what: "invalid dynamic huffman header",
        });
    }
    let mut code_lengths = [0_u8; 19];
    for &idx in &CODE_LEN_ORDER[..hclen] {
        code_lengths[idx] = u8::try_from(reader.read_bits(3)?).unwrap_or(0);
    }
    let code_table = HuffmanTable::build(&code_lengths)?;
    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = code_table.decode(reader)?;
        match sym {
            0..=15 => lengths.push(u8::try_from(sym).unwrap_or(0)),
            16 => {
                let &prev = lengths.last().ok_or(Error::InvalidArgument {
                    what: "invalid huffman repeat code",
                })?;
                let repeat = usize::try_from(reader.read_bits(2)?).unwrap_or(0) + 3;
                if lengths.len() + repeat > total {
                    return Err(Error::InvalidArgument {
                        what: "huffman lengths overflow",
                    });
                }
                lengths.resize(lengths.len() + repeat, prev);
            }
            17 => {
                let repeat = usize::try_from(reader.read_bits(3)?).unwrap_or(0) + 3;
                if lengths.len() + repeat > total {
                    return Err(Error::InvalidArgument {
                        what: "huffman lengths overflow",
                    });
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = usize::try_from(reader.read_bits(7)?).unwrap_or(0) + 11;
                if lengths.len() + repeat > total {
                    return Err(Error::InvalidArgument {
                        what: "huffman lengths overflow",
                    });
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => {
                return Err(Error::InvalidArgument {
                    what: "invalid huffman code length symbol",
                });
            }
        }
    }
    let lit = HuffmanTable::build(&lengths[..hlit])?;
    let dist = HuffmanTable::build(&lengths[hlit..])?;
    Ok((lit, dist))
}

fn decode_stored(
    reader: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), Error> {
    let len = reader.read_u16_le_aligned()?;
    let nlen = reader.read_u16_le_aligned()?;
    if len != !nlen {
        return Err(Error::InvalidArgument {
            what: "corrupt stored block length",
        });
    }
    let count = usize::from(len);
    if out.len().saturating_add(count) > max_out {
        return Err(Error::InvalidArgument {
            what: "decompressed archive exceeds 32 MiB safety cap",
        });
    }
    reader.read_bytes_aligned(count, out)
}

fn decode_huffman(
    reader: &mut BitReader<'_>,
    lit_table: &HuffmanTable,
    dist_table: &HuffmanTable,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), Error> {
    loop {
        let sym = lit_table.decode(reader)?;
        match sym {
            0..=255 => {
                if out.len() >= max_out {
                    return Err(Error::InvalidArgument {
                        what: "decompressed archive exceeds 32 MiB safety cap",
                    });
                }
                out.push(u8::try_from(sym).unwrap_or(0));
            }
            256 => break,
            257..=285 => {
                let len_idx = usize::from(sym - 257);
                let extra_len = usize::try_from(reader.read_bits(LEN_EXTRA[len_idx])?).unwrap_or(0);
                let length = usize::from(LEN_BASE[len_idx]) + extra_len;
                let dist_sym = usize::from(dist_table.decode(reader)?);
                if dist_sym >= DIST_BASE.len() {
                    return Err(Error::InvalidArgument {
                        what: "invalid deflate distance code",
                    });
                }
                let extra_dist =
                    usize::try_from(reader.read_bits(DIST_EXTRA[dist_sym])?).unwrap_or(0);
                let distance = usize::from(DIST_BASE[dist_sym]) + extra_dist;
                if distance == 0 || distance > out.len() {
                    return Err(Error::InvalidArgument {
                        what: "invalid deflate back-reference",
                    });
                }
                if out.len().saturating_add(length) > max_out {
                    return Err(Error::InvalidArgument {
                        what: "decompressed archive exceeds 32 MiB safety cap",
                    });
                }
                out.reserve(length);
                for _ in 0..length {
                    let b = out[out.len() - distance];
                    out.push(b);
                }
            }
            _ => {
                return Err(Error::InvalidArgument {
                    what: "invalid deflate literal/length symbol",
                });
            }
        }
    }
    Ok(())
}
