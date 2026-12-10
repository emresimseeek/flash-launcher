//! File change batches, index status/roots, blocked paths, dangling counts and ABI version.

use super::core::{FlashEventKind, FlashTextRef};
use super::lists::FlashListKind;
use super::search::FlashActionKind;

/// What one file change record says. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashFileChangeKind {
    /// A file or folder appeared at `path`.
    Created = 1,
    /// The file or folder at `path` is gone.
    Removed = 2,
    /// `old_path` became `path`.
    Renamed = 3,
    /// The folder at `path` may have changed in any way: it is walked again. At a root, the core
    /// first looks at the root again: a root whose volume is absent keeps its entries unread,
    /// one whose folder is gone from a mounted volume empties, and one that is there is walked.
    RescanDir = 4,
    /// Events were lost: every root is scanned again. Both paths are empty.
    RescanAll = 5,
}

/// One change in a `FlashFileBatch`: 20 bytes, 4-aligned. Paths are `(offset, len)` refs
/// into the batch's text area.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashFileChange {
    /// A `FlashFileChangeKind` value.
    pub kind: u8,
    /// 1 when the entry is a folder, 0 when not.
    pub is_dir: u8,
    /// Must be 0.
    pub reserved: u16,
    /// The absolute path, UTF-8; empty only for `RESCAN_ALL`.
    pub path: FlashTextRef,
    /// The old absolute path; non-empty exactly for `RENAMED`.
    pub old_path: FlashTextRef,
}

/// One batch of file changes for `flash_files_changed`. Every pointer is read during
/// the call only.
///
/// `struct_size` must be at least 48, the size of this first version; a larger value from a newer
/// app is accepted and only this prefix is read. Records are read `record_size` bytes apart, at
/// least 20, so a newer app may send longer records.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashFileBatch {
    /// `sizeof(FlashFileBatch)` as the app sees it.
    pub struct_size: u32,
    /// `sizeof(FlashFileChange)` as the app sees it.
    pub record_size: u32,
    /// `count` records; may be NULL when `count` is 0.
    pub records: *const FlashFileChange,
    /// Number of records, at most 65 536.
    pub count: usize,
    /// The text area the records' paths point into; may be NULL when `text_len` is 0.
    pub text: *const u8,
    /// Bytes in the text area, at most 64 MiB.
    pub text_len: usize,
    /// The opaque OS position after this batch (`FSEvents` event id, USN); 0 = none.
    pub cursor: u64,
}

/// Size of the first `FlashFileBatch`; smaller `struct_size` values are rejected.
pub const FLASH_FILE_BATCH_V1_SIZE: u32 = 48;
/// Size of the first `FlashFileChange`; a smaller `record_size` is rejected.
pub(crate) const FLASH_FILE_CHANGE_V1_SIZE: usize = 20;

/// Where the file index is. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashIndexState {
    /// The core has not opened the index yet.
    Loading = 0,
    /// There is no index: never scanned, or a damaged one was deleted. Call `flash_index_scan`.
    Empty = 1,
    /// A scan walks the folders; searches use the previous index meanwhile.
    Scanning = 2,
    /// The index is ready.
    Ready = 3,
}

/// The file index's status (`flash_index_status`, `FLASH_EVENT_KIND_INDEX_PROGRESS`), 48 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashIndexStatus {
    /// The bytes the core wrote: `sizeof(FlashIndexStatus)` of this version.
    pub struct_size: u32,
    /// A `FlashIndexState` value.
    pub state: u32,
    /// The cursor of the last applied batch (0 = none); resume the OS stream there.
    pub cursor: u64,
    /// Live files and folders outside unreachable roots.
    pub entries: u64,
    /// Entries the running scan has recorded; 0 when no scan runs.
    pub scanned: u64,
    /// Names and changes skipped since the core started: not UTF-8, unreadable, outside the
    /// roots, under an unreachable root, or dropped while the index was empty.
    pub skipped: u64,
    /// `FLASH_INDEX_FLAG_*` bits.
    pub flags: u32,
    /// Always 0.
    pub reserved: u32,
}

/// Size of `FlashIndexStatus` in this version; `flash_index_status` needs at least this many.
pub const FLASH_INDEX_STATUS_V1_SIZE: u32 = 48;
/// The index was built with other `[files]` settings: scan again.
pub const FLASH_INDEX_FLAG_STALE: u32 = 1;
/// A damaged index, or one in another format, was deleted at start.
pub const FLASH_INDEX_FLAG_DISCARDED: u32 = 2;
/// The last scan stopped at the index's entry cap.
pub const FLASH_INDEX_FLAG_TRUNCATED: u32 = 4;
/// A root cannot be reached (its volume is absent or it cannot be read). Its entries are kept,
/// hidden from search and left out of `entries`, until it has been unreachable for 30 days; then
/// they are dropped. `flash_index_roots` says which roots.
pub const FLASH_INDEX_FLAG_UNREACHABLE: u32 = 8;

/// What the core knows of one `[files]` root (`FlashIndexRootRecord.state`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashIndexRootState {
    /// No scan or root rescan has looked at it yet.
    Unread = 0,
    /// The last look read it; its entries are searchable.
    Read = 1,
    /// Its volume is absent or it cannot be read: its entries are kept, hidden, for up to 30
    /// consecutive days.
    Unreachable = 2,
    /// Nothing is there on a mounted volume (no folder, or a file).
    Missing = 3,
    /// At or below a blocked path: listed, never read.
    Blocked = 4,
    /// Unreachable for 30 days: its entries were dropped; a look after its volume returns reads
    /// it again.
    Expired = 5,
}

/// One root in a `FLASH_LIST_KIND_ROOTS` block (`flash_index_roots`), 16 bytes; readers stride by
/// `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashIndexRootRecord {
    /// The root as the core spells it, UTF-8: the prefix change paths must start with.
    pub path: FlashTextRef,
    /// A `FlashIndexRootState` value.
    pub state: u32,
    /// Always 0.
    pub reserved: u32,
}

const _: () = assert!(FLASH_INDEX_FLAG_UNREACHABLE == flash_core::INDEX_FLAG_UNREACHABLE);
const _: () =
    assert!(std::mem::size_of::<FlashIndexRootRecord>() == flash_core::lists::ROOT_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashIndexRootRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashIndexRootRecord, path) == 0);
const _: () = assert!(std::mem::offset_of!(FlashIndexRootRecord, state) == 8);
const _: () = assert!(std::mem::offset_of!(FlashIndexRootRecord, reserved) == 12);
const _: () = assert!(FlashListKind::Roots as u32 == flash_core::lists::ListKind::Roots as u32);
const _: () = assert!(
    FlashIndexRootState::Unread as u32 == flash_core::IndexRootState::Unread as u32
        && FlashIndexRootState::Read as u32 == flash_core::IndexRootState::Read as u32
        && FlashIndexRootState::Unreachable as u32
            == flash_core::IndexRootState::Unreachable as u32
        && FlashIndexRootState::Missing as u32 == flash_core::IndexRootState::Missing as u32
        && FlashIndexRootState::Blocked as u32 == flash_core::IndexRootState::Blocked as u32
        && FlashIndexRootState::Expired as u32 == flash_core::IndexRootState::Expired as u32
);

/// A list of absolute paths, as (offset, len) refs into one UTF-8 text area
/// (`flash_files_set_blocked`), 40 bytes. Fields are only ever appended after `struct_size`, and
/// the core reads the prefix it knows.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPathList {
    /// `sizeof(FlashPathList)` as the app sees it; at least 40.
    pub struct_size: u32,
    /// Must be 0.
    pub reserved: u32,
    /// `count` refs into `text`; may be NULL when `count` is 0.
    pub paths: *const FlashTextRef,
    /// Number of paths, at most 64.
    pub count: usize,
    /// The text area the refs point into; may be NULL when `text_len` is 0.
    pub text: *const u8,
    /// Bytes in the text area, at most 64 * 4096.
    pub text_len: usize,
}

/// Size of the first `FlashPathList`; a smaller `struct_size` is rejected.
pub const FLASH_PATH_LIST_V1_SIZE: u32 = 40;

/// How hard the file index works on scans and folder walks (`flash_index_set_priority`).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashIndexPriority {
    /// The default at `flash_core_new`: utility priority and the walk's usual threads.
    Normal = 0,
    /// Background priority and one walking thread, for Low Power Mode or a hot Mac.
    Low = 1,
}

impl FlashIndexPriority {
    pub(crate) fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Normal),
            1 => Some(Self::Low),
            _ => None,
        }
    }
}

const _: () = assert!(std::mem::size_of::<FlashPathList>() == FLASH_PATH_LIST_V1_SIZE as usize);
const _: () = assert!(std::mem::offset_of!(FlashPathList, paths) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPathList, count) == 16);
const _: () = assert!(std::mem::offset_of!(FlashPathList, text) == 24);
const _: () = assert!(std::mem::offset_of!(FlashPathList, text_len) == 32);

const _: () = assert!(std::mem::size_of::<FlashFileChange>() == FLASH_FILE_CHANGE_V1_SIZE);
const _: () = assert!(std::mem::align_of::<FlashFileChange>() == 4);
const _: () = assert!(std::mem::size_of::<FlashFileBatch>() == FLASH_FILE_BATCH_V1_SIZE as usize);
const _: () =
    assert!(std::mem::size_of::<FlashIndexStatus>() == FLASH_INDEX_STATUS_V1_SIZE as usize);
const _: () = assert!(FLASH_INDEX_FLAG_STALE == flash_core::INDEX_FLAG_STALE);
const _: () = assert!(FLASH_INDEX_FLAG_DISCARDED == flash_core::INDEX_FLAG_DISCARDED);
const _: () = assert!(FLASH_INDEX_FLAG_TRUNCATED == flash_core::INDEX_FLAG_TRUNCATED);

impl From<flash_core::IndexStatus> for FlashIndexStatus {
    fn from(s: flash_core::IndexStatus) -> Self {
        FlashIndexStatus {
            struct_size: FLASH_INDEX_STATUS_V1_SIZE,
            state: s.state as u32,
            cursor: s.cursor,
            entries: s.entries,
            scanned: s.scanned,
            skipped: s.skipped,
            flags: s.flags,
            reserved: 0,
        }
    }
}

/// The payload of `FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED`, 16 bytes. Both counts
/// mean exactly what `flash_shortcuts_dangling` returns.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashShortcutsDangling {
    /// `FLASH_SHORTCUTS_DANGLING_V1_SIZE` in this version; the core writes the size it knows.
    pub struct_size: u32,
    /// Alias names whose item does not exist now.
    pub aliases: u32,
    /// Hotkey entries whose item does not exist now.
    pub hotkeys: u32,
    /// Always 0.
    pub reserved: u32,
}

/// Size of `FlashShortcutsDangling` in this version.
pub const FLASH_SHORTCUTS_DANGLING_V1_SIZE: u32 = 16;

/// The bridge ABI version `flash_version` writes: 1 for bridge v1. An app built against
/// header ABI n may use a library that reports n.
pub const FLASH_ABI_VERSION: u32 = 1;

const _: () = assert!(
    std::mem::size_of::<FlashShortcutsDangling>() == FLASH_SHORTCUTS_DANGLING_V1_SIZE as usize
);
const _: () =
    assert!(FLASH_SHORTCUTS_DANGLING_V1_SIZE as usize == flash_core::abi::SHORTCUTS_DANGLING_LEN);
const _: () = assert!(FLASH_ABI_VERSION == flash_core::abi::ABI_VERSION);
const _: () = assert!(
    FlashActionKind::PasteCalcResult as u32 == flash_core::abi::ActionKind::PasteCalcResult as u32
);
const _: () =
    assert!(FlashActionKind::RevealFile as u32 == flash_core::abi::ActionKind::RevealFile as u32);
const _: () = assert!(
    FlashEventKind::ShortcutsDanglingChanged as u32
        == flash_core::abi::EventKind::ShortcutsDanglingChanged as u32
);

impl From<flash_core::DanglingShortcuts> for FlashShortcutsDangling {
    fn from(d: flash_core::DanglingShortcuts) -> Self {
        FlashShortcutsDangling {
            struct_size: FLASH_SHORTCUTS_DANGLING_V1_SIZE,
            aliases: d.aliases,
            hotkeys: d.hotkeys,
            reserved: 0,
        }
    }
}

/// Maximum number of change records in one `FlashFileBatch`.
pub const FLASH_FILE_BATCH_MAX_CHANGES: u32 = 65_536;
/// Maximum byte length of the packed path text area in one `FlashFileBatch`.
pub const FLASH_FILE_BATCH_MAX_TEXT_BYTES: u32 = 67_108_864;
/// Days an unreachable file-index root keeps its hidden entries before expiring.
pub const FLASH_INDEX_UNREACHABLE_KEEP_DAYS: u32 = 30;

const _: () =
    assert!(FLASH_FILE_BATCH_MAX_CHANGES as usize == flash_core::plugins::files::MAX_CHANGES);
const _: () = assert!(
    FLASH_FILE_BATCH_MAX_TEXT_BYTES as usize == flash_core::plugins::files::MAX_CHANGE_TEXT_BYTES
);
const _: () = assert!(FLASH_INDEX_UNREACHABLE_KEEP_DAYS == flash_core::UNREACHABLE_KEEP_DAYS);
