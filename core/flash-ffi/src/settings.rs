//! Reading, writing and describing settings.

use flash_core::Error;
use flash_core::abi::{MAX_SETTING_KEY_BYTES, MAX_SETTING_VALUE_BYTES};

use crate::boundary::{boundary, boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::string::{EMPTY_STR, borrowed_str, into_owned_str};
use crate::types::{
    FLASH_SETTING_INFO_V1_SIZE, FlashCore, FlashError, FlashSettingInfo, FlashStatus, FlashStr,
};

/// Writes the effective value of the setting `key` (`section.key`, UTF-8) to `*out_value` as a
/// canonical TOML value fragment such as `false`, `500`, `"text"` or `["a", "b"]`.
///
/// `*out_value` is owned by the app, which frees it with `flash_string_free`; on any failure it
/// is `{NULL, 0}`. An unknown key is `FLASH_STATUS_NOT_FOUND`. A key that is not UTF-8, longer
/// than 256 bytes or not of the form `section.key`, a NULL `core` or a NULL `out_value` is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe and lock-free; allowed inside the callback, where
/// it keeps answering while `flash_core_free` waits for that callback (it is not refused with
/// `FLASH_STATUS_CANCELLED`).
///
/// # Safety
/// `core` must be NULL or a live handle; `key` must be NULL or readable for `key_len` bytes;
/// `out_value` must be NULL or valid for writing one `FlashStr`; `out_err` must be NULL or valid
/// for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_setting_get(
    core: *const FlashCore,
    key: *const u8,
    key_len: usize,
    out_value: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_value.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_value.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_value.is_null() {
            return Err(Error::InvalidArgument { what: "out_value" });
        }
        check_len(key_len, MAX_SETTING_KEY_BYTES, "key")?;
        // SAFETY: the caller guarantees `key_len` readable bytes during this call.
        let key = unsafe { str_arg(key, key_len, "key") }?;
        let value = core.setting_get(key)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_value.write(into_owned_str(value)) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Sets the setting `key` (`section.key`) to `value`, a TOML value fragment such as `true`,
/// `500`, `"text"` or `["a", "b"]`, by editing config.toml in place: the user's comments and key
/// order stay.
///
/// The change applies at once; the event callback then receives `FLASH_EVENT_KIND_SETTINGS_CHANGED`
/// for the section (setting the current value again writes the file but sends nothing). An
/// unknown key is `FLASH_STATUS_NOT_FOUND`. A value of the wrong kind, one that fails the
/// setting's rule or is not a single TOML value, a value over 64 KiB, the key rules of
/// `flash_setting_get`, or a NULL `core` are `FLASH_STATUS_INVALID_ARGUMENT`. When config.toml
/// itself does not parse, the call is `FLASH_STATUS_CONFIG_INVALID` and the user's file is left
/// as it is. File errors are `FLASH_STATUS_IO`. Thread-safe; sets are serialised.
///
/// # Safety
/// `core` must be NULL or a live handle; `key` and `value` must each be NULL or readable for
/// their length in bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_setting_set(
    core: *const FlashCore,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        check_len(key_len, MAX_SETTING_KEY_BYTES, "key")?;
        check_len(value_len, MAX_SETTING_VALUE_BYTES, "value")?;
        // SAFETY: the caller guarantees `key_len` readable bytes during this call.
        let key = unsafe { str_arg(key, key_len, "key") }?;
        // SAFETY: the caller guarantees `value_len` readable bytes during this call.
        let value = unsafe { str_arg(value, value_len, "value") }?;
        core.setting_set(key, value)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Describes setting number `index` in form order (`[core]` first, then each plugin in turn, each
/// in its declared key order) by writing `sizeof(FlashSettingInfo)` bytes to `*out_info`.
///
/// Apps iterate from 0 until `FLASH_STATUS_NOT_FOUND`. `info_size` is the app's
/// `sizeof(FlashSettingInfo)`; below this version's size is `FLASH_STATUS_INVALID_ARGUMENT`, and
/// exactly this version's size is written, so fields can be appended. The app never frees the
/// strings: `default_value` and `doc` are static, and `key` stays valid until `flash_core_free`
/// returns. A NULL `core` or `out_info` is `FLASH_STATUS_INVALID_ARGUMENT`. On any failure with an
/// `info_size` of at least this version's size, `*out_info` is all zeros. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_info` must be NULL or valid for writing
/// `info_size` bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_setting_describe(
    core: *const FlashCore,
    index: u32,
    out_info: *mut FlashSettingInfo,
    info_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let is_writable = !out_info.is_null() && info_size >= FLASH_SETTING_INFO_V1_SIZE;
    let zero = FlashSettingInfo {
        key: EMPTY_STR,
        kind: 0,
        default_value: EMPTY_STR,
        doc: EMPTY_STR,
    };
    let reset = || {
        if is_writable {
            // SAFETY: non-NULL with at least this struct's size writable, per the contract.
            unsafe { out_info.write_unaligned(zero) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_info.is_null() {
            return Err(Error::InvalidArgument { what: "out_info" });
        }
        if info_size < FLASH_SETTING_INFO_V1_SIZE {
            return Err(Error::InvalidArgument { what: "info_size" });
        }
        let (key, desc) = core
            .setting_descriptor(index as usize)
            .ok_or(Error::NotFound { what: "setting" })?;
        let info = FlashSettingInfo {
            key: borrowed_str(key),
            kind: desc.kind as u32,
            default_value: borrowed_str(desc.default),
            doc: borrowed_str(desc.doc),
        };
        // SAFETY: non-NULL, and the caller guarantees `info_size` (at least this struct's size)
        // writable bytes; unaligned, since the app may pass any buffer of that size.
        unsafe { out_info.write_unaligned(info) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
