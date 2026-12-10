//! Account sync C exports (`flash_sync_*`).

use flash_core::{Error, SyncConflictAction, SyncRequestKind};

use crate::boundary::boundary;
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus};

/// Writes one `FlashSyncRecord` in a `FLASH_LIST_KIND_SYNC` block to `*out_list`; free with
/// `flash_list_free`. Lock-free and safe on the UI thread. Returns `FLASH_STATUS_NOT_FOUND` when
/// the core was created without `FLASH_CONFIG_FLAG_SYNC` or host services.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_sync_get(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let snap = c.sync_snapshot()?;
            flash_core::sync_engine::list_block::sync_block(&snap)
        })
    }
}

/// Writes `FlashSyncConflictRecord`s in a `FLASH_LIST_KIND_SYNC_CONFLICTS` block to `*out_list`;
/// free with `flash_list_free`. Lock-free and safe on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_sync_conflicts(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list`, and `out_err` per contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let list = c.sync_conflicts()?;
            flash_core::sync_engine::list_block::sync_conflicts_block(&list)
        })
    }
}

/// Queues a sync request (`FlashSyncRequest`: `SHOWN`, `NOW`, `CONFLICTS`, `ERASE`). Non-blocking
/// and safe on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_sync_request(
    core: *const FlashCore,
    request: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        let req =
            SyncRequestKind::from_u32(request).ok_or(Error::InvalidArgument { what: "request" })?;
        // SAFETY: caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.sync_request(req)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Queues restoring or deleting one conflict copy (`FlashSyncConflictAction`: `RESTORE`, `DELETE`).
/// Non-blocking and safe on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_sync_resolve_conflict(
    core: *const FlashCore,
    conflict_id: i64,
    action: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        let act = SyncConflictAction::from_u32(action)
            .ok_or(Error::InvalidArgument { what: "action" })?;
        // SAFETY: caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.sync_resolve_conflict(conflict_id, act)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}
