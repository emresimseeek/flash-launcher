//! Empty-window home requests/sections, pins, block sections and fallback entries.

use super::core::{FlashEventKind, FlashRecordKind, FlashTextRef};
use super::lists::FlashListKind;
use super::search::{FlashActionKind, FlashPick, FlashScope};

/// One pin in a `FLASH_LIST_KIND_PINS` block; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPinRecord {
    /// The pinned item (`plugin:stable-id`, UTF-8), as config.toml lists it.
    pub item_key: FlashTextRef,
}

/// `FlashHomeRequest.flags` bit: put the release-notes row first.
pub const FLASH_HOME_FLAG_WHATS_NEW: u32 = 1;
/// `FlashHomeRequest.flags` bit: include up to 5 most recently launched items above `Suggested`.
pub const FLASH_HOME_FLAG_RECENT: u32 = 2;
/// Size of the first version of `FlashHomeSections`; `flash_home` needs at least this many bytes.
pub const FLASH_HOME_SECTIONS_V1_SIZE: u32 = 16;

/// One `flash_home` request. Fields are only ever appended after `struct_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashHomeRequest {
    /// `sizeof(FlashHomeRequest)` as the app sees it; at least 12.
    pub struct_size: u32,
    /// Suggestions wanted, 1-12; 0 means the `ui.suggestion_count` setting.
    pub suggestion_limit: u32,
    /// `FLASH_HOME_FLAG_*` bits.
    pub flags: u32,
    /// Add flash's own commands after the suggested rows until the block holds this many rows, at
    /// most 64 (more is `FLASH_STATUS_INVALID_ARGUMENT`); 0 adds none and keeps the three-part
    /// block. Read only when `struct_size >= 16`.
    pub fill_rows: u32,
}

/// Size of the first `FlashHomeRequest`; a smaller `struct_size` is rejected.
pub(crate) const FLASH_HOME_REQUEST_V1_SIZE: u32 = 12;

/// How many rows each part of a home block has, in row order. Fields are only ever appended
/// after `struct_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashHomeSections {
    /// The bytes the core wrote: `sizeof(FlashHomeSections)` of this version.
    pub struct_size: u32,
    /// Rows `0 .. flash_rows`: flash's own rows (the release notes; on a cold start the settings
    /// row).
    pub flash_rows: u32,
    /// The pinned rows that follow.
    pub pinned: u32,
    /// The suggested rows that follow.
    pub suggested: u32,
    /// flash's own command rows after the suggested ones (`FlashHomeRequest.fill_rows`). Written
    /// only when `sections_size >= 20`.
    pub commands: u32,
    /// Store safety/staleness notice rows at the top of the home block. Written only when
    /// `sections_size >= 24`.
    pub notices: u32,
    /// Up Next calendar event rows right after `notices`. Written only when `sections_size >= 28`.
    pub upcoming: u32,
    /// Seconds until the next Up Next window boundary changes (`0` when no calendar timing applies).
    /// Written only when `sections_size >= 32`.
    pub upcoming_valid_s: u32,
    /// Most recently launched items shown right after `pinned` and before `suggested` when
    /// `FLASH_HOME_FLAG_RECENT` is set. Written only when `sections_size >= 36`.
    pub recent: u32,
}

/// `struct_size` of `FlashHomeRequest` from which `fill_rows` is read.
pub(crate) const FLASH_HOME_REQUEST_FILL_END: u32 = 16;

const _: () = assert!(std::mem::size_of::<FlashPinRecord>() == flash_core::lists::PIN_RECORD_LEN);
const _: () =
    assert!(std::mem::size_of::<FlashHomeRequest>() == FLASH_HOME_REQUEST_FILL_END as usize);
const _: () = assert!(
    std::mem::offset_of!(FlashHomeRequest, fill_rows) == FLASH_HOME_REQUEST_V1_SIZE as usize
);
const _: () = assert!(std::mem::size_of::<FlashHomeSections>() == 36);
const _: () = assert!(
    std::mem::offset_of!(FlashHomeSections, commands) == FLASH_HOME_SECTIONS_V1_SIZE as usize
);
const _: () = assert!(std::mem::offset_of!(FlashHomeSections, notices) == 20);
const _: () = assert!(std::mem::offset_of!(FlashHomeSections, upcoming) == 24);
const _: () = assert!(std::mem::offset_of!(FlashHomeSections, upcoming_valid_s) == 28);
const _: () = assert!(std::mem::offset_of!(FlashHomeSections, recent) == 32);
const _: () = assert!(std::mem::align_of::<FlashHomeSections>() == 4);
const _: () = assert!(std::mem::align_of::<FlashHomeRequest>() == 4);
const _: () = assert!(std::mem::align_of::<FlashPinRecord>() == 4);
const _: () = assert!(
    FlashActionKind::FlashCommand as u32 == flash_core::abi::ActionKind::FlashCommand as u32
);
const _: () =
    assert!(FlashActionKind::CopyClip as u32 == flash_core::abi::ActionKind::CopyClip as u32);
const _: () =
    assert!(FlashActionKind::SearchList as u32 == flash_core::abi::ActionKind::SearchList as u32);
const _: () =
    assert!(FlashActionKind::OpenPlugin as u32 == flash_core::abi::ActionKind::OpenPlugin as u32);
const _: () =
    assert!(FlashActionKind::SetQuery as u32 == flash_core::abi::ActionKind::SetQuery as u32);
const _: () =
    assert!(FlashActionKind::Pending as u32 == flash_core::abi::ActionKind::Pending as u32);
const _: () =
    assert!(FlashActionKind::ShowMessage as u32 == flash_core::abi::ActionKind::ShowMessage as u32);
const _: () = assert!(
    FlashActionKind::PasteClipPlain as u32 == flash_core::abi::ActionKind::PasteClipPlain as u32
);
const _: () = assert!(FlashPick::Action8 as u32 == flash_core::abi::Pick::Action8 as u32);
const _: () = assert!(FlashPick::PlainText as u32 == flash_core::abi::Pick::PlainText as u32);
const _: () = assert!(FlashScope::Plugin as u32 == flash_core::abi::Scope::Plugin as u32);
const _: () =
    assert!(FlashRecordKind::PluginItem as u16 == flash_core::abi::RecordKind::PluginItem as u16);
const _: () = assert!(FlashRecordKind::Script as u16 == flash_core::abi::RecordKind::Script as u16);
const _: () = assert!(
    FlashEventKind::PluginsChanged as u32 == flash_core::abi::EventKind::PluginsChanged as u32
);
const _: () =
    assert!(FlashEventKind::PluginAction as u32 == flash_core::abi::EventKind::PluginAction as u32);
const _: () = assert!(FlashListKind::Pins as u32 == flash_core::lists::ListKind::Pins as u32);

impl From<flash_core::HomeSections> for FlashHomeSections {
    fn from(s: flash_core::HomeSections) -> Self {
        FlashHomeSections {
            struct_size: u32::try_from(std::mem::size_of::<FlashHomeSections>()).unwrap_or(0),
            flash_rows: s.flash_rows,
            pinned: s.pinned,
            suggested: s.suggested,
            commands: s.commands,
            notices: s.notices,
            upcoming: s.upcoming,
            upcoming_valid_s: s.upcoming_valid_s,
            recent: s.recent,
        }
    }
}

/// How the rows of one search block split into its parts, in row order (`flash_block_sections`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashBlockSections {
    /// The bytes the core wrote: `sizeof(FlashBlockSections)` of this version.
    pub struct_size: u32,
    /// Rows `0 .. results`: every row that is not a file row of a root block or a fallback row.
    pub results: u32,
    /// The file rows that follow.
    pub files: u32,
    /// The fallback rows that end the block.
    pub fallbacks: u32,
    /// Of the `results` rows, how many lead a clipboard block as pinned clips; 0 elsewhere.
    pub pinned: u32,
}

/// Size of the first `FlashBlockSections` (without `pinned`).
pub const FLASH_BLOCK_SECTIONS_V1_SIZE: u32 = 16;

/// `FlashFallbackRecord.flags` bit: `[fallbacks] hidden` keeps the entry out of the rows.
pub const FLASH_FALLBACK_FLAG_HIDDEN: u32 = 1;

/// What `flash_fallback_edit` does to one fallback entry. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashFallbackEdit {
    /// To `position` in the shown list, counted without the entry itself.
    Move = 0,
    /// Out of `[fallbacks] order` and into `hidden`.
    Remove = 1,
    /// Out of `hidden`, back at its default place.
    Add = 2,
}

impl FlashFallbackEdit {
    pub(crate) fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Move),
            1 => Some(Self::Remove),
            2 => Some(Self::Add),
            _ => None,
        }
    }
}

/// One fallback entry in a `FLASH_LIST_KIND_FALLBACKS` block; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashFallbackRecord {
    /// The target, UTF-8: `commands:files.search`, `commands:clipboard.history` or
    /// `quicklinks:<id>`; the `[fallbacks]` lists name entries by it.
    pub item_key: FlashTextRef,
    /// What the row shows, UTF-8.
    pub title: FlashTextRef,
    /// A `FlashRecordKind`: `COMMAND` or `QUICKLINK`.
    pub kind: u32,
    /// `FLASH_FALLBACK_FLAG_*` bits.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<FlashBlockSections>() == 20);
const _: () = assert!(std::mem::align_of::<FlashBlockSections>() == 4);
const _: () = assert!(
    std::mem::offset_of!(FlashBlockSections, pinned) == FLASH_BLOCK_SECTIONS_V1_SIZE as usize
);
const _: () =
    assert!(std::mem::size_of::<FlashFallbackRecord>() == flash_core::lists::FALLBACK_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashFallbackRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashFallbackRecord, kind) == 16);
const _: () = assert!(std::mem::offset_of!(FlashFallbackRecord, flags) == 20);
const _: () = assert!(FLASH_FALLBACK_FLAG_HIDDEN == flash_core::lists::FALLBACK_FLAG_HIDDEN);
const _: () =
    assert!(FlashListKind::Fallbacks as u32 == flash_core::lists::ListKind::Fallbacks as u32);
