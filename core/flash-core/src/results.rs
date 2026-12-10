//! The result block: one allocation per keystroke that Swift and C# read in place.
//!
//! Layout, little-endian: a 32-byte header (layout version 2: `block_no` at byte 24),
//! `item_count` records of 52 bytes, then a text area.
//! Text refs are `(offset, len)` relative to the start of the text area; an empty text is `(0, 0)`.

use std::ops::{Deref, DerefMut};

use crate::abi::{HEADER_LEN, LAYOUT_VERSION, PluginId, RECORD_LEN, RecordKind};
use crate::error::Error;

#[cfg(target_endian = "big")]
compile_error!("the result block is little-endian; every supported target is");

/// An 8-byte-aligned owned byte buffer backed by `Box<[u64]>`, built once in `flash-core` and
/// transferred across `flash-ffi` in O(1) with no copy or second allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignedBytes {
    words: Box<[u64]>,
    len: usize,
}

impl AlignedBytes {
    /// Concatenates `parts` directly into one 8-byte-aligned `Box<[u64]>` allocation with a single
    /// `copy_from_slice` per part and no second copy across FFI.
    #[must_use]
    pub fn from_parts(parts: &[&[u8]]) -> Self {
        let len: usize = parts.iter().map(|p| p.len()).sum();
        let word_count = len.div_ceil(8);
        let mut words = vec![0_u64; word_count].into_boxed_slice();
        let dst = bytemuck::cast_slice_mut::<u64, u8>(&mut words);
        let mut offset = 0_usize;
        for &part in parts {
            let end = offset + part.len();
            dst[offset..end].copy_from_slice(part);
            offset = end;
        }
        Self { words, len }
    }

    /// The logical byte slice (`0..len`).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &bytemuck::cast_slice::<u64, u8>(&self.words)[..self.len]
    }

    /// Mutable view of the logical byte slice (`0..len`).
    #[must_use]
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        &mut bytemuck::cast_slice_mut::<u64, u8>(&mut self.words)[..self.len]
    }

    /// Logical length in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when no bytes are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Unwraps the owned 8-byte-aligned backing words and logical byte length for O(1) FFI transfer.
    #[must_use]
    pub fn into_boxed_words(self) -> (Box<[u64]>, usize) {
        (self.words, self.len)
    }
}

impl Deref for AlignedBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl DerefMut for AlignedBytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.as_bytes_mut()
    }
}

impl AsRef<[u8]> for AlignedBytes {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

/// One row to append to a block. Texts are borrowed; the builder copies them into its buffers.
#[derive(Debug, Clone, Copy)]
pub struct RecordIn<'a> {
    /// The plugin's slot number for this item.
    pub slot: u32,
    /// The plugin that produced the row (`PluginId`).
    pub plugin: u16,
    /// What the row is.
    pub kind: RecordKind,
    /// Display and debug score.
    pub score: f32,
    /// Main text.
    pub title: &'a str,
    /// Second line.
    pub subtitle: &'a str,
    /// Key of the icon the app loads from its own cache.
    pub icon_key: &'a str,
    /// Matched ranges of the title as `(start, len)` in UTF-16 units.
    pub matches: &'a [(u16, u16)],
    /// Right-side hint.
    pub accessory: &'a str,
}

/// Builds result blocks, reusing its buffers from one block to the next.
#[derive(Debug, Default)]
pub struct BlockBuilder {
    records: Vec<u8>,
    text: Vec<u8>,
    item_count: u32,
    query_no: u64,
    block_no: u64,
}

const TOO_LARGE: Error = Error::InvalidArgument {
    what: "result block larger than 4 GiB",
};

/// Appends `bytes` to a block's text area and returns its `(offset, len)` ref; empty is `(0, 0)`.
#[inline]
pub(crate) fn push_text_ref(
    text: &mut Vec<u8>,
    bytes: &[u8],
    too_large_what: &'static str,
) -> Result<(u32, u32), Error> {
    if bytes.is_empty() {
        return Ok((0, 0));
    }
    let err = |_| Error::InvalidArgument {
        what: too_large_what,
    };
    let off = u32::try_from(text.len()).map_err(err)?;
    let len = u32::try_from(bytes.len()).map_err(err)?;
    text.extend_from_slice(bytes);
    Ok((off, len))
}

impl BlockBuilder {
    /// An empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts block `block_no` for `query_no`, dropping any rows not yet finished. Block numbers
    /// tell the two blocks of one query apart; 0 is the test block and never resolves.
    pub fn begin(&mut self, query_no: u64, block_no: u64) {
        self.records.clear();
        self.text.clear();
        self.item_count = 0;
        self.query_no = query_no;
        self.block_no = block_no;
    }

    /// Appends one row.
    #[inline]
    pub fn push(&mut self, record: &RecordIn<'_>) -> Result<(), Error> {
        let item_count = self.item_count.checked_add(1).ok_or(TOO_LARGE)?;
        let match_bytes = record.matches.len().checked_mul(4).ok_or(TOO_LARGE)?;
        let extra = record
            .title
            .len()
            .checked_add(record.subtitle.len())
            .and_then(|n| n.checked_add(record.icon_key.len()))
            .and_then(|n| n.checked_add(record.accessory.len()))
            .and_then(|n| n.checked_add(match_bytes))
            .and_then(|n| n.checked_add(usize::from(!record.matches.is_empty())))
            .ok_or(TOO_LARGE)?;
        let final_len = self.text.len().checked_add(extra).ok_or(TOO_LARGE)?;
        if u32::try_from(final_len).is_err() {
            return Err(TOO_LARGE);
        }
        self.text.reserve(extra);
        let refs = self.push_texts(record)?;
        let mut buf = [0_u8; RECORD_LEN];
        buf[0..4].copy_from_slice(&record.slot.to_le_bytes());
        buf[4..6].copy_from_slice(&record.plugin.to_le_bytes());
        buf[6..8].copy_from_slice(&(record.kind as u16).to_le_bytes());
        buf[8..12].copy_from_slice(&record.score.to_le_bytes());
        for (i, (off, len)) in refs.into_iter().enumerate() {
            let at = 12 + i * 8;
            buf[at..at + 4].copy_from_slice(&off.to_le_bytes());
            buf[at + 4..at + 8].copy_from_slice(&len.to_le_bytes());
        }
        self.records.extend_from_slice(&buf);
        self.item_count = item_count;
        Ok(())
    }

    #[inline]
    fn push_texts(&mut self, record: &RecordIn<'_>) -> Result<[(u32, u32); 5], Error> {
        let title = self.push_text(record.title.as_bytes())?;
        let subtitle = self.push_text(record.subtitle.as_bytes())?;
        let icon_key = self.push_text(record.icon_key.as_bytes())?;
        let matches = self.push_matches(record.matches)?;
        let accessory = self.push_text(record.accessory.as_bytes())?;
        Ok([title, subtitle, icon_key, matches, accessory])
    }

    #[inline]
    fn push_text(&mut self, bytes: &[u8]) -> Result<(u32, u32), Error> {
        push_text_ref(&mut self.text, bytes, "result block larger than 4 GiB")
    }

    #[inline]
    fn push_matches(&mut self, matches: &[(u16, u16)]) -> Result<(u32, u32), Error> {
        if matches.is_empty() {
            return Ok((0, 0));
        }
        // The header and records have even sizes, so an even text offset is 2-aligned in the block too.
        if self.text.len() % 2 == 1 {
            self.text.push(0);
        }
        let off = u32::try_from(self.text.len()).map_err(|_| TOO_LARGE)?;
        let len = u32::try_from(matches.len() * 4).map_err(|_| TOO_LARGE)?;
        for (start, count) in matches {
            let [s0, s1] = start.to_le_bytes();
            let [c0, c1] = count.to_le_bytes();
            self.text.extend_from_slice(&[s0, s1, c0, c1]);
        }
        Ok((off, len))
    }

    /// Returns the finished 8-byte-aligned block. The builder keeps its buffers for the next `begin`.
    pub fn finish(&mut self) -> Result<AlignedBytes, Error> {
        let text_offset = HEADER_LEN + self.records.len();
        let total = text_offset + self.text.len();
        let text_offset_u32 = u32::try_from(text_offset).map_err(|_| TOO_LARGE)?;
        let total_u32 = u32::try_from(total).map_err(|_| TOO_LARGE)?;
        let mut header = [0_u8; HEADER_LEN];
        header[0..4].copy_from_slice(&LAYOUT_VERSION.to_le_bytes());
        header[4..8].copy_from_slice(&self.item_count.to_le_bytes());
        header[8..16].copy_from_slice(&self.query_no.to_le_bytes());
        header[16..20].copy_from_slice(&text_offset_u32.to_le_bytes());
        header[20..24].copy_from_slice(&total_u32.to_le_bytes());
        header[24..32].copy_from_slice(&self.block_no.to_le_bytes());
        let block = AlignedBytes::from_parts(&[&header, &self.records, &self.text]);
        self.begin(self.query_no, self.block_no);
        Ok(block)
    }
}

/// Builds the fixed test block of the `flash_test_dummy_results` hook.
pub fn dummy_block(builder: &mut BlockBuilder) -> Result<AlignedBytes, Error> {
    builder.begin(42, 0);
    builder.push(&RecordIn {
        slot: 0,
        plugin: PluginId::APPS,
        kind: RecordKind::App,
        score: 1.0,
        title: "Safari",
        subtitle: "/Applications/Safari.app",
        icon_key: "apps:com.apple.Safari",
        matches: &[(0, 1)],
        accessory: "Application",
    })?;
    builder.push(&RecordIn {
        slot: 1,
        plugin: PluginId::APPS,
        kind: RecordKind::App,
        score: 0.5,
        title: "Slack",
        subtitle: "/Applications/Slack.app",
        icon_key: "apps:com.tinyspeck.slackmacgap",
        matches: &[(0, 1), (2, 1)],
        accessory: "Application",
    })?;
    // Non-ASCII on purpose: UTF-8 byte lengths and the UTF-16 match ranges differ here.
    builder.push(&RecordIn {
        slot: 2,
        plugin: PluginId::FILES,
        kind: RecordKind::File,
        score: 0.25,
        title: "Şeker notları.txt",
        subtitle: "~/Documents",
        icon_key: "",
        matches: &[(0, 2)],
        accessory: "",
    })?;
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::{BlockBuilder, RecordIn, dummy_block};
    use crate::abi::{HEADER_LEN, LAYOUT_VERSION, PluginId, RECORD_LEN, RecordKind};
    use crate::test_support::block::u32_at;

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }
    fn u64_at(b: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
    }
    fn f32_at(b: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }
    fn record_at(i: usize) -> usize {
        HEADER_LEN + RECORD_LEN * i
    }
    /// Reads text ref `field` (0 = title .. 4 = accessory) of record `i`.
    fn text_of(b: &[u8], i: usize, field: usize) -> &[u8] {
        let text_offset = u32_at(b, 16) as usize;
        let at = record_at(i) + 12 + field * 8;
        let off = u32_at(b, at) as usize;
        let len = u32_at(b, at + 4) as usize;
        &b[text_offset + off..text_offset + off + len]
    }

    #[test]
    fn header_fields() {
        let mut builder = BlockBuilder::new();
        let block = dummy_block(&mut builder).unwrap();
        assert_eq!(u32_at(&block, 0), LAYOUT_VERSION);
        assert_eq!(u32_at(&block, 4), 3);
        assert_eq!(u64_at(&block, 8), 42);
        assert_eq!(u32_at(&block, 16) as usize, 32 + 52 * 3);
        assert_eq!(u32_at(&block, 20) as usize, block.len());
        assert_eq!(
            u64_at(&block, 24),
            0,
            "the test block is block 0, which never resolves"
        );
    }

    #[test]
    fn dummy_records_match_the_fixed_test_block() {
        let mut builder = BlockBuilder::new();
        let block = dummy_block(&mut builder).unwrap();
        let expected = [
            RecordIn {
                slot: 0,
                plugin: PluginId::APPS,
                kind: RecordKind::App,
                score: 1.0,
                title: "Safari",
                subtitle: "/Applications/Safari.app",
                icon_key: "apps:com.apple.Safari",
                matches: &[(0, 1)],
                accessory: "Application",
            },
            RecordIn {
                slot: 1,
                plugin: PluginId::APPS,
                kind: RecordKind::App,
                score: 0.5,
                title: "Slack",
                subtitle: "/Applications/Slack.app",
                icon_key: "apps:com.tinyspeck.slackmacgap",
                matches: &[(0, 1), (2, 1)],
                accessory: "Application",
            },
            RecordIn {
                slot: 2,
                plugin: PluginId::FILES,
                kind: RecordKind::File,
                score: 0.25,
                title: "Şeker notları.txt",
                subtitle: "~/Documents",
                icon_key: "",
                matches: &[(0, 2)],
                accessory: "",
            },
        ];
        for (i, e) in expected.iter().enumerate() {
            let at = record_at(i);
            assert_eq!(u32_at(&block, at), e.slot);
            assert_eq!(u16_at(&block, at + 4), e.plugin);
            assert_eq!(u16_at(&block, at + 6), e.kind as u16);
            assert!((f32_at(&block, at + 8) - e.score).abs() < f32::EPSILON);
            assert_eq!(text_of(&block, i, 0), e.title.as_bytes());
            assert_eq!(text_of(&block, i, 1), e.subtitle.as_bytes());
            assert_eq!(text_of(&block, i, 2), e.icon_key.as_bytes());
            let m = text_of(&block, i, 3);
            let pairs: Vec<(u16, u16)> = m
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| (u16_at(c, 0), u16_at(c, 2)))
                .collect();
            assert_eq!(pairs, e.matches);
            assert_eq!(text_of(&block, i, 4), e.accessory.as_bytes());
        }
    }

    #[test]
    fn record_two_bytes_are_exact() {
        let mut builder = BlockBuilder::new();
        let block = dummy_block(&mut builder).unwrap();
        // Text area of record 0 and 1, in push order: title, subtitle, icon, matches (2-aligned), accessory.
        // Record 0: "Safari"(6) "/Applications/Safari.app"(24) "apps:com.apple.Safari"(21) -> 51,
        // pad 1 -> 52, matches 4 -> 56, "Application"(11) -> 67.
        // Record 1: "Slack"(5) -> 72, "/Applications/Slack.app"(23) -> 95,
        // "apps:com.tinyspeck.slackmacgap"(30) -> 125, pad 1 -> 126, matches 8 -> 134, "Application"(11) -> 145.
        // Record 2: "Şeker notları.txt" is 17 chars but 19 UTF-8 bytes -> 164, "~/Documents"(11) -> 175,
        // empty icon, pad 1 -> 176, matches 4 -> 180, empty accessory.
        let at = record_at(2);
        let refs: Vec<(u32, u32)> = (0..5)
            .map(|f| {
                (
                    u32_at(&block, at + 12 + f * 8),
                    u32_at(&block, at + 16 + f * 8),
                )
            })
            .collect();
        assert_eq!(refs, vec![(145, 19), (164, 11), (0, 0), (176, 4), (0, 0)]);
        let text_offset = 32 + 52 * 3;
        assert_eq!(block.len(), text_offset + 180);
        assert_eq!(
            &block[text_offset + 145..text_offset + 164],
            "Şeker notları.txt".as_bytes()
        );
    }

    #[test]
    fn matches_start_two_byte_aligned() {
        let mut builder = BlockBuilder::new();
        let block = dummy_block(&mut builder).unwrap();
        let text_offset = u32_at(&block, 16) as usize;
        for i in 0..3 {
            let at = record_at(i) + 12 + 3 * 8;
            let off = u32_at(&block, at) as usize;
            let len = u32_at(&block, at + 4) as usize;
            assert_eq!((text_offset + off) % 2, 0, "record {i}");
            assert_eq!(len % 4, 0, "record {i}");
        }
    }

    #[test]
    fn empty_block_is_just_the_header() {
        let mut builder = BlockBuilder::new();
        builder.begin(7, 9);
        let block = builder.finish().unwrap();
        assert_eq!(block.len(), 32);
        assert_eq!(u32_at(&block, 0), 2);
        assert_eq!(u32_at(&block, 4), 0);
        assert_eq!(u64_at(&block, 8), 7);
        assert_eq!(u32_at(&block, 16), 32);
        assert_eq!(u32_at(&block, 20), 32);
        assert_eq!(u64_at(&block, 24), 9);
    }

    #[test]
    fn reuse_gives_identical_bytes() {
        let mut builder = BlockBuilder::new();
        let first = dummy_block(&mut builder).unwrap();
        let second = dummy_block(&mut builder).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn begin_drops_unfinished_rows() {
        let mut builder = BlockBuilder::new();
        builder.begin(1, 1);
        builder
            .push(&RecordIn {
                slot: 9,
                plugin: PluginId::APPS,
                kind: RecordKind::App,
                score: 0.0,
                title: "left over",
                subtitle: "",
                icon_key: "",
                matches: &[],
                accessory: "",
            })
            .unwrap();
        builder.begin(2, 2);
        assert_eq!(builder.finish().unwrap().len(), 32);
    }

    #[test]
    fn aligned_bytes_preserves_unaligned_parts_and_8_byte_alignment() {
        let a = b"abc";
        let b = b"0123456789abcdef!";
        let c = b"z";
        let buf = super::AlignedBytes::from_parts(&[a, b, c]);
        assert_eq!(buf.as_ptr() as usize % 8, 0);
        let mut expected = Vec::new();
        expected.extend_from_slice(a);
        expected.extend_from_slice(b);
        expected.extend_from_slice(c);
        assert_eq!(buf.as_bytes(), expected.as_slice());
        let (words, len) = buf.into_boxed_words();
        assert_eq!(len, expected.len());
        assert_eq!(words.len(), expected.len().div_ceil(8));
    }
}
