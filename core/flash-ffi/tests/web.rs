//! FFI contract, buffer-sentinel, and round-trip tests for web panel APIs and quicklink `opens_in`.

use crate::common;

use std::ptr;

use common::{fs, temp_dir};
use flash_ffi::{
    FLASH_CONFIG_FLAG_WEB_PANEL, FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH,
    FLASH_QUICKLINK_OPENS_IN_FLASH, FLASH_WEB_CHECK_FLAG_NOT_SECURE, FLASH_WEB_STATE_CAN_GO_BACK,
    FLASH_WEB_STATE_LOADING, FLASH_WEB_VISIT_FLAG_TITLE_ONLY, FlashConfig, FlashCore, FlashError,
    FlashListHeader, FlashQuicklinkInput, FlashQuicklinkRecordV2, FlashRowActionKind,
    FlashRowActionRecordV2, FlashStatus, FlashStr, FlashWebCheck, FlashWebTarget, FlashWebVisit,
    flash_core_flush, flash_core_free, flash_core_new, flash_error_free, flash_list_free,
    flash_quicklink_list, flash_quicklink_put, flash_web_actions, flash_web_check,
    flash_web_history_clear, flash_web_history_delete, flash_web_visit,
};

struct Handle(*mut FlashCore);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: live core created by this test.
            unsafe { flash_core_free(self.0) };
        }
    }
}

fn zeroed_check() -> FlashWebCheck {
    FlashWebCheck {
        struct_size: 0,
        target: 0,
        flags: 0,
        host_offset: 0,
        host_len: 0,
        keep_ms: 0,
    }
}

fn start_core(name: &str) -> Handle {
    let dir = temp_dir(name);
    let dir_s = dir.to_str().unwrap_or_else(|| panic!("utf8 temp dir"));
    let cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>())
            .unwrap_or_else(|e| panic!("config size fits u32: {e}")),
        data_dir: fs(dir_s),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_WEB_PANEL,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: `cfg`, `core`, and `err` are valid stack pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    Handle(core)
}

#[repr(C, align(4))]
struct CheckWithSentinel {
    check: FlashWebCheck,
    sentinel: [u8; 8],
}

#[test]
fn web_check_and_buffer_sentinel() {
    let core = start_core("web_check_sentinel");
    let mut err: *mut FlashError = ptr::null_mut();
    let check_size =
        u32::try_from(size_of::<FlashWebCheck>()).unwrap_or_else(|e| panic!("size: {e}"));

    let mut buf = CheckWithSentinel {
        check: zeroed_check(),
        sentinel: [0xA5; 8],
    };
    let url = "https://docs.example.com/a";
    // SAFETY: `buf.check` is 4-byte aligned and 24 bytes; trailing `sentinel` must stay intact.
    let status = unsafe {
        flash_web_check(
            core.0,
            url.as_ptr(),
            url.len(),
            &raw mut buf.check,
            check_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(buf.sentinel, [0xA5; 8]);
    assert_eq!(buf.check.struct_size, 24);
    assert_eq!(buf.check.target, FlashWebTarget::Panel as u32);
    assert_eq!(buf.check.flags, 0);
    assert_eq!(
        &url[buf.check.host_offset as usize..(buf.check.host_offset + buf.check.host_len) as usize],
        "docs.example.com"
    );
    assert_eq!(buf.check.keep_ms, 120_000);

    let local = "http://localhost:8080/";
    let mut out = zeroed_check();
    // SAFETY: valid core, UTF-8 slice, and output struct.
    let status = unsafe {
        flash_web_check(
            core.0,
            local.as_ptr(),
            local.len(),
            &raw mut out,
            check_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(out.target, FlashWebTarget::Panel as u32);
    assert_eq!(
        out.flags & FLASH_WEB_CHECK_FLAG_NOT_SECURE,
        FLASH_WEB_CHECK_FLAG_NOT_SECURE
    );

    let mail = "mailto:test@example.com";
    // SAFETY: valid core, UTF-8 slice, and output struct.
    let status = unsafe {
        flash_web_check(
            core.0,
            mail.as_ptr(),
            mail.len(),
            &raw mut out,
            check_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(out.target, FlashWebTarget::Os as u32);

    let bad_utf8: &[u8] = &[0xFF, 0xFE];
    // SAFETY: valid core, raw bytes, and output struct; invalid UTF-8 answers Refused.
    let status = unsafe {
        flash_web_check(
            core.0,
            bad_utf8.as_ptr(),
            bad_utf8.len(),
            &raw mut out,
            check_size,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(out.target, FlashWebTarget::Refused as u32);

    // SAFETY: testing undersized `out_size` rejection.
    let status = unsafe {
        flash_web_check(
            core.0,
            url.as_ptr(),
            url.len(),
            &raw mut out,
            16,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    if !err.is_null() {
        // SAFETY: error allocated by `flash_web_check`.
        unsafe { flash_error_free(err) };
    }
}

#[test]
fn web_actions_and_visit_clear() {
    let core = start_core("web_actions_visit");
    let mut err: *mut FlashError = ptr::null_mut();

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid core and out-pointer.
    let status = unsafe {
        flash_web_actions(
            core.0,
            FLASH_WEB_STATE_CAN_GO_BACK | FLASH_WEB_STATE_LOADING,
            &raw mut list,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(!list.is_null());
    // SAFETY: `list` is a non-null `FlashRowActionRecordV2` block returned by `flash_web_actions`.
    let actions = unsafe {
        let hdr = &*list;
        std::slice::from_raw_parts(
            list.add(1).cast::<FlashRowActionRecordV2>(),
            hdr.item_count as usize,
        )
    };
    assert!(
        actions
            .iter()
            .any(|a| a.v1.kind == FlashRowActionKind::WebBack as u32)
    );
    assert!(
        !actions
            .iter()
            .any(|a| a.v1.kind == FlashRowActionKind::WebForward as u32)
    );
    // SAFETY: list returned by `flash_web_actions`.
    unsafe { flash_list_free(list) };

    let visit_size =
        u32::try_from(size_of::<FlashWebVisit>()).unwrap_or_else(|e| panic!("size: {e}"));
    let visit = FlashWebVisit {
        struct_size: visit_size,
        flags: 0,
        url: fs("https://example.com/page"),
        title: fs("Example"),
    };
    // SAFETY: valid core and `FlashWebVisit`.
    let status = unsafe { flash_web_visit(core.0, &raw const visit, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    let title_update = FlashWebVisit {
        struct_size: visit_size,
        flags: FLASH_WEB_VISIT_FLAG_TITLE_ONLY,
        url: visit.url,
        title: fs("Example Updated"),
    };
    // SAFETY: valid core and `FlashWebVisit`.
    let status = unsafe { flash_web_visit(core.0, &raw const title_update, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // SAFETY: valid core.
    let status = unsafe { flash_core_flush(core.0, 5_000, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // SAFETY: deleting unknown id returns NotFound.
    let status = unsafe { flash_web_history_delete(core.0, 999_999, &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    if !err.is_null() {
        // SAFETY: error allocated by `flash_web_history_delete`.
        unsafe { flash_error_free(err) };
        err = ptr::null_mut();
    }

    let mut removed: u64 = 0;
    // SAFETY: valid core and output u64.
    let status = unsafe { flash_web_history_clear(core.0, &raw mut removed, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(removed, 1);
}

#[test]
fn quicklink_opens_in_flash_flag() {
    let core = start_core("web_quicklink_opens_in");
    let mut err: *mut FlashError = ptr::null_mut();

    let ql = FlashQuicklinkInput {
        struct_size: u32::try_from(size_of::<FlashQuicklinkInput>())
            .unwrap_or_else(|e| panic!("size: {e}")),
        reserved: 0,
        id: 0,
        name: fs("Docs"),
        link: fs("https://docs.example.com/{query}"),
        open_with: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        tags: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        opens_in: FLASH_QUICKLINK_OPENS_IN_FLASH,
        reserved2: 0,
        flags: 0,
        reserved3: 0,
    };
    let mut qid: i64 = 0;
    // SAFETY: valid core and `FlashQuicklinkInput`.
    let status = unsafe { flash_quicklink_put(core.0, &raw const ql, &raw mut qid, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(qid > 0);

    let mut qlist: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid core and out-pointer.
    let status = unsafe { flash_quicklink_list(core.0, &raw mut qlist, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    #[expect(
        clippy::cast_ptr_alignment,
        reason = "list buffer is 8-byte aligned and FlashListHeader is 24 bytes"
    )]
    // SAFETY: `qlist` is a non-null `FlashQuicklinkRecordV2` list returned by `flash_quicklink_list`.
    let qentries = unsafe {
        let hdr = &*qlist;
        std::slice::from_raw_parts(
            qlist.add(1).cast::<FlashQuicklinkRecordV2>(),
            hdr.item_count as usize,
        )
    };
    assert_eq!(qentries.len(), 1);
    assert_eq!(
        qentries[0].flags & FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH,
        FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH
    );
    // SAFETY: list returned by `flash_quicklink_list`.
    unsafe { flash_list_free(qlist) };
}
