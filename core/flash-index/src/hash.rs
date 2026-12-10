//! The one 64-bit hash of the index: header and journal checksums and the path table.
//!
//! FNV-1a over little-endian 8-byte words, the tail folded in with the length, then a final
//! avalanche. It detects corruption and spreads table keys; it is not cryptographic.

const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// An incremental [`hash`], so a key made of parts (a parent id and a name) needs no buffer.
#[derive(Debug, Clone, Copy)]
pub struct Hasher {
    state: u64,
    word: u64,
    filled: u32,
    len: u64,
}

impl Default for Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Hasher {
    /// A hasher over no bytes yet.
    #[must_use]
    pub fn new() -> Self {
        Hasher {
            state: OFFSET,
            word: 0,
            filled: 0,
            len: 0,
        }
    }

    /// Adds `bytes`.
    #[must_use]
    pub fn write(mut self, bytes: &[u8]) -> Self {
        self.len = self.len.wrapping_add(bytes.len() as u64);
        let mut rest = bytes;
        while self.filled != 0 && !rest.is_empty() {
            self.push_byte(rest[0]);
            rest = &rest[1..];
        }
        let (words, tail) = rest.as_chunks::<8>();
        for w in words {
            self.mix(u64::from_le_bytes(*w));
        }
        for &byte in tail {
            self.push_byte(byte);
        }
        self
    }

    fn push_byte(&mut self, byte: u8) {
        self.word |= u64::from(byte) << (8 * self.filled);
        self.filled += 1;
        if self.filled == 8 {
            let w = self.word;
            self.word = 0;
            self.filled = 0;
            self.mix(w);
        }
    }

    fn mix(&mut self, word: u64) {
        self.state = (self.state ^ word).wrapping_mul(PRIME);
    }

    /// The hash of everything written.
    #[must_use]
    pub fn finish(mut self) -> u64 {
        let tail = self.word;
        self.mix(tail ^ self.len.rotate_left(56));
        let mut h = self.state;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
}

/// The hash of `bytes`.
#[must_use]
pub fn hash(bytes: &[u8]) -> u64 {
    Hasher::new().write(bytes).finish()
}

/// The table slot of `hash` in a table of `mask + 1` slots. Tables hold at most 2^31 slots, so the low
/// 32 bits are enough on every target.
#[must_use]
pub fn bucket(hash: u64, mask: usize) -> usize {
    usize::try_from(hash & u64::from(u32::MAX)).unwrap_or(0) & mask
}

/// The path-table key of a name under a parent: `hash(parent as 4 LE bytes ++ name)`.
#[must_use]
pub fn place_hash(parent: u32, name: &str) -> u64 {
    Hasher::new()
        .write(&parent.to_le_bytes())
        .write(name.as_bytes())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::{Hasher, hash, place_hash};

    #[test]
    fn golden_values() {
        assert_eq!(hash(b""), GOLDEN[0]);
        assert_eq!(hash(b"flash"), GOLDEN[1]);
        assert_eq!(hash(b"Budget-2026.xlsx in Documents"), GOLDEN[2]);
    }

    const GOLDEN: [u64; 3] = [
        0xb903_4ad3_7056_f5fb,
        0x9762_eadc_e5a9_941e,
        0x6fe1_e7db_52ae_0f1c,
    ];

    #[test]
    fn parts_hash_like_the_whole() {
        let whole = hash(b"abcdefghijklmnopqrstuvwxyz");
        for split in 0..26 {
            let (a, b) = b"abcdefghijklmnopqrstuvwxyz".split_at(split);
            assert_eq!(Hasher::new().write(a).write(b).finish(), whole, "{split}");
        }
        let mut key = 7_u32.to_le_bytes().to_vec();
        key.extend_from_slice("notes.txt".as_bytes());
        assert_eq!(place_hash(7, "notes.txt"), hash(&key));
    }

    #[test]
    fn length_and_zero_tails_differ() {
        assert_ne!(hash(b"a"), hash(b"a\0"));
        assert_ne!(hash(b""), hash(b"\0"));
        assert_ne!(hash(b"12345678"), hash(b"1234567\08"));
    }
}
