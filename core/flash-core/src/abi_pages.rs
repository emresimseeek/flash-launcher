//! ABI numbers and value structs for plugin layouts, images, pages, and forms. Append-only.

/// Layout kind of a plugin result block (`FlashLayoutKind`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LayoutKind {
    /// Standard vertical list.
    #[default]
    List = 0,
    /// Multi-column image grid.
    Grid = 1,
    /// Day-grouped agenda list.
    Agenda = 2,
    /// KPI metric dashboard (`api >= 1.13`).
    Dashboard = 3,
}

/// `FlashBlockLayout.flags` bit: grid cells crop to fill instead of contain.
pub const LAYOUT_FLAG_FIT_FILL: u32 = 1;
/// `FlashBlockLayout.flags` bit: vertical list renders a split-view right detail pane (`api >= 1.12`).
pub const LAYOUT_FLAG_SPLIT_VIEW: u32 = 2;
/// `FlashBlockLayout.flags` bit: reply has more rows loadable via pagination cursor (`api >= 1.12`).
pub const LAYOUT_FLAG_HAS_MORE: u32 = 4;
/// `FlashBlockLayout.flags` bit: reply includes a header filter dropdown (`api >= 1.12`).
pub const LAYOUT_FLAG_HAS_FILTER: u32 = 8;
/// `FlashBlockLayout.flags` bit: reply includes a rich empty-view state (`api >= 1.12`).
pub const LAYOUT_FLAG_HAS_EMPTY_VIEW: u32 = 16;
/// `FlashBlockLayout.flags` bit: active `Page::List` is dynamic (live queries plugin on typing).
pub const LAYOUT_FLAG_DYNAMIC_PAGE: u32 = 32;
/// `FlashBlockLayout.flags` bit: grid cells render solid colour swatches (`api >= 1.13`).
pub const LAYOUT_FLAG_CELL_SWATCH: u32 = 64;
/// `FlashBlockLayout.flags` bit: grid cells render large typography glyphs (`api >= 1.13`).
pub const LAYOUT_FLAG_CELL_GLYPH: u32 = 128;
/// `FlashBlockLayout.flags` bit: reply requests the responsive `studio` launcher window preset.
pub const LAYOUT_FLAG_WINDOW_STUDIO: u32 = 512;
/// `FlashBlockLayout.flags` bit: reply requests the responsive `browser` launcher window preset.
pub const LAYOUT_FLAG_WINDOW_BROWSER: u32 = 1024;
/// `FlashBlockLayout.flags` bit: list header filter renders as segmented tabs (`api >= 1.14`).
pub const LAYOUT_FLAG_FILTER_TABS: u32 = 2048;
/// `FlashBlockLayout.flags` bit: scope requests multiline query input up to 16 KiB (`api >= 1.14`).
pub const LAYOUT_FLAG_MULTILINE_INPUT: u32 = 4096;

/// Summary of a block's layout written by `block_layout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlockLayoutInfo {
    /// List, grid, or agenda.
    pub kind: LayoutKind,
    /// Grid columns (1-8); 0 outside grid.
    pub columns: u32,
    /// Grid aspect width numerator; 0 outside grid.
    pub aspect_w: u32,
    /// Grid aspect height denominator; 0 outside grid.
    pub aspect_h: u32,
    /// `LAYOUT_FLAG_*` bitmask.
    pub flags: u32,
}

/// Kind of one record in a `FLASH_LIST_KIND_BLOCK_LAYOUT` list (`FlashLayoutRecordKind`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayoutRecordKind {
    /// Agenda day or list section header.
    Section = 1,
    /// Per-row image or agenda time decoration.
    Item = 2,
    /// One option in a list header filter dropdown (`row = 1` when selected, `text = title`, `image_ref = value`).
    FilterOption = 3,
    /// Rich empty-view payload (`text = "title\ndescription"`, `image_ref = icon`).
    EmptyState = 4,
    /// Semantic badge pill for `row` (`flags = BadgeTone 0..6`, `text = label`, `image_ref = icon`).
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
    /// Radial gauge primitive (`flags = tone | (scale << 8)`, `count = (angle_decideg << 16) | permille`,
    /// `text = display`, `image_ref = label`; `api >= 1.14`).
    Gauge = 12,
    /// Capsule range bar (`flags = tone`, `count = (start_permille << 16) | end_permille`,
    /// `text = low_label`, `image_ref = high_label`; `api >= 1.14`).
    RangeBar = 13,
    /// 360-degree directional compass (`flags = tone`, `count = degrees 0..360`,
    /// `text = label`, `image_ref = sublabel`; `api >= 1.14`).
    Compass = 14,
    /// Semicircular progress arc (`flags = tone`, `count = permille 0..=1000`, `text = label`; `api >= 1.14`).
    ArcGauge = 15,
    /// One item of a horizontal strip (`flags = tone`, `count = item index`,
    /// `text = "label\tvalue"`, `image_ref = icon`; `api >= 1.14`).
    Strip = 16,
    /// WCAG 2.1 contrast preview (`flags = CONTRAST_PASS_*`, `count = ratio_x100`,
    /// `text = "#FG\t#BG"`, `image_ref = sample`; `api >= 1.14`).
    Contrast = 17,
    /// Image or sanitized inline SVG preview (`flags = checkerboard bit`, `text = caption`, `image_ref = src`; `api >= 1.14`).
    ImagePreview = 18,
    /// Explicit Bento dashboard grid placement (`flags = (x << 8) | y`, `count = (w << 8) | h`; `api >= 1.14`).
    Placement = 19,
    /// Block-level semantic backdrop token (`flags = BackdropToken id`, `text = token name`; `api >= 1.14`).
    Backdrop = 20,
    /// Block-level live progress bar (`flags = tone`, `count = permille 0..=1000`, `text = label`; `api >= 1.14`).
    Progress = 21,
    /// Horizontal progress timeline (`flags = tone`, `count = permille`, `text = start`, `image_ref = end`; `api >= 1.14`).
    Timeline = 22,
    /// Host-ticked live countdown (`flags = tone`, `count = total_secs`, `text = target_epoch_ms`, `image_ref = label`; `api >= 1.14`).
    Countdown = 23,
    /// Host-native document / PDF page preview (`flags = total_pages`, `count = page`, `text = caption`, `image_ref = path`; `api >= 1.14`).
    DocumentPage = 24,
    /// Tree inspector row hierarchy (`flags = disclosure 0..=2`, `count = indent depth 0..=8`; `api >= 1.14`).
    RowHierarchy = 25,
}

/// `FlashLayoutRecord.flags` bit: agenda item is all day.
pub const LAYOUT_ITEM_ALL_DAY: u32 = 1;
/// `FlashLayoutRecord.flags` bit: agenda item is currently in progress.
pub const LAYOUT_ITEM_NOW: u32 = 2;
/// `FlashLayoutRecord.flags` bit: agenda item on today's date has ended.
pub const LAYOUT_ITEM_PAST: u32 = 4;
/// `FlashLayoutRecord.flags` bit: swatch cell colour requires light ink (`#FFFFFF`) for WCAG contrast (`api >= 1.13`).
pub const LAYOUT_ITEM_LIGHT_INK: u32 = 8;

/// One record encoded into a `ListKind::BlockLayout` list block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutRecord {
    /// Section or Item.
    pub kind: LayoutRecordKind,
    /// `LAYOUT_ITEM_*` for Item; 0 for Section.
    pub flags: u32,
    /// Row index for Item; first row index for Section.
    pub row: u32,
    /// Row count for Section (0 = empty day); 0 for Item.
    pub count: u32,
    /// Time text for Item; section title for Section.
    pub text: String,
    /// Image reference for Item; empty-day words for Section when `count == 0`.
    pub image_ref: String,
}

/// Resolution state of `plugin_image_open` (`FlashImageState`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageState {
    /// Local file is verified and ready to decode at the returned path.
    Ready = 0,
    /// Remote image fetch is in flight; `Event::PluginImage` will fire when done.
    Loading = 1,
    /// Image is invalid, missing, oversized, or denied.
    Refused = 2,
}

/// Sniffed image format (`FlashImageType`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageType {
    /// Unknown or not ready.
    None = 0,
    /// PNG.
    Png = 1,
    /// GIF.
    Gif = 2,
    /// JPEG.
    Jpeg = 3,
}

/// Outcome of `Core::plugin_image_open`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageOpenResult {
    /// Ready, loading, or refused.
    pub state: ImageState,
    /// Sniffed format when ready.
    pub image_type: ImageType,
    /// File size in bytes when ready.
    pub size_bytes: u32,
    /// Absolute local path when ready; empty otherwise.
    pub path: String,
}

/// Kind of a pushed plugin page (`FlashPageKind`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageKind {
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
pub const PAGE_FLAG_FILTER: u32 = 1;

/// Metadata about a pushed page returned by `Core::page_get`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageInfo {
    /// List, detail, reading, or form.
    pub kind: PageKind,
    /// Monotonic page number (from 1).
    pub page_no: u32,
    /// 1-based depth on the plugin's stack.
    pub depth: u32,
    /// `PAGE_FLAG_*` bitmask.
    pub flags: u32,
    /// Milliseconds a hidden panel keeps the stack; 0 when not kept.
    pub keep_ms: u32,
}

/// Kind of one record in a `FLASH_LIST_KIND_PAGE_FORM` list (`FlashFormRecordKind`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormRecordKind {
    /// Form title.
    Title = 1,
    /// Submit button title.
    Submit = 2,
    /// Form field definition.
    Field = 3,
    /// Choice or tag option belonging to a field.
    Option = 4,
}

/// Kind of one record in a `FLASH_LIST_KIND_PAGE_STATE` list (`FlashPageStateKind`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageStateKind {
    /// Validation or plugin error message.
    Error = 1,
    /// Recipient suggestion item.
    Suggestion = 2,
    /// Form submission is currently in flight.
    Submitting = 3,
}

/// One record encoded into a `ListKind::PageState` list block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageStateRecord {
    /// Error, suggestion, or submitting.
    pub kind: PageStateKind,
    /// Field index (`0xFFFF_FFFF` for a form-level error or submitting).
    pub field_no: u32,
    /// Error message or suggestion display title.
    pub text: String,
    /// Suggestion recipient wire value (`"Name <addr>"` or `"addr"`), else empty.
    pub value: String,
}
