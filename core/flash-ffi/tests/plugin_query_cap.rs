//! `flash_search` reads the query text through the window the core sets for the scope: 1024 bytes
//! everywhere, 16 KiB in a plugin scope once the reply the core holds asked for multiline input.
//! A byte that is not UTF-8 between the two limits shows which window was read.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ptr;

use common::{config, fs, take_error, temp_dir};
use flash_ffi::{
    FLASH_CONFIG_FLAG_PLUGIN_VIEWS, FLASH_CONFIG_FLAG2_PLUGIN_VISUALS, FlashCore, FlashScope,
    FlashSearchRequest, FlashStatus, FlashStr, flash_core_free, flash_core_new,
    flash_plugin_install, flash_search, flash_test_plugin_feed,
};

const PLUGIN: &str = "me/notes";

fn visuals_core(name: &str) -> *mut FlashCore {
    let dir = temp_dir(name);
    let dir = dir.to_str().unwrap();
    let mut cfg = config(dir, None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_PLUGIN_VIEWS;
    cfg.flags2 = FLASH_CONFIG_FLAG2_PLUGIN_VISUALS;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: every pointer is valid for the call, `dir` outlives it.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{}", take_error(err).1);
    core
}

fn install(core: *const FlashCore, name: &str) {
    let folder = temp_dir(name).join("notes");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.json"),
        format!(
            r#"{{"id":"{PLUGIN}","name":"Notes","version":"1.0.0","description":"Notes","api":"1.0","keyword":"notes","runtime":"node","main":"main.mts"}}"#
        ),
    )
    .unwrap();
    std::fs::write(folder.join("main.mts"), "export default {};\n").unwrap();
    let folder = folder.to_str().unwrap();
    let mut err = ptr::null_mut();
    // SAFETY: a live core; `folder` outlives the call.
    let s = unsafe { flash_plugin_install(core, folder.as_ptr(), folder.len(), &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

fn feed_multiline_reply(core: *const FlashCore) {
    let (kind, json) = ("query", r#"{"rows":[],"multiline":true}"#);
    let mut err = ptr::null_mut();
    // SAFETY: a live core; every slice outlives the call.
    let s = unsafe {
        flash_test_plugin_feed(
            core,
            PLUGIN.as_ptr(),
            PLUGIN.len(),
            kind.as_ptr(),
            kind.len(),
            json.as_ptr(),
            json.len(),
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

fn search(core: *const FlashCore, text: &[u8], scope: FlashScope) -> FlashStatus {
    let none = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: FlashStr {
            ptr: text.as_ptr(),
            len: text.len(),
        },
        scope: scope as u32,
        limit: 0,
        offset: 0,
        plugin: fs(PLUGIN),
        clip_kinds: 0,
        reserved: 0,
        tag: none,
        filter: none,
        cursor: none,
    };
    let mut q = 0;
    let mut err = ptr::null_mut();
    // SAFETY: `req` and `text` outlive the call; the outs are valid.
    let s = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut err) };
    let _ = take_error(err);
    s
}

#[test]
fn the_plugin_scope_window_widens_only_after_a_multiline_reply() {
    let core = visuals_core("ffi-query-cap");
    install(core, "ffi-query-cap-folders");
    let mut text = vec![b'a'; 3000];
    text[2000] = 0xFF;
    assert_eq!(search(core, &text, FlashScope::Root), FlashStatus::Ok);
    assert_eq!(
        search(core, &text, FlashScope::Plugin),
        FlashStatus::Ok,
        "before any reply only 1024 bytes are read"
    );
    feed_multiline_reply(core);
    assert_eq!(
        search(core, &text, FlashScope::Plugin),
        FlashStatus::InvalidArgument,
        "the 16 KiB window now reaches the bad byte"
    );
    assert_eq!(
        search(core, &text, FlashScope::Root),
        FlashStatus::Ok,
        "root still reads 1024 bytes"
    );
    text[2000] = b'a';
    assert_eq!(search(core, &text, FlashScope::Plugin), FlashStatus::Ok);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}
