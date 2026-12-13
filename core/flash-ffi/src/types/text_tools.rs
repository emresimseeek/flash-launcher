//! C-compatible types for text tools 2, arguments, QR codes, and import/export/backup.

use super::core::FlashTextRef;
use super::lists::{FlashListKind, FlashQuicklinkRecord, FlashSnippetRecord};
use super::status::{FlashBytes, FlashStr};

/// `FlashQuicklinkRecordV2.flags` bit: `open_with` names no currently installed app.
pub const FLASH_QUICKLINK_FLAG_APP_MISSING: u32 = 1;
/// `FlashQuicklinkRecordV2.flags` bit: the quicklink opens in Flash's web panel by default.
pub const FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH: u32 = 2;
/// `FlashQuicklinkRecordV2.flags` / `FlashQuicklinkRenderRecordV2.flags` bit: prefer focusing an
/// existing matching browser tab before opening a new tab.
pub const FLASH_QUICKLINK_FLAG_PREFER_EXISTING_TAB: u32 = 4;
/// `FlashQuicklinkInput.flags` bit: prefer focusing an existing matching browser tab.
pub const FLASH_QUICKLINK_INPUT_FLAG_PREFER_EXISTING_TAB: u32 = 1;
/// `FlashQuicklinkInput.opens_in`: open in the default browser (or `open_with`).
pub const FLASH_QUICKLINK_OPENS_IN_DEFAULT: u32 = 0;
/// `FlashQuicklinkInput.opens_in`: open inside Flash's web panel.
pub const FLASH_QUICKLINK_OPENS_IN_FLASH: u32 = 1;
/// `flash_link_target` / `FlashQuicklinkRenderRecord.kind` value for a URL.
pub const FLASH_LINK_KIND_URL: u32 = 1;
/// `flash_link_target` / `FlashQuicklinkRenderRecord.kind` value for a file or folder path.
pub const FLASH_LINK_KIND_PATH: u32 = 2;
/// `FlashArgumentRecord.flags` bit: the argument has no default and must be non-empty.
pub const FLASH_ARGUMENT_FLAG_REQUIRED: u32 = 1;

/// Input to `flash_snippet_put` (80 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSnippetInput {
    /// `sizeof(FlashSnippetInput)` as the caller sees it; must be at least 80.
    pub struct_size: u32,
    /// Must be 0.
    pub reserved: u32,
    /// `0` adds a new snippet; any positive id updates that snippet.
    pub id: i64,
    /// Display name, UTF-8, trimmed.
    pub name: FlashStr,
    /// Typed trigger keyword, UTF-8; empty for a keyword-less snippet.
    pub keyword: FlashStr,
    /// Expansion text, UTF-8.
    pub text: FlashStr,
    /// LF-joined tags, UTF-8; may be empty.
    pub tags: FlashStr,
}

/// Input to `flash_quicklink_put` (96 bytes, align 8; callers passing the 80-byte V1 prefix
/// default `opens_in` to `FLASH_QUICKLINK_OPENS_IN_DEFAULT` and `flags` to `0`; 88-byte V2 callers
/// default `flags` to `0`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQuicklinkInput {
    /// `sizeof(FlashQuicklinkInput)` as the caller sees it; must be at least 80.
    pub struct_size: u32,
    /// Must be 0.
    pub reserved: u32,
    /// `0` adds a new quicklink; any positive id updates that quicklink.
    pub id: i64,
    /// Display name, UTF-8, trimmed.
    pub name: FlashStr,
    /// URL or file/folder path template, UTF-8.
    pub link: FlashStr,
    /// Stable id of the Open With app, UTF-8; empty for default.
    pub open_with: FlashStr,
    /// LF-joined tags, UTF-8; may be empty.
    pub tags: FlashStr,
    /// `FLASH_QUICKLINK_OPENS_IN_*`; read only when `struct_size >= 88`.
    pub opens_in: u32,
    /// Must be 0 when `struct_size >= 88`.
    pub reserved2: u32,
    /// `FLASH_QUICKLINK_INPUT_FLAG_*` bits; read only when `struct_size >= 96`.
    pub flags: u32,
    /// Must be 0 when `struct_size >= 96`.
    pub reserved3: u32,
}

/// A `FLASH_LIST_KIND_SNIPPETS` record with tags (48 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSnippetRecordV2 {
    /// The V1 fields, unchanged.
    pub v1: FlashSnippetRecord,
    /// LF-joined normalized tags, UTF-8; empty when none.
    pub tags: FlashTextRef,
}

/// A `FLASH_LIST_KIND_QUICKLINKS` record with `open_with`, `tags`, and `flags` (48 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQuicklinkRecordV2 {
    /// The V1 fields, unchanged.
    pub v1: FlashQuicklinkRecord,
    /// Stable id of the Open With app, UTF-8; empty for default.
    pub open_with: FlashTextRef,
    /// LF-joined normalized tags, UTF-8; empty when none.
    pub tags: FlashTextRef,
    /// `FLASH_QUICKLINK_FLAG_*` bits.
    pub flags: u32,
    /// Always 0.
    pub reserved: u32,
}

/// One `{argument}` declaration in a `FLASH_LIST_KIND_ARGUMENTS` block (32 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashArgumentRecord {
    /// Argument label, UTF-8.
    pub name: FlashTextRef,
    /// Default value, UTF-8; empty when none.
    pub default_value: FlashTextRef,
    /// LF-joined dropdown option labels, UTF-8; empty for a free-text argument.
    pub options: FlashTextRef,
    /// `FLASH_ARGUMENT_FLAG_*` bits.
    pub flags: u32,
    /// Always 0.
    pub reserved: u32,
}

/// One rendered quicklink in a `FLASH_LIST_KIND_QUICKLINK_RENDER` block (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQuicklinkRenderRecord {
    /// Rendered URL or `~`-expanded path, UTF-8.
    pub link: FlashTextRef,
    /// Open With app launch value, UTF-8; empty when default or missing.
    pub launch: FlashTextRef,
    /// `FLASH_LINK_KIND_URL` or `FLASH_LINK_KIND_PATH`.
    pub kind: u32,
    /// Always 0.
    pub reserved: u32,
}

/// One V2 rendered quicklink in a `FLASH_LIST_KIND_QUICKLINK_RENDER` block with `flags`
/// (`FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH`; 32 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQuicklinkRenderRecordV2 {
    /// The V1 fields, unchanged.
    pub v1: FlashQuicklinkRenderRecord,
    /// `FLASH_QUICKLINK_FLAG_*` bits.
    pub flags: u32,
    /// Always 0.
    pub reserved2: u32,
}

/// One recent-delete time window in a `FLASH_LIST_KIND_CLIP_WINDOWS` block (16 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashClipWindowRecord {
    /// Duration in milliseconds measured back from the core clock's now.
    pub within_ms: i64,
    /// Display title, UTF-8.
    pub title: FlashTextRef,
}

/// One encoded QR code in a `FLASH_LIST_KIND_QR_CODE` block (16 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQrRecord {
    /// Modules per side (`21..=177`).
    pub size: u32,
    /// QR version (`1..=40`).
    pub version: u32,
    /// `size * size` ASCII `'0'`/`'1'` bytes, rows top to bottom.
    pub modules: FlashTextRef,
}

/// Where an import request's files came from (`FlashImportRequest.source`). 0 is never valid.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImportSource {
    /// Single file auto-detected by content.
    File = 1,
    /// Alfred snippets folder.
    Alfred = 2,
    /// Espanso `match/` folder of YAML files.
    Espanso = 3,
    /// `TextExpander` CSV file.
    TextExpanderCsv = 4,
}

/// Resolution status of one candidate item in `FlashImportItemRecord.status`. 0 is never valid.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImportStatus {
    /// Will be added as-is.
    New = 1,
    /// Skipped as a duplicate.
    Duplicate = 2,
    /// Snippet will be added without its conflicting keyword.
    WithoutKeyword = 3,
    /// Skipped due to invalid fields.
    Invalid = 4,
    /// Skipped because the store cap was reached.
    OverCap = 5,
}

/// Which export `flash_export` produces. 0 is never valid.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashExportKind {
    /// Raycast-shaped snippets JSON array.
    SnippetsJson = 1,
    /// Raycast-shaped quicklinks JSON array.
    QuicklinksJson = 2,
    /// Full Flash backup JSON.
    Backup = 3,
}

/// One input file in `FlashImportRequest.files` (32 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashImportFile {
    /// Relative UTF-8 file name or path.
    pub name: FlashStr,
    /// Raw file bytes.
    pub bytes: FlashBytes,
}

/// Input to `flash_import_preview` and `flash_import_apply` (24 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashImportRequest {
    /// `sizeof(FlashImportRequest)` as the caller sees it; must be at least 24.
    pub struct_size: u32,
    /// A `FlashImportSource` value.
    pub source: u32,
    /// Array of `file_count` files.
    pub files: *const FlashImportFile,
    /// Number of entries at `files`.
    pub file_count: usize,
}

/// Summary counts written by `flash_import_preview`, `flash_import_apply`, and
/// `flash_backup_restore` (32 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FlashImportCounts {
    /// Items added (or to be added) intact.
    pub added: u32,
    /// Duplicate items skipped.
    pub duplicates: u32,
    /// Snippets added without their conflicting keyword.
    pub without_keyword: u32,
    /// Items skipped due to invalid fields or unsupported constructs.
    pub invalid: u32,
    /// Items skipped because the store cap was reached.
    pub over_cap: u32,
    /// Source-specific placeholders kept literal.
    pub kept_placeholders: u32,
    /// Source-specific options ignored.
    pub options_ignored: u32,
    /// Restore only: `1` when `config.toml` was skipped (other-OS backup).
    pub config_skipped: u32,
}

/// One item in a `FLASH_LIST_KIND_IMPORT_PREVIEW` block (48 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashImportItemRecord {
    /// `FLASH_RECORD_KIND_SNIPPET` or `FLASH_RECORD_KIND_QUICKLINK`.
    pub kind: u32,
    /// A `FlashImportStatus` value.
    pub status: u32,
    /// Display name, UTF-8.
    pub name: FlashTextRef,
    /// Effective keyword, UTF-8; empty for quicklinks or `WITHOUT_KEYWORD` snippets.
    pub keyword: FlashTextRef,
    /// First-line snippet preview, UTF-8; empty for quicklinks.
    pub preview: FlashTextRef,
    /// Quicklink URL or path, UTF-8; empty for snippets.
    pub link: FlashTextRef,
    /// LF-joined normalized tags, UTF-8.
    pub tags: FlashTextRef,
}

/// One exported file in a `FLASH_LIST_KIND_EXPORT` block (16 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashExportRecord {
    /// Pretty-printed UTF-8 JSON bytes.
    pub bytes: FlashTextRef,
    /// Suggested file name, UTF-8.
    pub file_name: FlashTextRef,
}

const _: () = assert!(std::mem::size_of::<FlashSnippetInput>() == 80);
const _: () = assert!(std::mem::align_of::<FlashSnippetInput>() == 8);
const _: () = assert!(std::mem::size_of::<FlashQuicklinkInput>() == 96);
const _: () = assert!(std::mem::align_of::<FlashQuicklinkInput>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashQuicklinkInput, opens_in) == 80);
const _: () = assert!(std::mem::offset_of!(FlashQuicklinkInput, reserved2) == 84);
const _: () = assert!(std::mem::offset_of!(FlashQuicklinkInput, flags) == 88);
const _: () = assert!(std::mem::offset_of!(FlashQuicklinkInput, reserved3) == 92);
const _: () =
    assert!(FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH == flash_core::abi::QUICKLINK_FLAG_OPENS_IN_FLASH);
const _: () = assert!(
    FLASH_QUICKLINK_FLAG_PREFER_EXISTING_TAB == flash_core::abi::QUICKLINK_FLAG_PREFER_EXISTING_TAB
);
const _: () =
    assert!(FLASH_QUICKLINK_OPENS_IN_DEFAULT == flash_core::abi::QUICKLINK_OPENS_IN_DEFAULT);
const _: () = assert!(FLASH_QUICKLINK_OPENS_IN_FLASH == flash_core::abi::QUICKLINK_OPENS_IN_FLASH);
const _: () = assert!(
    std::mem::size_of::<FlashSnippetRecordV2>() == flash_core::lists::SNIPPET_RECORD_V2_LEN
);
const _: () = assert!(std::mem::align_of::<FlashSnippetRecordV2>() == 8);
const _: () = assert!(
    std::mem::size_of::<FlashQuicklinkRecordV2>() == flash_core::lists::QUICKLINK_RECORD_V2_LEN
);
const _: () = assert!(std::mem::align_of::<FlashQuicklinkRecordV2>() == 8);
const _: () =
    assert!(std::mem::size_of::<FlashArgumentRecord>() == flash_core::lists::ARGUMENT_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashArgumentRecord>() == 4);
const _: () = assert!(
    std::mem::size_of::<FlashQuicklinkRenderRecord>()
        == flash_core::lists::QUICKLINK_RENDER_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashQuicklinkRenderRecord>() == 4);
const _: () = assert!(
    std::mem::size_of::<FlashQuicklinkRenderRecordV2>()
        == flash_core::lists::QUICKLINK_RENDER_RECORD_V2_LEN
);
const _: () = assert!(std::mem::align_of::<FlashQuicklinkRenderRecordV2>() == 4);
const _: () = assert!(
    std::mem::size_of::<FlashClipWindowRecord>() == flash_core::lists::CLIP_WINDOW_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashClipWindowRecord>() == 8);
const _: () = assert!(std::mem::size_of::<FlashQrRecord>() == flash_core::lists::QR_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashQrRecord>() == 4);
const _: () = assert!(std::mem::size_of::<FlashImportFile>() == 32);
const _: () = assert!(std::mem::align_of::<FlashImportFile>() == 8);
const _: () = assert!(std::mem::size_of::<FlashImportRequest>() == 24);
const _: () = assert!(std::mem::align_of::<FlashImportRequest>() == 8);
const _: () = assert!(std::mem::size_of::<FlashImportCounts>() == 32);
const _: () = assert!(std::mem::align_of::<FlashImportCounts>() == 4);
const _: () = assert!(
    std::mem::size_of::<FlashImportItemRecord>() == flash_core::lists::IMPORT_ITEM_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashImportItemRecord>() == 4);
const _: () =
    assert!(std::mem::size_of::<FlashExportRecord>() == flash_core::lists::EXPORT_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashExportRecord>() == 4);
const _: () =
    assert!(FlashListKind::Arguments as u32 == flash_core::lists::ListKind::Arguments as u32);
const _: () = assert!(
    FlashListKind::QuicklinkRender as u32 == flash_core::lists::ListKind::QuicklinkRender as u32
);
const _: () =
    assert!(FlashListKind::ClipWindows as u32 == flash_core::lists::ListKind::ClipWindows as u32);
const _: () = assert!(FlashListKind::QrCode as u32 == flash_core::lists::ListKind::QrCode as u32);
const _: () = assert!(
    FlashListKind::ImportPreview as u32 == flash_core::lists::ListKind::ImportPreview as u32
);
const _: () = assert!(FlashListKind::Export as u32 == flash_core::lists::ListKind::Export as u32);
const _: () = assert!(
    FLASH_QUICKLINK_FLAG_APP_MISSING
        == flash_core::plugins::quicklinks_link::QUICKLINK_FLAG_APP_MISSING
);
const _: () =
    assert!(FLASH_LINK_KIND_URL == flash_core::plugins::quicklinks_link::QUICKLINK_LINK_KIND_URL);
const _: () =
    assert!(FLASH_LINK_KIND_PATH == flash_core::plugins::quicklinks_link::QUICKLINK_LINK_KIND_PATH);
const _: () =
    assert!(FLASH_ARGUMENT_FLAG_REQUIRED == flash_core::plugins::snippets::ARGUMENT_FLAG_REQUIRED);
