//! Keyed BLAKE3 pseudorandom stream and uniform integer / alphabet draws.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arc_swap::ArcSwap;

/// Byte length of the per-core random key (256 bits, matching BLAKE3 keyed mode).
pub const RANDOM_KEY_LEN: usize = 32;

const DOMAIN_ROW: &[u8] = b"flash.devtools.row";
const DOMAIN_MADE: &[u8] = b"flash.devtools.made";
const DOMAIN_RATCHET: &[u8] = b"flash.devtools.ratchet";

/// Source of pseudorandom bytes; abstracted so unit tests can feed scripted sequences.
pub(crate) trait ByteSource {
    /// Fills `buf` completely with random bytes.
    fn fill(&mut self, buf: &mut [u8]);
}

/// Buffered wrapper over `blake3::OutputReader` that reads in `blake3::BLOCK_LEN` (64-byte)
/// chunks so small draws do not discard compression output.
pub(crate) struct KeyedReader {
    reader: blake3::OutputReader,
    buf: [u8; blake3::BLOCK_LEN],
    pos: usize,
}

impl KeyedReader {
    fn from_hasher(hasher: &blake3::Hasher) -> Self {
        Self {
            reader: hasher.finalize_xof(),
            buf: [0u8; blake3::BLOCK_LEN],
            pos: blake3::BLOCK_LEN,
        }
    }
}

impl ByteSource for KeyedReader {
    fn fill(&mut self, mut out: &mut [u8]) {
        while !out.is_empty() {
            if self.pos == blake3::BLOCK_LEN {
                self.reader.fill(&mut self.buf);
                self.pos = 0;
            }
            let avail = blake3::BLOCK_LEN - self.pos;
            let take = avail.min(out.len());
            out[..take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            out = &mut out[take..];
        }
    }
}

/// Per-core keyed BLAKE3 stream. The key lives in RAM only and is never logged or persisted.
pub struct RandomStream {
    key: ArcSwap<[u8; RANDOM_KEY_LEN]>,
    counter: AtomicU64,
}

impl RandomStream {
    /// Creates a new stream from a 32-byte key supplied by the OS generator at core start.
    #[must_use]
    pub fn new(key: [u8; RANDOM_KEY_LEN]) -> Self {
        Self {
            key: ArcSwap::from_pointee(key),
            counter: AtomicU64::new(0),
        }
    }

    /// Deterministic reader for a query-pinned row value (number, coin or dice) so both blocks of
    /// one query display the same result.
    #[must_use]
    pub(crate) fn row_reader(&self, query_no: u64, tool_id: &str, arg: &str) -> KeyedReader {
        let key = self.key.load();
        let mut hasher = blake3::Hasher::new_keyed(&key);
        hasher.update(DOMAIN_ROW);
        hasher.update(&query_no.to_le_bytes());
        hasher.update(tool_id.as_bytes());
        hasher.update(&[0x00]);
        hasher.update(arg.as_bytes());
        KeyedReader::from_hasher(&hasher)
    }

    /// Fresh reader for an activation-time draw (UUID or password), advancing the monotonic
    /// per-core counter.
    #[must_use]
    pub(crate) fn made_reader(&self) -> KeyedReader {
        let seq = self.counter.fetch_add(1, Ordering::Relaxed);
        let key = self.key.load();
        let mut hasher = blake3::Hasher::new_keyed(&key);
        hasher.update(DOMAIN_MADE);
        hasher.update(&seq.to_le_bytes());
        KeyedReader::from_hasher(&hasher)
    }

    /// One-way re-key after a password draw so later memory inspection cannot recompute earlier
    /// passwords from small counters.
    pub(crate) fn ratchet(&self) {
        let old = self.key.load();
        let next = blake3::keyed_hash(&old, DOMAIN_RATCHET);
        self.key.store(Arc::new(*next.as_bytes()));
    }
}

/// Draws a raw little-endian `u64`.
pub(crate) fn draw_u64(src: &mut impl ByteSource) -> u64 {
    let mut buf = [0u8; 8];
    src.fill(&mut buf);
    u64::from_le_bytes(buf)
}

/// Uniformly draws an integer in `0..bound` using rejection sampling (never raw modulo).
pub(crate) fn draw_u64_below(src: &mut impl ByteSource, bound: u64) -> u64 {
    debug_assert!(bound >= 1);
    if bound <= 1 {
        return 0;
    }
    // `bound.wrapping_neg() % bound` equals `2^64 % bound` without overflow.
    let rem = bound.wrapping_neg() % bound;
    if rem == 0 {
        return draw_u64(src) % bound;
    }
    let threshold = (u64::MAX - rem) + 1;
    loop {
        let value = draw_u64(src);
        if value < threshold {
            return value % bound;
        }
    }
}

/// Uniformly draws an `i64` in `min..=max` without signed subtraction overflow.
pub(crate) fn draw_i64_range(src: &mut impl ByteSource, min: i64, max: i64) -> i64 {
    debug_assert!(min <= max);
    let width = max.abs_diff(min);
    let offset = if width == u64::MAX {
        draw_u64(src)
    } else {
        draw_u64_below(src, width + 1)
    };
    min.wrapping_add_unsigned(offset)
}

/// Uniformly draws an index in `0..usize::from(bound)` from single bytes using rejection sampling.
pub(crate) fn draw_index_u8(src: &mut impl ByteSource, bound: u8) -> usize {
    debug_assert!(bound >= 1);
    let bound_u16 = u16::from(bound);
    let threshold = 256u16 - (256u16 % bound_u16);
    let mut byte = [0u8; 1];
    loop {
        src.fill(&mut byte);
        if u16::from(byte[0]) < threshold {
            return usize::from(byte[0] % bound);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{ByteSource, RANDOM_KEY_LEN, RandomStream, draw_i64_range, draw_u64_below};

    pub(crate) const TEST_KEY: [u8; RANDOM_KEY_LEN] = [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe,
        0x0f, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff, 0x01,
    ];

    pub(crate) struct ScriptedSource {
        bytes: Vec<u8>,
        pos: usize,
    }

    impl ScriptedSource {
        pub(crate) fn from_u64s(values: &[u64]) -> Self {
            let mut bytes = Vec::with_capacity(values.len() * 8);
            for v in values {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            Self { bytes, pos: 0 }
        }

        pub(crate) fn from_bytes(bytes: Vec<u8>) -> Self {
            Self { bytes, pos: 0 }
        }
    }

    impl ByteSource for ScriptedSource {
        fn fill(&mut self, buf: &mut [u8]) {
            for b in buf.iter_mut() {
                *b = self.bytes[self.pos % self.bytes.len()];
                self.pos += 1;
            }
        }
    }

    #[test]
    fn row_values_repeat_for_one_query_number() {
        let stream = RandomStream::new(TEST_KEY);
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        stream.row_reader(7, "dice", "2d6").fill(&mut a);
        stream.row_reader(7, "dice", "2d6").fill(&mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn row_values_differ_across_query_numbers() {
        let stream = RandomStream::new(TEST_KEY);
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        stream.row_reader(7, "dice", "2d6").fill(&mut a);
        stream.row_reader(8, "dice", "2d6").fill(&mut b);
        assert_ne!(a, b);
    }

    #[test]
    fn made_values_follow_the_counter() {
        let stream = RandomStream::new(TEST_KEY);
        let mut a = [0u8; 16];
        let mut b = [0u8; 16];
        stream.made_reader().fill(&mut a);
        stream.made_reader().fill(&mut b);
        assert_ne!(a, b);

        let stream2 = RandomStream::new(TEST_KEY);
        let mut a2 = [0u8; 16];
        let mut b2 = [0u8; 16];
        stream2.made_reader().fill(&mut a2);
        stream2.made_reader().fill(&mut b2);
        assert_eq!(a, a2);
        assert_eq!(b, b2);
    }

    #[test]
    fn the_ratchet_changes_every_later_value() {
        let unratcheted = RandomStream::new(TEST_KEY);
        let ratcheted = RandomStream::new(TEST_KEY);

        let mut first_a = [0u8; 16];
        let mut first_b = [0u8; 16];
        unratcheted.made_reader().fill(&mut first_a);
        ratcheted.made_reader().fill(&mut first_b);
        assert_eq!(first_a, first_b);

        ratcheted.ratchet();

        let mut second_a = [0u8; 16];
        let mut second_b = [0u8; 16];
        unratcheted.made_reader().fill(&mut second_a);
        ratcheted.made_reader().fill(&mut second_b);
        assert_ne!(second_a, second_b);
    }

    #[test]
    fn rejection_boundary_skips_biased_tail_for_range_6() {
        // 2^64 - 4 = 18446744073709551612 is the first rejected value for bound 6.
        let mut src = ScriptedSource::from_u64s(&[18_446_744_073_709_551_612, 11]);
        assert_eq!(draw_u64_below(&mut src, 6), 5);
        assert_eq!(src.pos, 16);

        // One below the boundary is accepted immediately.
        let mut src2 = ScriptedSource::from_u64s(&[18_446_744_073_709_551_611]);
        assert_eq!(draw_u64_below(&mut src2, 6), 5);
        assert_eq!(src2.pos, 8);
    }

    #[test]
    fn the_full_i64_range_takes_the_raw_draw() {
        let mut max_src = ScriptedSource::from_u64s(&[u64::MAX]);
        assert_eq!(draw_i64_range(&mut max_src, i64::MIN, i64::MAX), i64::MAX);
        assert_eq!(max_src.pos, 8);

        let mut min_src = ScriptedSource::from_u64s(&[0]);
        assert_eq!(draw_i64_range(&mut min_src, i64::MIN, i64::MAX), i64::MIN);
        assert_eq!(min_src.pos, 8);
    }

    #[test]
    fn sixty_thousand_dice_draws_are_uniform() {
        let stream = RandomStream::new(TEST_KEY);
        let mut counts = [0u32; 6];
        for q in 1u64..=60_000 {
            let mut reader = stream.row_reader(q, "random", "1..=6");
            let face = draw_i64_range(&mut reader, 1, 6);
            assert!((1..=6).contains(&face));
            let idx = usize::try_from(face - 1).expect("face in 1..=6");
            counts[idx] += 1;
        }
        for (i, &count) in counts.iter().enumerate() {
            assert!(
                (9_650..=10_350).contains(&count),
                "face {} count {count} outside +/-3.5% of 10000",
                i + 1
            );
        }
    }
}
