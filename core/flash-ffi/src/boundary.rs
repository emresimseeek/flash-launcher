//! The one place where Rust results and panics turn into C statuses.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use flash_core::Error;

use crate::error::new_error;
use crate::types::{FlashError, FlashStatus};

thread_local! {
    // The panic payload has no location; the hook stores it here for the boundary on the same thread.
    static LAST_PANIC_LOCATION: RefCell<Option<String>> = const { RefCell::new(None) };
}

static HOOK: Once = Once::new();

fn remember_panic_location(info: &std::panic::PanicHookInfo<'_>) {
    let Some(location) = info.location() else {
        return;
    };
    let text = format!(
        "{}:{}:{}",
        location.file(),
        location.line(),
        location.column()
    );
    // try_ variants: a panic inside a panic hook would abort the host app.
    let _ = LAST_PANIC_LOCATION.try_with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            *slot = Some(text);
        }
    });
}

fn install_panic_hook() {
    HOOK.call_once(|| {
        #[cfg(any(test, debug_assertions))]
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            remember_panic_location(info);
            // Forward to the default stderr hook only in debug/test builds; production stderr
            // must not receive panic payloads that may carry sliced queries, clips, or secrets.
            #[cfg(any(test, debug_assertions))]
            previous(info);
        }));
    });
}

/// Returns the recorded `file:line:col` location of the last panic on this thread, if any.
fn take_panic_location() -> Option<String> {
    LAST_PANIC_LOCATION
        .try_with(|slot| slot.try_borrow_mut().ok().and_then(|mut slot| slot.take()))
        .ok()
        .flatten()
}

/// Formats caller-visible `FlashError.details` (in memory only; never written to logs).
fn panic_error_details(payload: &(dyn std::any::Any + Send), location: Option<&str>) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic payload".to_owned());
    match location {
        Some(loc) => format!("{message} at {loc}"),
        None => message,
    }
}

/// Runs an export body: maps `Err` and panics to a status plus an error object in `*out_err`.
///
/// # Safety
/// `out_err` must be NULL or valid for writing one pointer.
pub(crate) unsafe fn boundary(
    out_err: *mut *mut FlashError,
    body: impl FnOnce() -> Result<(), Error>,
) -> FlashStatus {
    install_panic_hook();
    let outcome = match catch_unwind(AssertUnwindSafe(body)) {
        Ok(result) => result,
        Err(payload) => {
            let location = take_panic_location();
            let loc = location.as_deref().unwrap_or("unknown");
            // Log only `file:line:col`, never the panic payload string which may carry user text.
            tracing::error!(target: "flash::core", location = %loc, "panic caught at the bridge");
            let details = panic_error_details(payload.as_ref(), location.as_deref());
            Err(Error::Internal { message: details })
        }
    };
    let (status, error) = match outcome {
        Ok(()) => (FlashStatus::Ok, std::ptr::null_mut()),
        Err(err) => (FlashStatus::from(err.kind()), new_error(&err)),
    };
    if out_err.is_null() {
        if !error.is_null() {
            // SAFETY: `error` came from `new_error` just above and was handed to nobody.
            unsafe { crate::error::free_error(error) };
        }
    } else {
        // SAFETY: the caller guarantees a non-NULL `out_err` is valid for writes.
        unsafe { out_err.write(error) };
    }
    status
}

/// Runs an out-writing export: resets outs before the body and again on any failure, so a failed
/// call never leaves the app's old bytes.
///
/// # Safety
/// `out_err` must be NULL or valid for writing one pointer.
pub(crate) unsafe fn boundary_with_reset(
    out_err: *mut *mut FlashError,
    reset: impl Fn(),
    body: impl FnOnce() -> Result<(), Error>,
) -> FlashStatus {
    reset();
    // SAFETY: forwarded from the caller.
    let status = unsafe { boundary(out_err, body) };
    if status != FlashStatus::Ok {
        reset();
    }
    status
}

/// Runs a free-style export that has no way to report errors: panics are logged and swallowed.
pub(crate) fn boundary_void(what: &'static str, body: impl FnOnce()) {
    install_panic_hook();
    if catch_unwind(AssertUnwindSafe(body)).is_err() {
        let location = take_panic_location();
        let loc = location.as_deref().unwrap_or("unknown");
        // Log only `file:line:col`, never the panic payload string.
        tracing::error!(target: "flash::core", what, location = %loc, "panic caught in a free function");
    }
}

/// Refuses a length past `max` before any slice is formed.
pub(crate) fn check_len(len: usize, max: usize, what: &'static str) -> Result<(), Error> {
    if len > max {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}

/// Decodes an inbound `ptr + len` byte argument.
///
/// NULL with length 0 is empty; NULL with a length is `InvalidArgument`.
///
/// # Safety
/// A non-NULL `ptr` must be valid for reading `len` bytes for the returned lifetime.
pub(crate) unsafe fn bytes_arg<'a>(
    ptr: *const u8,
    len: usize,
    what: &'static str,
) -> Result<&'a [u8], Error> {
    if ptr.is_null() {
        return if len == 0 {
            Ok(&[])
        } else {
            Err(Error::InvalidArgument { what })
        };
    }
    // SAFETY: non-NULL here, and the caller guarantees `len` readable bytes.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Decodes an inbound `ptr + len` UTF-8 argument.
///
/// NULL with length 0 is the empty string; NULL with a length is `InvalidArgument`.
///
/// # Safety
/// A non-NULL `ptr` must be valid for reading `len` bytes for the returned lifetime.
pub(crate) unsafe fn str_arg<'a>(
    ptr: *const u8,
    len: usize,
    what: &'static str,
) -> Result<&'a str, Error> {
    // SAFETY: forwarded from the caller.
    let bytes = unsafe { bytes_arg(ptr, len, what) }?;
    std::str::from_utf8(bytes).map_err(|_| Error::InvalidArgument { what })
}

/// Decodes an inbound `FlashStr` UTF-8 argument.
///
/// # Safety
/// If `s.ptr` is non-NULL, it must be valid for reading `s.len` bytes for the returned lifetime.
pub(crate) unsafe fn flash_str_arg<'a>(
    s: crate::types::FlashStr,
    what: &'static str,
) -> Result<&'a str, Error> {
    // SAFETY: forwarded from the caller.
    unsafe { str_arg(s.ptr, s.len, what) }
}
