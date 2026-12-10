//! Strings and actions the core hands to the app.

use crate::boundary::boundary_void;
use crate::types::{FlashAction, FlashActionKind, FlashStr};

/// The empty `{NULL, 0}` string shared across all out resets and empty owned strings.
pub(crate) const EMPTY_STR: FlashStr = FlashStr {
    ptr: std::ptr::null(),
    len: 0,
};

/// The empty action written to `*out_action` before a call and on failure.
pub(crate) const NO_ACTION: FlashAction = FlashAction {
    kind: FlashActionKind::None as u32,
    arg: EMPTY_STR,
};

/// Borrows `text` as a `FlashStr` for the caller's lifetime (never freed by the app).
pub(crate) fn borrowed_str(text: &str) -> FlashStr {
    FlashStr {
        ptr: text.as_ptr(),
        len: text.len(),
    }
}

/// Converts a core action into an app-owned `FlashAction` whose `arg` is freed with
/// `flash_string_free`.
pub(crate) fn owned_action(action: flash_core::Action) -> FlashAction {
    FlashAction {
        kind: action.kind() as u32,
        arg: into_owned_str(action.into_arg()),
    }
}

/// Moves `text` into an allocation `flash_string_free` releases; empty text is `{NULL, 0}`.
pub(crate) fn into_owned_str(text: String) -> FlashStr {
    if text.is_empty() {
        return EMPTY_STR;
    }
    // A boxed slice has exactly `len` bytes, so the free side can rebuild it from the pair alone.
    let bytes: Box<[u8]> = text.into_bytes().into_boxed_slice();
    let len = bytes.len();
    FlashStr {
        ptr: Box::into_raw(bytes).cast::<u8>().cast_const(),
        len,
    }
}

/// Frees a string the core gave the app: the `arg` of a `FlashAction` from `flash_activate`, or
/// the value from `flash_setting_get`.
///
/// `{NULL, len}` and `{ptr, 0}` are no-ops. Each string must be freed exactly once, and only
/// strings documented as app-owned may be passed. Thread-safe.
///
/// # Safety
/// `s` must be `{NULL, _}`, `{_, 0}` or an app-owned string from this library not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_string_free(s: FlashStr) {
    if s.ptr.is_null() || s.len == 0 {
        return;
    }
    boundary_void("flash_string_free", || {
        let slice = std::ptr::slice_from_raw_parts_mut(s.ptr.cast_mut(), s.len);
        // SAFETY: per the contract this is the exact boxed slice `into_owned_str` leaked, freed once.
        drop(unsafe { Box::from_raw(slice) });
    });
}
