//! Reading raw C structs and blocks from the bridge, shared by the integration tests and the
//! scenario player.
#![expect(
    clippy::unwrap_used,
    reason = "helpers fail the calling test on bad library output"
)]

use std::ptr;

use flash_ffi::{
    FlashResultHeader, FlashResultRecord, FlashScope, FlashSearchRequest, FlashStr, FlashTextRef,
};

/// Copies a `FlashStr` into a `String`.
pub fn flash_str(s: FlashStr) -> String {
    if s.len == 0 {
        return String::new();
    }
    // SAFETY: library strings are valid UTF-8 slices for as long as their owner lives.
    let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Borrows a Rust string slice as a `FlashStr`.
pub fn fs(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

/// Builds a `FlashSearchRequest` in the root scope for `text`.
pub fn request(text: &str) -> FlashSearchRequest {
    request_in(text, FlashScope::Root)
}

/// Builds a `FlashSearchRequest` in `scope` for `text`.
pub fn request_in(text: &str, scope: FlashScope) -> FlashSearchRequest {
    FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: fs(text),
        scope: scope as u32,
        limit: 0,
        offset: 0,
        plugin: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    }
}

/// Current Unix timestamp in milliseconds, for test clock and seed helpers.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Read-only view of a result block for assertions.
pub struct BlockView<'a> {
    pub header: &'a FlashResultHeader,
    pub records: &'a [FlashResultRecord],
    pub bytes: &'a [u8],
}

/// # Safety
/// `block` must be a live result block from the library.
pub unsafe fn view<'a>(block: *const FlashResultHeader) -> BlockView<'a> {
    // SAFETY: the caller guarantees a live block; its header is aligned and initialised.
    let header = unsafe { &*block };
    // SAFETY: the block is `total_len` readable bytes starting at `block`.
    let bytes =
        unsafe { std::slice::from_raw_parts(block.cast::<u8>(), header.total_len as usize) };
    // SAFETY: the header is 32 bytes and the block 8-aligned, so the records start in bounds.
    let first = unsafe { block.cast::<u8>().add(size_of::<FlashResultHeader>()) };
    #[expect(
        clippy::cast_ptr_alignment,
        reason = "32 bytes into an 8-aligned block is 4-aligned"
    )]
    let first = first.cast::<FlashResultRecord>();
    // SAFETY: `item_count` records follow the header inside `total_len`.
    let records = unsafe { std::slice::from_raw_parts(first, header.item_count as usize) };
    BlockView {
        header,
        records,
        bytes,
    }
}

impl BlockView<'_> {
    pub fn text(&self, r: FlashTextRef) -> &str {
        let start = self.header.text_offset as usize + r.offset as usize;
        std::str::from_utf8(&self.bytes[start..start + r.len as usize]).unwrap()
    }

    pub fn matches(&self, r: FlashTextRef) -> Vec<(u16, u16)> {
        let start = self.header.text_offset as usize + r.offset as usize;
        self.bytes[start..start + r.len as usize]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| {
                (
                    u16::from_le_bytes([c[0], c[1]]),
                    u16::from_le_bytes([c[2], c[3]]),
                )
            })
            .collect()
    }

    /// Asserts the fixed test block `flash_test_dummy_results` writes.
    pub fn assert_dummy(&self) {
        assert_eq!(self.header.layout_version, 2);
        assert_eq!(self.header.item_count, 3);
        assert_eq!(self.header.query_no, 42);
        assert_eq!(
            self.header.text_offset as usize,
            size_of::<FlashResultHeader>() + size_of::<FlashResultRecord>() * 3
        );
        assert_eq!(self.header.block_no, 0, "the test block never resolves");
        let expected = [
            DummyRow {
                slot: 0,
                plugin: flash_ffi::FLASH_PLUGIN_APPS,
                kind: flash_ffi::FlashRecordKind::App as u16,
                score: 1.0,
                title: "Safari",
                subtitle: "/Applications/Safari.app",
                icon_key: "apps:com.apple.Safari",
                matches: &[(0, 1)],
                accessory: "Application",
            },
            DummyRow {
                slot: 1,
                plugin: flash_ffi::FLASH_PLUGIN_APPS,
                kind: flash_ffi::FlashRecordKind::App as u16,
                score: 0.5,
                title: "Slack",
                subtitle: "/Applications/Slack.app",
                icon_key: "apps:com.tinyspeck.slackmacgap",
                matches: &[(0, 1), (2, 1)],
                accessory: "Application",
            },
            DummyRow {
                slot: 2,
                plugin: flash_ffi::FLASH_PLUGIN_FILES,
                kind: flash_ffi::FlashRecordKind::File as u16,
                score: 0.25,
                title: "Şeker notları.txt",
                subtitle: "~/Documents",
                icon_key: "",
                matches: &[(0, 2)],
                accessory: "",
            },
        ];
        for (r, e) in self.records.iter().zip(expected) {
            assert_eq!(r.slot, e.slot);
            assert_eq!(r.plugin, e.plugin);
            assert_eq!(r.kind, e.kind);
            assert!((r.score - e.score).abs() < f32::EPSILON);
            assert_eq!(self.text(r.title), e.title);
            assert_eq!(self.text(r.subtitle), e.subtitle);
            assert_eq!(self.text(r.icon_key), e.icon_key);
            assert_eq!(self.matches(r.matches), e.matches);
            assert_eq!(self.text(r.accessory), e.accessory);
        }
        assert_eq!(
            (
                self.records[2].icon_key.offset,
                self.records[2].icon_key.len
            ),
            (0, 0)
        );
    }
}

struct DummyRow {
    slot: u32,
    plugin: u16,
    kind: u16,
    score: f32,
    title: &'static str,
    subtitle: &'static str,
    icon_key: &'static str,
    matches: &'static [(u16, u16)],
    accessory: &'static str,
}
