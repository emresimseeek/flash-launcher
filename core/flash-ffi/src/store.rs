//! In-app Plugin Store FFI exports, detail line records, and notice event payload.

use std::ffi::c_void;

use flash_core::Error;

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::string::borrowed_str;
use crate::types::{
    FlashCore, FlashError, FlashEventKind, FlashListHeader, FlashStatus, FlashStr, FlashTextRef,
};

/// Kind of one line in a `FLASH_LIST_KIND_STORE_DETAIL` block. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashStoreLineKind {
    /// Entry title.
    Title = 0,
    /// Author / version / verified or built-in subtitle.
    Byline = 1,
    /// Body paragraph.
    Paragraph = 2,
    /// Section heading.
    Heading = 3,
    /// Bulleted capability, permission, or finding.
    Item = 4,
    /// Negative capability line (e.g. "No files or folders").
    ItemNone = 5,
    /// Secondary trust or informational note.
    Note = 6,
    /// Safety or compatibility warning.
    Warning = 7,
    /// Monospaced source code text.
    Code = 8,
}

/// Store detail line flag: a right added by a pending update.
pub const FLASH_STORE_LINE_FLAG_NEW: u32 = 1;

/// Kind of a store notice (`FlashStoreNoticeEvent.kind`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashStoreNoticeKind {
    /// One or more installed store plugins were revoked by the signed kill list.
    Revoked = 1,
    /// No successful store safety check completed for 30 days.
    CheckStale = 2,
    /// A store plugin update requires additional rights and waits for user approval.
    UpdateRights = 3,
}

/// One typed line in a `FLASH_LIST_KIND_STORE_DETAIL` block (16 bytes, align 4).
/// Readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashStoreDetailLine {
    /// A `FlashStoreLineKind` value.
    pub kind: u32,
    /// `FLASH_STORE_LINE_FLAG_*` bitmask.
    pub flags: u32,
    /// UTF-8 text ref relative to `text_offset`.
    pub text: FlashTextRef,
}

/// Payload for `FLASH_EVENT_KIND_STORE_NOTICE` (48 bytes, align 8).
/// Borrowed for the callback only; wrappers must copy strings before returning.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashStoreNoticeEvent {
    /// `sizeof(FlashStoreNoticeEvent)` (48).
    pub struct_size: u32,
    /// A `FlashStoreNoticeKind` value.
    pub kind: u32,
    /// Monotonically increasing notice id; never reused.
    pub notice_id: u64,
    /// Borrowed UTF-8 notification title.
    pub title: FlashStr,
    /// Borrowed UTF-8 notification body.
    pub body: FlashStr,
}

const _: () = assert!(
    std::mem::size_of::<FlashStoreDetailLine>() == flash_core::lists::STORE_DETAIL_LINE_LEN
);
const _: () = assert!(std::mem::align_of::<FlashStoreDetailLine>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashStoreDetailLine, flags) == 4);
const _: () = assert!(std::mem::offset_of!(FlashStoreDetailLine, text) == 8);
const _: () = assert!(std::mem::size_of::<FlashStoreNoticeEvent>() == 48);
const _: () = assert!(std::mem::align_of::<FlashStoreNoticeEvent>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashStoreNoticeEvent, kind) == 4);
const _: () = assert!(std::mem::offset_of!(FlashStoreNoticeEvent, notice_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashStoreNoticeEvent, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashStoreNoticeEvent, body) == 32);

pub(crate) fn emit_store_notice(
    ev: &flash_core::StoreNoticeEvent,
    emit: impl Fn(FlashEventKind, *const c_void),
) {
    let payload = FlashStoreNoticeEvent {
        struct_size: u32::try_from(std::mem::size_of::<FlashStoreNoticeEvent>()).unwrap_or(48),
        kind: ev.kind as u32,
        notice_id: ev.notice_id,
        title: borrowed_str(&ev.title),
        body: borrowed_str(&ev.body),
    };
    emit(
        FlashEventKind::StoreNotice,
        (&raw const payload).cast::<c_void>(),
    );
}

/// Returns a `FLASH_LIST_KIND_STORE_DETAIL` list block for `item_key` (`store:native.<name>`,
/// `store:<id>`, `storefile:<idx>`, or `storesub:<id>`). Reads RAM only. Free with
/// `flash_list_free`.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be readable for `item_key_len` bytes
/// when non-zero; `out_list` and `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_store_detail(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: pointer contracts are forwarded to `list_export` and `str_arg`.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let key = str_arg(item_key, item_key_len, "item_key")?;
            c.store_detail_list(key)
        })
    }
}

/// Walks `folder`, runs plugin checks, and prepares a publish draft for the `"store-publish"`
/// scope. Blocks on disk I/O: never call it on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `folder` must be readable for `folder_len` bytes when
/// non-zero; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_store_publish_prepare(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: pointer contracts are forwarded to `boundary`, `core_ref`, and `str_arg`.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let path = str_arg(folder, folder_len, "folder")?;
            if path.is_empty() {
                return Err(Error::InvalidArgument { what: "folder" });
            }
            core.store_publish_prepare(path)
        })
    }
}

/// Test hook (unstable, outside bridge compatibility): redirects store index and blob reads to
/// `<folder>/store/index` and `<folder>/store/blobs/<sha256>` and pins `root_key_hex` (64
/// lowercase hex). An empty `folder` restores the real store source.
///
/// # Safety
/// `core` must be NULL or a live handle; byte slices must be readable for their lengths when
/// non-zero; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_store_source(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    root_key_hex: *const u8,
    root_key_hex_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: pointer contracts are forwarded to `boundary`, `core_ref`, and `str_arg`.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let folder_str = str_arg(folder, folder_len, "folder")?;
            let key_str = str_arg(root_key_hex, root_key_hex_len, "root_key_hex")?;
            core.test_set_store_source(folder_str, key_str)
        })
    }
}
