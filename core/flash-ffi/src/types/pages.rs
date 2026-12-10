//! C ABI types for plugin layouts, images, pages, documents, forms, and page state.

use super::core::FlashTextRef;
use super::status::FlashStr;

/// Layout kind of a plugin result block. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashLayoutKind {
    /// Standard vertical list.
    List = 0,
    /// Multi-column image grid.
    Grid = 1,
    /// Day-grouped agenda list.
    Agenda = 2,
    /// KPI metric dashboard (`api >= 1.13`).
    Dashboard = 3,
}

/// `FlashBlockLayout.flags` bit: grid cells crop to fill instead of contain.
pub const FLASH_LAYOUT_FLAG_FIT_FILL: u32 = 1;
/// `FlashBlockLayout.flags` bit: list renders a split-view right detail pane (`api >= 1.12`).
pub const FLASH_LAYOUT_FLAG_SPLIT_VIEW: u32 = 2;
/// `FlashBlockLayout.flags` bit: reply has more rows loadable via pagination cursor (`api >= 1.12`).
pub const FLASH_LAYOUT_FLAG_HAS_MORE: u32 = 4;
/// `FlashBlockLayout.flags` bit: reply includes a header filter dropdown (`api >= 1.12`).
pub const FLASH_LAYOUT_FLAG_HAS_FILTER: u32 = 8;
/// `FlashBlockLayout.flags` bit: reply includes a rich empty-view state (`api >= 1.12`).
pub const FLASH_LAYOUT_FLAG_HAS_EMPTY_VIEW: u32 = 16;
/// `FlashBlockLayout.flags` bit: active `Page::List` is dynamic (live queries plugin on typing).
pub const FLASH_LAYOUT_FLAG_DYNAMIC_PAGE: u32 = 32;
/// `FlashBlockLayout.flags` bit: grid cells render solid colour swatches (`api >= 1.13`).
pub const FLASH_LAYOUT_FLAG_CELL_SWATCH: u32 = 64;
/// `FlashBlockLayout.flags` bit: grid cells render large typography glyphs (`api >= 1.13`).
pub const FLASH_LAYOUT_FLAG_CELL_GLYPH: u32 = 128;
/// `FlashBlockLayout.flags` bit: reply requests the responsive `studio` launcher window preset.
pub const FLASH_LAYOUT_FLAG_WINDOW_STUDIO: u32 = 512;
/// `FlashBlockLayout.flags` bit: reply requests the responsive `browser` launcher window preset.
pub const FLASH_LAYOUT_FLAG_WINDOW_BROWSER: u32 = 1024;
/// `FlashBlockLayout.flags` bit: list header filter renders as segmented tabs (`api >= 1.14`).
pub const FLASH_LAYOUT_FLAG_FILTER_TABS: u32 = 2048;
/// `FlashBlockLayout.flags` bit: scope requests multiline query input up to 16 KiB (`api >= 1.14`).
pub const FLASH_LAYOUT_FLAG_MULTILINE_INPUT: u32 = 4096;

/// Layout summary written by `flash_block_layout` (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBlockLayout {
    /// `sizeof(FlashBlockLayout)` bytes the core wrote.
    pub struct_size: u32,
    /// A `FlashLayoutKind` value.
    pub kind: u32,
    /// Grid columns (1-8); 0 outside grid.
    pub columns: u32,
    /// Grid aspect width numerator; 0 outside grid.
    pub aspect_w: u32,
    /// Grid aspect height denominator; 0 outside grid.
    pub aspect_h: u32,
    /// `FLASH_LAYOUT_FLAG_*` bitmask.
    pub flags: u32,
}

/// Kind of one record in a `FLASH_LIST_KIND_BLOCK_LAYOUT` list. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashLayoutRecordKind {
    /// Agenda day or list section header.
    Section = 1,
    /// Per-row image or agenda time decoration.
    Item = 2,
    /// Header filter dropdown option (`row = 1` when selected, `text = title`, `image_ref = value`).
    FilterOption = 3,
    /// Rich empty view (`text = "title\ndescription"`, `image_ref = icon`).
    EmptyState = 4,
    /// Semantic row badge (`row = row index`, `flags = tone 0..6`, `text = label`, `image_ref = icon`).
    Badge = 5,
    /// Semantic token icon for `row` (`image_ref = icon name`).
    RowIcon = 6,
    /// Pagination cursor token (`text = cursor`).
    PaginationCursor = 7,
    /// Header filter dropdown placeholder (`text = placeholder`).
    FilterPlaceholder = 8,
    /// Featured hero row pinned above a list, agenda, or dashboard (`row = row index`; `api >= 1.13`).
    Hero = 9,
    /// Primary KPI metric for a dashboard or hero row (`row = row index`, `flags = tone 0..6`,
    /// `count = 0` for none or `1..=1001` for `0..=1000` permille progress, `text = value`; `api >= 1.13`).
    Metric = 10,
    /// Normalized sparkline series for a dashboard or hero row (`row = row index`,
    /// `flags = tone 0..6`, `count = point count 1..=32`, `text = comma-separated ASCII u16 0..=1000`; `api >= 1.13`).
    Sparkline = 11,
    /// Radial gauge primitive (`api >= 1.14`).
    Gauge = 12,
    /// Capsule range bar (`api >= 1.14`).
    RangeBar = 13,
    /// 360-degree directional compass (`api >= 1.14`).
    Compass = 14,
    /// Semicircular progress arc (`api >= 1.14`).
    ArcGauge = 15,
    /// Horizontal strip item (`api >= 1.14`).
    Strip = 16,
    /// WCAG 2.1 contrast preview (`api >= 1.14`).
    Contrast = 17,
    /// Image or sanitized inline SVG preview (`api >= 1.14`).
    ImagePreview = 18,
    /// Explicit Bento dashboard grid placement (`api >= 1.14`).
    Placement = 19,
    /// Block-level semantic backdrop token (`api >= 1.14`).
    Backdrop = 20,
    /// Block-level live progress bar (`api >= 1.14`).
    Progress = 21,
    /// Horizontal progress timeline (`api >= 1.14`).
    Timeline = 22,
    /// Host-ticked live countdown (`api >= 1.14`).
    Countdown = 23,
    /// Host-native document / PDF page preview (`api >= 1.14`).
    DocumentPage = 24,
    /// Tree inspector row hierarchy (`api >= 1.14`).
    RowHierarchy = 25,
}

/// `FlashLayoutRecord.flags` bit: agenda item is all day.
pub const FLASH_LAYOUT_ITEM_ALL_DAY: u32 = 1;
/// `FlashLayoutRecord.flags` bit: agenda item is currently in progress.
pub const FLASH_LAYOUT_ITEM_NOW: u32 = 2;
/// `FlashLayoutRecord.flags` bit: agenda item on today's date has ended.
pub const FLASH_LAYOUT_ITEM_PAST: u32 = 4;
/// `FlashLayoutRecord.flags` bit: swatch cell colour requires light ink (`#FFFFFF`) for WCAG contrast (`api >= 1.13`).
pub const FLASH_LAYOUT_ITEM_LIGHT_INK: u32 = 8;

/// One record in a `FLASH_LIST_KIND_BLOCK_LAYOUT` list (32 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashLayoutRecord {
    /// A `FlashLayoutRecordKind` value.
    pub kind: u32,
    /// `FLASH_LAYOUT_ITEM_*` for `ITEM`; 0 for `SECTION`.
    pub flags: u32,
    /// Row index for `ITEM`; first row index for `SECTION`.
    pub row: u32,
    /// Row count for `SECTION` (0 = empty day); 0 for `ITEM`.
    pub count: u32,
    /// Time text for `ITEM`; section title for `SECTION`.
    pub text: FlashTextRef,
    /// Image reference for `ITEM`; empty-day words for `SECTION` when `count == 0`.
    pub image_ref: FlashTextRef,
}

/// Resolution state of `flash_plugin_image_open`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImageState {
    /// Local image file is verified and ready to decode.
    Ready = 0,
    /// Remote image fetch is in flight; `FLASH_EVENT_KIND_PLUGIN_IMAGE` will fire.
    Loading = 1,
    /// Image is invalid, missing, oversized, or denied.
    Refused = 2,
}

/// Sniffed image format returned by `flash_plugin_image_open`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImageType {
    /// Unknown or not ready.
    None = 0,
    /// PNG.
    Png = 1,
    /// GIF.
    Gif = 2,
    /// JPEG.
    Jpeg = 3,
}

/// Outcome metadata written by `flash_plugin_image_open` (16 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashImageInfo {
    /// `sizeof(FlashImageInfo)` bytes the core wrote.
    pub struct_size: u32,
    /// A `FlashImageState` value.
    pub state: u32,
    /// A `FlashImageType` value.
    pub image_type: u32,
    /// File size in bytes when ready; 0 otherwise.
    pub size_bytes: u32,
}

/// Borrowed payload for `FLASH_EVENT_KIND_PLUGIN_IMAGE` (40 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashImageEvent {
    /// `sizeof(FlashImageEvent)`.
    pub struct_size: u32,
    /// Plugin id.
    pub plugin: FlashStr,
    /// Image reference that finished loading or failed.
    pub image_ref: FlashStr,
}

/// Kind of a pushed plugin page. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPageKind {
    /// Static sub-list.
    List = 1,
    /// Compiled Markdown detail page.
    Detail = 2,
    /// Compiled HTML reading page.
    Reading = 3,
    /// Interactive form page.
    Form = 4,
}

/// `FlashPageInfo.flags` bit: a list page whose search field filters its rows.
pub const FLASH_PAGE_FLAG_FILTER: u32 = 1;

/// Page metadata written by `flash_page_get` (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPageInfo {
    /// `sizeof(FlashPageInfo)` bytes the core wrote.
    pub struct_size: u32,
    /// A `FlashPageKind` value.
    pub kind: u32,
    /// Monotonic page number (from 1).
    pub page_no: u32,
    /// 1-based depth on the plugin's stack.
    pub depth: u32,
    /// `FLASH_PAGE_FLAG_*` bitmask.
    pub flags: u32,
    /// Milliseconds a hidden panel keeps the stack; 0 when not kept.
    pub keep_ms: u32,
}

/// Block kind of a compiled document run. Append-only.
#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashDocBlock {
    /// Page title.
    Title = 1,
    /// Metadata or header pair.
    Meta = 2,
    /// Body paragraph.
    Paragraph = 3,
    /// Heading (level 1-6).
    Heading = 4,
    /// Block quote (level = depth).
    Quote = 5,
    /// List item (level = depth, optional ordered number).
    ListItem = 6,
    /// Preformatted / fenced code block.
    Code = 7,
    /// Horizontal rule.
    Rule = 8,
    /// Table row.
    TableRow = 9,
    /// Standalone image block.
    Image = 10,
    /// Reading-page attachment entry.
    Attachment = 11,
}

/// `FlashDocRecord.style` bit: bold / strong emphasis.
pub const FLASH_DOC_STYLE_STRONG: u32 = 1;
/// `FlashDocRecord.style` bit: italic / emphasis.
pub const FLASH_DOC_STYLE_EMPHASIS: u32 = 2;
/// `FlashDocRecord.style` bit: underline.
pub const FLASH_DOC_STYLE_UNDERLINE: u32 = 4;
/// `FlashDocRecord.style` bit: strikethrough.
pub const FLASH_DOC_STYLE_STRIKE: u32 = 8;
/// `FlashDocRecord.style` bit: inline code span.
pub const FLASH_DOC_STYLE_CODE: u32 = 16;
/// `FlashDocRecord.style` bit: clickable link (`target` holds URL).
pub const FLASH_DOC_STYLE_LINK: u32 = 32;
/// `FlashDocRecord.style` bit: inline or block image (`text` is alt, `target` is image ref).
pub const FLASH_DOC_STYLE_IMAGE: u32 = 64;
/// `FlashDocRecord.style` bit: first run of a table cell.
pub const FLASH_DOC_STYLE_CELL: u32 = 128;
/// `FlashDocRecord.style` bit: first run of a table header cell.
pub const FLASH_DOC_STYLE_HEADER_CELL: u32 = 256;
/// `FlashDocRecord.style` bit: label run of a `META` block.
pub const FLASH_DOC_STYLE_META_LABEL: u32 = 512;
/// `FlashDocRecord.style` bit: hard line break before this run.
pub const FLASH_DOC_STYLE_LINE_BREAK: u32 = 1024;
/// `FlashDocRecord.style` bit: ordered list item (`number` holds 1-based index).
pub const FLASH_DOC_STYLE_ORDERED: u32 = 2048;
/// `FlashDocRecord.style` bit: unchecked task list item.
pub const FLASH_DOC_STYLE_TASK_OPEN: u32 = 4096;
/// `FlashDocRecord.style` bit: checked task list item.
pub const FLASH_DOC_STYLE_TASK_DONE: u32 = 8192;

/// One run in a `FLASH_LIST_KIND_PAGE_DOCUMENT` list (32 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashDocRecord {
    /// A `FlashDocBlock` value.
    pub block: u16,
    /// Heading level (1-6) or nesting depth (1-16), else 0.
    pub level: u16,
    /// Runs sharing `block_no` form one block, in order.
    pub block_no: u32,
    /// `FLASH_DOC_STYLE_*` bitmask.
    pub style: u32,
    /// Ordered list number or attachment index, else 0.
    pub number: u32,
    /// Run text (or alt text for an image).
    pub text: FlashTextRef,
    /// Link URL or image reference, else empty.
    pub target: FlashTextRef,
}

/// Kind of one record in a `FLASH_LIST_KIND_PAGE_FORM` list. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashFormRecordKind {
    /// Form title.
    Title = 1,
    /// Submit button title.
    Submit = 2,
    /// Form field definition.
    Field = 3,
    /// Option belonging to a `Choice` or `Tags` field.
    Option = 4,
}

/// Kind of one form field. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashFieldKind {
    /// Single-line text.
    Text = 1,
    /// Multi-line text area.
    TextArea = 2,
    /// Finite number.
    Number = 3,
    /// Boolean toggle.
    Toggle = 4,
    /// Single-choice selector.
    Choice = 5,
    /// Multi-choice tags.
    Tags = 6,
    /// Date or date-time picker.
    Date = 7,
    /// Email recipients token field.
    Recipients = 8,
    /// User-picked file attachments.
    Attachments = 9,
    /// Plain description text.
    Description = 10,
    /// Masked secret input (`api >= 1.12`; never logged or stored in form drafts).
    Password = 11,
    /// File or directory picker (`api >= 1.12`).
    FilePicker = 12,
}

/// `FlashFormRecord.flags` bit: field is required.
pub const FLASH_FIELD_FLAG_REQUIRED: u32 = 1;
/// `FlashFormRecord.flags` bit: date field includes time of day.
pub const FLASH_FIELD_FLAG_WITH_TIME: u32 = 2;
/// `FlashFormRecord.flags` bit: recipients field supports live suggestions.
pub const FLASH_FIELD_FLAG_SUGGEST: u32 = 4;
/// `FlashFormRecord.flags` bit: toggle on or option selected by default.
pub const FLASH_FIELD_FLAG_DEFAULT_ON: u32 = 8;
/// `FlashFormRecord.flags` bit: `FilePicker` allows selecting multiple items.
pub const FLASH_FIELD_FLAG_ALLOW_MULTIPLE: u32 = 16;
/// `FlashFormRecord.flags` bit: `FilePicker` allows choosing directories.
pub const FLASH_FIELD_FLAG_CHOOSE_DIRS: u32 = 32;
/// `FlashFormRecord.flags` bit: `FilePicker` allows choosing files.
pub const FLASH_FIELD_FLAG_CHOOSE_FILES: u32 = 64;

/// Borrowed payload for `FLASH_EVENT_KIND_PLUGIN_TOAST` (96 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginToastEvent {
    /// `sizeof(FlashPluginToastEvent)`.
    pub struct_size: u32,
    /// Visual style (`0 = Success`, `1 = Failure`, `2 = Animated`).
    pub style: u32,
    /// Non-zero for a floating HUD (shown even when the panel is hidden); 0 for an in-launcher toast.
    pub is_hud: u32,
    /// Reserved; always 0.
    pub reserved: u32,
    /// Plugin id that emitted the toast or HUD.
    pub plugin: FlashStr,
    /// Optional client id so a newer toast updates an existing toast in place.
    pub id: FlashStr,
    /// Short heading text.
    pub title: FlashStr,
    /// Optional secondary line (toasts only).
    pub message: FlashStr,
    /// Optional semantic token icon name.
    pub icon: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashPluginToastEvent>() == 96);
const _: () = assert!(std::mem::align_of::<FlashPluginToastEvent>() == 8);

/// One record in a `FLASH_LIST_KIND_PAGE_FORM` list (52 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashFormRecord {
    /// A `FlashFormRecordKind` value.
    pub kind: u32,
    /// A `FlashFieldKind` value for `FIELD` and `OPTION`, else 0.
    pub field_kind: u32,
    /// `FLASH_FIELD_FLAG_*` bitmask.
    pub flags: u32,
    /// 0-based field index for `FIELD` and its `OPTION`s.
    pub field_no: u32,
    /// `maxChars`, `maxCount`, or `maxBytes` for the field kind, else 0.
    pub limit: u32,
    /// Field id for `FIELD`; option wire value for `OPTION`.
    pub id: FlashTextRef,
    /// Title for `TITLE`/`SUBMIT`/`FIELD`/`OPTION` (or description text).
    pub title: FlashTextRef,
    /// Default value in `FlashFormValue` wire encoding.
    pub value: FlashTextRef,
    /// `placeholder\ninfo` (or `label\ninfo` for `TOGGLE`).
    pub hint: FlashTextRef,
}

/// Kind of one record in a `FLASH_LIST_KIND_PAGE_STATE` list. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPageStateKind {
    /// Validation or plugin error message.
    Error = 1,
    /// Recipient suggestion item.
    Suggestion = 2,
    /// Form submission is currently in flight.
    Submitting = 3,
}

/// Sentinel `field_no` for form-level errors or `SUBMITTING`.
pub const FLASH_PAGE_STATE_NO_FIELD: u32 = 0xFFFF_FFFF;

/// One record in a `FLASH_LIST_KIND_PAGE_STATE` list (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPageStateRecord {
    /// A `FlashPageStateKind` value.
    pub kind: u32,
    /// Field index (`FLASH_PAGE_STATE_NO_FIELD` for form-level error or submitting).
    pub field_no: u32,
    /// Error message or suggestion display title.
    pub text: FlashTextRef,
    /// Suggestion recipient wire value (`"Name <address>"` or `"address"`), else empty.
    pub value: FlashTextRef,
}

/// Borrowed payload for `FLASH_EVENT_KIND_PAGE_STATE` (24 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPageEvent {
    /// `sizeof(FlashPageEvent)`.
    pub struct_size: u32,
    /// Page number whose state changed.
    pub page_no: u32,
    /// Plugin id.
    pub plugin: FlashStr,
}

/// One submitted field value passed to `flash_form_submit` (32 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashFormValue {
    /// Field id.
    pub field: FlashStr,
    /// Encoded text value for the field kind.
    pub value: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashBlockLayout>() == 24);
const _: () = assert!(std::mem::align_of::<FlashBlockLayout>() == 4);
const _: () =
    assert!(std::mem::size_of::<FlashLayoutRecord>() == flash_core::lists_pages::LAYOUT_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashLayoutRecord>() == 4);
const _: () = assert!(std::mem::size_of::<FlashImageInfo>() == 16);
const _: () = assert!(std::mem::align_of::<FlashImageInfo>() == 4);
const _: () = assert!(std::mem::size_of::<FlashImageEvent>() == 40);
const _: () = assert!(std::mem::align_of::<FlashImageEvent>() == 8);
const _: () = assert!(std::mem::size_of::<FlashPageInfo>() == 24);
const _: () = assert!(std::mem::align_of::<FlashPageInfo>() == 4);
const _: () =
    assert!(std::mem::size_of::<FlashDocRecord>() == flash_core::lists_pages::DOC_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashDocRecord>() == 4);
const _: () =
    assert!(std::mem::size_of::<FlashFormRecord>() == flash_core::lists_pages::FORM_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashFormRecord>() == 4);
const _: () = assert!(
    std::mem::size_of::<FlashPageStateRecord>() == flash_core::lists_pages::PAGE_STATE_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashPageStateRecord>() == 4);
const _: () = assert!(std::mem::size_of::<FlashPageEvent>() == 24);
const _: () = assert!(std::mem::align_of::<FlashPageEvent>() == 8);
const _: () = assert!(std::mem::size_of::<FlashFormValue>() == 32);
const _: () = assert!(std::mem::align_of::<FlashFormValue>() == 8);
const _: () =
    assert!(FLASH_LAYOUT_FLAG_FILTER_TABS == flash_core::abi_pages::LAYOUT_FLAG_FILTER_TABS);
const _: () = assert!(
    FLASH_LAYOUT_FLAG_MULTILINE_INPUT == flash_core::abi_pages::LAYOUT_FLAG_MULTILINE_INPUT
);
const _: () = assert!(
    FlashLayoutRecordKind::Gauge as u32 == flash_core::abi_pages::LayoutRecordKind::Gauge as u32
);
const _: () = assert!(
    FlashLayoutRecordKind::RowHierarchy as u32
        == flash_core::abi_pages::LayoutRecordKind::RowHierarchy as u32
);
