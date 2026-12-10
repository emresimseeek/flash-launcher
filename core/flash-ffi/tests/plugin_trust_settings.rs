//! C ABI coverage for the plugin trust, settings, secrets, and entries exports, plus
//! `FlashPluginRecordV2` stride and field decoding.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::path::PathBuf;
use std::ptr;

use common::{empty_str, new_core, take_error, temp_dir};
use flash_ffi::{
    FlashListHeader, FlashListKind, FlashPluginEntryRecord, FlashPluginRecordV2,
    FlashPluginReviewRecord, FlashPluginSettingRecord, FlashPluginState, FlashStatus, FlashTextRef,
    flash_core_free, flash_list_free, flash_plugin_approve, flash_plugin_entries,
    flash_plugin_git_fetch, flash_plugin_list, flash_plugin_review, flash_plugin_secret_provide,
    flash_plugin_setting_set, flash_plugin_settings,
};

const SENTINEL: usize = 0xAAAA_AAAA_AAAA_AAAA;

fn make_plugin(dir: &std::path::Path) -> PathBuf {
    let folder = dir.join("sample-plugin");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.json"),
        r#"{
  "id": "demo/echo",
  "name": "Echo",
  "version": "1.2.3",
  "author": "Tester",
  "api": "1.0",
  "keyword": "ec",
  "runtime": "node",
  "main": "main.mjs",
  "settings": [
    {"key": "prefix", "title": "Prefix", "type": "text", "required": true},
    {"key": "token", "title": "Token", "type": "secret", "required": false}
  ]
}"#,
    )
    .unwrap();
    std::fs::write(folder.join("main.mjs"), "export default {};\n").unwrap();
    folder
}

unsafe fn text(block: *const FlashListHeader, r: FlashTextRef) -> String {
    // SAFETY: caller passes a live block and a FlashTextRef from one of its records.
    unsafe {
        let h = *block;
        let base = block.cast::<u8>();
        let bytes = std::slice::from_raw_parts(
            base.add((h.text_offset + r.offset) as usize),
            r.len as usize,
        );
        String::from_utf8(bytes.to_vec()).unwrap()
    }
}

#[test]
fn new_plugin_exports_reset_outs_on_null_arguments() {
    let dir = temp_dir("ffi-plugin-trust-nulls");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut err = ptr::null_mut();

    // SAFETY: NULL pointers on purpose to verify out-reset and InvalidArgument.
    unsafe {
        let mut list = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_review(ptr::null(), ptr::null(), 0, &raw mut list, &raw mut err);
        assert_eq!(s, FlashStatus::InvalidArgument);
        assert!(list.is_null());
        let _ = take_error(err);

        let s = flash_plugin_approve(ptr::null(), ptr::null(), 0, ptr::null(), 0, &raw mut err);
        assert_eq!(s, FlashStatus::InvalidArgument);
        let _ = take_error(err);

        let mut folder_out = empty_str();
        let s = flash_plugin_git_fetch(
            ptr::null(),
            ptr::null(),
            0,
            &raw mut folder_out,
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::InvalidArgument);
        assert!(folder_out.ptr.is_null());
        let _ = take_error(err);

        let mut list = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_settings(ptr::null(), ptr::null(), 0, &raw mut list, &raw mut err);
        assert_eq!(s, FlashStatus::InvalidArgument);
        assert!(list.is_null());
        let _ = take_error(err);

        let s = flash_plugin_setting_set(
            ptr::null(),
            ptr::null(),
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::InvalidArgument);
        let _ = take_error(err);

        let s = flash_plugin_secret_provide(
            ptr::null(),
            ptr::null(),
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::InvalidArgument);
        let _ = take_error(err);

        let mut list = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_entries(ptr::null(), ptr::null(), 0, &raw mut list, &raw mut err);
        assert_eq!(s, FlashStatus::InvalidArgument);
        assert!(list.is_null());
        let _ = take_error(err);

        flash_core_free(core);
    }
}

#[test]
fn review_approve_settings_entries_and_v2_record_round_trip() {
    let dir = temp_dir("ffi-plugin-trust-roundtrip");
    let folder = make_plugin(&dir);
    let folder_str = folder.to_string_lossy().into_owned();
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut err = ptr::null_mut();

    // SAFETY: live core and valid local buffers throughout.
    unsafe {
        // 1. Review the folder.
        let mut review_block = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_review(
            core,
            folder_str.as_ptr(),
            folder_str.len(),
            &raw mut review_block,
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::Ok, "{:?}", take_error(err));
        assert!(!review_block.is_null());
        let h = *review_block;
        assert_eq!(h.list_kind, FlashListKind::PluginReview as u32);
        assert!(h.item_count >= 2);
        let base = review_block.cast::<u8>().cast_const();
        let mut pin = String::new();
        for i in 0..h.item_count as usize {
            let rec = base
                .add(24 + h.record_size as usize * i)
                .cast::<FlashPluginReviewRecord>()
                .read_unaligned();
            if rec.part == flash_ffi::FlashReviewPart::Hash as u32 {
                pin = text(review_block, rec.text);
            }
        }
        assert!(pin.starts_with("blake3:"), "missing pin row: {pin}");
        flash_list_free(review_block);

        // 2. Approve with the pin returned by review.
        let s = flash_plugin_approve(
            core,
            folder_str.as_ptr(),
            folder_str.len(),
            pin.as_ptr(),
            pin.len(),
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::Ok, "{:?}", take_error(err));

        // 3. List plugins and verify V2 fields + NEEDS_SETUP (required `prefix` missing).
        let mut list_block = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_list(core, &raw mut list_block, &raw mut err);
        assert_eq!(s, FlashStatus::Ok);
        let lh = *list_block;
        assert_eq!(lh.record_size, 88);
        assert_eq!(lh.item_count, 1);
        let v2 = list_block
            .cast::<u8>()
            .cast_const()
            .add(24)
            .cast::<FlashPluginRecordV2>()
            .read_unaligned();
        assert_eq!(v2.v1.state, FlashPluginState::NeedsSetup as u32);
        assert_eq!(text(list_block, v2.version), "1.2.3");
        assert_eq!(text(list_block, v2.author), "Tester");
        assert_eq!(text(list_block, v2.source), "");
        flash_list_free(list_block);

        verify_settings_and_entries(core);
        flash_core_free(core);
    }
}

unsafe fn verify_settings_and_entries(core: *const flash_ffi::FlashCore) {
    let mut err = ptr::null_mut();
    let id = "demo/echo";
    // SAFETY: live core and valid local buffers throughout.
    unsafe {
        let mut settings_block = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_settings(
            core,
            id.as_ptr(),
            id.len(),
            &raw mut settings_block,
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::Ok);
        let sh = *settings_block;
        assert_eq!(sh.list_kind, FlashListKind::PluginSettings as u32);
        assert_eq!(sh.item_count, 2);
        let s0 = settings_block
            .cast::<u8>()
            .cast_const()
            .add(24)
            .cast::<FlashPluginSettingRecord>()
            .read_unaligned();
        assert_eq!(text(settings_block, s0.key), "prefix");
        flash_list_free(settings_block);

        let key = "prefix";
        let val = "\"hello\"";
        let s = flash_plugin_setting_set(
            core,
            id.as_ptr(),
            id.len(),
            key.as_ptr(),
            key.len(),
            val.as_ptr(),
            val.len(),
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::Ok, "{:?}", take_error(err));

        let sec_key = "token";
        let sec_val = "sec-value-1234";
        let s = flash_plugin_secret_provide(
            core,
            id.as_ptr(),
            id.len(),
            sec_key.as_ptr(),
            sec_key.len(),
            sec_val.as_ptr(),
            sec_val.len(),
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::Ok, "{:?}", take_error(err));

        let mut entries_block = SENTINEL as *mut FlashListHeader;
        let s = flash_plugin_entries(
            core,
            id.as_ptr(),
            id.len(),
            &raw mut entries_block,
            &raw mut err,
        );
        assert_eq!(s, FlashStatus::Ok, "{:?}", take_error(err));
        let eh = *entries_block;
        assert_eq!(eh.list_kind, FlashListKind::PluginEntries as u32);
        assert_eq!(eh.item_count, 1);
        let e0 = entries_block
            .cast::<u8>()
            .cast_const()
            .add(24)
            .cast::<FlashPluginEntryRecord>()
            .read_unaligned();
        assert_eq!(text(entries_block, e0.item_key), "plugins:demo/echo");
        assert_eq!(text(entries_block, e0.title), "Echo");
        flash_list_free(entries_block);
    }
}
