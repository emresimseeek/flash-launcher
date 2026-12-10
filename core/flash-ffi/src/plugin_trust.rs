//! Plugin trust C exports: `flash_plugin_review`, `flash_plugin_approve`, `flash_plugin_git_fetch`,
//! plus `FlashPluginReviewRecord` and `FlashPluginRecordV2`.

use std::ptr;

use flash_core::Error;

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::plugins::FlashPluginRecord;
use crate::string::into_owned_str;
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus, FlashStr, FlashTextRef};

/// Structured part kind inside a `FLASH_LIST_KIND_PLUGIN_REVIEW` list block. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashReviewPart {
    /// Dialog title ("Install …?", "Approve changes to …?", "Update …?").
    Title = 1,
    /// Plugin or script folder identifier.
    Id = 2,
    /// Plugin version.
    Version = 3,
    /// Plugin author.
    Author = 4,
    /// Plugin description.
    Description = 5,
    /// Plugin keyword.
    Keyword = 6,
    /// Plugin kind description.
    Kind = 7,
    /// Source folder path or git URL and commit.
    Source = 8,
    /// File count and size summary.
    Size = 9,
    /// Honest plain-language statement of what this kind of plugin can do.
    RunsAs = 10,
    /// One declared network host.
    Network = 11,
    /// One declared folder (local plugins only).
    Folder = 12,
    /// One declared setting summary.
    Setting = 13,
    /// One script command summary.
    Script = 14,
    /// Supported OSes summary.
    Platforms = 15,
    /// Warning or informational note.
    Note = 16,
    /// Folder fingerprint (`blake3:<64 hex>`) passed back to `flash_plugin_approve`.
    Hash = 17,
    /// Confirm button label ("Install", "Approve Changes", "Update").
    Confirm = 18,
    /// Menu-bar / tray item declaration.
    MenuBar = 19,
    /// Invoke-time selected text or clipboard input permission.
    Input = 20,
    /// OAuth sign-in declaration ("Signs in to").
    SignIn = 21,
    /// Measured network transfer permission ("Measures").
    Measure = 22,
}

/// `FlashPluginReviewRecord.flags` bit: newly added compared to the prior approval record.
pub const FLASH_REVIEW_FLAG_ADDED: u32 = 1;
/// `FlashPluginReviewRecord.flags` bit: removed compared to the prior approval record.
pub const FLASH_REVIEW_FLAG_REMOVED: u32 = 2;
/// `FlashPluginReviewRecord.flags` bit: changed compared to the prior approval record.
pub const FLASH_REVIEW_FLAG_CHANGED: u32 = 4;
/// `FlashPluginReviewRecord.flags` bit: warning note.
pub const FLASH_REVIEW_FLAG_WARNING: u32 = 8;

/// One part in a `FLASH_LIST_KIND_PLUGIN_REVIEW` list block (24 bytes, align 4); readers stride
/// by `record_size`. Unknown `part` values are skipped.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginReviewRecord {
    /// A `FlashReviewPart` value.
    pub part: u32,
    /// `FLASH_REVIEW_FLAG_*` bitmask.
    pub flags: u32,
    /// Core-provided row label; may be empty.
    pub label: FlashTextRef,
    /// Core-provided display text.
    pub text: FlashTextRef,
}

/// Prefix-compatible V2 record written by `flash_plugin_list` (88 bytes, align 4).
/// Readers striding by `record_size` read `version`, `author`, and `source` when `record_size`
/// covers them.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginRecordV2 {
    /// Plugin-1's 64-byte record, unchanged.
    pub v1: FlashPluginRecord,
    /// Plugin version from `plugin.json`; empty for scripts or while `LOADING`.
    pub version: FlashTextRef,
    /// Plugin author from `plugin.json`; empty when absent.
    pub author: FlashTextRef,
    /// Git repository URL when `FLASH_PLUGIN_FLAG_GIT` is set; empty otherwise.
    pub source: FlashTextRef,
}

const _: () = assert!(
    std::mem::size_of::<FlashPluginReviewRecord>() == flash_core::lists::PLUGIN_REVIEW_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashPluginReviewRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginReviewRecord, part) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginReviewRecord, flags) == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginReviewRecord, label) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginReviewRecord, text) == 16);

const _: () =
    assert!(std::mem::size_of::<FlashPluginRecordV2>() == flash_core::lists::PLUGIN_RECORD_V2_LEN);
const _: () = assert!(std::mem::align_of::<FlashPluginRecordV2>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecordV2, v1) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecordV2, version) == 64);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecordV2, author) == 72);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecordV2, source) == 80);

const _: () = assert!(FLASH_REVIEW_FLAG_ADDED == flash_core::abi::REVIEW_FLAG_ADDED);
const _: () = assert!(FLASH_REVIEW_FLAG_REMOVED == flash_core::abi::REVIEW_FLAG_REMOVED);
const _: () = assert!(FLASH_REVIEW_FLAG_CHANGED == flash_core::abi::REVIEW_FLAG_CHANGED);
const _: () = assert!(FLASH_REVIEW_FLAG_WARNING == flash_core::abi::REVIEW_FLAG_WARNING);
const _: () = assert!(FlashReviewPart::Title as u32 == flash_core::abi::ReviewPart::Title as u32);
const _: () =
    assert!(FlashReviewPart::Confirm as u32 == flash_core::abi::ReviewPart::Confirm as u32);
const _: () =
    assert!(FlashReviewPart::MenuBar as u32 == flash_core::abi::ReviewPart::MenuBar as u32);
const _: () = assert!(FlashReviewPart::Input as u32 == flash_core::abi::ReviewPart::Input as u32);
const _: () = assert!(FlashReviewPart::SignIn as u32 == flash_core::abi::ReviewPart::SignIn as u32);
const _: () =
    assert!(FlashReviewPart::Measure as u32 == flash_core::abi::ReviewPart::Measure as u32);

/// Reviews `folder` (local plugin, box package, or script folder) without mutating config or state.
///
/// Writes a `FLASH_LIST_KIND_PLUGIN_REVIEW` list block of `FlashPluginReviewRecord`s to `*out_list`
/// (freed with `flash_list_free`). Blocks for the folder walk and hash (up to 256 MiB), so never
/// call it on the UI thread or inside the event callback.
///
/// # Safety
///
/// `core`, `out_list`, and `out_err` must be valid pointers (or NULL, which returns
/// `FLASH_STATUS_INVALID_ARGUMENT`). `folder` must be readable for `folder_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_review(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for out_list and out_err; folder is checked inside.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let folder = str_arg(folder, folder_len, "folder")?;
            c.plugin_review(folder)
        })
    }
}

/// Approves and installs (or updates/re-pins) `folder` only if its current folder hash equals
/// `hash` (`blake3:<64 lowercase hex>`).
///
/// Writes config.toml and the approval record, fires `FLASH_EVENT_KIND_PLUGINS_CHANGED`, and
/// returns once both writes complete. Blocks for the folder hash and file moves, so never call it
/// on the UI thread or inside the event callback.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `folder` and `hash` must be readable for
/// their given byte lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_approve(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    hash: *const u8,
    hash_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for core, folder, hash, and out_err.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let folder = str_arg(folder, folder_len, "folder")?;
            let hash = str_arg(hash, hash_len, "hash")?;
            c.plugin_approve(folder, hash)
        })
    }
}

/// Clones an `https://` git repository into a staging folder ready for `flash_plugin_review` and
/// `flash_plugin_approve`.
///
/// Resets `*out_folder` to `{NULL, 0}` first and on any failure. On `FLASH_STATUS_OK`, `*out_folder`
/// holds the staging folder path (owned by the caller; free with `flash_string_free`) or `{NULL, 0}`
/// when an already-installed git plugin is up to date. Blocks for git network operations, so never
/// call it on the UI thread or inside the event callback.
///
/// # Safety
///
/// `core`, `out_folder`, and `out_err` must be valid pointers (or NULL). `url` must be readable for
/// `url_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_git_fetch(
    core: *const FlashCore,
    url: *const u8,
    url_len: usize,
    out_folder: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    if !out_folder.is_null() {
        // SAFETY: Caller provided a writable non-null out_folder pointer.
        unsafe {
            *out_folder = FlashStr {
                ptr: ptr::null(),
                len: 0,
            };
        }
    }
    // SAFETY: Caller upholds pointer validity for core, url, out_folder, and out_err.
    unsafe {
        boundary(out_err, || {
            if out_folder.is_null() {
                return Err(Error::InvalidArgument { what: "out_folder" });
            }
            let c = core_ref(core)?;
            let url = str_arg(url, url_len, "url")?;
            let staged = c.plugin_git_fetch(url)?;
            *out_folder = into_owned_str(staged);
            Ok(())
        })
    }
}
