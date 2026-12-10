//! C ABI integration tests for retired Bridge v1 lookup exports (`flash_lookup_answer`,
//! `flash_lookup_clear`).

use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_LOOKUPS, FlashConfig, FlashCore, FlashError, FlashLookupAnswer,
    FlashLookupKind, FlashLookupStatus, FlashScope, FlashSearchRequest, FlashStatus, FlashStr,
    flash_core_free, flash_core_new, flash_error_free, flash_lookup_answer, flash_lookup_clear,
    flash_search,
};

fn fstr(s: &str) -> FlashStr {
    FlashStr {
        ptr: if s.is_empty() {
            ptr::null()
        } else {
            s.as_ptr()
        },
        len: s.len(),
    }
}

fn size_u32<T>() -> u32 {
    u32::try_from(std::mem::size_of::<T>()).unwrap_or(0)
}

fn ok_answer(kind: FlashLookupKind, source: &str, result: &str) -> FlashLookupAnswer {
    FlashLookupAnswer {
        struct_size: size_u32::<FlashLookupAnswer>(),
        kind: kind as u32,
        status: FlashLookupStatus::Ok as u32,
        reserved: 0,
        source: fstr(source),
        result: fstr(result),
        term: fstr(if kind == FlashLookupKind::Define {
            source
        } else {
            ""
        }),
        from_name: fstr(if kind == FlashLookupKind::Translate {
            "English"
        } else {
            ""
        }),
        to_name: fstr(if kind == FlashLookupKind::Translate {
            "Turkish"
        } else {
            ""
        }),
    }
}

fn new_core(dir: &std::path::Path, flags: u64) -> *mut FlashCore {
    let path_str = dir.to_str().unwrap_or("");
    let cfg = FlashConfig {
        struct_size: size_u32::<FlashConfig>(),
        data_dir: fstr(path_str),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags,
        box_helper: fstr(""),
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

fn assert_invalid_answer(core: *const FlashCore, ans: *const FlashLookupAnswer) {
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: caller passes NULL or valid pointers for ABI validation tests.
    let status = unsafe { flash_lookup_answer(core, ans, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: freeing error allocated by `flash_lookup_answer`.
    unsafe { flash_error_free(err) };
}

#[test]
fn lookup_answer_and_clear_validate_arguments_and_noop_safely() {
    let dir = flash_testkit::Scratch::new("ffi-lookups", "validate");
    let core = new_core(dir.path(), FLASH_CONFIG_FLAG_LOOKUPS);
    let mut err: *mut FlashError = ptr::null_mut();

    let mut ans = ok_answer(FlashLookupKind::Translate, "hello", "merhaba");
    assert_invalid_answer(ptr::null(), &raw const ans);
    assert_invalid_answer(core, ptr::null());

    ans.struct_size = 95;
    assert_invalid_answer(core, &raw const ans);
    ans.struct_size = 96;

    ans.reserved = 1;
    assert_invalid_answer(core, &raw const ans);
    ans.reserved = 0;

    // SAFETY: valid core and answer.
    let ok = unsafe { flash_lookup_answer(core, &raw const ans, &raw mut err) };
    assert_eq!(ok, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: valid core.
    let cleared = unsafe { flash_lookup_clear(core, &raw mut err) };
    assert_eq!(cleared, FlashStatus::Ok);
    assert!(err.is_null());

    // SAFETY: testing NULL core contract.
    let bad_clear = unsafe { flash_lookup_clear(ptr::null(), &raw mut err) };
    assert_eq!(bad_clear, FlashStatus::InvalidArgument);
    // SAFETY: error pointer returned by call above.
    unsafe { flash_error_free(err) };

    // SAFETY: live core.
    unsafe { flash_core_free(core) };
}

#[test]
fn retired_lookup_scopes_are_rejected() {
    let dir = flash_testkit::Scratch::new("ffi-lookups", "retired-scopes");
    let core = new_core(dir.path(), FLASH_CONFIG_FLAG_LOOKUPS);
    for scope in [FlashScope::Translate, FlashScope::Define] {
        let req = FlashSearchRequest {
            struct_size: size_u32::<FlashSearchRequest>(),
            scope: scope as u32,
            text: fstr("hello"),
            limit: 10,
            offset: 0,
            plugin: fstr(""),
            clip_kinds: 0,
            reserved: 0,
            tag: FlashStr {
                ptr: ptr::null(),
                len: 0,
            },
            filter: FlashStr {
                ptr: ptr::null(),
                len: 0,
            },
            cursor: FlashStr {
                ptr: ptr::null(),
                len: 0,
            },
        };
        let mut query_no = 0_u64;
        let mut err: *mut FlashError = ptr::null_mut();
        // SAFETY: valid search request.
        let status = unsafe { flash_search(core, &raw const req, &raw mut query_no, &raw mut err) };
        assert_eq!(status, FlashStatus::InvalidArgument);
        // SAFETY: error pointer from call above.
        unsafe { flash_error_free(err) };
    }
    // SAFETY: live core.
    unsafe { flash_core_free(core) };
}
