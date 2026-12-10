//! Account and host-services scenario ops for the Rust scenario player.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use flash_ffi::{
    FLASH_ACCOUNT_FLAG_DELETION_PENDING, FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER,
    FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN, FLASH_ACCOUNT_FLAG_RECOVERY_DUE,
    FLASH_ACCOUNT_FLAG_RECOVERY_WAITING, FLASH_ACCOUNT_FLAG_SERVER, FLASH_ACCOUNT_FLAG_STALE,
    FLASH_ACCOUNT_FLAG_TWO_FACTOR, FLASH_HOST_FAILED, FLASH_HOST_NOT_FOUND, FLASH_HOST_OK,
    FLASH_HOST_TOO_LARGE, FlashAccountReason, FlashAccountRecord, FlashAccountState,
    FlashHostServices, FlashListHeader, FlashListKind,
};

use super::super::bridge::{self, LISTS};
use super::super::format::{Expect, Step};
use super::checks::{check_status, eq, ok};
use super::{Out, Player};

#[derive(Default)]
pub(super) struct FakeHostServices {
    pub(super) secrets: Mutex<HashMap<String, Vec<u8>>>,
    pub(super) calls: AtomicU32,
}

impl FakeHostServices {
    pub(super) fn table(self: &std::sync::Arc<Self>) -> FlashHostServices {
        FlashHostServices {
            struct_size: u32::try_from(std::mem::size_of::<FlashHostServices>()).unwrap_or(0),
            ctx: std::sync::Arc::as_ptr(self).cast_mut().cast::<c_void>(),
            secret_read: Some(cb_secret_read),
            secret_write: Some(cb_secret_write),
            secret_delete: Some(cb_secret_delete),
            proxy_read: Some(cb_proxy_read),
        }
    }
}

unsafe extern "C" fn cb_secret_read(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    buf: *mut u8,
    buf_cap: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: `ctx` is an `Arc<FakeHostServices>` owned by `Player` for longer than the core.
    let state = unsafe { &*(ctx.cast::<FakeHostServices>()) };
    state.calls.fetch_add(1, Ordering::Relaxed);
    // SAFETY: valid out pointer.
    unsafe { *out_os_status = 0 };
    // SAFETY: valid key slice from core.
    let Ok(k) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return FLASH_HOST_FAILED;
    };
    let Ok(map) = state.secrets.lock() else {
        return FLASH_HOST_FAILED;
    };
    let Some(val) = map.get(k) else {
        return FLASH_HOST_NOT_FOUND;
    };
    if val.len() > buf_cap {
        return FLASH_HOST_TOO_LARGE;
    }
    // SAFETY: `val.len() <= buf_cap` and `buf`/`out_len` are writable.
    unsafe {
        ptr::copy_nonoverlapping(val.as_ptr(), buf, val.len());
        *out_len = val.len();
    }
    FLASH_HOST_OK
}

unsafe extern "C" fn cb_secret_write(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: `ctx` is an `Arc<FakeHostServices>` owned by `Player`.
    let state = unsafe { &*(ctx.cast::<FakeHostServices>()) };
    state.calls.fetch_add(1, Ordering::Relaxed);
    // SAFETY: valid out pointer.
    unsafe { *out_os_status = 0 };
    // SAFETY: valid key slice.
    let Ok(k) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return FLASH_HOST_FAILED;
    };
    // SAFETY: valid value slice.
    let v = unsafe { std::slice::from_raw_parts(value, value_len) }.to_vec();
    let Ok(mut map) = state.secrets.lock() else {
        return FLASH_HOST_FAILED;
    };
    map.insert(k.to_owned(), v);
    FLASH_HOST_OK
}

unsafe extern "C" fn cb_secret_delete(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: `ctx` is an `Arc<FakeHostServices>` owned by `Player`.
    let state = unsafe { &*(ctx.cast::<FakeHostServices>()) };
    state.calls.fetch_add(1, Ordering::Relaxed);
    // SAFETY: valid out pointer.
    unsafe { *out_os_status = 0 };
    // SAFETY: valid key slice.
    let Ok(k) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return FLASH_HOST_FAILED;
    };
    let Ok(mut map) = state.secrets.lock() else {
        return FLASH_HOST_FAILED;
    };
    map.remove(k);
    FLASH_HOST_OK
}

unsafe extern "C" fn cb_proxy_read(
    ctx: *mut c_void,
    _buf: *mut u8,
    _buf_cap: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: `ctx` is an `Arc<FakeHostServices>` owned by `Player`.
    let state = unsafe { &*(ctx.cast::<FakeHostServices>()) };
    state.calls.fetch_add(1, Ordering::Relaxed);
    // SAFETY: valid out pointers.
    unsafe {
        *out_os_status = 0;
        *out_len = 0;
    }
    FLASH_HOST_OK
}

fn state_name(v: u32) -> &'static str {
    match v {
        x if x == FlashAccountState::SignedOut as u32 => "signed_out",
        x if x == FlashAccountState::Starting as u32 => "starting",
        x if x == FlashAccountState::AwaitingApproval as u32 => "awaiting_approval",
        x if x == FlashAccountState::SignedIn as u32 => "signed_in",
        x if x == FlashAccountState::SigningOut as u32 => "signing_out",
        _ => "unknown",
    }
}

fn reason_name(v: u32) -> &'static str {
    match v {
        x if x == FlashAccountReason::None as u32 => "none",
        x if x == FlashAccountReason::Offline as u32 => "offline",
        x if x == FlashAccountReason::Proxy as u32 => "proxy",
        x if x == FlashAccountReason::Server as u32 => "server",
        x if x == FlashAccountReason::RateLimited as u32 => "rate_limited",
        x if x == FlashAccountReason::Declined as u32 => "declined",
        x if x == FlashAccountReason::CodeExpired as u32 => "code_expired",
        x if x == FlashAccountReason::SessionEnded as u32 => "session_ended",
        x if x == FlashAccountReason::SecretStore as u32 => "secret_store",
        _ => "unknown",
    }
}

fn flag_names(bits: u32) -> Vec<String> {
    let table = [
        (FLASH_ACCOUNT_FLAG_SERVER, "server"),
        (FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER, "development_server"),
        (FLASH_ACCOUNT_FLAG_STALE, "stale"),
        (FLASH_ACCOUNT_FLAG_TWO_FACTOR, "two_factor"),
        (FLASH_ACCOUNT_FLAG_DELETION_PENDING, "deletion_pending"),
        (FLASH_ACCOUNT_FLAG_RECOVERY_WAITING, "recovery_waiting"),
        (FLASH_ACCOUNT_FLAG_RECOVERY_DUE, "recovery_due"),
        (FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN, "email_change_open"),
    ];
    table
        .into_iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, name)| name.to_owned())
        .collect()
}

impl Player<'_> {
    pub(super) fn op_host_secret_put(
        &mut self,
        step: &Step,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let key = String::from_utf8(self.field(&step.key, "key", rep)?)
            .map_err(|e| format!("host_secret_put key utf8: {e}"))?;
        let val = self.field(&step.value, "value", rep)?;
        if let Ok(mut map) = self.host_services[label].secrets.lock() {
            map.insert(key, val);
        }
        Ok(())
    }

    pub(super) fn op_account_get(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let core = self.core(label)?;
        let (c, list) = bridge::account_get(core)?;
        check_status(step, &c)?;
        if !ok(&c) {
            return Ok(());
        }
        // SAFETY: `list` is an owned block returned by `flash_account_get`.
        let (hdr, rec) = unsafe {
            let h = *list;
            let r = list
                .cast::<u8>()
                .add(size_of::<FlashListHeader>())
                .cast::<FlashAccountRecord>()
                .read_unaligned();
            flash_ffi::flash_list_free(list);
            LISTS.fetch_sub(1, Ordering::Relaxed);
            (h, r)
        };
        eq(
            "account list_kind",
            &hdr.list_kind,
            &(FlashListKind::Account as u32),
        )?;
        eq("account item_count", &hdr.item_count, &1)?;
        if let Some(want) = &e.account_state {
            eq("account_state", state_name(rec.state), want.as_str())?;
        }
        if let Some(want) = &e.account_reason {
            eq("account_reason", reason_name(rec.reason), want.as_str())?;
        }
        if let Some(want) = &e.account_flags {
            eq("account_flags", &flag_names(rec.flags), want)?;
        }
        if let Some(missing) = &e.missing {
            for p in missing {
                let path = self.path(p)?;
                if path.exists() {
                    return Err(format!("expected {} to be missing", path.display()));
                }
            }
        }
        Ok(())
    }

    pub(super) fn op_account_sign_in(&mut self, step: &Step, label: usize) -> Out {
        let core = self.core(label)?;
        let (c, ()) = bridge::account_sign_in(core)?;
        check_status(step, &c)
    }

    pub(super) fn op_account_sign_out(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let core = self.core(label)?;
        let before = self.host_services[label].calls.load(Ordering::Relaxed);
        let (c, ()) = bridge::account_sign_out(core)?;
        check_status(step, &c)?;
        if let Some(want) = e.host_calls {
            let after = self.host_services[label].calls.load(Ordering::Relaxed);
            eq("host_calls", &after.saturating_sub(before), &want)?;
        }
        Ok(())
    }
}
