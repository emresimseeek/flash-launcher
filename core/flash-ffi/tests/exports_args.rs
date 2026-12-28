//! Argument validation and out-reset tests for the exported functions.

use crate::common;

use std::ptr;

use common::{BAD_UTF8, INVALID, Plain, empty_str, flash_str, new_core, status, temp_dir};
use flash_core::abi::{MAX_SETTING_KEY_BYTES, MAX_SETTING_VALUE_BYTES};
use flash_core::plugins::snippets::{MAX_KEYWORD_BYTES, MAX_NAME_BYTES, MAX_TEXT_BYTES};
use flash_ffi::{
    FLASH_FILE_BATCH_V1_SIZE, FLASH_INDEX_STATUS_V1_SIZE, FlashCore, FlashFileBatch,
    FlashFileChange, FlashIndexStatus, FlashKeyDecision, FlashKeyKind, FlashListHeader,
    FlashSettingInfo, FlashSettingKind, FlashStatus, FlashStr, flash_core_free,
};

const KEY: &str = "core.developer_mode";
const MAX_FLUSH_TIMEOUT_MS: u32 = 60_000;

#[test]
fn flush_rejects_bad_arguments() {
    let core = Plain::new("args-flush");
    let mut err = ptr::null_mut();
    // SAFETY: NULL core on purpose, then the live core; `err` is a valid local.
    unsafe {
        let s = flash_ffi::flash_core_flush(ptr::null(), 100, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        for bad in [0, MAX_FLUSH_TIMEOUT_MS + 1] {
            let s = flash_ffi::flash_core_flush(core.0, bad, &raw mut err);
            assert_eq!(status(s, err), INVALID, "timeout {bad}");
        }
        let s = flash_ffi::flash_core_flush(core.0, MAX_FLUSH_TIMEOUT_MS, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    }
}

#[test]
fn ranking_clear_rejects_a_null_core() {
    let core = Plain::new("args-ranking-clear");
    let mut err = ptr::null_mut();
    // SAFETY: NULL core on purpose, then the live core; `err` is a valid local.
    unsafe {
        let s = flash_ffi::flash_ranking_clear(ptr::null(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_ranking_clear(core.0, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    }
}

#[test]
fn shortcuts_dangling_rejects_null_and_resets_its_outs() {
    let core = Plain::new("args-dangling");
    let mut err = ptr::null_mut();
    let (mut aliases, mut hotkeys) = (7_u32, 7_u32);
    // SAFETY: NULL pointers on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = flash_ffi::flash_shortcuts_dangling(
            ptr::null(),
            &raw mut aliases,
            &raw mut hotkeys,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert_eq!((aliases, hotkeys), (0, 0));
        (aliases, hotkeys) = (7, 7);
        let s = flash_ffi::flash_shortcuts_dangling(
            core.0,
            ptr::null_mut(),
            &raw mut hotkeys,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert_eq!(hotkeys, 0);
        let s = flash_ffi::flash_shortcuts_dangling(
            core.0,
            &raw mut aliases,
            ptr::null_mut(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert_eq!(aliases, 0);
        (aliases, hotkeys) = (7, 7);
        let s = flash_ffi::flash_shortcuts_dangling(
            core.0,
            &raw mut aliases,
            &raw mut hotkeys,
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!((aliases, hotkeys), (0, 0));
    }
}

#[test]
fn setting_get_rejects_bad_arguments() {
    let core = Plain::new("args-get");
    let mut value = empty_str();
    let mut err = ptr::null_mut();
    let long = "a".repeat(MAX_SETTING_KEY_BYTES + 1);
    let unknown = "core.unknown";
    // SAFETY: NULL pointers on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = flash_ffi::flash_setting_get(
            ptr::null(),
            KEY.as_ptr(),
            KEY.len(),
            &raw mut value,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_get(
            core.0,
            KEY.as_ptr(),
            KEY.len(),
            ptr::null_mut(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_get(
            core.0,
            BAD_UTF8.as_ptr(),
            BAD_UTF8.len(),
            &raw mut value,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert!(value.ptr.is_null() && value.len == 0);
        let s = flash_ffi::flash_setting_get(core.0, ptr::null(), 4, &raw mut value, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_get(
            core.0,
            long.as_ptr(),
            long.len(),
            &raw mut value,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_get(
            core.0,
            unknown.as_ptr(),
            unknown.len(),
            &raw mut value,
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
    }
}

#[test]
fn setting_set_rejects_bad_arguments() {
    let core = Plain::new("args-set");
    let v = "true";
    let unknown = "core.unknown";
    let mut err = ptr::null_mut();
    // SAFETY: NULL pointers and an over-long length on purpose (refused before any read),
    // otherwise valid locals and the live core.
    unsafe {
        let s = flash_ffi::flash_setting_set(
            ptr::null(),
            KEY.as_ptr(),
            KEY.len(),
            v.as_ptr(),
            v.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_set(
            core.0,
            BAD_UTF8.as_ptr(),
            BAD_UTF8.len(),
            v.as_ptr(),
            v.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_set(
            core.0,
            KEY.as_ptr(),
            KEY.len(),
            BAD_UTF8.as_ptr(),
            BAD_UTF8.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_set(
            core.0,
            KEY.as_ptr(),
            KEY.len(),
            ptr::null(),
            3,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_set(
            core.0,
            KEY.as_ptr(),
            KEY.len(),
            v.as_ptr(),
            MAX_SETTING_VALUE_BYTES + 1,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_set(
            core.0,
            unknown.as_ptr(),
            unknown.len(),
            v.as_ptr(),
            v.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
    }
}

#[test]
fn setting_describe_rejects_bad_arguments_and_fills_the_info() {
    let core = Plain::new("args-describe");
    let mut info = FlashSettingInfo {
        key: empty_str(),
        kind: 99,
        default_value: empty_str(),
        doc: empty_str(),
    };
    let size = size_of::<FlashSettingInfo>();
    let mut err = ptr::null_mut();
    // SAFETY: NULL pointers on purpose, otherwise valid locals and the live core.
    unsafe {
        let s =
            flash_ffi::flash_setting_describe(ptr::null(), 0, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_describe(core.0, 0, ptr::null_mut(), size, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_setting_describe(core.0, 0, &raw mut info, size - 1, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        // [core] has two keys, [commands] three, [calculator] five, [clipboard] two, [snippets] four,
        // [files] four, [ui] seven, [home] two, [fallbacks] two, [plugins] twelve, [timers] five,
        // [text] one, [windows] four, [root] three, [devtools] two, [launcher] five, [translate]
        // three, [projects] one, [obsidian] one, [shell] one, [terminals] one, [packages] one,
        // [onepassword] two, [bitwarden] three, [network] one, [cloud] one, [sync] five,
        // [store] two, [browsers] one, [web] one, [screenshots] one, [text_in_images] one,
        // [contacts] one, [calendar] two, [reminders] one, [app_notes] one, [emoji] one,
        // [hyperkey] three, [auto_quit] four, [notes] three, [quicklinks] two, [paste] one,
        // [clipboard_history] three, [focus] eight, [dictation] nine, [browser] six,
        // [theme_studio] two, [widgets] five, [backup] five, [byo_sync] nine,
        // [sync_e2ee] two, [dictation_locale] one, [widgets_layout] four, and
        // [dictation_smart] four, so index 164 is past the end.
        let s = flash_ffi::flash_setting_describe(core.0, 164, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        let s = flash_ffi::flash_setting_describe(core.0, 160, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "dictation_smart.phonetic_correction");
        let s = flash_ffi::flash_setting_describe(core.0, 156, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "widgets_layout.layout");
        let s = flash_ffi::flash_setting_describe(core.0, 126, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "browser.enabled");
        let s = flash_ffi::flash_setting_describe(core.0, 48, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "text.copy_fallback");
        assert_eq!(info.kind, FlashSettingKind::Bool as u32);
        assert_eq!(flash_str(info.default_value), "false");
        let s = flash_ffi::flash_setting_describe(core.0, 12, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "snippets.paste_threshold");
        assert_eq!(info.kind, FlashSettingKind::Integer as u32);
        assert_eq!(flash_str(info.default_value), "100");
        let s = flash_ffi::flash_setting_describe(core.0, 13, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "snippets.expand");
        assert_eq!(info.kind, FlashSettingKind::Bool as u32);
        assert_eq!(flash_str(info.default_value), "true");
        let s = flash_ffi::flash_setting_describe(core.0, 16, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "files.roots");
        assert_eq!(info.kind, FlashSettingKind::StringList as u32);
        let s = flash_ffi::flash_setting_describe(core.0, 18, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "files.skip_hidden");
        let s = flash_ffi::flash_setting_describe(core.0, 10, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "clipboard.ignored_apps");
        assert_eq!(info.kind, FlashSettingKind::StringList as u32);
        let ignored_apps = if cfg!(target_os = "linux") {
            "[\"org.keepassxc.KeePassXC\", \"Bitwarden\", \"com.bitwarden.desktop\", \"1Password\"]"
        } else {
            "[\"com.apple.Passwords\", \"com.apple.keychainaccess\"]"
        };
        assert_eq!(flash_str(info.default_value), ignored_apps);
        let s = flash_ffi::flash_setting_describe(core.0, 6, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "calculator.rem_px");
        assert_eq!(info.kind, FlashSettingKind::Integer as u32);
        assert_eq!(flash_str(info.default_value), "16");
        let s = flash_ffi::flash_setting_describe(core.0, 5, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "calculator.decimal_separator");
        assert_eq!(info.kind, FlashSettingKind::String as u32);
        let s = flash_ffi::flash_setting_describe(core.0, 1, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "core.learning");
        let s = flash_ffi::flash_setting_describe(core.0, 4, &raw mut info, size, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(flash_str(info.key), "commands.aliases");
        assert_eq!(info.kind, FlashSettingKind::StringListMap as u32);
        let s = flash_ffi::flash_setting_describe(core.0, 0, &raw mut info, size + 8, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    }
    assert_eq!(flash_str(info.key), "core.developer_mode");
    assert_eq!(info.kind, FlashSettingKind::Bool as u32);
    assert_eq!(flash_str(info.default_value), "false");
    assert_ne!(flash_str(info.doc), "");
}

#[test]
fn set_clock_rejects_bad_arguments() {
    let core = Plain::new("args-clock");
    let mut err = ptr::null_mut();
    // SAFETY: NULL core on purpose, then the live core; `err` is a valid local.
    unsafe {
        let s = flash_ffi::flash_test_set_clock(ptr::null(), 1, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_test_set_clock(core.0, -1, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_test_set_clock(core.0, 0, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    }
}

#[test]
fn describe_writes_exactly_its_own_size() {
    let dir = temp_dir("describe-size");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    let size = size_of::<FlashSettingInfo>();
    let mut buffer = vec![0xab_u8; size + 16];
    // SAFETY: the buffer has `size + 16` writable bytes; describe writes unaligned.
    let s = unsafe {
        flash_ffi::flash_setting_describe(
            core,
            0,
            buffer.as_mut_ptr().add(1).cast(),
            size + 15,
            ptr::null_mut(),
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(buffer[0], 0xab);
    assert!(buffer[size + 1..].iter().all(|b| *b == 0xab));
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn the_file_functions_refuse_null_arguments_and_reset_their_outs() {
    let dir = temp_dir("files-null");
    let core = new_core(dir.to_str().unwrap(), None, ptr::null_mut());
    let mut err = ptr::null_mut();
    let batch = FlashFileBatch {
        struct_size: FLASH_FILE_BATCH_V1_SIZE,
        record_size: u32::try_from(size_of::<FlashFileChange>()).unwrap(),
        records: ptr::null(),
        count: 0,
        text: ptr::null(),
        text_len: 0,
        cursor: 0,
    };
    let mut skipped = 99_u32;
    let mut index_status = FlashIndexStatus {
        struct_size: 7,
        state: 9,
        ..Default::default()
    };
    // SAFETY: NULL pointers on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = flash_ffi::flash_index_scan(ptr::null(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_files_changed(
            ptr::null(),
            &raw const batch,
            &raw mut skipped,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert_eq!(skipped, 0, "reset first");
        skipped = 99;
        let s = flash_ffi::flash_files_changed(core, ptr::null(), &raw mut skipped, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        assert_eq!(skipped, 0);
        let s =
            flash_ffi::flash_files_changed(core, &raw const batch, ptr::null_mut(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_index_status(
            ptr::null(),
            &raw mut index_status,
            FLASH_INDEX_STATUS_V1_SIZE,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert_eq!(
            (index_status.struct_size, index_status.state),
            (0, 0),
            "reset on failure"
        );
        let s = flash_ffi::flash_index_status(
            core,
            ptr::null_mut(),
            FLASH_INDEX_STATUS_V1_SIZE,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_index_status(
            core,
            &raw mut index_status,
            FLASH_INDEX_STATUS_V1_SIZE - 1,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_index_status(
            core,
            &raw mut index_status,
            FLASH_INDEX_STATUS_V1_SIZE,
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(index_status.struct_size, FLASH_INDEX_STATUS_V1_SIZE);
        flash_core_free(core);
    }
}

#[derive(Clone, Copy)]
struct SnippetBytes<'a> {
    name: &'a [u8],
    keyword: &'a [u8],
    text: &'a [u8],
}

unsafe fn snippet_add_raw(
    core: *const FlashCore,
    fields: SnippetBytes<'_>,
    id: *mut i64,
    err: *mut *mut flash_ffi::FlashError,
) -> FlashStatus {
    // SAFETY: forwarded from the caller.
    unsafe {
        flash_ffi::flash_snippet_add(
            core,
            fields.name.as_ptr(),
            fields.name.len(),
            fields.keyword.as_ptr(),
            fields.keyword.len(),
            fields.text.as_ptr(),
            fields.text.len(),
            id,
            err,
        )
    }
}

#[test]
fn snippet_functions_reject_null_and_bad_utf8_and_reset_their_outs() {
    let core = Plain::new("args-snippets");
    let mut err = ptr::null_mut();
    let mut id = 7_i64;
    let valid = SnippetBytes {
        name: b"Mail",
        keyword: b"@@mail",
        text: b"someone@example.com",
    };
    // SAFETY: NULL pointers and bad bytes on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = snippet_add_raw(
            ptr::null(),
            SnippetBytes { ..valid },
            &raw mut id,
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        assert_eq!(id, 0);
        let s = snippet_add_raw(
            core.0,
            SnippetBytes { ..valid },
            ptr::null_mut(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        for bad in [
            SnippetBytes {
                name: &BAD_UTF8,
                ..valid
            },
            SnippetBytes {
                keyword: &BAD_UTF8,
                ..valid
            },
            SnippetBytes {
                text: &BAD_UTF8,
                ..valid
            },
        ] {
            id = 7;
            let s = snippet_add_raw(core.0, bad, &raw mut id, &raw mut err);
            assert_eq!(status(s, err), INVALID);
            assert_eq!(id, 0);
        }
        // Over-long lengths are refused before a slice is formed.
        let long = vec![b'a'; MAX_TEXT_BYTES + 1];
        for over in [
            SnippetBytes {
                name: &long[..=MAX_NAME_BYTES],
                ..valid
            },
            SnippetBytes {
                keyword: &long[..=MAX_KEYWORD_BYTES],
                ..valid
            },
            SnippetBytes {
                text: &long[..],
                ..valid
            },
        ] {
            let s = snippet_add_raw(core.0, over, &raw mut id, &raw mut err);
            assert_eq!(status(s, err), INVALID);
        }
        let s = snippet_add_raw(core.0, valid, &raw mut id, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        assert_eq!(id, 1);
    }
}

#[test]
fn snippet_update_remove_and_list_reject_bad_arguments() {
    let core = Plain::new("args-snippets-edit");
    let mut err = ptr::null_mut();
    let (name, kw, text) = ("Mail", "@@mail", "someone@example.com");
    // SAFETY: NULL pointers and bad bytes on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = flash_ffi::flash_snippet_update(
            ptr::null(),
            1,
            name.as_ptr(),
            name.len(),
            kw.as_ptr(),
            kw.len(),
            text.as_ptr(),
            text.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_snippet_update(
            core.0,
            1,
            BAD_UTF8.as_ptr(),
            BAD_UTF8.len(),
            kw.as_ptr(),
            kw.len(),
            text.as_ptr(),
            text.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_snippet_update(
            core.0,
            9,
            name.as_ptr(),
            name.len(),
            kw.as_ptr(),
            kw.len(),
            text.as_ptr(),
            text.len(),
            &raw mut err,
        );
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        let s = flash_ffi::flash_snippet_remove(ptr::null(), 1, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        let s = flash_ffi::flash_snippet_remove(core.0, 9, &raw mut err);
        assert_eq!(status(s, err), (FlashStatus::NotFound, 2));
        let mut list: *mut FlashListHeader = ptr::dangling_mut();
        let s = flash_ffi::flash_snippet_list(ptr::null(), &raw mut list, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        assert!(list.is_null());
        let s = flash_ffi::flash_snippet_list(core.0, ptr::null_mut(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
    }
}

fn decision() -> FlashKeyDecision {
    FlashKeyDecision {
        kind: 9,
        erase: 9,
        cursor_back: 9,
        mode: 9,
        text: FlashStr {
            ptr: ptr::dangling(),
            len: 9,
        },
    }
}

fn is_none(d: &FlashKeyDecision) -> bool {
    d.kind == 0 && d.erase == 0 && d.cursor_back == 0 && d.mode == 0 && d.text.len == 0
}

#[test]
fn key_typed_rejects_bad_keys_and_resets_the_decision() {
    let core = Plain::new("args-keys");
    let mut err = ptr::null_mut();
    let mut d = decision();
    let char_kind = FlashKeyKind::Char as u32;
    let backspace = FlashKeyKind::Backspace as u32;
    let enter = FlashKeyKind::Enter as u32;
    let other = FlashKeyKind::Other as u32;
    // SAFETY: NULL pointers and bad keys on purpose, otherwise valid locals and the live core.
    unsafe {
        let s = flash_ffi::flash_key_typed(ptr::null(), char_kind, 97, &raw mut d, &raw mut err);
        assert_eq!(status(s, err), INVALID);
        assert!(is_none(&d));
        let s = flash_ffi::flash_key_typed(core.0, char_kind, 97, ptr::null_mut(), &raw mut err);
        assert_eq!(status(s, err), INVALID);
        for (kind, ch) in [
            (0, 0),
            (5, 0),
            (char_kind, 0xD800),
            (char_kind, 0x11_0000),
            (backspace, 65),
            (other, 1),
        ] {
            d = decision();
            let s = flash_ffi::flash_key_typed(core.0, kind, ch, &raw mut d, &raw mut err);
            assert_eq!(status(s, err), INVALID, "kind {kind} ch {ch:#x}");
            assert!(is_none(&d), "kind {kind} ch {ch:#x}");
        }
        for (kind, ch) in [(char_kind, 97), (backspace, 0), (enter, 0), (other, 0)] {
            d = decision();
            let s = flash_ffi::flash_key_typed(core.0, kind, ch, &raw mut d, &raw mut err);
            assert_eq!(status(s, err), (FlashStatus::Ok, 0));
            assert!(is_none(&d));
        }
    }
}
