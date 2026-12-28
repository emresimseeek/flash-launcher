//! Little-endian parser for `flash-core` result blocks (layout version 2).

use flash_core::AlignedBytes;

const LAYOUT_VERSION: u32 = 2;
const HEADER_LEN: usize = 32;
const RECORD_LEN: usize = 52;

/// Built-in row kind constants matching `flash_core::abi::RecordKind`.
pub mod kind {
    pub const APP: u16 = 0;
    pub const FILE: u16 = 1;
    pub const COMMAND: u16 = 2;
    pub const CLIP: u16 = 3;
    pub const SNIPPET: u16 = 4;
    pub const CALC: u16 = 5;
    pub const QUICKLINK: u16 = 6;
    pub const DIR: u16 = 7;
    pub const PLUGIN: u16 = 8;
    pub const PLUGIN_ITEM: u16 = 9;
    pub const SCRIPT: u16 = 10;
    pub const SETTINGS_PANE: u16 = 11;
    pub const APPLE_SHORTCUT: u16 = 12;
    pub const PROCESS: u16 = 13;
    pub const AUDIO_DEVICE: u16 = 14;
    pub const TIMER: u16 = 15;
    pub const TEXT_ACTION: u16 = 16;
    pub const COLOR: u16 = 17;
    pub const GENERATOR: u16 = 18;
    pub const WINDOW: u16 = 19;
    pub const MENU_ITEM: u16 = 20;
    pub const LOOKUP: u16 = 21;
    pub const PROJECT: u16 = 22;
    pub const NOTE: u16 = 23;
    pub const OUTPUT_LINE: u16 = 24;
    pub const PACKAGE: u16 = 25;
    pub const PASSWORD_ITEM: u16 = 26;
    pub const SYSTEM_STAT: u16 = 27;
    pub const IP_ADDRESS: u16 = 28;
    pub const SPEED_RESULT: u16 = 29;
    pub const BLUETOOTH_DEVICE: u16 = 30;
    pub const WIFI_NETWORK: u16 = 31;
    pub const FILE_SELECTION: u16 = 36;
    pub const TAB: u16 = 38;
    pub const TRACK: u16 = 39;
    pub const WEB_PAGE: u16 = 40;
    pub const BOOKMARK: u16 = 41;
    pub const SCREENSHOT: u16 = 42;
    pub const CALENDAR_EVENT: u16 = 43;
    pub const CONTACT: u16 = 44;
    pub const REMINDER: u16 = 45;
    pub const APP_NOTE: u16 = 46;
    pub const EMOJI: u16 = 47;
    pub const BANG: u16 = 48;
    pub const FLASH_NOTE: u16 = 49;
    pub const FLASH_TASK: u16 = 50;
    pub const GIT_REPO: u16 = 51;
    pub const SSH_HOST: u16 = 52;
    pub const DEV_TESTER: u16 = 53;
}

/// Decoded row from a result block.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultRow {
    pub slot: u32,
    pub plugin: u16,
    pub kind: u16,
    pub score: f32,
    pub title: String,
    pub subtitle: String,
    pub icon_key: String,
    /// Matched ranges as `(start_utf16, len_utf16)`.
    pub matches: Vec<(u16, u16)>,
    pub accessory: String,
}

impl ResultRow {
    pub fn is_file_or_folder(&self) -> bool {
        self.kind == kind::FILE || self.kind == kind::DIR
    }

    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            kind::APP => "Application",
            kind::FILE => "File",
            kind::COMMAND => "Command",
            kind::CLIP => "Clipboard",
            kind::SNIPPET => "Snippet",
            kind::CALC => "Calculator",
            kind::QUICKLINK => "Quicklink",
            kind::DIR => "Folder",
            kind::PLUGIN => "Plugin",
            kind::PLUGIN_ITEM => "",
            kind::SCRIPT => "Script Command",
            kind::SETTINGS_PANE => "Settings",
            kind::APPLE_SHORTCUT => "Shortcut",
            kind::PROCESS => "Process",
            kind::AUDIO_DEVICE => "Audio Device",
            kind::TIMER => "Timer",
            kind::TEXT_ACTION => "Text",
            kind::COLOR => "Color",
            kind::GENERATOR => "Generator",
            kind::WINDOW => "Window",
            kind::MENU_ITEM => "Menu Item",
            kind::LOOKUP => "",
            kind::PROJECT => "Project",
            kind::NOTE => "Note",
            kind::OUTPUT_LINE => "",
            kind::PACKAGE => "Package",
            kind::PASSWORD_ITEM => "Password",
            kind::SYSTEM_STAT => "System",
            kind::IP_ADDRESS => "Network",
            kind::SPEED_RESULT => "Speed Test",
            kind::BLUETOOTH_DEVICE => "Bluetooth",
            kind::WIFI_NETWORK => "Wi-Fi",
            kind::FILE_SELECTION => "Selection",
            kind::TAB => "Tab",
            kind::TRACK => "Track",
            kind::WEB_PAGE => "Web Page",
            kind::BOOKMARK => "Bookmark",
            kind::SCREENSHOT => "Screenshot",
            kind::CALENDAR_EVENT => "Event",
            kind::CONTACT => "Contact",
            kind::REMINDER => "Reminder",
            kind::APP_NOTE => "Note",
            kind::EMOJI => "Emoji",
            kind::BANG => "Shortcut",
            kind::FLASH_NOTE => "Note",
            kind::FLASH_TASK => "Task",
            kind::GIT_REPO => "Git Repository",
            kind::SSH_HOST => "SSH Host",
            kind::DEV_TESTER => "Dev Tester",
            _ => "",
        }
    }
}

/// Decoded result block header and rows.
#[derive(Debug, Clone)]
pub struct ResultBlock {
    pub query_no: u64,
    pub block_no: u64,
    pub rows: Vec<ResultRow>,
}

impl ResultBlock {
    pub fn decode(bytes: &AlignedBytes) -> Option<Self> {
        Self::decode_slice(bytes.as_bytes())
    }

    pub fn decode_slice(data: &[u8]) -> Option<Self> {
        if data.len() < HEADER_LEN {
            return None;
        }
        let version = read_u32(data, 0)?;
        if version != LAYOUT_VERSION {
            return None;
        }
        let item_count = read_u32(data, 4)? as usize;
        let query_no = read_u64(data, 8)?;
        let text_offset = read_u32(data, 16)? as usize;
        let total_len = read_u32(data, 20)? as usize;
        let block_no = read_u64(data, 24)?;

        if total_len > data.len() || text_offset > total_len {
            return None;
        }
        let records_len = item_count.checked_mul(RECORD_LEN)?;
        let records_end = HEADER_LEN.checked_add(records_len)?;
        if records_end > text_offset {
            return None;
        }

        let text_area = &data[text_offset..total_len];
        let mut rows = Vec::with_capacity(item_count);
        for i in 0..item_count {
            let base = HEADER_LEN + i * RECORD_LEN;
            let slot = read_u32(data, base)?;
            let plugin = read_u16(data, base + 4)?;
            let kind = read_u16(data, base + 6)?;
            let score = f32::from_bits(read_u32(data, base + 8)?);

            let title = read_str(text_area, data, base + 12)?;
            let subtitle = read_str(text_area, data, base + 20)?;
            let icon_key = read_str(text_area, data, base + 28)?;
            let matches = read_matches(text_area, data, base + 36)?;
            let accessory = read_str(text_area, data, base + 44)?;

            rows.push(ResultRow {
                slot,
                plugin,
                kind,
                score,
                title,
                subtitle,
                icon_key,
                matches,
                accessory,
            });
        }

        Some(Self {
            query_no,
            block_no,
            rows,
        })
    }
}

fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    let bytes: [u8; 2] = data.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u64(data: &[u8], off: usize) -> Option<u64> {
    let bytes: [u8; 8] = data.get(off..off + 8)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

fn read_str(text_area: &[u8], data: &[u8], ref_off: usize) -> Option<String> {
    let off = read_u32(data, ref_off)? as usize;
    let len = read_u32(data, ref_off + 4)? as usize;
    if len == 0 {
        return Some(String::new());
    }
    let end = off.checked_add(len)?;
    let slice = text_area.get(off..end)?;
    Some(std::str::from_utf8(slice).ok()?.to_owned())
}

fn read_matches(text_area: &[u8], data: &[u8], ref_off: usize) -> Option<Vec<(u16, u16)>> {
    let off = read_u32(data, ref_off)? as usize;
    let len = read_u32(data, ref_off + 4)? as usize;
    if len == 0 {
        return Some(Vec::new());
    }
    if !len.is_multiple_of(4) {
        return None;
    }
    let end = off.checked_add(len)?;
    let slice = text_area.get(off..end)?;
    let mut out = Vec::with_capacity(len / 4);
    for chunk in slice.as_chunks::<4>().0 {
        let start = u16::from_le_bytes([chunk[0], chunk[1]]);
        let count = u16::from_le_bytes([chunk[2], chunk[3]]);
        if count > 0 {
            out.push((start, count));
        }
    }
    Some(out)
}

/// Converts UTF-16 match ranges to UTF-8 byte ranges for Pango attributes.
pub fn utf16_ranges_to_utf8(text: &str, ranges: &[(u16, u16)]) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let mut u16_to_u8: Vec<usize> = Vec::with_capacity(text.len() + 1);
    let mut byte_idx = 0usize;
    for ch in text.chars() {
        let units = ch.len_utf16();
        for _ in 0..units {
            u16_to_u8.push(byte_idx);
        }
        byte_idx += ch.len_utf8();
    }
    u16_to_u8.push(byte_idx);
    let max_u16 = u16_to_u8.len() - 1;

    let mut out = Vec::with_capacity(ranges.len());
    for &(start, len) in ranges {
        let s = start as usize;
        let e = s.saturating_add(len as usize);
        if s < e && e <= max_u16 {
            let bs = u16_to_u8[s];
            let be = u16_to_u8[e];
            if bs < be {
                out.push((bs, be));
            }
        }
    }
    out
}

/// Parses a `color:rrggbbaa` icon key into packed `(r, g, b, a)` bytes.
pub fn parse_color_swatch_key(key: &str) -> Option<[u8; 4]> {
    let hex = key.strip_prefix("color:")?;
    if hex.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
    Some([r, g, b, a])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_utf16_match_ranges_across_turkish_and_emoji() {
        let text = "İzmir 🚀 App";
        // 'İ' is 1 UTF-16 unit (2 UTF-8 bytes), '🚀' is 2 UTF-16 units (4 UTF-8 bytes).
        let ranges = vec![(0, 2), (6, 2), (9, 3)];
        let utf8 = utf16_ranges_to_utf8(text, &ranges);
        assert_eq!(&text[utf8[0].0..utf8[0].1], "İz");
        assert_eq!(&text[utf8[1].0..utf8[1].1], "🚀");
        assert_eq!(&text[utf8[2].0..utf8[2].1], "App");
    }

    #[test]
    fn parses_color_swatch_keys_strictly() {
        assert_eq!(
            parse_color_swatch_key("color:ff8800cc"),
            Some([0xff, 0x88, 0x00, 0xcc])
        );
        assert_eq!(parse_color_swatch_key("color:xyz"), None);
        assert_eq!(parse_color_swatch_key("apps.test"), None);
    }
}
