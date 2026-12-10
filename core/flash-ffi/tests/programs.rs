//! FFI tests for `flash_apple_shortcuts_refresh`, `flash_program_run`, `flash_program_cancel`,
//! and `flash_test_set_apple_shortcuts_fake`.
#![expect(clippy::unwrap_used, reason = "tests panic on setup failure")]
#![cfg_attr(
    not(target_os = "macos"),
    expect(
        dead_code,
        unused_imports,
        reason = "macOS-only program integration helpers are exercised on macOS"
    )
)]

use std::ffi::c_void;
use std::ptr;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_ffi::{
    FLASH_CONFIG_FLAG_APPLE_SHORTCUTS, FLASH_CONFIG_FLAG_PACKAGES, FLASH_CONFIG_FLAG_SHELL,
    FLASH_CONFIG_FLAG_TERMINALS, FLASH_PLUGIN_APPLE_SHORTCUTS, FlashAction, FlashActionKind,
    FlashConfig, FlashCore, FlashError, FlashEventKind, FlashProgramDone, FlashProgramOutcome,
    FlashScope, FlashStatus, FlashStr, flash_apple_shortcuts_refresh, flash_core_free,
    flash_core_new, flash_error_free, flash_program_cancel, flash_program_run, flash_scope_shown,
    flash_shell_history_clear, flash_string_free, flash_terminal_open_action,
    flash_test_set_apple_shortcuts_fake, flash_test_set_packages_fake, flash_test_set_shell_fake,
};
use flash_testkit::Scratch;

const UUID_1: &str = "11111111-1111-1111-1111-111111111111";
const UUID_2: &str = "22222222-2222-2222-2222-222222222222";

#[derive(Debug, Clone)]
struct OwnedProgramDone {
    struct_size: u32,
    run_id: u64,
    plugin: u32,
    outcome: u32,
    exit_code: i32,
}

#[derive(Debug, Clone)]
enum BridgeEvent {
    Stale,
    ProgramDone(OwnedProgramDone),
}

struct EventCtx {
    tx: Mutex<Sender<BridgeEvent>>,
}

unsafe extern "C" fn on_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `ctx` was leaked from an `Arc<EventCtx>` for the lifetime of the core.
    let ctx = unsafe { &*(ctx.cast::<EventCtx>()) };
    if kind == FlashEventKind::ResultsStale as u32 {
        let _ = ctx.tx.lock().unwrap().send(BridgeEvent::Stale);
    } else if kind == FlashEventKind::ProgramDone as u32 && !payload.is_null() {
        // SAFETY: `payload` is a valid `const FlashProgramDone *` for the duration of the callback.
        let done = unsafe { *payload.cast::<FlashProgramDone>() };
        let _ = ctx
            .tx
            .lock()
            .unwrap()
            .send(BridgeEvent::ProgramDone(OwnedProgramDone {
                struct_size: done.struct_size,
                run_id: done.run_id,
                plugin: done.plugin,
                outcome: done.outcome,
                exit_code: done.exit_code,
            }));
    }
}

fn free_err(err: *mut FlashError) {
    if !err.is_null() {
        // SAFETY: `err` came from a bridge export.
        unsafe { flash_error_free(err) };
    }
}

#[test]
fn null_and_sentinel_guards_on_program_exports() {
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: NULL core is explicitly handled by the bridge.
    let s = unsafe { flash_apple_shortcuts_refresh(ptr::null(), &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    free_err(err);

    err = ptr::null_mut();
    let mut run_id: u64 = 0xAAAA_AAAA_AAAA_AAAA;
    // SAFETY: NULL core with valid out pointer.
    let s =
        unsafe { flash_program_run(ptr::null(), b"k".as_ptr(), 1, &raw mut run_id, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert_eq!(run_id, 0, "out_run_id must be reset to 0 on failure");
    free_err(err);

    err = ptr::null_mut();
    // SAFETY: NULL core is explicitly handled by the bridge.
    let s = unsafe { flash_program_cancel(ptr::null(), b"k".as_ptr(), 1, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    free_err(err);

    err = ptr::null_mut();
    // SAFETY: NULL core is explicitly handled by the bridge.
    let s =
        unsafe { flash_test_set_apple_shortcuts_fake(ptr::null(), b"x".as_ptr(), 1, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    free_err(err);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_shortcuts_refresh_run_cancel_and_fake_hook() {
    let dir = Scratch::new("ffi_programs", "mac_run");
    let dir_str = dir.path().to_string_lossy().into_owned();
    let (tx, rx) = mpsc::channel();
    let ctx = Arc::new(EventCtx { tx: Mutex::new(tx) });
    let ctx_ptr = Arc::into_raw(Arc::clone(&ctx)).cast_mut().cast::<c_void>();

    let cfg = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap(),
        data_dir: FlashStr {
            ptr: dir_str.as_ptr(),
            len: dir_str.len(),
        },
        callback: Some(on_event),
        ctx: ctx_ptr,
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_APPLE_SHORTCUTS,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };

    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `cfg`, `core`, `err` are valid pointers for this call.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!core.is_null());

    let fixture = format!("Fixture One ({UUID_1})\nFixture Two ({UUID_2})\n");
    // SAFETY: `core` is live; `fixture` is readable for `fixture.len()` bytes.
    let status = unsafe {
        flash_test_set_apple_shortcuts_fake(core, fixture.as_ptr(), fixture.len(), &raw mut err)
    };
    assert_eq!(status, FlashStatus::Ok);

    // SAFETY: `core` is live.
    let status = unsafe { flash_apple_shortcuts_refresh(core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // Wait for ResultsStale from the published list.
    let stale = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(matches!(stale, BridgeEvent::Stale));

    // Hook must be refused after a list refresh has started.
    // SAFETY: `core` is live; `fixture` is readable for `fixture.len()` bytes.
    let status = unsafe {
        flash_test_set_apple_shortcuts_fake(core, fixture.as_ptr(), fixture.len(), &raw mut err)
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    free_err(err);
    err = ptr::null_mut();

    // Run first shortcut -> Exited(0).
    let key1 = format!("apple_shortcuts:{UUID_1}");
    let mut run_id1: u64 = 0xAAAA_AAAA_AAAA_AAAA;
    // SAFETY: `core` is live; `key1` and out pointers are valid for this call.
    let status = unsafe {
        flash_program_run(
            core,
            key1.as_ptr(),
            key1.len(),
            &raw mut run_id1,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(run_id1 > 0);
    let BridgeEvent::ProgramDone(done1) = rx.recv_timeout(Duration::from_secs(3)).unwrap() else {
        panic!("expected ProgramDone for first shortcut");
    };
    assert_eq!(done1.struct_size, 40);
    assert_eq!(done1.run_id, run_id1);
    assert_eq!(done1.plugin, u32::from(FLASH_PLUGIN_APPLE_SHORTCUTS));
    assert_eq!(done1.outcome, FlashProgramOutcome::Exited as u32);
    assert_eq!(done1.exit_code, 0);

    // Run second shortcut -> Exited(1).
    let key2 = format!("apple_shortcuts:{UUID_2}");
    let mut run_id2: u64 = 0;
    // SAFETY: `core` is live; `key2` and out pointers are valid for this call.
    let status = unsafe {
        flash_program_run(
            core,
            key2.as_ptr(),
            key2.len(),
            &raw mut run_id2,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    let BridgeEvent::ProgramDone(done2) = rx.recv_timeout(Duration::from_secs(3)).unwrap() else {
        panic!("expected ProgramDone for second shortcut");
    };
    assert_eq!(done2.run_id, run_id2);
    assert_eq!(done2.outcome, FlashProgramOutcome::Exited as u32);
    assert_eq!(done2.exit_code, 1);

    // Cancel on idle valid key returns Ok.
    // SAFETY: `core` is live; `key1` and `err` are valid for this call.
    let status = unsafe { flash_program_cancel(core, key1.as_ptr(), key1.len(), &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // Unknown key returns NotFound and resets out_run_id to 0.
    let mut bad_id: u64 = 0xAAAA_AAAA_AAAA_AAAA;
    let bad_key = b"quicklinks:1";
    // SAFETY: `core` is live; `bad_key` and out pointers are valid for this call.
    let status = unsafe {
        flash_program_run(
            core,
            bad_key.as_ptr(),
            bad_key.len(),
            &raw mut bad_id,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::NotFound);
    assert_eq!(bad_id, 0);
    free_err(err);

    // SAFETY: `core` is freed once; no callbacks fire after return.
    unsafe { flash_core_free(core) };
    // SAFETY: balance `Arc::into_raw` now that the core is freed.
    drop(unsafe { Arc::from_raw(ctx_ptr.cast::<EventCtx>()) });
}

#[test]
fn scope_shown_shell_history_clear_and_terminal_open_action() {
    let dir = Scratch::new("programs", "ffi-int2");
    let data_str = dir.path().to_str().unwrap();
    let cfg = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap(),
        data_dir: FlashStr {
            ptr: data_str.as_ptr(),
            len: data_str.len(),
        },
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_SHELL | FLASH_CONFIG_FLAG_TERMINALS | FLASH_CONFIG_FLAG_PACKAGES,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid locals.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // Scope transitions: Output, Packages, Root succeed; invalid scope fails.
    // SAFETY: `core` is live.
    unsafe {
        assert_eq!(
            flash_scope_shown(core, FlashScope::Output as u32, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_scope_shown(core, FlashScope::Packages as u32, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_scope_shown(core, FlashScope::Root as u32, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_scope_shown(core, 999, &raw mut err),
            FlashStatus::InvalidArgument
        );
        free_err(err);
        err = ptr::null_mut();
    }

    // Shell history clear and fake hooks succeed.
    let fake_shell = b"line one\n";
    let fake_pkgs = br#"{"formulae":"ripgrep\n"}"#;
    // SAFETY: `core` is live, byte buffers are valid for the call.
    unsafe {
        assert_eq!(
            flash_shell_history_clear(core, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_test_set_shell_fake(core, fake_shell.as_ptr(), fake_shell.len(), 0, &raw mut err),
            FlashStatus::Ok
        );
        assert_eq!(
            flash_test_set_packages_fake(core, fake_pkgs.as_ptr(), fake_pkgs.len(), &raw mut err),
            FlashStatus::Ok
        );
    }

    // Terminal open action returns OpenTerminal for `/tmp` on macOS (built-in Terminal.app fallback).
    #[cfg(target_os = "macos")]
    {
        let folder = b"/tmp";
        let mut action = FlashAction {
            kind: 0,
            arg: FlashStr {
                ptr: ptr::null(),
                len: 0,
            },
        };
        // SAFETY: `core` is live, `folder` and `action` are valid.
        unsafe {
            assert_eq!(
                flash_terminal_open_action(
                    core,
                    FlashStr {
                        ptr: folder.as_ptr(),
                        len: folder.len(),
                    },
                    &raw mut action,
                    &raw mut err
                ),
                FlashStatus::Ok
            );
            assert_eq!(action.kind, FlashActionKind::OpenTerminal as u32);
            assert!(action.arg.len > 0);
            flash_string_free(action.arg);
        }
    }
    // SAFETY: `core` is live.
    unsafe {
        flash_core_free(core);
    }
}
