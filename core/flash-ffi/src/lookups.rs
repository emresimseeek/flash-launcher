//! Lookup answer exports (`flash_lookup_answer`, `flash_lookup_clear`).

use flash_core::{Error, LookupAnswerInput, LookupKind, LookupStatus};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::types::{
    FLASH_LOOKUP_ANSWER_SIZE, FlashCore, FlashError, FlashLookupAnswer, FlashStatus,
};

/// Stores a RAM-only Translate or Define Word answer in `core` and posts
/// `FLASH_EVENT_KIND_RESULTS_STALE` when the newest search is in that lookup's scope.
///
/// The answer lives in RAM only: nothing is written to disk, logged, or added to ranking. `source`
/// is cut at 1024 bytes and `result` at 65,536 bytes on UTF-8 char boundaries. Returns
/// `FLASH_STATUS_INVALID_ARGUMENT` when `core` or `answer` is NULL, `struct_size < 96`, `core`
/// lacks `FLASH_CONFIG_FLAG_LOOKUPS`, `[translate] enabled` is false, `reserved != 0`, the
/// `(kind, status)` pair is invalid, `source` is empty, `result` is empty for `OK` or non-empty
/// otherwise, `term` exceeds 1024 bytes, `from_name`/`to_name` exceeds 256 bytes, or any string is
/// invalid UTF-8. Returns `FLASH_STATUS_CANCELLED` once `flash_core_free` has started. On failure
/// the previously held answer is unchanged. Thread-safe, and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `answer` must be NULL or valid to read
/// `sizeof(FlashLookupAnswer)` bytes, with each `FlashStr` readable for its `len`; `out_err` must
/// be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_lookup_answer(
    core: *const FlashCore,
    answer: *const FlashLookupAnswer,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if answer.is_null() {
            return Err(Error::InvalidArgument { what: "answer" });
        }
        // SAFETY: non-null per check above; caller guarantees readable `FlashLookupAnswer`.
        let raw = unsafe { &*answer };
        if (raw.struct_size as usize) < FLASH_LOOKUP_ANSWER_SIZE {
            return Err(Error::InvalidArgument {
                what: "struct_size",
            });
        }
        if raw.reserved != 0 {
            return Err(Error::InvalidArgument { what: "reserved" });
        }
        let kind = LookupKind::from_u32(raw.kind).ok_or(Error::InvalidArgument { what: "kind" })?;
        let status =
            LookupStatus::from_u32(raw.status).ok_or(Error::InvalidArgument { what: "status" })?;
        // SAFETY: each `FlashStr` is valid per the caller's contract.
        let source = unsafe { str_arg(raw.source.ptr, raw.source.len, "source") }?;
        // SAFETY: valid per the caller's contract.
        let result = unsafe { str_arg(raw.result.ptr, raw.result.len, "result") }?;
        // SAFETY: valid per the caller's contract.
        let term = unsafe { str_arg(raw.term.ptr, raw.term.len, "term") }?;
        // SAFETY: valid per the caller's contract.
        let from_name = unsafe { str_arg(raw.from_name.ptr, raw.from_name.len, "from_name") }?;
        // SAFETY: valid per the caller's contract.
        let to_name = unsafe { str_arg(raw.to_name.ptr, raw.to_name.len, "to_name") }?;
        core.lookup_answer(LookupAnswerInput {
            kind,
            status,
            source,
            result,
            term,
            from_name,
            to_name,
        })
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Drops both held lookup answers immediately and bumps both generations; with nothing held it
/// succeeds and changes nothing. Rows from earlier lookup blocks then activate to
/// `FLASH_STATUS_NOT_FOUND`.
///
/// Returns `FLASH_STATUS_INVALID_ARGUMENT` for a NULL `core` or a core created without
/// `FLASH_CONFIG_FLAG_LOOKUPS`, and `FLASH_STATUS_CANCELLED` once `flash_core_free` has started.
/// Thread-safe, and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_lookup_clear(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.clear_lookups()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
