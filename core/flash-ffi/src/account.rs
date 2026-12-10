//! Account C exports (`flash_account_*`) and the `FlashHostServices` adapter.

use std::ffi::c_void;
use std::sync::Arc;

use flash_core::{
    Error, HostServices, HostStatus, SECRET_VALUE_BYTES, SecretBytes, SecretReadResult,
};

use crate::boundary::boundary;
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FLASH_HOST_SERVICES_V1_SIZE, FlashCore, FlashError, FlashHostServices, FlashListHeader,
    FlashStatus,
};

/// Maximum proxy text bytes read from the host `proxy_read` callback (8 KiB).
const PROXY_READ_CAP: usize = 8 * 1024;

type RawSecretRead = unsafe extern "C" fn(
    *mut c_void,
    *const u8,
    usize,
    *mut u8,
    usize,
    *mut usize,
    *mut i32,
) -> u32;
type RawSecretWrite =
    unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize, *mut i32) -> u32;
type RawSecretDelete = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut i32) -> u32;
type RawProxyRead = unsafe extern "C" fn(*mut c_void, *mut u8, usize, *mut usize, *mut i32) -> u32;

/// Adapts a caller-supplied `FlashHostServices` table into `flash_core::HostServices`.
pub(crate) struct FfiHostServices {
    ctx: *mut c_void,
    secret_read: RawSecretRead,
    secret_write: RawSecretWrite,
    secret_delete: RawSecretDelete,
    proxy_read: RawProxyRead,
}

// SAFETY: The `FlashHostServices` C ABI contract guarantees `ctx` and all four callbacks are
// thread-safe and remain valid until `flash_core_free` returns.
unsafe impl Send for FfiHostServices {}
// SAFETY: As above.
unsafe impl Sync for FfiHostServices {}

/// Reads and validates a `FlashHostServices` table from `ptr` during `flash_core_new`.
///
/// # Safety
/// If `ptr` is non-NULL, it must point to at least `ptr->struct_size` readable bytes.
pub(crate) unsafe fn read_host_services(
    ptr: *const FlashHostServices,
) -> Result<Option<Arc<dyn HostServices>>, Error> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: non-NULL; reading the leading `struct_size` field unaligned is valid for any table version.
    let struct_size = unsafe { std::ptr::addr_of!((*ptr).struct_size).read_unaligned() } as usize;
    if struct_size < FLASH_HOST_SERVICES_V1_SIZE {
        return Err(Error::InvalidArgument {
            what: "config.host_services.struct_size",
        });
    }
    // SAFETY: `struct_size` covers the full V1 prefix.
    let raw = unsafe { ptr.read_unaligned() };
    let (Some(secret_read), Some(secret_write), Some(secret_delete), Some(proxy_read)) = (
        raw.secret_read,
        raw.secret_write,
        raw.secret_delete,
        raw.proxy_read,
    ) else {
        return Err(Error::InvalidArgument {
            what: "config.host_services callback",
        });
    };
    Ok(Some(Arc::new(FfiHostServices {
        ctx: raw.ctx,
        secret_read,
        secret_write,
        secret_delete,
        proxy_read,
    })))
}

impl HostServices for FfiHostServices {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        // Backed by volatile-zeroed SecretBytes so error, truncation, and scratch bytes are
        // always wiped before deallocation.
        let mut buf = SecretBytes::zeroed(SECRET_VALUE_BYTES);
        let mut out_len: usize = 0;
        let mut os_status: i32 = 0;
        // SAFETY: `self.ctx` and `self.secret_read` are valid per the FlashHostServices contract;
        // `key`, `buf`, `out_len`, and `os_status` are valid for the duration of this call.
        let status = unsafe {
            let slice = buf.as_mut_slice();
            (self.secret_read)(
                self.ctx,
                key.as_ptr(),
                key.len(),
                slice.as_mut_ptr(),
                slice.len(),
                &raw mut out_len,
                &raw mut os_status,
            )
        };
        match HostStatus::from_u32(status) {
            HostStatus::Ok => {
                if out_len > buf.len() {
                    return SecretReadResult::TooLarge(os_status);
                }
                buf.truncate_wipe(out_len);
                SecretReadResult::Found(buf.as_bytes().to_vec())
            }
            HostStatus::NotFound => SecretReadResult::NotFound,
            HostStatus::Denied => SecretReadResult::Denied(os_status),
            HostStatus::TooLarge => SecretReadResult::TooLarge(os_status),
            HostStatus::Failed => SecretReadResult::Failed(os_status),
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        let mut os_status: i32 = 0;
        // SAFETY: `self.ctx` and `self.secret_write` are valid per contract; buffers are readable.
        let status = unsafe {
            (self.secret_write)(
                self.ctx,
                key.as_ptr(),
                key.len(),
                value.as_ptr(),
                value.len(),
                &raw mut os_status,
            )
        };
        match HostStatus::from_u32(status) {
            HostStatus::Ok => Ok(()),
            other => Err((other, os_status)),
        }
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        let mut os_status: i32 = 0;
        // SAFETY: `self.ctx` and `self.secret_delete` are valid per contract.
        let status =
            unsafe { (self.secret_delete)(self.ctx, key.as_ptr(), key.len(), &raw mut os_status) };
        match HostStatus::from_u32(status) {
            HostStatus::Ok | HostStatus::NotFound => Ok(()),
            other => Err((other, os_status)),
        }
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        let mut buf = vec![0u8; PROXY_READ_CAP];
        let mut out_len: usize = 0;
        let mut os_status: i32 = 0;
        // SAFETY: `self.ctx` and `self.proxy_read` are valid per contract; `buf` is writable.
        let status = unsafe {
            (self.proxy_read)(
                self.ctx,
                buf.as_mut_ptr(),
                buf.len(),
                &raw mut out_len,
                &raw mut os_status,
            )
        };
        match HostStatus::from_u32(status) {
            HostStatus::Ok => {
                if out_len > buf.len() {
                    return Err((HostStatus::TooLarge, os_status));
                }
                buf.truncate(out_len);
                String::from_utf8(buf).map_err(|_| (HostStatus::Failed, os_status))
            }
            other => Err((other, os_status)),
        }
    }
}

/// Writes one `FlashAccountRecord` in a `FLASH_LIST_KIND_ACCOUNT` block to `*out_list`; free with
/// `flash_list_free`. Lock-free and safe on the UI thread. Returns `FLASH_STATUS_NOT_FOUND` when
/// the core was created without host services.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_account_get(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let snap = c.account_snapshot()?;
            flash_core::lists::account_block(&snap)
        })
    }
}

/// Queues a device-code sign-in and returns immediately. Progress arrives via
/// `FLASH_EVENT_KIND_ACCOUNT_CHANGED`. Returns `FLASH_STATUS_NOT_FOUND` when no host services or
/// account server are configured. Safe on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_account_sign_in(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.account_sign_in()
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Cancels an in-progress sign-in or signs out. No-op (`FLASH_STATUS_OK`) when already signed
/// out. Non-blocking and safe on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_account_sign_out(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.account_sign_out()
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Requests an account refresh now (rate-limited inside the core). No-op (`FLASH_STATUS_OK`) when
/// signed out. Non-blocking and safe on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_account_refresh(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.account_refresh()
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}
