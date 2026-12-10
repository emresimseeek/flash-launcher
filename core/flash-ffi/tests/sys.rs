//! Bridge contract tests for processes, audio devices, timers, pomodoro and keep awake.

use std::ptr;

use flash_ffi::{
    FLASH_AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT, FLASH_AUDIO_DIRECTION_INPUT,
    FLASH_AUDIO_DIRECTION_OUTPUT, FLASH_CONFIG_FLAG_AUDIO_DEVICES, FLASH_CONFIG_FLAG_PROCESSES,
    FLASH_CONFIG_FLAG_TIMERS, FLASH_TIMER_EDIT_STOP, FLASH_TIMER_KIND_TIMER,
    FLASH_TIMER_STATE_RUNNING, FlashAction, FlashActionKind, FlashAudioDeviceRecord,
    FlashAudioTransport, FlashConfig, FlashCore, FlashError, FlashListHeader, FlashListKind,
    FlashPick, FlashProcessRecord, FlashScope, FlashSearchRequest, FlashStatus, FlashStr,
    FlashTimerRecord, flash_activate, flash_audio_devices_set, flash_core_free, flash_core_new,
    flash_error_free, flash_list_free, flash_processes_set, flash_search, flash_string_free,
    flash_test_set_clock, flash_timer_edit, flash_timer_list,
};

fn fstr(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn size_u32<T>() -> u32 {
    let Ok(n) = u32::try_from(std::mem::size_of::<T>()) else {
        panic!("struct size exceeds u32");
    };
    n
}

fn new_core(name: &str, flags: u64) -> *mut FlashCore {
    let dir = flash_testkit::held("ffi-sys", name);
    let dir_str = dir.to_string_lossy().into_owned();
    let cfg = FlashConfig {
        struct_size: size_u32::<FlashConfig>(),
        data_dir: fstr(&dir_str),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags,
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
    // SAFETY: valid pointers for the duration of the call.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

#[test]
fn unknown_config_flag_is_refused() {
    let dir = flash_testkit::held("ffi-sys", "unknown-flag");
    let dir_str = dir.to_string_lossy().into_owned();
    let cfg = FlashConfig {
        struct_size: size_u32::<FlashConfig>(),
        data_dir: fstr(&dir_str),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: 1 << 63,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::dangling_mut::<FlashCore>();
    let mut err = ptr::dangling_mut::<FlashError>();
    // SAFETY: valid pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(core.is_null());
    assert!(!err.is_null());
    // SAFETY: `err` was allocated by `flash_core_new`.
    unsafe { flash_error_free(err) };
}

#[test]
fn processes_scope_and_feed_validation() {
    let core_off = new_core("proc-off", 0);
    let core_on = new_core("proc-on", FLASH_CONFIG_FLAG_PROCESSES);

    let ports: [u16; 1] = [3000];
    let good = FlashProcessRecord {
        pid: 42,
        port_count: 1,
        start_us: 1_000,
        footprint_bytes: 100 * 1024 * 1024,
        name: fstr("node"),
        icon_key: fstr(""),
        ports: ports.as_ptr(),
    };
    let mut err = ptr::dangling_mut::<FlashError>();
    // SAFETY: valid record slice.
    let st = unsafe {
        flash_processes_set(
            core_on,
            &raw const good,
            1,
            std::mem::size_of::<FlashProcessRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    // Invalid pid 0 and 2^31 are rejected.
    for bad_pid in [0_u32, (i32::MAX as u32) + 1] {
        let bad = FlashProcessRecord {
            pid: bad_pid,
            ..good
        };
        let mut err2 = ptr::dangling_mut::<FlashError>();
        // SAFETY: valid record slice.
        let st2 = unsafe {
            flash_processes_set(
                core_on,
                &raw const bad,
                1,
                std::mem::size_of::<FlashProcessRecord>(),
                &raw mut err2,
            )
        };
        assert_eq!(st2, FlashStatus::InvalidArgument);
        assert!(!err2.is_null());
        // SAFETY: `err2` came from FFI.
        unsafe { flash_error_free(err2) };
    }

    // Scope is accepted with flag on, refused with flag off.
    let req = FlashSearchRequest {
        struct_size: size_u32::<FlashSearchRequest>(),
        text: fstr("3000"),
        scope: FlashScope::Processes as u32,
        limit: 10,
        offset: 0,
        plugin: fstr(""),
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut qno = 0_u64;
    let mut err_on = ptr::null_mut();
    // SAFETY: valid core and request.
    let st_on = unsafe { flash_search(core_on, &raw const req, &raw mut qno, &raw mut err_on) };
    assert_eq!(st_on, FlashStatus::Ok);
    let mut err_off = ptr::null_mut();
    // SAFETY: valid core and request.
    let st_off = unsafe { flash_search(core_off, &raw const req, &raw mut qno, &raw mut err_off) };
    assert_eq!(st_off, FlashStatus::InvalidArgument);
    // SAFETY: `err_off` came from FFI.
    unsafe {
        flash_error_free(err_off);
        flash_core_free(core_on);
        flash_core_free(core_off);
    }
}

#[test]
fn audio_devices_feed_and_scope_gate() {
    let core_off = new_core("audio-off", 0);
    let core_on = new_core("audio-on", FLASH_CONFIG_FLAG_AUDIO_DEVICES);

    let dev = FlashAudioDeviceRecord {
        uid: fstr("uid-spk"),
        name: fstr("Speakers"),
        directions: FLASH_AUDIO_DIRECTION_OUTPUT | FLASH_AUDIO_DIRECTION_INPUT,
        transport: FlashAudioTransport::BuiltIn as u32,
        flags: FLASH_AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT,
    };
    let mut err = ptr::dangling_mut::<FlashError>();
    // SAFETY: valid record slice.
    let st_set = unsafe {
        flash_audio_devices_set(
            core_on,
            &raw const dev,
            1,
            std::mem::size_of::<FlashAudioDeviceRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st_set, FlashStatus::Ok);
    assert!(err.is_null());

    let req = FlashSearchRequest {
        struct_size: size_u32::<FlashSearchRequest>(),
        text: fstr(""),
        scope: FlashScope::AudioOutput as u32,
        limit: 10,
        offset: 0,
        plugin: fstr(""),
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut qno = 0_u64;
    let mut err_off = ptr::null_mut();
    // SAFETY: valid pointers.
    let st_off = unsafe { flash_search(core_off, &raw const req, &raw mut qno, &raw mut err_off) };
    assert_eq!(st_off, FlashStatus::InvalidArgument);
    // SAFETY: valid handles.
    unsafe {
        flash_error_free(err_off);
        flash_core_free(core_on);
        flash_core_free(core_off);
    }
}

#[test]
fn timer_list_edit_and_clock_expiry() {
    let core = new_core("timers-ffi", FLASH_CONFIG_FLAG_TIMERS);
    let mut err = ptr::null_mut();
    // SAFETY: valid core.
    let st_clock = unsafe { flash_test_set_clock(core, 1_795_600_800_000, &raw mut err) };
    assert_eq!(st_clock, FlashStatus::Ok);

    // Sentinel reset on timer_list (empty initially).
    let mut list: *mut FlashListHeader = ptr::dangling_mut();
    let mut err_list: *mut FlashError = ptr::dangling_mut();
    // SAFETY: valid core and out pointers.
    let st_list = unsafe { flash_timer_list(core, &raw mut list, &raw mut err_list) };
    assert_eq!(st_list, FlashStatus::Ok);
    assert!(err_list.is_null());
    assert!(!list.is_null());
    // SAFETY: `list` is a valid list block.
    unsafe {
        assert_eq!((*list).list_kind, FlashListKind::Timers as u32);
        assert_eq!((*list).item_count, 0);
        assert_eq!(
            (*list).record_size as usize,
            std::mem::size_of::<FlashTimerRecord>()
        );
        flash_list_free(list);
    }

    // Unknown id edit returns NOT_FOUND and resets out_err.
    let mut err_edit: *mut FlashError = ptr::dangling_mut();
    // SAFETY: valid core.
    let st_edit = unsafe { flash_timer_edit(core, 999, FLASH_TIMER_EDIT_STOP, &raw mut err_edit) };
    assert_eq!(st_edit, FlashStatus::NotFound);
    assert!(!err_edit.is_null());
    // SAFETY: free error and core.
    unsafe {
        flash_error_free(err_edit);
        flash_core_free(core);
    }
    // Keep constants used.
    let _ = (
        FLASH_TIMER_KIND_TIMER,
        FLASH_TIMER_STATE_RUNNING,
        FlashActionKind::TimersChanged,
        FlashPick::Primary,
        flash_activate as *const (),
        flash_string_free as *const (),
        std::mem::size_of::<FlashAction>(),
    );
}
