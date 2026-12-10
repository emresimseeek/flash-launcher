//! C-compatible types for screenshots capture feeds, capture plugin, and image text recognition.

use super::FlashStr;

/// Built-in plugin id for Screen Capture (`capture:*` programs; has no rows).
pub const FLASH_PLUGIN_CAPTURE: u16 = 51;
/// Screenshots scope rows (`FLASH_SCOPE_SCREENSHOTS`).
pub const FLASH_PLUGIN_SCREENSHOTS: u16 = 50;

const _: () = assert!(FLASH_PLUGIN_CAPTURE == flash_core::abi::PluginId::CAPTURE);
const _: () = assert!(FLASH_PLUGIN_SCREENSHOTS == flash_core::abi::PluginId::SCREENSHOTS);

/// Purpose of a `FlashImageTextRequest` handed through `FLASH_EVENT_KIND_IMAGE_TEXT_WANTED`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImageTextPurpose {
    /// Interactive screen-area OCR: the user is waiting, so read at accurate level.
    ScreenArea = 1,
    /// Background OCR of a copied image clip.
    Clip = 2,
    /// Background OCR of a screenshot file in the open Search Screenshots scope.
    Screenshot = 3,
}

/// Recognition accuracy/speed trade-off requested by a `FlashImageTextRequest`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImageTextLevel {
    /// Accurate recognition with language correction (default for 32-byte requests).
    Accurate = 0,
    /// Fast low-priority recognition without language correction (background lane).
    Fast = 1,
}

/// Status reported by the app in `flash_image_text_recognized`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashImageTextStatus {
    /// Recognition ran and `text` holds the lines in reading order (possibly empty).
    Read = 1,
    /// The image could not be opened or the OS refused recognition.
    NotRead = 2,
}

/// Payload for `FLASH_EVENT_KIND_IMAGE_TEXT_WANTED`, 40 bytes, align 8. Borrowed for the callback
/// only. Apps read `level` only when `struct_size >= 40`, defaulting to `ACCURATE` below that.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashImageTextRequest {
    /// `sizeof(FlashImageTextRequest)` (`40`).
    pub struct_size: u32,
    /// A `FlashImageTextPurpose` value.
    pub purpose: u32,
    /// Request id to pass back to `flash_image_text_recognized`.
    pub request_id: u64,
    /// Absolute UTF-8 path of the image file to read; borrowed for the callback only.
    pub path: FlashStr,
    /// A `FlashImageTextLevel` value (`0` accurate, `1` fast).
    pub level: u32,
    /// Reserved for future use; always `0`.
    pub reserved: u32,
}

const _: () = assert!(std::mem::size_of::<FlashImageTextRequest>() == 40);
const _: () = assert!(std::mem::align_of::<FlashImageTextRequest>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashImageTextRequest, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashImageTextRequest, purpose) == 4);
const _: () = assert!(std::mem::offset_of!(FlashImageTextRequest, request_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashImageTextRequest, path) == 16);
const _: () = assert!(std::mem::offset_of!(FlashImageTextRequest, level) == 32);
const _: () = assert!(std::mem::offset_of!(FlashImageTextRequest, reserved) == 36);

/// One screenshot record handed to `flash_screenshots_set` and `flash_screenshots_latest`
/// (`32` bytes, align `8`; callers pass `sizeof(FlashScreenshotRecord)` as `record_size`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashScreenshotRecord {
    /// File creation time in Unix milliseconds (`0..=i64::MAX`).
    pub created_ms: i64,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Absolute UTF-8 file path without NUL or LF.
    pub path: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashScreenshotRecord>() == 32);
const _: () = assert!(std::mem::align_of::<FlashScreenshotRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashScreenshotRecord, created_ms) == 0);
const _: () = assert!(std::mem::offset_of!(FlashScreenshotRecord, size_bytes) == 8);
const _: () = assert!(std::mem::offset_of!(FlashScreenshotRecord, path) == 16);
