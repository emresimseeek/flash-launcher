//! Stateless QR code encoding across the bridge.

use flash_core::Error;
use flash_core::lists::qr_code_block;
use flash_core::qr::{MAX_QR_BYTES, encode};

use crate::boundary::{boundary_with_reset, check_len, str_arg};
use crate::lists::into_raw_list;
use crate::types::{FlashError, FlashListHeader, FlashStatus};

/// Encodes `text` (UTF-8, at most 2331 bytes) into a Level M QR code and writes a one-record
/// `FLASH_LIST_KIND_QR_CODE` block of `FlashQrRecord` to `*out_list`; freed with
/// `flash_list_free`. Stateless (takes no core handle), thread-safe, and never logs `text`.
/// `*out_list` is NULL on any failure.
///
/// # Safety
/// `text` must be NULL or readable for `text_len` bytes; `out_list` and `out_err` must each be
/// NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_qr_encode(
    text: *const u8,
    text_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_list.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_list.write(std::ptr::null_mut()) };
        }
    };
    let body = || {
        if out_list.is_null() {
            return Err(Error::InvalidArgument { what: "out_list" });
        }
        check_len(text_len, MAX_QR_BYTES, "qr text")?;
        // SAFETY: caller guarantees `text` readable for `text_len` bytes.
        let text = unsafe { str_arg(text, text_len, "text") }?;
        let qr = encode(text)?;
        let bytes = qr_code_block(&qr)?;
        let block = into_raw_list(bytes)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_list.write(block) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
