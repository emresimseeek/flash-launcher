//! Window management structs, enums and flags crossing the C bridge.

use super::core::FlashTextRef;
use super::status::FlashStr;

/// Maximum number of displays in one placement or layout-save request.
pub const FLASH_WINDOW_MAX_SCREENS: u32 = 16;
/// Number of distinct windows remembered by the placement memory and each app's token table.
pub const FLASH_WINDOW_MEMORY_CAP: u32 = 64;
/// Maximum number of windows accepted in one layout save draft.
pub const FLASH_WINDOW_LAYOUT_MAX_DRAFT_WINDOWS: u32 = 64;

/// `FlashWindowPlacement.flags` bit: target frame equals the current frame within 1 unit.
pub const FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED: u32 = 1;
/// `FlashWindowPlacement.flags` bit: Restore had no saved frame for this window token.
pub const FLASH_WINDOW_PLACEMENT_FLAG_NOTHING_TO_RESTORE: u32 = 2;
/// `FlashWindowPlacement.flags` bit: a display move or display-repeat command ran on one screen.
pub const FLASH_WINDOW_PLACEMENT_FLAG_NO_OTHER_SCREEN: u32 = 4;

/// `FlashWindowCommandRecord.flags` bit: the command is user-defined.
pub const FLASH_WINDOW_COMMAND_FLAG_CUSTOM: u32 = 1;

/// `FlashWindowLayoutDraft.others` / `FlashWindowLayoutRecord.others`: leave other windows alone.
pub const FLASH_WINDOW_LAYOUT_OTHERS_LEAVE: u32 = 0;
/// `FlashWindowLayoutDraft.others` / `FlashWindowLayoutRecord.others`: minimize other windows on
/// the screens the layout uses.
pub const FLASH_WINDOW_LAYOUT_OTHERS_MINIMIZE: u32 = 1;

/// `FlashWindowLayoutEntryRecord.flags` bit: open the app if it is not running.
pub const FLASH_WINDOW_LAYOUT_ENTRY_FLAG_OPENS_APP: u32 = 1;

/// Anchor point of a custom window command on its target screen. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashWindowAnchor {
    /// Top-left corner.
    TopLeft = 0,
    /// Top center.
    Top = 1,
    /// Top-right corner.
    TopRight = 2,
    /// Left center.
    Left = 3,
    /// Screen center.
    Center = 4,
    /// Right center.
    Right = 5,
    /// Bottom-left corner.
    BottomLeft = 6,
    /// Bottom center.
    Bottom = 7,
    /// Bottom-right corner.
    BottomRight = 8,
}

/// Unit of a custom window command's size or offset. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashWindowUnit {
    /// Percentage of the screen's usable dimension.
    Percent = 0,
    /// Points, multiplied by the screen's `scale`.
    Points = 1,
}

/// A rectangle in top-left-origin screen coordinates (y grows downward).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashWindowRect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width (must be positive).
    pub width: f64,
    /// Height (must be positive).
    pub height: f64,
}

/// One display's geometry in the app's coordinate space.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashWindowScreen {
    /// Full display frame.
    pub frame: FlashWindowRect,
    /// Usable display frame (without menu bar, Dock or taskbar), inside `frame`.
    pub visible: FlashWindowRect,
    /// Units per point (1.0 on macOS, DPI / 96.0 on Windows).
    pub scale: f64,
}

/// Input to `flash_window_place`. `struct_size` must be at least 72 (the V1 prefix without
/// `layout_id`/`entry`); fields are only appended.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowRequest {
    /// `sizeof(FlashWindowRequest)` as the app sees it.
    pub struct_size: u32,
    /// Number of displays in `screens` (`1..=FLASH_WINDOW_MAX_SCREENS`).
    pub screen_count: u32,
    /// Pointer to `screen_count` display descriptors.
    pub screens: *const FlashWindowScreen,
    /// The window's current frame.
    pub window: FlashWindowRect,
    /// Opaque stable token for this window.
    pub window_token: u64,
    /// UTF-8 command id (`"left_half"`, `"7"`), ignored when `layout_id != 0`.
    pub command: FlashStr,
    /// When `struct_size >= 88` and non-zero, places entry `entry` of layout `layout_id`.
    pub layout_id: i64,
    /// Zero-based entry index within `layout_id`.
    pub entry: u32,
    /// Must be 0 when `struct_size >= 88`; reserved tail padding.
    pub reserved: u32,
}

/// Output written by `flash_window_place`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashWindowPlacement {
    /// Bytes written by the core.
    pub struct_size: u32,
    /// Index into the request's `screens`.
    pub screen: u32,
    /// Target frame in the app's coordinate space.
    pub frame: FlashWindowRect,
    /// Bitmask of `FLASH_WINDOW_PLACEMENT_FLAG_*`.
    pub flags: u32,
    /// Reserved tail padding, always 0.
    pub reserved: u32,
}

/// A scalar size or offset paired with its unit.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashWindowLength {
    /// Numeric value.
    pub value: f64,
    /// A `FlashWindowUnit` value.
    pub unit: u32,
    /// Must be 0; reserved padding.
    pub reserved: u32,
}

/// Specification of a user-defined custom window command.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowCommandSpec {
    /// `sizeof(FlashWindowCommandSpec)` as the app sees it (at least 88).
    pub struct_size: u32,
    /// A `FlashWindowAnchor` value.
    pub anchor: u32,
    /// Display name, UTF-8 (1..=64 chars trimmed, no control chars).
    pub name: FlashStr,
    /// Target width (positive).
    pub width: FlashWindowLength,
    /// Target height (positive).
    pub height: FlashWindowLength,
    /// Horizontal offset (positive right).
    pub offset_x: FlashWindowLength,
    /// Vertical offset (positive down).
    pub offset_y: FlashWindowLength,
}

/// V1 prefix of a record in a `FLASH_LIST_KIND_WINDOW_COMMANDS` block.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowCommandRecord {
    /// Full item key (`"windows:left_half"`, `"windows:7"`).
    pub item_key: FlashTextRef,
    /// Display title.
    pub title: FlashTextRef,
    /// Symbol key (`"left_half"`, `"custom"`).
    pub icon_key: FlashTextRef,
    /// Bitmask of `FLASH_WINDOW_COMMAND_FLAG_*`.
    pub flags: u32,
}

/// V2 record in a `FLASH_LIST_KIND_WINDOW_COMMANDS` block (stride 96).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowCommandRecordV2 {
    /// V1 prefix.
    pub v1: FlashWindowCommandRecord,
    /// Anchor for custom rows; 0 on built-ins.
    pub anchor: u32,
    /// Target width (zeroed on built-ins).
    pub width: FlashWindowLength,
    /// Target height (zeroed on built-ins).
    pub height: FlashWindowLength,
    /// Horizontal offset (zeroed on built-ins).
    pub offset_x: FlashWindowLength,
    /// Vertical offset (zeroed on built-ins).
    pub offset_y: FlashWindowLength,
}

/// One captured window in `FlashWindowLayoutDraft`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowLayoutDraftWindow {
    /// App identity (bundle id on macOS, AUMID or path on Windows), UTF-8.
    pub app: FlashStr,
    /// Window frame in the app's coordinate space.
    pub frame: FlashWindowRect,
}

/// Input to `flash_window_layout_save`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowLayoutDraft {
    /// `sizeof(FlashWindowLayoutDraft)` as the app sees it (at least 56).
    pub struct_size: u32,
    /// `FLASH_WINDOW_LAYOUT_OTHERS_*`.
    pub others: u32,
    /// `0` to create a new layout, or an existing layout id to replace its entries.
    pub layout_id: i64,
    /// Display name, UTF-8.
    pub name: FlashStr,
    /// Number of displays in `screens` (`1..=FLASH_WINDOW_MAX_SCREENS`).
    pub screen_count: u32,
    /// Number of windows in `windows` (`0..=FLASH_WINDOW_LAYOUT_MAX_DRAFT_WINDOWS`).
    pub window_count: u32,
    /// Pointer to `screen_count` display descriptors.
    pub screens: *const FlashWindowScreen,
    /// Pointer to `window_count` captured windows (may be NULL when `window_count == 0`).
    pub windows: *const FlashWindowLayoutDraftWindow,
}

/// One layout record in a `FLASH_LIST_KIND_WINDOW_LAYOUTS` block. Entry records follow all
/// `item_count` layout records immediately before `text_offset`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowLayoutRecord {
    /// Layout database id (never reused).
    pub id: i64,
    /// Full item key (`"windows:layout.<id>"`).
    pub item_key: FlashTextRef,
    /// Display name.
    pub name: FlashTextRef,
    /// `FLASH_WINDOW_LAYOUT_OTHERS_*`.
    pub others: u32,
    /// Index of the first `FlashWindowLayoutEntryRecord` in the entry array.
    pub first_entry: u32,
    /// Number of entry records belonging to this layout.
    pub entry_count: u32,
    /// Reserved tail padding, always 0.
    pub reserved: u32,
}

/// One entry record following the layout records in a `FLASH_LIST_KIND_WINDOW_LAYOUTS` block.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWindowLayoutEntryRecord {
    /// App identity, UTF-8.
    pub app: FlashTextRef,
    /// Display slot index in left-to-right, top-to-bottom order.
    pub display: u32,
    /// Bitmask of `FLASH_WINDOW_LAYOUT_ENTRY_FLAG_*`.
    pub flags: u32,
}

/// Size of the V1 prefix of `FlashWindowRequest` (without `layout_id`/`entry`).
pub(crate) const FLASH_WINDOW_REQUEST_V1_SIZE: usize = 72;
/// Size of `FlashWindowRequest` with `layout_id`, `entry` and `reserved`.
pub(crate) const FLASH_WINDOW_REQUEST_V2_SIZE: usize = 88;
/// Size of `FlashWindowPlacement`.
pub(crate) const FLASH_WINDOW_PLACEMENT_SIZE: usize = 48;
/// Size of `FlashWindowCommandSpec`.
pub(crate) const FLASH_WINDOW_COMMAND_SPEC_SIZE: usize = 88;
/// Size of `FlashWindowLayoutDraft`.
pub(crate) const FLASH_WINDOW_LAYOUT_DRAFT_SIZE: usize = 56;

const _: () = assert!(std::mem::size_of::<FlashWindowRect>() == 32);
const _: () = assert!(std::mem::align_of::<FlashWindowRect>() == 8);
const _: () = assert!(std::mem::size_of::<FlashWindowScreen>() == 72);
const _: () = assert!(std::mem::align_of::<FlashWindowScreen>() == 8);
const _: () =
    assert!(std::mem::offset_of!(FlashWindowRequest, layout_id) == FLASH_WINDOW_REQUEST_V1_SIZE);
const _: () = assert!(std::mem::size_of::<FlashWindowRequest>() == FLASH_WINDOW_REQUEST_V2_SIZE);
const _: () = assert!(std::mem::align_of::<FlashWindowRequest>() == 8);
const _: () = assert!(std::mem::size_of::<FlashWindowPlacement>() == FLASH_WINDOW_PLACEMENT_SIZE);
const _: () = assert!(std::mem::align_of::<FlashWindowPlacement>() == 8);
const _: () = assert!(std::mem::size_of::<FlashWindowLength>() == 16);
const _: () = assert!(std::mem::align_of::<FlashWindowLength>() == 8);
const _: () =
    assert!(std::mem::size_of::<FlashWindowCommandSpec>() == FLASH_WINDOW_COMMAND_SPEC_SIZE);
const _: () = assert!(std::mem::align_of::<FlashWindowCommandSpec>() == 8);
const _: () = assert!(std::mem::size_of::<FlashWindowCommandRecord>() == 28);
const _: () = assert!(std::mem::align_of::<FlashWindowCommandRecord>() == 4);
const _: () = assert!(
    std::mem::size_of::<FlashWindowCommandRecordV2>()
        == flash_core::lists::WINDOW_COMMAND_RECORD_V2_LEN
);
const _: () = assert!(std::mem::align_of::<FlashWindowCommandRecordV2>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashWindowCommandRecordV2, anchor) == 28);
const _: () = assert!(std::mem::offset_of!(FlashWindowCommandRecordV2, width) == 32);
const _: () = assert!(std::mem::size_of::<FlashWindowLayoutDraftWindow>() == 48);
const _: () = assert!(std::mem::align_of::<FlashWindowLayoutDraftWindow>() == 8);
const _: () =
    assert!(std::mem::size_of::<FlashWindowLayoutDraft>() == FLASH_WINDOW_LAYOUT_DRAFT_SIZE);
const _: () = assert!(std::mem::align_of::<FlashWindowLayoutDraft>() == 8);
const _: () = assert!(
    std::mem::size_of::<FlashWindowLayoutRecord>() == flash_core::lists::WINDOW_LAYOUT_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashWindowLayoutRecord>() == 8);
const _: () = assert!(
    std::mem::size_of::<FlashWindowLayoutEntryRecord>()
        == flash_core::lists::WINDOW_LAYOUT_ENTRY_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashWindowLayoutEntryRecord>() == 4);
