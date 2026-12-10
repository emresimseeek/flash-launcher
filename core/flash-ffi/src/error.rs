//! Error objects handed to the app.

use flash_core::Error;

use crate::boundary::boundary_void;
use crate::string::borrowed_str;
use crate::types::{FlashError, FlashStatus};

// `public` comes first so a pointer to the box is also a valid `FlashError *`.
#[repr(C)]
struct ErrorBox {
    public: FlashError,
    message: Box<str>,
    details: Box<str>,
}

pub(crate) fn new_error(err: &Error) -> *mut FlashError {
    let message: Box<str> = err.to_string().into_boxed_str();
    let details: Box<str> = err.details().into_boxed_str();
    let public = FlashError {
        kind: FlashStatus::from(err.kind()) as u32,
        message: borrowed_str(&message),
        details: borrowed_str(&details),
    };
    // Moving a Box<str> keeps its heap buffer in place, so the FlashStr pointers stay valid.
    Box::into_raw(Box::new(ErrorBox {
        public,
        message,
        details,
    }))
    .cast::<FlashError>()
}

/// # Safety
/// `err` must come from `new_error` and not have been freed.
pub(crate) unsafe fn free_error(err: *mut FlashError) {
    // SAFETY: per the contract `err` is the `public` field at offset 0 of a boxed `ErrorBox`.
    drop(unsafe { Box::from_raw(err.cast::<ErrorBox>()) });
}

/// Frees an error object returned through any `out_err`. NULL is a no-op. Each error object must
/// be freed exactly once. Thread-safe: any thread may free an error object, including one created
/// on another thread.
///
/// # Safety
/// `err` must be NULL or an error object from this library that has not been freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_error_free(err: *mut FlashError) {
    if err.is_null() {
        return;
    }
    boundary_void("flash_error_free", || {
        // SAFETY: non-NULL and, per this function's contract, an unfreed object from `new_error`.
        unsafe { free_error(err) };
    });
}
