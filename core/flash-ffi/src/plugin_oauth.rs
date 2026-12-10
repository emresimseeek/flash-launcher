//! C exports for plugin OAuth sign-in, sign-out, and grant state snapshots.

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus};

/// Reads the current OAuth grant state for `plugin` as a `FLASH_LIST_KIND_PLUGIN_OAUTH` list
/// block containing one `FlashOAuthGrantRecord` (freed with `flash_list_free`).
///
/// Lock-free and safe on the UI thread. Returns `FLASH_STATUS_NOT_FOUND` when
/// `FLASH_CONFIG_FLAG_PLUGIN_OAUTH` is unset, `plugin` is not installed, or `plugin` does not
/// declare an `oauth` block.
///
/// # Safety
///
/// `core`, `out_list`, and `out_err` must be valid pointers (or NULL). `plugin` must be readable
/// for `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_oauth_get(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for `core`, `plugin`, `out_list`, and `out_err`.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let id = str_arg(plugin, plugin_len, "plugin")?;
            let progress = c.plugin_oauth_get(id)?;
            flash_core::lists_plugin::encode_plugin_oauth(&progress)
        })
    }
}

/// Queues an OAuth sign-in for `plugin` and returns immediately without blocking on network,
/// socket bind, or keychain calls.
///
/// Returns `FLASH_STATUS_NOT_FOUND` when `FLASH_CONFIG_FLAG_PLUGIN_OAUTH` is unset, host services
/// were not provided, or `plugin` is not installed or declares no `oauth` block. Idempotent while
/// an authorization is running or when already signed in.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin` must be readable for
/// `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_oauth_sign_in(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for `core`, `plugin`, and `out_err`.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let id = str_arg(plugin, plugin_len, "plugin")?;
            c.plugin_oauth_sign_in(id)
        })
    }
}

/// Cancels an in-flight OAuth sign-in or revokes and removes the stored grant for `plugin`.
/// Non-blocking; returns `FLASH_STATUS_OK` when already signed out.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin` must be readable for
/// `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_oauth_sign_out(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for `core`, `plugin`, and `out_err`.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let id = str_arg(plugin, plugin_len, "plugin")?;
            c.plugin_oauth_sign_out(id)
        })
    }
}
