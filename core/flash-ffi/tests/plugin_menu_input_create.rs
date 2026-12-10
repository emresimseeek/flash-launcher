//! Integration tests for plugin menu bar, invoke-time input, and Create Plugin C ABI exports.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use std::fs;
use std::ptr;

use flash_ffi::{
    FLASH_CONFIG_FLAG_CREATE_PLUGIN, FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR, FLASH_PLUGIN_FLAG_DEV,
    FLASH_PLUGIN_FLAG_INPUT_ALLOWED, FLASH_PLUGIN_FLAG_INPUT_SELECTION, FLASH_PLUGIN_FLAG_MENU_BAR,
    FLASH_PLUGIN_FLAG_MENU_BAR_ON, FLASH_PLUGIN_INPUT_MAX_BYTES,
    FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED, FlashAction, FlashActionKind, FlashConfig, FlashCore,
    FlashError, FlashListHeader, FlashPluginMenuItemKind, FlashPluginMenuItemRecord,
    FlashPluginRecord, FlashScope, FlashSearchRequest, FlashStatus, FlashStr, FlashTextSource,
    flash_core_free, flash_core_new, flash_error_free, flash_list_free, flash_plugin_create,
    flash_plugin_input_allow, flash_plugin_input_set, flash_plugin_install, flash_plugin_list,
    flash_plugin_menu, flash_plugin_menu_activate, flash_plugin_menu_opened,
    flash_plugin_menu_set_enabled, flash_setting_set, flash_string_free, flash_text_input_clear,
};
use flash_testkit::Scratch;

fn make_core(dir: &std::path::Path, flags: u64) -> *mut FlashCore {
    let path = dir.to_string_lossy();
    let cfg = FlashConfig {
        struct_size: u32::try_from(std::mem::size_of::<FlashConfig>()).unwrap(),
        data_dir: FlashStr {
            ptr: path.as_ptr(),
            len: path.len(),
        },
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        host_services: ptr::null(),
        random_key: [0; 32],
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid stack structs for test core creation.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

fn free_core(core: *mut FlashCore) {
    // SAFETY: core was allocated by `flash_core_new`.
    unsafe { flash_core_free(core) };
}

fn install_plugin(core: *const FlashCore, dir: &std::path::Path) {
    let folder = dir.to_string_lossy();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid core and UTF-8 folder slice.
    let st = unsafe { flash_plugin_install(core, folder.as_ptr(), folder.len(), &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
}

fn read_menu(
    core: *const FlashCore,
    id: &str,
) -> Result<Vec<FlashPluginMenuItemRecord>, FlashStatus> {
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid pointers for FFI menu fetch.
    let st = unsafe { flash_plugin_menu(core, id.as_ptr(), id.len(), &raw mut list, &raw mut err) };
    if st != FlashStatus::Ok {
        assert!(list.is_null());
        // SAFETY: error was allocated by FFI on non-Ok status.
        unsafe { flash_error_free(err) };
        return Err(st);
    }
    // SAFETY: list header and trailing records are valid until `flash_list_free`.
    let out = unsafe {
        let count = (*list).item_count as usize;
        let ptr = list.add(1).cast::<FlashPluginMenuItemRecord>();
        let slice = std::slice::from_raw_parts(ptr, count);
        let copied = slice.to_vec();
        flash_list_free(list);
        copied
    };
    Ok(out)
}

fn first_plugin_flags(core: *const FlashCore) -> u32 {
    let mut plist: *mut FlashListHeader = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid pointers for FFI plugin list.
    let st = unsafe { flash_plugin_list(core, &raw mut plist, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    // SAFETY: list header and record 0 are valid until `flash_list_free`.
    unsafe {
        assert_eq!((*plist).item_count, 1);
        let rec = plist.add(1).cast::<FlashPluginRecord>();
        let flags = (*rec).flags;
        flash_list_free(plist);
        flags
    }
}

fn write_plugin(dir: &std::path::Path, manifest_json: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("plugin.json"), manifest_json).unwrap();
    fs::write(dir.join("main.ts"), "export default { query: () => [] };\n").unwrap();
}

#[test]
fn menu_bar_opt_in_toggle_restore_and_activate() {
    let scratch = Scratch::new("ffi-plugin-menu", "flow");
    let data_dir = scratch.path().join("data");
    let plugin_dir = scratch.path().join("demo");
    write_plugin(
        &plugin_dir,
        r#"{
          "id": "you/menu-demo",
          "name": "Menu Demo",
          "version": "1.0.0",
          "api": "1.0",
          "runtime": "node",
          "main": "main.ts",
          "menuBar": { "intervalMinutes": 15 }
        }"#,
    );

    let id = "you/menu-demo";
    let core_no_bit = make_core(&data_dir, 0);
    assert_eq!(
        read_menu(core_no_bit, id).unwrap_err(),
        FlashStatus::InvalidArgument
    );
    free_core(core_no_bit);

    let core = make_core(&data_dir, FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR);
    install_plugin(core, &plugin_dir);
    assert!(read_menu(core, id).unwrap().is_empty());

    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid core and UTF-8 plugin id.
    let st = unsafe { flash_plugin_menu_set_enabled(core, id.as_ptr(), id.len(), 1, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    let recs = read_menu(core, id).unwrap();
    assert_eq!(recs.len(), 6);
    assert_eq!(recs[0].kind, FlashPluginMenuItemKind::Head as u32);
    assert_eq!(recs[1].kind, FlashPluginMenuItemKind::Item as u32);
    assert_ne!(recs[1].flags & FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED, 0);
    assert_eq!(recs[2].kind, FlashPluginMenuItemKind::Separator as u32);

    let mut action = FlashAction {
        kind: FlashActionKind::None as u32,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: valid pointers for menu activation.
    let st = unsafe {
        flash_plugin_menu_activate(
            core,
            id.as_ptr(),
            id.len(),
            0,
            3,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::OpenPlugin as u32);
    // SAFETY: `action.arg` was allocated by `flash_plugin_menu_activate`.
    unsafe { flash_string_free(action.arg) };

    // SAFETY: valid pointers for menu opened notification.
    let st = unsafe { flash_plugin_menu_opened(core, id.as_ptr(), id.len(), &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    let flags = first_plugin_flags(core);
    assert_ne!(flags & FLASH_PLUGIN_FLAG_MENU_BAR, 0);
    assert_ne!(flags & FLASH_PLUGIN_FLAG_MENU_BAR_ON, 0);

    // SAFETY: valid pointers for Hide activation (record 5).
    let st = unsafe {
        flash_plugin_menu_activate(
            core,
            id.as_ptr(),
            id.len(),
            0,
            5,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::None as u32);
    assert!(read_menu(core, id).unwrap().is_empty());

    free_core(core);
}

#[test]
fn plugin_input_enforces_grant_and_256kib_cap() {
    let scratch = Scratch::new("ffi-plugin-input", "flow");
    let data_dir = scratch.path().join("data");
    let plugin_dir = scratch.path().join("sel-demo");
    write_plugin(
        &plugin_dir,
        r#"{
          "id": "you/sel-demo",
          "name": "Sel Demo",
          "version": "1.0.0",
          "api": "1.0",
          "runtime": "node",
          "main": "main.ts",
          "permissions": { "input": ["selection"] }
        }"#,
    );

    let core = make_core(&data_dir, 0);
    install_plugin(core, &plugin_dir);

    let id = "you/sel-demo";
    let text = "hello world";
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid pointers for input set before grant.
    let st = unsafe {
        flash_plugin_input_set(
            core,
            id.as_ptr(),
            id.len(),
            text.as_ptr(),
            text.len(),
            FlashTextSource::Selection as u32,
            0,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: error was allocated by FFI on InvalidArgument.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: valid pointers for input grant.
    let st = unsafe { flash_plugin_input_allow(core, id.as_ptr(), id.len(), 1, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    let flags = first_plugin_flags(core);
    assert_ne!(flags & FLASH_PLUGIN_FLAG_INPUT_SELECTION, 0);
    assert_ne!(flags & FLASH_PLUGIN_FLAG_INPUT_ALLOWED, 0);

    // SAFETY: valid pointers for input set after grant.
    let st = unsafe {
        flash_plugin_input_set(
            core,
            id.as_ptr(),
            id.len(),
            text.as_ptr(),
            text.len(),
            FlashTextSource::Selection as u32,
            0,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);

    let big = "a".repeat(FLASH_PLUGIN_INPUT_MAX_BYTES + 1);
    // SAFETY: valid pointers for oversized input check.
    let st = unsafe {
        flash_plugin_input_set(
            core,
            id.as_ptr(),
            id.len(),
            big.as_ptr(),
            big.len(),
            FlashTextSource::Selection as u32,
            0,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: error was allocated by FFI on InvalidArgument.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: valid pointers for clearing text input.
    let st = unsafe { flash_text_input_clear(core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    free_core(core);
}

#[test]
fn create_plugin_scaffolds_pins_and_marks_dev() {
    let scratch = Scratch::new("ffi-plugin-create", "flow");
    let data_dir = scratch.path().join("data");
    let create_root = scratch.path().join("created");
    let core = make_core(&data_dir, FLASH_CONFIG_FLAG_CREATE_PLUGIN);

    let mut err: *mut FlashError = ptr::null_mut();
    for (key, val) in [
        ("core.developer_mode", "true".to_owned()),
        (
            "plugins.create_folder",
            format!(
                "\"{}\"",
                create_root.to_string_lossy().replace('\\', "\\\\")
            ),
        ),
    ] {
        // SAFETY: valid pointers for setting update.
        let st = unsafe {
            flash_setting_set(
                core,
                key.as_ptr(),
                key.len(),
                val.as_ptr(),
                val.len(),
                &raw mut err,
            )
        };
        assert_eq!(st, FlashStatus::Ok);
    }

    let tmpl = "list";
    let name = "Fixture List";
    let mut action = FlashAction {
        kind: FlashActionKind::None as u32,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: valid pointers for plugin creation.
    let st = unsafe {
        flash_plugin_create(
            core,
            tmpl.as_ptr(),
            tmpl.len(),
            name.as_ptr(),
            name.len(),
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(action.kind, FlashActionKind::RevealFile as u32);
    // SAFETY: `action.arg` was allocated by `flash_plugin_create`.
    unsafe { flash_string_free(action.arg) };

    assert!(
        create_root
            .join("fixture-list")
            .join("plugin.json")
            .is_file()
    );
    assert!(create_root.join("fixture-list").join("main.ts").is_file());

    assert_ne!(first_plugin_flags(core) & FLASH_PLUGIN_FLAG_DEV, 0);

    let _ = (
        FlashScope::PluginTemplates,
        FlashActionKind::CreatePlugin,
        std::mem::size_of::<FlashSearchRequest>(),
    );
    free_core(core);
}

#[test]
fn create_plugin_rejects_traversal_parent_before_creating_files() {
    let scratch = Scratch::new("ffi-plugin-create-bad", "flow");
    let data_dir = scratch.path().join("data");
    let bad_parent = scratch.path().join("a").join("..").join("escaped");
    let core = make_core(&data_dir, FLASH_CONFIG_FLAG_CREATE_PLUGIN);

    let mut err: *mut FlashError = ptr::null_mut();
    for (key, val) in [
        ("core.developer_mode", "true".to_owned()),
        (
            "plugins.create_folder",
            format!("\"{}\"", bad_parent.to_string_lossy().replace('\\', "\\\\")),
        ),
    ] {
        // SAFETY: valid pointers for setting update.
        let st = unsafe {
            flash_setting_set(
                core,
                key.as_ptr(),
                key.len(),
                val.as_ptr(),
                val.len(),
                &raw mut err,
            )
        };
        assert_eq!(st, FlashStatus::Ok);
    }

    let tmpl = "list";
    let name = "Should Not Exist";
    let mut action = FlashAction {
        kind: FlashActionKind::None as u32,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: valid pointers for refused plugin creation.
    let st = unsafe {
        flash_plugin_create(
            core,
            tmpl.as_ptr(),
            tmpl.len(),
            name.as_ptr(),
            name.len(),
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: error allocated by FFI on InvalidArgument.
    unsafe { flash_error_free(err) };
    assert!(!scratch.path().join("escaped").exists());
    free_core(core);
}
