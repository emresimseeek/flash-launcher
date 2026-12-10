//! Text input exports for the text scope (`flash_text_input_set`, `flash_text_input_clear`).

use flash_core::{Error, TextSource};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::types::{FlashCore, FlashError, FlashStatus};

/// Sets the RAM-only text input held by `core` for `FLASH_SCOPE_TEXT` and posts
/// `FLASH_EVENT_KIND_RESULTS_STALE` so an open text scope re-runs.
///
/// The text is held in RAM only: it is never written to disk, never logged, and never enters
/// ranking or query memory. The app should call `flash_text_input_clear` when leaving the text
/// scope and on every hide.
///
/// `source` is a `FlashTextSource` value:
/// - `FLASH_TEXT_SOURCE_SELECTION` (1): `text` must be non-empty valid UTF-8 of at most
///   `FLASH_TEXT_INPUT_MAX_BYTES` (1 MiB) bytes; the bytes are copied once.
/// - `FLASH_TEXT_SOURCE_CLIPBOARD_HISTORY` (2): `text` must be empty (`text_len == 0`); the core
///   loads the full text of its newest text clip from the store, waiting up to 5 s for a queued
///   write (`FLASH_STATUS_TIMEOUT` on timeout, `FLASH_STATUS_NOT_FOUND` when no text clip exists,
///   `FLASH_STATUS_INVALID_ARGUMENT` when that clip exceeds `FLASH_TEXT_INPUT_MAX_BYTES`). Because
///   this source may wait up to 5 s for the writer, apps should call it off the UI thread.
///
/// `flags` is a bitmask of `FLASH_TEXT_INPUT_FLAG_*` bits (`TURKISH`, `NOT_EDITABLE`); unknown
/// bits are `FLASH_STATUS_INVALID_ARGUMENT`. A NULL `core`, a NULL `text` with `text_len > 0`, a
/// core created without `FLASH_CONFIG_FLAG_SELECTED_TEXT`, an unknown `source`, invalid UTF-8, or
/// a length past the cap are `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started
/// it is `FLASH_STATUS_CANCELLED`. On failure the previously held input is unchanged. Thread-safe,
/// and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `text` must be NULL or readable for `text_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_text_input_set(
    core: *const FlashCore,
    text: *const u8,
    text_len: usize,
    source: u32,
    flags: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let source =
            TextSource::from_u32(source).ok_or(Error::InvalidArgument { what: "source" })?;
        // SAFETY: forwarded from the caller's contract.
        let text = unsafe { str_arg(text, text_len, "text") }?;
        core.text_input_set(text, source, flags)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Drops the held text input immediately and bumps its generation; with nothing held it succeeds
/// and changes nothing. Rows from earlier text-scope blocks then activate to
/// `FLASH_STATUS_NOT_FOUND`.
///
/// A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. Allocates nothing. Thread-safe, and allowed from inside the event
/// callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_text_input_clear(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.text_input_clear()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
