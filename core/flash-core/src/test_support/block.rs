//! Reads a result block the way the apps do: the header, then every record with all its fields.
//! The crate's unit tests and the integration tests include this one file, so a layout change
//! fails one reader and its own tests instead of a copy in every test file.

use flash_core::abi::{BLOCK_NO_AT, COUNT_AT, HEADER_LEN, QUERY_NO_AT, RECORD_LEN, TEXT_OFFSET_AT};

// Record fields: slot, plugin, kind and score, then five text refs of an offset and a length each.
const PLUGIN_AT: usize = 4;
const KIND_AT: usize = 6;
const SCORE_AT: usize = 8;
const TITLE_AT: usize = 12;
const SUBTITLE_AT: usize = 20;
const ICON_KEY_AT: usize = 28;
const MATCHES_AT: usize = 36;
const ACCESSORY_AT: usize = 44;

/// One record of a block, every field the record holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub slot: u32,
    pub plugin: u16,
    pub kind: u16,
    pub score: f32,
    pub title: String,
    pub subtitle: String,
    pub icon_key: String,
    /// Matched ranges of the title as `(start, len)` in UTF-16 units.
    pub matches: Vec<(u16, u16)>,
    pub accessory: String,
}

/// A delivered result block.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_field_names,
    reason = "the header's own name for the field, as the apps read it"
)]
pub struct Block {
    pub query_no: u64,
    pub block_no: u64,
    pub rows: Vec<Row>,
}

/// The `N` bytes at `at`; out of range panics, which fails the test that read the block.
fn bytes_at<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    std::array::from_fn(|i| bytes[at + i])
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes_at(bytes, at))
}

pub fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes_at(bytes, at))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes_at(bytes, at))
}

/// The bytes of the text ref at `at`, inside the text area that starts at `text`.
fn text_bytes(block: &[u8], text: usize, at: usize) -> &[u8] {
    let off = text + u32_at(block, at) as usize;
    &block[off..off + u32_at(block, at + 4) as usize]
}

fn text_at(block: &[u8], text: usize, at: usize) -> String {
    String::from_utf8(text_bytes(block, text, at).to_vec())
        .unwrap_or_else(|e| panic!("a text ref holds no UTF-8: {e}"))
}

fn matches_at(block: &[u8], text: usize, at: usize) -> Vec<(u16, u16)> {
    let (pairs, _) = text_bytes(block, text, at).as_chunks::<4>();
    pairs
        .iter()
        .map(|pair| (u16_at(pair, 0), u16_at(pair, 2)))
        .collect()
}

/// Every field of `block`.
pub fn read_block(block: &[u8]) -> Block {
    let text = u32_at(block, TEXT_OFFSET_AT) as usize;
    let rows = (0..u32_at(block, COUNT_AT) as usize)
        .map(|i| {
            let r = HEADER_LEN + RECORD_LEN * i;
            Row {
                slot: u32_at(block, r),
                plugin: u16_at(block, r + PLUGIN_AT),
                kind: u16_at(block, r + KIND_AT),
                score: f32::from_le_bytes(bytes_at(block, r + SCORE_AT)),
                title: text_at(block, text, r + TITLE_AT),
                subtitle: text_at(block, text, r + SUBTITLE_AT),
                icon_key: text_at(block, text, r + ICON_KEY_AT),
                matches: matches_at(block, text, r + MATCHES_AT),
                accessory: text_at(block, text, r + ACCESSORY_AT),
            }
        })
        .collect();
    Block {
        query_no: u64_at(block, QUERY_NO_AT),
        block_no: u64_at(block, BLOCK_NO_AT),
        rows,
    }
}
