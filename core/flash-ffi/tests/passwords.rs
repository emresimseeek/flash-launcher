//! FFI contract tests and secret-canary privacy tests for 1Password and Bitwarden exports.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::undocumented_unsafe_blocks,
    reason = "FFI integration test exercises raw C exports and panics on setup failure"
)]
#![cfg_attr(
    not(unix),
    expect(
        dead_code,
        unused_imports,
        reason = "secret-canary integration helpers are exercised on unix only"
    )
)]

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_ffi::{
    FLASH_CONFIG_FLAG_BITWARDEN, FLASH_CONFIG_FLAG_ONEPASSWORD, FlashAction, FlashActionKind,
    FlashConfig, FlashCore, FlashError, FlashEventKind, FlashPick, FlashResultHeader, FlashScope,
    FlashSearchRequest, FlashSecretKind, FlashSecretOutcome, FlashSecretReady, FlashStatus,
    FlashStr, FlashVaultState, FlashVaultStatus, flash_activate, flash_core_flush, flash_core_free,
    flash_core_new, flash_error_free, flash_passwords_expire, flash_passwords_lock,
    flash_passwords_unlock, flash_results_free, flash_search, flash_secret_fetch,
    flash_setting_set, flash_string_free, flash_test_set_clock, flash_test_set_program,
};
use flash_testkit::Scratch;

const OP_PW_CANARY: &str = "CANARY-OP-PASSWORD-98765";
const OP_OTP_CANARY: &str = "CANARY-OP-TOTP-654321";
const BW_MASTER_CANARY: &str = "CANARY-BW-MASTER-445566";
const BW_SESSION_CANARY: &str = "CANARY-BW-SESSION-778899";
const BW_PW_CANARY: &str = "CANARY-BW-PASSWORD-112233";
const BW_OTP_CANARY: &str = "CANARY-BW-TOTP-998877";
const BW_LIST_PW_CANARY: &str = "CANARY-BW-UNREAD-PW-000111";
const BW_LIST_SEED_CANARY: &str = "CANARY-BW-UNREAD-SEED-222333";
const BW_LIST_NOTE_CANARY: &str = "CANARY-BW-UNREAD-NOTE-444555";
const BW_ITEM_UUID: &str = "11111111-2222-3333-4444-555555555555";
const ALL_CANARIES: &[&str] = &[
    OP_PW_CANARY,
    OP_OTP_CANARY,
    BW_MASTER_CANARY,
    BW_SESSION_CANARY,
    BW_PW_CANARY,
    BW_OTP_CANARY,
    BW_LIST_PW_CANARY,
    BW_LIST_SEED_CANARY,
    BW_LIST_NOTE_CANARY,
];

#[derive(Debug, Clone)]
enum BridgeEvent {
    Results {
        query_no: u64,
        block_no: u64,
        count: u32,
        first_kind: u16,
    },
    Stale,
    SecretReady {
        outcome: u32,
        run_id: u64,
        secret: String,
        message: String,
        kind: u32,
        clear_after_ms: u32,
    },
    VaultState {
        status: u32,
        run_id: u64,
        message: String,
        lock_after_ms: u64,
    },
}

struct EventCtx {
    tx: Mutex<Sender<BridgeEvent>>,
}

fn copy_str(s: FlashStr) -> String {
    if s.ptr.is_null() || s.len == 0 {
        return String::new();
    }
    // SAFETY: `s` is borrowed from the bridge for the duration of the callback.
    let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe extern "C" fn on_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `ctx` was leaked from an `Arc<EventCtx>` for the lifetime of the core.
    let ctx = unsafe { &*(ctx.cast::<EventCtx>()) };
    if kind == FlashEventKind::Results as u32 && !payload.is_null() {
        // SAFETY: `payload` is an owned `FlashResultHeader *`.
        let header = unsafe { *payload.cast::<FlashResultHeader>() };
        let first_kind = if header.item_count > 0 {
            // SAFETY: header followed by at least one FlashResultRecord.
            let rec = unsafe {
                payload
                    .cast::<u8>()
                    .add(std::mem::size_of::<FlashResultHeader>())
                    .cast::<flash_ffi::FlashResultRecord>()
                    .read_unaligned()
            };
            rec.kind
        } else {
            0
        };
        // SAFETY: freeing owned result block after reading its header.
        unsafe { flash_results_free(payload.cast_mut().cast::<FlashResultHeader>()) };
        let _ = ctx.tx.lock().unwrap().send(BridgeEvent::Results {
            query_no: header.query_no,
            block_no: header.block_no,
            count: header.item_count,
            first_kind,
        });
    } else if kind == FlashEventKind::ResultsStale as u32 {
        let _ = ctx.tx.lock().unwrap().send(BridgeEvent::Stale);
    } else if kind == FlashEventKind::SecretReady as u32 && !payload.is_null() {
        // SAFETY: `payload` is a valid borrowed `const FlashSecretReady *`.
        let raw = unsafe { *payload.cast::<FlashSecretReady>() };
        let _ = ctx.tx.lock().unwrap().send(BridgeEvent::SecretReady {
            outcome: raw.outcome,
            run_id: raw.run_id,
            secret: copy_str(raw.secret),
            message: copy_str(raw.message),
            kind: raw.kind,
            clear_after_ms: raw.clear_after_ms,
        });
    } else if kind == FlashEventKind::VaultState as u32 && !payload.is_null() {
        // SAFETY: `payload` is a valid borrowed `const FlashVaultState *`.
        let raw = unsafe { *payload.cast::<FlashVaultState>() };
        let _ = ctx.tx.lock().unwrap().send(BridgeEvent::VaultState {
            status: raw.status,
            run_id: raw.run_id,
            message: copy_str(raw.message),
            lock_after_ms: raw.lock_after_ms,
        });
    }
}

fn flash_str(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn free_err(err: *mut FlashError) {
    if !err.is_null() {
        // SAFETY: `err` came from a bridge export.
        unsafe { flash_error_free(err) };
    }
}

fn wait_for<F>(rx: &Receiver<BridgeEvent>, pred: F) -> BridgeEvent
where
    F: Fn(&BridgeEvent) -> bool,
{
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let rem = end.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for bridge event");
        let ev = rx.recv_timeout(rem).expect("timed out waiting for event");
        if pred(&ev) {
            return ev;
        }
    }
}

#[test]
fn null_sentinel_and_missing_bit_guards_on_password_exports() {
    let mut err: *mut FlashError = ptr::null_mut();
    let mut run_id: u64 = 0xAAAA_AAAA_AAAA_AAAA;

    // SAFETY: NULL core and out-sentinel are explicitly handled by the bridge.
    let s =
        unsafe { flash_secret_fetch(ptr::null(), flash_str("1"), &raw mut run_id, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert_eq!(run_id, 0);
    free_err(err);

    err = ptr::null_mut();
    run_id = 0xAAAA_AAAA_AAAA_AAAA;
    // SAFETY: NULL core and out-sentinel are explicitly handled by the bridge.
    let s = unsafe {
        flash_passwords_unlock(ptr::null(), flash_str("pw"), &raw mut run_id, &raw mut err)
    };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert_eq!(run_id, 0);
    free_err(err);

    err = ptr::null_mut();
    // SAFETY: NULL core is explicitly handled by the bridge.
    assert_eq!(
        unsafe { flash_passwords_lock(ptr::null(), &raw mut err) },
        FlashStatus::InvalidArgument
    );
    free_err(err);

    err = ptr::null_mut();
    // SAFETY: NULL core is explicitly handled by the bridge.
    assert_eq!(
        unsafe { flash_passwords_expire(ptr::null(), &raw mut err) },
        FlashStatus::InvalidArgument
    );
    free_err(err);

    // Core without bits refuses all four exports.
    let dir = Scratch::new("ffi_passwords", "no_bits");
    let dir_str = dir.path().to_string_lossy();
    let config = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap(),
        data_dir: flash_str(&dir_str),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: 0,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    err = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    assert_eq!(
        unsafe { flash_core_new(&raw const config, &raw mut core, &raw mut err) },
        FlashStatus::Ok
    );

    run_id = 0xAAAA_AAAA_AAAA_AAAA;
    // SAFETY: valid core handle.
    assert_eq!(
        unsafe { flash_secret_fetch(core, flash_str("1"), &raw mut run_id, &raw mut err) },
        FlashStatus::InvalidArgument
    );
    assert_eq!(run_id, 0);
    free_err(err);

    err = ptr::null_mut();
    run_id = 0xAAAA_AAAA_AAAA_AAAA;
    // SAFETY: valid core handle.
    assert_eq!(
        unsafe { flash_passwords_unlock(core, flash_str("pw"), &raw mut run_id, &raw mut err) },
        FlashStatus::InvalidArgument
    );
    assert_eq!(run_id, 0);
    free_err(err);

    err = ptr::null_mut();
    // SAFETY: valid core handle.
    assert_eq!(
        unsafe { flash_passwords_lock(core, &raw mut err) },
        FlashStatus::InvalidArgument
    );
    free_err(err);

    err = ptr::null_mut();
    // SAFETY: valid core handle.
    assert_eq!(
        unsafe { flash_passwords_expire(core, &raw mut err) },
        FlashStatus::InvalidArgument
    );
    free_err(err);

    // SAFETY: freeing core created above.
    unsafe { flash_core_free(core) };
}

#[cfg(unix)]
fn write_executable_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
fn write_canary_scripts(bin_dir: &Path) -> (PathBuf, PathBuf) {
    let op_script = format!(
        "#!/bin/sh\n\
case \"$1 $2\" in\n\
  \"account list\") printf '%s' '[{{\"account_uuid\":\"ACCT1\"}}]' ;;\n\
  \"item list\") printf '%s' '[{{\"id\":\"ITEM1\",\"title\":\"GitHub\",\"vault\":{{\"id\":\"V1\",\"name\":\"Personal\"}},\"category\":\"LOGIN\",\"additional_information\":\"alice@example.com\",\"favorite\":true}}]' ;;\n\
  \"read --no-newline\") printf '%s\\n' '{OP_PW_CANARY}' ;;\n\
  \"item get\") printf '%s\\n' '{OP_OTP_CANARY}' ;;\n\
  *) echo 'unexpected op args' >&2; exit 1 ;;\n\
esac\n"
    );
    let bw_script = format!(
        "#!/bin/sh\n\
case \"$1 $2\" in\n\
  \"status --nointeraction\") printf '%s' '{{\"status\":\"locked\"}}' ;;\n\
  \"unlock --passwordenv\")\n\
    if [ \"$BW_PASSWORD\" = \"{BW_MASTER_CANARY}\" ]; then\n\
      printf '%s\\n' '{BW_SESSION_CANARY}'\n\
    else\n\
      echo 'Invalid master password.' >&2; exit 1\n\
    fi ;;\n\
  \"sync --nointeraction\") printf 'Syncing complete.\\n' ;;\n\
  \"list items\")\n\
    if [ \"$BW_SESSION\" = \"{BW_SESSION_CANARY}\" ]; then\n\
      printf '%s' '[{{\"id\":\"{BW_ITEM_UUID}\",\"type\":1,\"name\":\"GitHub\",\"favorite\":false,\"reprompt\":0,\"notes\":\"{BW_LIST_NOTE_CANARY}\",\"login\":{{\"username\":\"bob\",\"password\":\"{BW_LIST_PW_CANARY}\",\"totp\":\"{BW_LIST_SEED_CANARY}\"}}}}]'\n\
    else\n\
      echo 'Vault is locked.' >&2; exit 1\n\
    fi ;;\n\
  \"get password\") printf '%s\\n' '{BW_PW_CANARY}' ;;\n\
  \"get totp\") printf '%s\\n' '{BW_OTP_CANARY}' ;;\n\
  \"lock --nointeraction\") printf 'Your vault is locked.\\n' ;;\n\
  *) echo 'unexpected bw args' >&2; exit 1 ;;\n\
esac\n"
    );
    (
        write_executable_script(bin_dir, "op", &op_script),
        write_executable_script(bin_dir, "bw", &bw_script),
    )
}

#[cfg(unix)]
fn start_canary_core(
    data_dir: &Path,
    op_path: &Path,
    bw_path: &Path,
) -> (*mut FlashCore, *mut c_void, Receiver<BridgeEvent>) {
    let (tx, rx) = mpsc::channel();
    let ctx = Arc::new(EventCtx { tx: Mutex::new(tx) });
    let ctx_ptr = Arc::into_raw(Arc::clone(&ctx)).cast_mut().cast::<c_void>();
    let data_str = data_dir.to_string_lossy();
    let config = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap(),
        data_dir: flash_str(&data_str),
        callback: Some(on_event),
        ctx: ctx_ptr,
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_ONEPASSWORD | FLASH_CONFIG_FLAG_BITWARDEN,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    assert_eq!(
        unsafe { flash_core_new(&raw const config, &raw mut core, &raw mut err) },
        FlashStatus::Ok
    );
    let op_str = op_path.to_string_lossy();
    let bw_str = bw_path.to_string_lossy();
    unsafe {
        assert_eq!(
            flash_test_set_clock(core, 1_700_000_000_000, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_test_set_program(
                core,
                flash_str("onepassword"),
                flash_str(&op_str),
                &raw mut err
            ),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_test_set_program(
                core,
                flash_str("bitwarden"),
                flash_str(&bw_str),
                &raw mut err
            ),
            FlashStatus::Ok
        );
        let set = |k: &str, v: &str| {
            let mut e: *mut FlashError = ptr::null_mut();
            assert_eq!(
                flash_setting_set(core, k.as_ptr(), k.len(), v.as_ptr(), v.len(), &raw mut e),
                FlashStatus::Ok
            );
        };
        set("core.developer_mode", "true");
        set("onepassword.enabled", "true");
        set("bitwarden.enabled", "true");
    }
    (core, ctx_ptr, rx)
}

#[cfg(unix)]
#[test]
fn no_secret_canary_reaches_disk_db_or_messages() {
    let dir = Scratch::new("ffi_passwords", "canary");
    let data_dir = dir.path().join("data");
    let bin_dir = dir.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let (op_path, bw_path) = write_canary_scripts(&bin_dir);
    let (core, ctx_ptr, rx) = start_canary_core(&data_dir, &op_path, &bw_path);
    let mut err: *mut FlashError = ptr::null_mut();

    let mut seen_secrets = Vec::new();
    let mut seen_messages = Vec::new();

    // 1Password: wait for PasswordItem row, copy password & OTP.
    let (op_q, op_block) = wait_for_password_item(core, &rx, FlashScope::OnePassword);
    for (pick, expected_secret, expected_kind) in [
        (
            FlashPick::Primary,
            OP_PW_CANARY,
            FlashSecretKind::Password as u32,
        ),
        (
            FlashPick::Alternate,
            OP_OTP_CANARY,
            FlashSecretKind::OneTimeCode as u32,
        ),
    ] {
        let (secret, message) = fetch_and_assert_secret(
            core,
            &rx,
            op_q,
            op_block,
            pick,
            expected_secret,
            expected_kind,
        );
        seen_secrets.push(secret);
        seen_messages.push(message);
    }

    // Bitwarden: wrong master password, then right master password, copy password & OTP, lock.
    exercise_bitwarden_unlock(core, &rx, &mut seen_messages);

    let (bw_q, bw_block) = wait_for_password_item(core, &rx, FlashScope::Bitwarden);
    for (pick, expected_secret, expected_kind) in [
        (
            FlashPick::Primary,
            BW_PW_CANARY,
            FlashSecretKind::Password as u32,
        ),
        (
            FlashPick::Alternate,
            BW_OTP_CANARY,
            FlashSecretKind::OneTimeCode as u32,
        ),
    ] {
        let (secret, message) = fetch_and_assert_secret(
            core,
            &rx,
            bw_q,
            bw_block,
            pick,
            expected_secret,
            expected_kind,
        );
        seen_secrets.push(secret);
        seen_messages.push(message);
    }

    // Lock, flush, and free.
    // SAFETY: valid core.
    unsafe {
        assert_eq!(flash_passwords_lock(core, &raw mut err), FlashStatus::Ok);
        assert_eq!(flash_core_flush(core, 5000, &raw mut err), FlashStatus::Ok);
        flash_core_free(core);
        drop(Arc::from_raw(ctx_ptr.cast::<EventCtx>()));
    }

    assert_eq!(seen_secrets.len(), 4);
    for msg in &seen_messages {
        for canary in ALL_CANARIES {
            assert!(!msg.contains(canary), "canary leaked in event message");
        }
    }
    // Scan every file under data_dir (config.toml, flash.db, -wal, -shm, logs).
    scan_dir_for_canaries(&data_dir, ALL_CANARIES);
}

#[cfg(unix)]
fn exercise_bitwarden_unlock(
    core: *mut FlashCore,
    rx: &Receiver<BridgeEvent>,
    seen_messages: &mut Vec<String>,
) {
    let mut err: *mut FlashError = ptr::null_mut();
    let mut run_id: u64 = 0;
    assert_eq!(
        unsafe {
            flash_passwords_unlock(core, flash_str("wrong-pw"), &raw mut run_id, &raw mut err)
        },
        FlashStatus::Ok
    );
    let BridgeEvent::VaultState {
        status, message, ..
    } = wait_for(
        rx,
        |e| matches!(e, BridgeEvent::VaultState { run_id: r, .. } if *r == run_id),
    )
    else {
        unreachable!()
    };
    assert_eq!(status, FlashVaultStatus::Locked as u32);
    seen_messages.push(message);

    assert_eq!(
        unsafe {
            flash_passwords_unlock(
                core,
                flash_str(BW_MASTER_CANARY),
                &raw mut run_id,
                &raw mut err,
            )
        },
        FlashStatus::Ok
    );
    let BridgeEvent::VaultState {
        status,
        message,
        lock_after_ms,
        ..
    } = wait_for(
        rx,
        |e| matches!(e, BridgeEvent::VaultState { run_id: r, .. } if *r == run_id),
    )
    else {
        unreachable!()
    };
    assert_eq!(status, FlashVaultStatus::Unlocked as u32);
    assert_eq!(lock_after_ms, 15 * 60_000);
    seen_messages.push(message);
}

#[cfg(unix)]
fn wait_for_password_item(
    core: *mut FlashCore,
    rx: &Receiver<BridgeEvent>,
    scope: FlashScope,
) -> (u64, u64) {
    let mut err: *mut FlashError = ptr::null_mut();
    let mut q_no: u64 = 0;
    let req = FlashSearchRequest {
        struct_size: u32::try_from(std::mem::size_of::<FlashSearchRequest>()).unwrap(),
        text: flash_str(""),
        scope: scope as u32,
        limit: 50,
        offset: 0,
        plugin: flash_str(""),
        clip_kinds: 0,
        reserved: 0,
        tag: flash_str(""),
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    loop {
        assert_eq!(
            unsafe { flash_search(core, &raw const req, &raw mut q_no, &raw mut err) },
            FlashStatus::Ok
        );
        let BridgeEvent::Results {
            block_no,
            count,
            first_kind,
            ..
        } = wait_for(
            rx,
            |e| matches!(e, BridgeEvent::Results { query_no, .. } if *query_no == q_no),
        )
        else {
            unreachable!()
        };
        if count == 1 && first_kind == flash_ffi::FlashRecordKind::PasswordItem as u16 {
            return (q_no, block_no);
        }
        let _ = wait_for(rx, |e| matches!(e, BridgeEvent::Stale));
    }
}

#[cfg(unix)]
fn fetch_and_assert_secret(
    core: *mut FlashCore,
    rx: &Receiver<BridgeEvent>,
    q_no: u64,
    block_no: u64,
    pick: FlashPick,
    expected_secret: &str,
    expected_kind: u32,
) -> (String, String) {
    let mut err: *mut FlashError = ptr::null_mut();
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    assert_eq!(
        unsafe {
            flash_activate(
                core,
                q_no,
                block_no,
                0,
                pick as u32,
                &raw mut action,
                &raw mut err,
            )
        },
        FlashStatus::Ok
    );
    assert_eq!(action.kind, FlashActionKind::CopySecret as u32);
    let arg = copy_str(action.arg);
    unsafe { flash_string_free(action.arg) };

    let mut run_id: u64 = 0;
    assert_eq!(
        unsafe { flash_secret_fetch(core, flash_str(&arg), &raw mut run_id, &raw mut err) },
        FlashStatus::Ok
    );
    let BridgeEvent::SecretReady {
        outcome,
        secret,
        message,
        kind,
        clear_after_ms,
        ..
    } = wait_for(
        rx,
        |e| matches!(e, BridgeEvent::SecretReady { run_id: r, .. } if *r == run_id),
    )
    else {
        unreachable!()
    };
    assert_eq!(outcome, FlashSecretOutcome::Copied as u32);
    assert_eq!(kind, expected_kind);
    assert_eq!(secret, expected_secret);
    assert_eq!(clear_after_ms, 90_000);
    (secret, message)
}

#[cfg(unix)]
fn scan_dir_for_canaries(dir: &Path, canaries: &[&str]) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            scan_dir_for_canaries(&path, canaries);
        } else {
            let bytes = fs::read(&path).unwrap();
            for canary in canaries {
                assert!(
                    !bytes.windows(canary.len()).any(|w| w == canary.as_bytes()),
                    "canary leaked into {}",
                    path.display()
                );
            }
        }
    }
}
