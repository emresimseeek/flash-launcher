//! FFI contract, sentinel-reset, and round-trip tests for text tools 2, arguments, QR codes,
//! and import/export/backup.

use crate::common;

use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_ARGUMENTS, FLASH_CONFIG_FLAG_CLIP_ACTIONS, FLASH_CONFIG_FLAG_CLIP_TOOLS,
    FLASH_CONFIG_FLAG_QR_CODES, FLASH_CONFIG_FLAG_QR_DECODE,
    FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES, FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
    FLASH_CONFIG_FLAG_TEXT_RECORDS, FLASH_LINK_KIND_PATH, FLASH_LINK_KIND_URL, FlashBytes,
    FlashClipWindowRecord, FlashConfig, FlashCore, FlashExportKind, FlashExportRecord,
    FlashImportCounts, FlashImportFile, FlashImportItemRecord, FlashImportRequest,
    FlashImportSource, FlashImportStatus, FlashListHeader, FlashListKind, FlashQrRecord,
    FlashQuicklinkInput, FlashQuicklinkRecordV2, FlashQuicklinkRenderRecordV2, FlashSnippetInput,
    FlashSnippetRecordV2, FlashSnippetRenderRequest, FlashStatus, FlashStr, flash_backup_restore,
    flash_clip_delete_recent, flash_clip_recent_windows, flash_clip_set_title, flash_core_free,
    flash_core_new, flash_error_free, flash_export, flash_import_apply, flash_import_preview,
    flash_item_arguments, flash_link_target, flash_list_free, flash_qr_encode,
    flash_quicklink_list, flash_quicklink_put, flash_quicklink_render, flash_snippet_list,
    flash_snippet_put, flash_string_free,
};

use common::{fs, temp_dir};

struct Handle(*mut FlashCore);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: live core created by this test.
            unsafe { flash_core_free(self.0) };
        }
    }
}

fn empty_str() -> FlashStr {
    FlashStr {
        ptr: ptr::null(),
        len: 0,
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
        flags: FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES
            | FLASH_CONFIG_FLAG_TEXT_RECORDS
            | FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES
            | FLASH_CONFIG_FLAG_ARGUMENTS
            | FLASH_CONFIG_FLAG_CLIP_ACTIONS
            | FLASH_CONFIG_FLAG_CLIP_TOOLS
            | FLASH_CONFIG_FLAG_QR_DECODE
            | FLASH_CONFIG_FLAG_QR_CODES,
        box_helper: empty_str(),
        random_key: [0x5A; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid locals.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    Handle(core)
}

#[test]
#[expect(clippy::too_many_lines, reason = "end-to-end FFI round-trip test")]
fn snippet_quicklink_arguments_and_link_target_round_trip() {
    let core = start_core("ffi-text-tools-records");
    let mut err = ptr::null_mut();

    let sn_in = FlashSnippetInput {
        struct_size: u32::try_from(size_of::<FlashSnippetInput>()).unwrap(),
        reserved: 0,
        id: 0,
        name: fs("Greet"),
        keyword: empty_str(),
        text: fs("Hi {argument name=\"Name\" default=\"All\"}"),
        tags: fs("Work\nEmail"),
    };
    let mut sid = -1_i64;
    // SAFETY: valid pointers.
    let s = unsafe { flash_snippet_put(core.0, &raw const sn_in, &raw mut sid, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    assert!(sid > 0);

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe { flash_snippet_list(core.0, &raw mut list, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: valid list block returned by `flash_snippet_list`.
    unsafe {
        assert_eq!((*list).list_kind, FlashListKind::Snippets as u32);
        assert_eq!(
            (*list).record_size as usize,
            size_of::<FlashSnippetRecordV2>()
        );
        assert_eq!((*list).item_count, 1);
        flash_list_free(list);
    }

    let ql_in = FlashQuicklinkInput {
        struct_size: u32::try_from(size_of::<FlashQuicklinkInput>()).unwrap(),
        reserved: 0,
        id: 0,
        name: fs("Docs"),
        link: fs("https://example.com/{argument name=\"Page\"}"),
        open_with: empty_str(),
        tags: fs("Dev"),
        opens_in: 0,
        reserved2: 0,
        flags: 0,
        reserved3: 0,
    };
    let mut qid = -1_i64;
    // SAFETY: valid pointers.
    let s = unsafe { flash_quicklink_put(core.0, &raw const ql_in, &raw mut qid, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    assert!(qid > 0);

    let mut qlist: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe { flash_quicklink_list(core.0, &raw mut qlist, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: valid list block returned by `flash_quicklink_list`.
    unsafe {
        assert_eq!((*qlist).list_kind, FlashListKind::Quicklinks as u32);
        assert_eq!(
            (*qlist).record_size as usize,
            size_of::<FlashQuicklinkRecordV2>()
        );
        assert_eq!((*qlist).item_count, 1);
        flash_list_free(qlist);
    }

    let mut kind = 0_u32;
    let mut target = empty_str();
    let url = "https://example.com/a";
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_link_target(
            core.0,
            url.as_ptr(),
            url.len(),
            &raw mut kind,
            &raw mut target,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(kind, FLASH_LINK_KIND_URL);
    // SAFETY: owned FlashStr returned by `flash_link_target`.
    unsafe {
        let got = std::str::from_utf8(std::slice::from_raw_parts(target.ptr, target.len)).unwrap();
        assert_eq!(got, "https:");
        flash_string_free(target);
    }

    let path = "/tmp/docs/{query}";
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_link_target(
            core.0,
            path.as_ptr(),
            path.len(),
            &raw mut kind,
            &raw mut target,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(kind, FLASH_LINK_KIND_PATH);
    // SAFETY: owned FlashStr returned by `flash_link_target`.
    unsafe { flash_string_free(target) };

    let key = format!("quicklinks:{qid}");
    let mut args_list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_item_arguments(
            core.0,
            key.as_ptr(),
            key.len(),
            &raw mut args_list,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: valid list block.
    unsafe {
        assert_eq!((*args_list).list_kind, FlashListKind::Arguments as u32);
        assert_eq!((*args_list).item_count, 1);
        flash_list_free(args_list);
    }

    let arg_val = fs("intro");
    let rreq = FlashSnippetRenderRequest {
        struct_size: u32::try_from(size_of::<FlashSnippetRenderRequest>()).unwrap(),
        flags: 0,
        utc_offset_s: 0,
        reserved: 0,
        date_words: empty_str(),
        argument_values: &raw const arg_val,
        argument_count: 1,
        reserved2: 0,
    };
    let mut rlist: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_quicklink_render(core.0, qid, &raw const rreq, &raw mut rlist, &raw mut err)
    };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: valid list block.
    unsafe {
        assert_eq!((*rlist).list_kind, FlashListKind::QuicklinkRender as u32);
        assert_eq!(
            (*rlist).record_size as usize,
            size_of::<FlashQuicklinkRenderRecordV2>()
        );
        assert_eq!((*rlist).item_count, 1);
        flash_list_free(rlist);
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "end-to-end FFI round-trip test")]
fn qr_clip_windows_and_import_export_restore_round_trip() {
    let core = start_core("ffi-text-tools-qr-import");
    let mut err = ptr::null_mut();

    // Stateless QR encode.
    let mut qr_list: *mut FlashListHeader = ptr::null_mut();
    let payload = "https://flash.app";
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_qr_encode(
            payload.as_ptr(),
            payload.len(),
            &raw mut qr_list,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: valid list block.
    unsafe {
        assert_eq!((*qr_list).list_kind, FlashListKind::QrCode as u32);
        assert_eq!((*qr_list).record_size as usize, size_of::<FlashQrRecord>());
        assert_eq!((*qr_list).item_count, 1);
        flash_list_free(qr_list);
    }

    // Clip recent windows + delete recent + bad title sentinel check.
    let mut win_list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe { flash_clip_recent_windows(core.0, &raw mut win_list, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: valid list block.
    unsafe {
        assert_eq!((*win_list).list_kind, FlashListKind::ClipWindows as u32);
        assert_eq!(
            (*win_list).record_size as usize,
            size_of::<FlashClipWindowRecord>()
        );
        assert_eq!((*win_list).item_count, 5);
        flash_list_free(win_list);
    }
    let mut removed = 99_u64;
    // SAFETY: valid pointers.
    let s = unsafe { flash_clip_delete_recent(core.0, 0, &raw mut removed, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert_eq!(removed, 0);
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    let bad_id = "not-a-hex";
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_clip_set_title(
            core.0,
            bad_id.as_ptr(),
            bad_id.len(),
            b"Title".as_ptr(),
            5,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::InvalidArgument);
    // SAFETY: error allocated by FFI call.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // Import preview + apply + export + backup restore.
    let json = br#"[{"name": "Hi", "keyword": ";hi", "text": "Hello"}]"#;
    let file = FlashImportFile {
        name: fs("snippets.json"),
        bytes: FlashBytes {
            ptr: json.as_ptr(),
            len: json.len(),
        },
    };
    let ireq = FlashImportRequest {
        struct_size: u32::try_from(size_of::<FlashImportRequest>()).unwrap(),
        source: FlashImportSource::File as u32,
        files: &raw const file,
        file_count: 1,
    };
    let mut counts = FlashImportCounts::default();
    let mut plist: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_import_preview(
            core.0,
            &raw const ireq,
            &raw mut counts,
            &raw mut plist,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(counts.added, 1);
    // SAFETY: valid list block.
    unsafe {
        assert_eq!((*plist).list_kind, FlashListKind::ImportPreview as u32);
        assert_eq!(
            (*plist).record_size as usize,
            size_of::<FlashImportItemRecord>()
        );
        let rec = plist
            .cast::<u8>()
            .add(size_of::<FlashListHeader>())
            .cast::<FlashImportItemRecord>()
            .read_unaligned();
        assert_eq!(rec.status, FlashImportStatus::New as u32);
        flash_list_free(plist);
    }

    let mut alist: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_import_apply(
            core.0,
            &raw const ireq,
            &raw mut counts,
            &raw mut alist,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(counts.added, 1);
    // SAFETY: valid list block.
    unsafe { flash_list_free(alist) };

    let mut elist: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_export(
            core.0,
            FlashExportKind::Backup as u32,
            &raw mut elist,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: `flash_export` returned Ok and populated `elist` with one `FlashExportRecord`.
    let backup_bytes = unsafe {
        assert_eq!((*elist).list_kind, FlashListKind::Export as u32);
        assert_eq!(
            (*elist).record_size as usize,
            size_of::<FlashExportRecord>()
        );
        let h = *elist;
        let rec = elist
            .cast::<u8>()
            .add(size_of::<FlashListHeader>())
            .cast::<FlashExportRecord>()
            .read_unaligned();
        let slice = std::slice::from_raw_parts(
            elist
                .cast::<u8>()
                .add((h.text_offset + rec.bytes.offset) as usize),
            rec.bytes.len as usize,
        );
        let out = slice.to_vec();
        flash_list_free(elist);
        out
    };

    let mut rcounts = FlashImportCounts::default();
    // SAFETY: valid pointers.
    let s = unsafe {
        flash_backup_restore(
            core.0,
            backup_bytes.as_ptr(),
            backup_bytes.len(),
            &raw mut rcounts,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(rcounts.added, 1);
    assert_eq!(rcounts.config_skipped, 0);
}

#[test]
fn snippet_render_v2_zero_args_rejects_missing_argument_values() {
    let core = start_core("render-v2-zero");
    let mut err = ptr::null_mut();
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let tmpl = "Hello {argument name=\"Who\"}";
    let req = FlashSnippetRenderRequest {
        struct_size: u32::try_from(size_of::<FlashSnippetRenderRequest>())
            .unwrap_or_else(|e| panic!("size: {e}")),
        flags: 0,
        utc_offset_s: 0,
        reserved: 0,
        date_words: empty_str(),
        argument_values: ptr::null(),
        argument_count: 0,
        reserved2: 0,
    };
    // SAFETY: valid core handle, template buffer, and V2 request with 0 argument values.
    let status = unsafe {
        flash_ffi::flash_snippet_render(
            core.0,
            tmpl.as_ptr(),
            tmpl.len(),
            &raw const req,
            &raw mut list,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(list.is_null());
    // SAFETY: error pointer returned by FFI.
    unsafe { flash_error_free(err) };
}
