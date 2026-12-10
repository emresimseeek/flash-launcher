//! Currency rates status and `CoinGecko` API key storage across the C bridge.

use flash_core::Error;
use flash_core::rates::RatesKeyError;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::types::{
    FLASH_RATES_STATUS_V1_SIZE, FlashCore, FlashError, FlashRatesStatus, FlashStatus,
};

/// Reads the currency rates status (loading the disk cache once if not yet loaded).
///
/// Blocking (may read `<data>/rates/cache.json` once); never call on the UI thread. A NULL `core`
/// or `out`, or `out->struct_size < FLASH_RATES_STATUS_V1_SIZE`, is `FLASH_STATUS_INVALID_ARGUMENT`.
/// Without `FLASH_CONFIG_FLAG_RATES`, answers `FLASH_STATUS_OK` with `flags = 0` and `fiat_date = 0`.
/// Once `flash_core_free` has started, returns `FLASH_STATUS_CANCELLED`.
///
/// # Safety
/// `core` must be NULL or a live handle; `out` must be NULL or point to at least `out->struct_size`
/// writable bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_rates_status(
    core: *const FlashCore,
    out: *mut FlashRatesStatus,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out.is_null() {
            // SAFETY: non-NULL; read leading struct_size to see if V1 fields are writable.
            let size = unsafe { std::ptr::addr_of!((*out).struct_size).read_unaligned() };
            if size >= FLASH_RATES_STATUS_V1_SIZE {
                // SAFETY: struct_size covers the V1 fields.
                unsafe {
                    std::ptr::addr_of_mut!((*out).flags).write_unaligned(0);
                    std::ptr::addr_of_mut!((*out).fiat_date).write_unaligned(0);
                }
            }
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out.is_null() {
            return Err(Error::InvalidArgument { what: "out" });
        }
        // SAFETY: non-NULL; leading u32 is readable for any struct version.
        let struct_size = unsafe { std::ptr::addr_of!((*out).struct_size).read_unaligned() };
        if struct_size < FLASH_RATES_STATUS_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "out.struct_size",
            });
        }
        let status = core.rates_status()?;
        // SAFETY: struct_size covers the V1 fields.
        unsafe {
            std::ptr::addr_of_mut!((*out).flags).write_unaligned(status.flags);
            std::ptr::addr_of_mut!((*out).fiat_date).write_unaligned(status.fiat_date);
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Stores or deletes (`key_len == 0`) the user's optional `CoinGecko` Demo API key in the OS
/// keychain.
///
/// Blocking (calls the host keychain callback on the calling thread); never call on the UI thread.
/// Key text must be 1 to 128 printable ASCII bytes without spaces; invalid text is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Without `FLASH_CONFIG_FLAG_RATES` or host services, returns
/// `FLASH_STATUS_NOT_FOUND`. A NULL `out_os_status` is `FLASH_STATUS_INVALID_ARGUMENT`. Keychain
/// denial returns `FLASH_STATUS_PERMISSION_DENIED` and keychain failure returns
/// `FLASH_STATUS_IO`, writing the OS status code to `*out_os_status`. Once `flash_core_free` has
/// started, returns `FLASH_STATUS_CANCELLED`.
///
/// # Safety
/// `core` must be NULL or a live handle; `key` must be NULL (only when `key_len == 0`) or readable
/// for `key_len` bytes during this call; `out_os_status` must be NULL or valid for writing an
/// `int32_t` (NULL returns `FLASH_STATUS_INVALID_ARGUMENT`); `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_rates_key_set(
    core: *const FlashCore,
    key: *const u8,
    key_len: usize,
    out_os_status: *mut i32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    if !out_os_status.is_null() {
        // SAFETY: non-NULL, and caller guarantees valid writable storage.
        unsafe { out_os_status.write(0) };
    }
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_os_status.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_os_status",
            });
        }
        let key_opt = if key_len == 0 {
            None
        } else {
            // SAFETY: caller guarantees `key` is readable for `key_len` bytes.
            Some(unsafe { str_arg(key, key_len, "key") }?)
        };
        match core.rates_key_set(key_opt) {
            Ok(()) => Ok(()),
            Err(RatesKeyError::Invalid(_)) => Err(Error::InvalidArgument { what: "key" }),
            Err(RatesKeyError::NotFound) => Err(Error::NotFound { what: "rates" }),
            Err(RatesKeyError::Cancelled) => Err(Error::ShuttingDown),
            Err(RatesKeyError::PermissionDenied(os)) => {
                // SAFETY: checked non-NULL above; caller guarantees valid writable storage.
                unsafe { out_os_status.write(os) };
                Err(Error::PermissionDenied {
                    context: "accessing keychain",
                })
            }
            Err(RatesKeyError::Io(os)) => {
                // SAFETY: checked non-NULL above; caller guarantees valid writable storage.
                unsafe { out_os_status.write(os) };
                Err(Error::Io {
                    context: "accessing keychain",
                    source: std::io::Error::other("keychain failed"),
                })
            }
        }
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
