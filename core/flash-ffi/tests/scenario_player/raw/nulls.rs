//! NULL-handle, NULL-out-parameter, and NULL-with-length misuse checks.

use std::ptr;

use flash_ffi::{
    FLASH_HOME_SECTIONS_V1_SIZE, FLASH_INDEX_STATUS_V1_SIZE, FlashAction, FlashAppRecord,
    FlashBlockSections, FlashCore, FlashFileChangeKind, FlashHomeRequest, FlashHomeSections,
    FlashIndexStatus, FlashKeyDecision, FlashKeyKind, FlashListHeader, FlashResultHeader,
    FlashSearchRequest, FlashSettingInfo, FlashStatus, FlashStr,
};

use super::{Case, INVALID, app, batch, change, clip_item, empty_str, raw_call, request};

pub(super) fn null_core(c: &mut Case) {
    null_core_search_home(c);
    null_core_settings_shortcuts(c);
    null_core_clipboard_files_apps(c);
    null_core_plugins_and_misc(c);
    // SAFETY: NULL is the documented no-op for `flash_core_free`.
    unsafe { flash_ffi::flash_core_free(ptr::null_mut()) };
}

fn null_core_search_home(c: &mut Case) {
    let n: *const FlashCore = ptr::null();
    let t = b"x";
    let req = request(t, u32::try_from(size_of::<FlashSearchRequest>()).unwrap());
    let home_req = FlashHomeRequest {
        struct_size: u32::try_from(size_of::<FlashHomeRequest>()).unwrap(),
        suggestion_limit: 0,
        flags: 0,
        fill_rows: 0,
    };
    let mut q = 0_u64;
    let mut action = FlashAction {
        kind: 0,
        arg: empty_str(),
    };
    let mut s = empty_str();
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut sections = FlashHomeSections::default();
    let mut block: *mut FlashResultHeader = ptr::null_mut();
    raw_call!(c, "flash_search", |e| flash_ffi::flash_search(
        n,
        &raw const req,
        &raw mut q,
        e
    ));
    raw_call!(c, "flash_activate", |e| flash_ffi::flash_activate(
        n,
        1,
        1,
        0,
        0,
        &raw mut action,
        e
    ));
    raw_call!(c, "flash_home", |e| flash_ffi::flash_home(
        n,
        &raw const home_req,
        &raw mut block,
        &raw mut sections,
        FLASH_HOME_SECTIONS_V1_SIZE,
        e
    ));
    raw_call!(c, "flash_row_item_key", |e| flash_ffi::flash_row_item_key(
        n, 1, 1, 0, &raw mut s, e
    ));
    raw_call!(c, "flash_pin_set", |e| flash_ffi::flash_pin_set(
        n,
        t.as_ptr(),
        1,
        0,
        e
    ));
    raw_call!(c, "flash_pin_remove", |e| flash_ffi::flash_pin_remove(
        n,
        t.as_ptr(),
        1,
        e
    ));
    raw_call!(c, "flash_pin_list", |e| flash_ffi::flash_pin_list(
        n,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_suggestion_hide", |e| {
        flash_ffi::flash_suggestion_hide(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_suggestion_unhide_all", |e| {
        flash_ffi::flash_suggestion_unhide_all(n, e)
    });
    raw_call!(c, "flash_command_list", |e| flash_ffi::flash_command_list(
        n,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_row_actions", |e| flash_ffi::flash_row_actions(
        n,
        1,
        1,
        0,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_row_action_shortcuts", |e| {
        flash_ffi::flash_row_action_shortcuts(n, &raw mut list, e)
    });
}

fn null_core_settings_shortcuts(c: &mut Case) {
    let n: *const FlashCore = ptr::null();
    let t = b"x";
    let mut s = empty_str();
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut id = 0_i64;
    let mut u = 0_u32;
    let mut u2 = 0_u32;
    let mut action = FlashAction {
        kind: 0,
        arg: empty_str(),
    };
    let mut info = FlashSettingInfo {
        key: empty_str(),
        kind: 0,
        default_value: empty_str(),
        doc: empty_str(),
    };
    raw_call!(c, "flash_setting_get", |e| flash_ffi::flash_setting_get(
        n,
        t.as_ptr(),
        1,
        &raw mut s,
        e
    ));
    raw_call!(c, "flash_setting_set", |e| flash_ffi::flash_setting_set(
        n,
        t.as_ptr(),
        1,
        t.as_ptr(),
        1,
        e
    ));
    raw_call!(c, "flash_setting_describe", |e| {
        flash_ffi::flash_setting_describe(n, 0, &raw mut info, size_of::<FlashSettingInfo>(), e)
    });
    raw_call!(c, "flash_quicklink_add", |e| {
        flash_ffi::flash_quicklink_add(n, t.as_ptr(), 1, t.as_ptr(), 1, &raw mut id, e)
    });
    raw_call!(c, "flash_quicklink_update", |e| {
        flash_ffi::flash_quicklink_update(n, 1, t.as_ptr(), 1, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_quicklink_remove", |e| {
        flash_ffi::flash_quicklink_remove(n, 1, e)
    });
    raw_call!(c, "flash_quicklink_list", |e| {
        flash_ffi::flash_quicklink_list(n, &raw mut list, e)
    });
    raw_call!(c, "flash_alias_add", |e| flash_ffi::flash_alias_add(
        n,
        t.as_ptr(),
        1,
        t.as_ptr(),
        1,
        e
    ));
    raw_call!(c, "flash_alias_remove", |e| flash_ffi::flash_alias_remove(
        n,
        t.as_ptr(),
        1,
        e
    ));
    raw_call!(c, "flash_alias_list", |e| flash_ffi::flash_alias_list(
        n,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_hotkey_set", |e| flash_ffi::flash_hotkey_set(
        n,
        t.as_ptr(),
        1,
        t.as_ptr(),
        1,
        e
    ));
    raw_call!(c, "flash_hotkey_remove", |e| {
        flash_ffi::flash_hotkey_remove(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_hotkey_list", |e| flash_ffi::flash_hotkey_list(
        n,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_hotkey_fired", |e| flash_ffi::flash_hotkey_fired(
        n,
        t.as_ptr(),
        1,
        &raw mut action,
        e
    ));
    raw_call!(c, "flash_shortcuts_dangling", |e| {
        flash_ffi::flash_shortcuts_dangling(n, &raw mut u, &raw mut u2, e)
    });
}

fn null_core_clipboard_files_apps(c: &mut Case) {
    let n: *const FlashCore = ptr::null();
    let t = b"x";
    let item = clip_item(t);
    let b = batch(&[], b"");
    let mut id = 0_i64;
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut u = 0_u32;
    let mut removed = 0_u64;
    let mut status = FlashIndexStatus::default();
    let mut decision = FlashKeyDecision {
        kind: 0,
        erase: 0,
        cursor_back: 0,
        mode: 0,
        text: empty_str(),
    };
    raw_call!(c, "flash_snippet_add", |e| flash_ffi::flash_snippet_add(
        n,
        t.as_ptr(),
        1,
        t.as_ptr(),
        1,
        t.as_ptr(),
        1,
        &raw mut id,
        e
    ));
    raw_call!(c, "flash_snippet_update", |e| {
        flash_ffi::flash_snippet_update(n, 1, t.as_ptr(), 1, t.as_ptr(), 1, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_snippet_remove", |e| {
        flash_ffi::flash_snippet_remove(n, 1, e)
    });
    raw_call!(c, "flash_snippet_list", |e| flash_ffi::flash_snippet_list(
        n,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_key_typed", |e| flash_ffi::flash_key_typed(
        n,
        FlashKeyKind::Char as u32,
        u32::from('a'),
        &raw mut decision,
        e
    ));
    raw_call!(c, "flash_clipboard_changed", |e| {
        flash_ffi::flash_clipboard_changed(n, &raw const item, e)
    });
    raw_call!(c, "flash_clip_get", |e| flash_ffi::flash_clip_get(
        n,
        t.as_ptr(),
        1,
        &raw mut list,
        e
    ));
    raw_call!(c, "flash_clip_delete", |e| flash_ffi::flash_clip_delete(
        n,
        t.as_ptr(),
        1,
        e
    ));
    raw_call!(c, "flash_clip_clear", |e| flash_ffi::flash_clip_clear(
        n,
        0,
        0,
        &raw mut removed,
        e
    ));
    raw_call!(c, "flash_calc_history_delete", |e| {
        flash_ffi::flash_calc_history_delete(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_calc_history_clear", |e| {
        flash_ffi::flash_calc_history_clear(n, &raw mut removed, e)
    });
    raw_call!(c, "flash_core_flush", |e| flash_ffi::flash_core_flush(
        n, 100, e
    ));
    raw_call!(c, "flash_index_scan", |e| flash_ffi::flash_index_scan(n, e));
    raw_call!(c, "flash_files_changed", |e| {
        flash_ffi::flash_files_changed(n, &raw const b, &raw mut u, e)
    });
    raw_call!(c, "flash_index_status", |e| flash_ffi::flash_index_status(
        n,
        &raw mut status,
        FLASH_INDEX_STATUS_V1_SIZE,
        e
    ));
    raw_call!(c, "flash_index_roots", |e| flash_ffi::flash_index_roots(
        n,
        &raw mut list,
        e
    ));
}

fn null_core_plugins_and_misc(c: &mut Case) {
    let n: *const FlashCore = ptr::null();
    let t = b"x";
    let apps = [app(b"a", b"A")];
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut parts = FlashBlockSections {
        struct_size: 0,
        results: 0,
        files: 0,
        fallbacks: 0,
        pinned: 0,
    };
    raw_call!(c, "flash_apps_sync", |e| flash_ffi::flash_apps_sync(
        n,
        apps.as_ptr(),
        1,
        size_of::<FlashAppRecord>(),
        e
    ));
    raw_call!(c, "flash_apps_changed", |e| flash_ffi::flash_apps_changed(
        n,
        apps.as_ptr(),
        1,
        size_of::<FlashAppRecord>(),
        ptr::null(),
        0,
        e
    ));
    raw_call!(c, "flash_block_sections", |e| {
        flash_ffi::flash_block_sections(
            n,
            1,
            1,
            &raw mut parts,
            u32::try_from(size_of::<FlashBlockSections>()).unwrap(),
            e,
        )
    });
    raw_call!(c, "flash_ranking_clear", |e| {
        flash_ffi::flash_ranking_clear(n, e)
    });
    raw_call!(c, "flash_fallback_list", |e| {
        flash_ffi::flash_fallback_list(n, &raw mut list, e)
    });
    raw_call!(c, "flash_fallback_edit", |e| {
        flash_ffi::flash_fallback_edit(n, t.as_ptr(), 1, 2, 0, e)
    });
    raw_call!(c, "flash_plugin_install", |e| {
        flash_ffi::flash_plugin_install(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_plugin_install_box", |e| {
        flash_ffi::flash_plugin_install_box(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_scripts_install", |e| {
        flash_ffi::flash_scripts_install(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_plugin_remove", |e| {
        flash_ffi::flash_plugin_remove(n, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_plugin_set_enabled", |e| {
        flash_ffi::flash_plugin_set_enabled(n, t.as_ptr(), 1, 1, e)
    });
    raw_call!(c, "flash_plugin_list", |e| flash_ffi::flash_plugin_list(
        n,
        &raw mut list,
        e
    ));
    let mut folder_out = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    raw_call!(c, "flash_plugin_review", |e| {
        flash_ffi::flash_plugin_review(n, t.as_ptr(), 1, &raw mut list, e)
    });
    raw_call!(c, "flash_plugin_approve", |e| {
        flash_ffi::flash_plugin_approve(n, t.as_ptr(), 1, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_plugin_git_fetch", |e| {
        flash_ffi::flash_plugin_git_fetch(n, t.as_ptr(), 1, &raw mut folder_out, e)
    });
    raw_call!(c, "flash_plugin_settings", |e| {
        flash_ffi::flash_plugin_settings(n, t.as_ptr(), 1, &raw mut list, e)
    });
    raw_call!(c, "flash_plugin_setting_set", |e| {
        flash_ffi::flash_plugin_setting_set(n, t.as_ptr(), 1, t.as_ptr(), 1, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_plugin_secret_provide", |e| {
        flash_ffi::flash_plugin_secret_provide(n, t.as_ptr(), 1, t.as_ptr(), 1, t.as_ptr(), 1, e)
    });
    raw_call!(c, "flash_plugin_entries", |e| {
        flash_ffi::flash_plugin_entries(n, t.as_ptr(), 1, &raw mut list, e)
    });
}

/// Every `*out_*` parameter of every non-test export in the header, as `function.param`.
fn header_outs() -> Vec<String> {
    let header = include_str!("../../../include/flash.h");
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for line in header.lines() {
        let l = line.trim();
        if l.starts_with('*') || l.starts_with("/*") {
            continue;
        }
        if let Some(at) = l
            .find("flash_")
            .filter(|_| l.starts_with("FlashStatus ") || l.starts_with("void "))
        {
            let name: String = l[at..]
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .collect();
            current = (!name.starts_with("flash_test_")).then_some(name);
        }
        if let Some(f) = &current {
            for part in l.split([',', '(', ')']) {
                if let Some(p) = part.trim().rsplit(['*', ' ']).next() {
                    let p = p.trim();
                    if (p.starts_with("out_") || p == "out") && p != "out_err" && part.contains('*')
                    {
                        out.push(format!("{f}.{p}"));
                    }
                }
            }
        }
        if l.ends_with(");") {
            current = None;
        }
    }
    out.sort();
    out.dedup();
    out
}

pub(super) fn null_outs(c: &mut Case, core: *mut FlashCore) {
    let mut covered = Vec::new();
    null_outs_search_home(core, &mut covered);
    null_outs_settings_shortcuts(core, &mut covered);
    null_outs_data_and_plugins(core, &mut covered);
    // SAFETY: NULL out_action / out_list with NULL out_err is allowed and returns InvalidArgument.
    let color_status = unsafe {
        flash_ffi::flash_color_picked(core, 0x3b82_f6ff, ptr::null_mut(), ptr::null_mut())
    };
    covered.push(("flash_color_picked.out_action", color_status));
    // SAFETY: NULL out_list with NULL out_err returns InvalidArgument.
    let account_status =
        unsafe { flash_ffi::flash_account_get(core, ptr::null_mut(), ptr::null_mut()) };
    covered.push(("flash_account_get.out_list", account_status));
    // SAFETY: NULL out_list with NULL out_err returns InvalidArgument.
    let sync_status = unsafe { flash_ffi::flash_sync_get(core, ptr::null_mut(), ptr::null_mut()) };
    covered.push(("flash_sync_get.out_list", sync_status));
    // SAFETY: NULL out_list with NULL out_err returns InvalidArgument.
    let sync_conflicts_status =
        unsafe { flash_ffi::flash_sync_conflicts(core, ptr::null_mut(), ptr::null_mut()) };
    covered.push(("flash_sync_conflicts.out_list", sync_conflicts_status));
    // SAFETY: NULL out_list with NULL out_err returns InvalidArgument.
    let store_detail_status = unsafe {
        flash_ffi::flash_store_detail(
            core,
            b"store:native.projects".as_ptr(),
            21,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    covered.push(("flash_store_detail.out_list", store_detail_status));
    null_outs_store_version(&mut covered);
    for (name, st) in &covered {
        c.want(name, *st, INVALID);
    }
    // The table must cover every out of the header, so a new export cannot slip past.
    for out in header_outs() {
        if !covered.iter().any(|(n, _)| *n == out) {
            c.failures.push(format!("the null_outs table misses {out}"));
        }
    }
}

fn null_outs_store_version(covered: &mut Vec<(&'static str, FlashStatus)>) {
    let mut schema_out = 0_u32;
    let e = ptr::null_mut();
    // SAFETY: each call passes one NULL out and otherwise valid arguments; NULL out_err is allowed.
    unsafe {
        covered.extend([
            (
                "flash_store_schema_version.out_known",
                flash_ffi::flash_store_schema_version(ptr::null_mut(), &raw mut schema_out, e),
            ),
            (
                "flash_store_schema_version.out_min_compat",
                flash_ffi::flash_store_schema_version(&raw mut schema_out, ptr::null_mut(), e),
            ),
            (
                "flash_store_prepare_downgrade.out_backup_created",
                flash_ffi::flash_store_prepare_downgrade(super::fs(b"x"), 30, ptr::null_mut(), e),
            ),
        ]);
    }
}

fn null_outs_search_home(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let req = request(
        b"x",
        u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
    );
    let cfg = super::sizes::dummy_config();
    let home_req = FlashHomeRequest {
        struct_size: u32::try_from(size_of::<FlashHomeRequest>()).unwrap(),
        suggestion_limit: 0,
        flags: 0,
        fill_rows: 0,
    };
    let mut sections = FlashHomeSections::default();
    let mut block: *mut FlashResultHeader = ptr::null_mut();
    let e = ptr::null_mut();
    // SAFETY: each call passes one NULL out and otherwise valid arguments; NULL out_err is allowed.
    unsafe {
        covered.extend([
            (
                "flash_search.out_query_no",
                flash_ffi::flash_search(core, &raw const req, ptr::null_mut(), e),
            ),
            (
                "flash_activate.out_action",
                flash_ffi::flash_activate(core, 1, 1, 0, 0, ptr::null_mut(), e),
            ),
            (
                "flash_version.out_abi",
                flash_ffi::flash_version(ptr::null_mut(), e),
            ),
            (
                "flash_build_version.out",
                flash_ffi::flash_build_version(ptr::null_mut(), e),
            ),
            (
                "flash_core_new.out_core",
                flash_ffi::flash_core_new(&raw const cfg, ptr::null_mut(), e),
            ),
            (
                "flash_home.out_block",
                flash_ffi::flash_home(
                    core,
                    &raw const home_req,
                    ptr::null_mut(),
                    &raw mut sections,
                    FLASH_HOME_SECTIONS_V1_SIZE,
                    e,
                ),
            ),
            (
                "flash_home.out_sections",
                flash_ffi::flash_home(
                    core,
                    &raw const home_req,
                    &raw mut block,
                    ptr::null_mut(),
                    FLASH_HOME_SECTIONS_V1_SIZE,
                    e,
                ),
            ),
            (
                "flash_row_item_key.out_key",
                flash_ffi::flash_row_item_key(core, 1, 1, 0, ptr::null_mut(), e),
            ),
            (
                "flash_pin_list.out_list",
                flash_ffi::flash_pin_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_command_list.out_list",
                flash_ffi::flash_command_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_row_actions.out_list",
                flash_ffi::flash_row_actions(core, 1, 1, 0, ptr::null_mut(), e),
            ),
            (
                "flash_row_action_shortcuts.out_list",
                flash_ffi::flash_row_action_shortcuts(core, ptr::null_mut(), e),
            ),
            (
                "flash_block_sections.out",
                flash_ffi::flash_block_sections(
                    core,
                    1,
                    1,
                    ptr::null_mut(),
                    u32::try_from(size_of::<FlashBlockSections>()).unwrap(),
                    e,
                ),
            ),
        ]);
    }
}

fn null_outs_settings_shortcuts(
    core: *mut FlashCore,
    covered: &mut Vec<(&'static str, FlashStatus)>,
) {
    let t = b"x";
    let key = b"core.learning";
    let mut u = 0_u32;
    let e = ptr::null_mut();
    // SAFETY: each call passes one NULL out and otherwise valid arguments; NULL out_err is allowed.
    unsafe {
        covered.extend([
            (
                "flash_hotkey_fired.out_action",
                flash_ffi::flash_hotkey_fired(core, t.as_ptr(), 1, ptr::null_mut(), e),
            ),
            (
                "flash_quicklink_list.out_list",
                flash_ffi::flash_quicklink_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_alias_list.out_list",
                flash_ffi::flash_alias_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_hotkey_list.out_list",
                flash_ffi::flash_hotkey_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_snippet_list.out_list",
                flash_ffi::flash_snippet_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_setting_get.out_value",
                flash_ffi::flash_setting_get(core, key.as_ptr(), key.len(), ptr::null_mut(), e),
            ),
            (
                "flash_setting_describe.out_info",
                flash_ffi::flash_setting_describe(
                    core,
                    0,
                    ptr::null_mut(),
                    size_of::<FlashSettingInfo>(),
                    e,
                ),
            ),
            (
                "flash_quicklink_add.out_id",
                flash_ffi::flash_quicklink_add(
                    core,
                    t.as_ptr(),
                    1,
                    t.as_ptr(),
                    1,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_snippet_add.out_id",
                flash_ffi::flash_snippet_add(
                    core,
                    t.as_ptr(),
                    1,
                    b"@@nullout".as_ptr(),
                    9,
                    t.as_ptr(),
                    1,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_shortcuts_dangling.out_aliases",
                flash_ffi::flash_shortcuts_dangling(core, ptr::null_mut(), &raw mut u, e),
            ),
            (
                "flash_shortcuts_dangling.out_hotkeys",
                flash_ffi::flash_shortcuts_dangling(core, &raw mut u, ptr::null_mut(), e),
            ),
        ]);
    }
}

fn null_outs_data_and_plugins(
    core: *mut FlashCore,
    covered: &mut Vec<(&'static str, FlashStatus)>,
) {
    let rec = change(FlashFileChangeKind::RescanAll as u8, 0, (0, 0), (0, 0));
    let b = batch(std::slice::from_ref(&rec), b"");
    let e = ptr::null_mut();
    // SAFETY: each call passes one NULL out and otherwise valid arguments; NULL out_err is allowed.
    unsafe {
        covered.extend([
            (
                "flash_clip_get.out_list",
                flash_ffi::flash_clip_get(core, [b'a'; 64].as_ptr(), 64, ptr::null_mut(), e),
            ),
            (
                "flash_key_typed.out_decision",
                flash_ffi::flash_key_typed(core, FlashKeyKind::Other as u32, 0, ptr::null_mut(), e),
            ),
            (
                "flash_index_status.out_status",
                flash_ffi::flash_index_status(core, ptr::null_mut(), FLASH_INDEX_STATUS_V1_SIZE, e),
            ),
            (
                "flash_files_changed.out_skipped",
                flash_ffi::flash_files_changed(core, &raw const b, ptr::null_mut(), e),
            ),
            (
                "flash_clip_clear.out_removed",
                flash_ffi::flash_clip_clear(core, 0, 0, ptr::null_mut(), e),
            ),
            (
                "flash_calc_history_clear.out_removed",
                flash_ffi::flash_calc_history_clear(core, ptr::null_mut(), e),
            ),
            (
                "flash_index_roots.out_list",
                flash_ffi::flash_index_roots(core, ptr::null_mut(), e),
            ),
            (
                "flash_fallback_list.out_list",
                flash_ffi::flash_fallback_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_program_run.out_run_id",
                flash_ffi::flash_program_run(core, b"k".as_ptr(), 1, ptr::null_mut(), e),
            ),
            (
                "flash_timer_list.out_list",
                flash_ffi::flash_timer_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_disabled_list.out_list",
                flash_ffi::flash_disabled_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_root_sources.out_list",
                flash_ffi::flash_root_sources(core, ptr::null_mut(), e),
            ),
            (
                "flash_query_history.out_list",
                flash_ffi::flash_query_history(core, ptr::null_mut(), e),
            ),
        ]);
    }
    null_outs_plugin_trust(core, covered);
    null_outs_plugin_pages(core, covered);
    let render_req = flash_ffi::FlashSnippetRenderRequest {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashSnippetRenderRequest>()).unwrap(),
        utc_offset_s: 0,
        flags: 0,
        reserved: 0,
        date_words: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        argument_values: std::ptr::null(),
        argument_count: 0,
        reserved2: 0,
    };
    // SAFETY: live core, valid request, NULL out_list is the misuse under test.
    covered.push(("flash_snippet_render.out_list", unsafe {
        flash_ffi::flash_snippet_render(
            core,
            b"a".as_ptr(),
            1,
            &raw const render_req,
            ptr::null_mut(),
            e,
        )
    }));
    null_outs_links(core, covered);
    null_outs_windows(core, covered);
    // SAFETY: live core, NULL out_action is the misuse under test.
    covered.push(("flash_terminal_open_action.out_action", unsafe {
        flash_ffi::flash_terminal_open_action(
            core,
            FlashStr {
                ptr: b"/tmp".as_ptr(),
                len: 4,
            },
            ptr::null_mut(),
            e,
        )
    }));
    null_outs_rates(core, covered);
    super::nulls_text::null_outs_text_tools(core, covered);
}

fn null_outs_rates(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let e = ptr::null_mut();
    // SAFETY: live core, NULL out pointers are the misuse under test.
    unsafe {
        covered.extend([
            (
                "flash_rates_status.out",
                flash_ffi::flash_rates_status(core, ptr::null_mut(), e),
            ),
            (
                "flash_rates_key_set.out_os_status",
                flash_ffi::flash_rates_key_set(core, ptr::null(), 0, ptr::null_mut(), e),
            ),
        ]);
    }
}

fn null_outs_plugin_trust(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let e = ptr::null_mut();
    // SAFETY: live core, NULL out pointers are the misuse under test.
    unsafe {
        covered.extend([
            (
                "flash_plugin_list.out_list",
                flash_ffi::flash_plugin_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_plugin_review.out_list",
                flash_ffi::flash_plugin_review(core, b"/a".as_ptr(), 2, ptr::null_mut(), e),
            ),
            (
                "flash_plugin_git_fetch.out_folder",
                flash_ffi::flash_plugin_git_fetch(
                    core,
                    b"https://x".as_ptr(),
                    9,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_plugin_settings.out_list",
                flash_ffi::flash_plugin_settings(core, b"a/b".as_ptr(), 3, ptr::null_mut(), e),
            ),
            (
                "flash_plugin_entries.out_list",
                flash_ffi::flash_plugin_entries(core, b"a/b".as_ptr(), 3, ptr::null_mut(), e),
            ),
            (
                "flash_plugin_menu.out_list",
                flash_ffi::flash_plugin_menu(core, b"a/b".as_ptr(), 3, ptr::null_mut(), e),
            ),
            (
                "flash_plugin_oauth_get.out_list",
                flash_ffi::flash_plugin_oauth_get(core, b"a/b".as_ptr(), 3, ptr::null_mut(), e),
            ),
            (
                "flash_plugin_menu_activate.out_action",
                flash_ffi::flash_plugin_menu_activate(
                    core,
                    b"a/b".as_ptr(),
                    3,
                    0,
                    0,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_plugin_create.out_action",
                flash_ffi::flash_plugin_create(
                    core,
                    b"list".as_ptr(),
                    4,
                    b"Demo".as_ptr(),
                    4,
                    ptr::null_mut(),
                    e,
                ),
            ),
        ]);
    }
}

fn null_outs_plugin_pages(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let e = ptr::null_mut();
    let mut layout = flash_ffi::FlashBlockLayout {
        struct_size: 0,
        kind: 0,
        columns: 0,
        aspect_w: 0,
        aspect_h: 0,
        flags: 0,
    };
    let mut page_info = flash_ffi::FlashPageInfo {
        struct_size: 0,
        kind: 0,
        page_no: 0,
        depth: 0,
        flags: 0,
        keep_ms: 0,
    };
    let mut list = ptr::null_mut();
    let id = b"a/b";
    let sz_l = u32::try_from(std::mem::size_of::<flash_ffi::FlashBlockLayout>()).unwrap();
    let sz_p = u32::try_from(std::mem::size_of::<flash_ffi::FlashPageInfo>()).unwrap();
    // SAFETY: live core, NULL out pointers are the misuse under test.
    unsafe {
        covered.extend([
            (
                "flash_block_layout.out",
                flash_ffi::flash_block_layout(core, 1, 1, ptr::null_mut(), sz_l, &raw mut list, e),
            ),
            (
                "flash_block_layout.out_list",
                flash_ffi::flash_block_layout(
                    core,
                    1,
                    1,
                    &raw mut layout,
                    sz_l,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_page_get.out_info",
                flash_ffi::flash_page_get(
                    core,
                    id.as_ptr(),
                    id.len(),
                    1,
                    ptr::null_mut(),
                    sz_p,
                    &raw mut list,
                    e,
                ),
            ),
            (
                "flash_page_get.out_list",
                flash_ffi::flash_page_get(
                    core,
                    id.as_ptr(),
                    id.len(),
                    1,
                    &raw mut page_info,
                    sz_p,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_page_state.out_list",
                flash_ffi::flash_page_state(core, id.as_ptr(), id.len(), 1, ptr::null_mut(), e),
            ),
            (
                "flash_page_actions.out_list",
                flash_ffi::flash_page_actions(core, id.as_ptr(), id.len(), 1, ptr::null_mut(), e),
            ),
            (
                "flash_page_activate.out_action",
                flash_ffi::flash_page_activate(
                    core,
                    id.as_ptr(),
                    id.len(),
                    1,
                    0,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_page_close.out_top",
                flash_ffi::flash_page_close(core, id.as_ptr(), id.len(), 1, ptr::null_mut(), e),
            ),
        ]);
    }
    null_outs_plugin_media(core, covered);
}

fn null_outs_plugin_media(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let e = ptr::null_mut();
    let mut img_info = flash_ffi::FlashImageInfo {
        struct_size: 0,
        state: 0,
        image_type: 0,
        size_bytes: 0,
    };
    let mut path = FlashStr {
        ptr: ptr::null(),
        len: 0,
    };
    let (id, img) = (b"a/b", b"https://example.com/a.png");
    let sz_i = u32::try_from(std::mem::size_of::<flash_ffi::FlashImageInfo>()).unwrap();
    // SAFETY: live core, NULL out pointers are the misuse under test.
    unsafe {
        covered.extend([
            (
                "flash_plugin_help.out_list",
                flash_ffi::flash_plugin_help(core, id.as_ptr(), id.len(), ptr::null_mut(), e),
            ),
            (
                "flash_plugin_image_open.out",
                flash_ffi::flash_plugin_image_open(
                    core,
                    id.as_ptr(),
                    id.len(),
                    img.as_ptr(),
                    img.len(),
                    ptr::null_mut(),
                    sz_i,
                    &raw mut path,
                    e,
                ),
            ),
            (
                "flash_plugin_image_open.out_path",
                flash_ffi::flash_plugin_image_open(
                    core,
                    id.as_ptr(),
                    id.len(),
                    img.as_ptr(),
                    img.len(),
                    &raw mut img_info,
                    sz_i,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_plugin_command_run.out_action",
                flash_ffi::flash_plugin_command_run(
                    core,
                    id.as_ptr(),
                    id.len(),
                    b"run".as_ptr(),
                    3,
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_plugin_row_detail.out_list",
                flash_ffi::flash_plugin_row_detail(core, 1, 1, 0, ptr::null_mut(), e),
            ),
            (
                "flash_activate_plugin_action.out_action",
                flash_ffi::flash_activate_plugin_action(core, 1, 1, 0, 0, ptr::null_mut(), e),
            ),
        ]);
    }
}

fn null_outs_links(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let e = ptr::null_mut();
    // SAFETY: live core, NULL out pointers are the misuse under test.
    unsafe {
        covered.extend([
            (
                "flash_link_parse.out_list",
                flash_ffi::flash_link_parse(
                    core,
                    b"flash://search".as_ptr(),
                    14,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_link_item_block.out_block",
                flash_ffi::flash_link_item_block(
                    core,
                    b"commands:system.lock".as_ptr(),
                    20,
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_link_for.out_link",
                flash_ffi::flash_link_for(
                    core,
                    b"commands:system.lock".as_ptr(),
                    20,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_secret_fetch.out_run_id",
                flash_ffi::flash_secret_fetch(
                    core,
                    FlashStr {
                        ptr: b"1".as_ptr(),
                        len: 1,
                    },
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_passwords_unlock.out_run_id",
                flash_ffi::flash_passwords_unlock(
                    core,
                    FlashStr {
                        ptr: b"pw".as_ptr(),
                        len: 2,
                    },
                    ptr::null_mut(),
                    e,
                ),
            ),
        ]);
    }
}

fn null_outs_windows(core: *mut FlashCore, covered: &mut Vec<(&'static str, FlashStatus)>) {
    let e = ptr::null_mut();
    let r = |x, y, width, height| flash_ffi::FlashWindowRect {
        x,
        y,
        width,
        height,
    };
    let len = |value| flash_ffi::FlashWindowLength {
        value,
        unit: 0,
        reserved: 0,
    };
    let screen = flash_ffi::FlashWindowScreen {
        frame: r(0.0, 0.0, 1440.0, 900.0),
        visible: r(0.0, 25.0, 1440.0, 875.0),
        scale: 1.0,
    };
    let req = flash_ffi::FlashWindowRequest {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashWindowRequest>()).unwrap(),
        screen_count: 1,
        screens: &raw const screen,
        window: r(0.0, 25.0, 400.0, 300.0),
        window_token: 1,
        command: FlashStr {
            ptr: b"left_half".as_ptr(),
            len: 9,
        },
        layout_id: 0,
        entry: 0,
        reserved: 0,
    };
    let spec = flash_ffi::FlashWindowCommandSpec {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashWindowCommandSpec>()).unwrap(),
        anchor: 0,
        name: FlashStr {
            ptr: b"Half".as_ptr(),
            len: 4,
        },
        width: len(50.0),
        height: len(50.0),
        offset_x: len(0.0),
        offset_y: len(0.0),
    };
    let draft = flash_ffi::FlashWindowLayoutDraft {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashWindowLayoutDraft>()).unwrap(),
        others: 0,
        layout_id: 0,
        name: FlashStr {
            ptr: b"Desk".as_ptr(),
            len: 4,
        },
        screen_count: 1,
        window_count: 0,
        screens: &raw const screen,
        windows: ptr::null(),
    };
    let mut id: i64 = 0;
    let mut dropped: u32 = 0;
    let place_size = u32::try_from(size_of::<flash_ffi::FlashWindowPlacement>()).unwrap();
    // SAFETY: each call passes one NULL out-pointer and otherwise valid stack locals.
    unsafe {
        covered.extend([
            (
                "flash_window_place.out",
                flash_ffi::flash_window_place(core, &raw const req, ptr::null_mut(), place_size, e),
            ),
            (
                "flash_window_command_list.out_list",
                flash_ffi::flash_window_command_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_window_command_add.out_id",
                flash_ffi::flash_window_command_add(core, &raw const spec, ptr::null_mut(), e),
            ),
            (
                "flash_window_layout_save.out_id",
                flash_ffi::flash_window_layout_save(
                    core,
                    &raw const draft,
                    ptr::null_mut(),
                    &raw mut dropped,
                    e,
                ),
            ),
            (
                "flash_window_layout_save.out_dropped",
                flash_ffi::flash_window_layout_save(
                    core,
                    &raw const draft,
                    &raw mut id,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_window_layout_list.out_list",
                flash_ffi::flash_window_layout_list(core, ptr::null_mut(), e),
            ),
        ]);
    }
}

pub(super) fn null_with_length(c: &mut Case, core: *mut FlashCore) {
    null_len_text_args(c, core);
    null_len_batches_and_items(c, core);
}

fn null_len_text_args(c: &mut Case, core: *mut FlashCore) {
    let n: *const u8 = ptr::null();
    let t = b"x";
    let mut q = 0;
    let mut s = empty_str();
    let mut id = 0;
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: FlashStr { ptr: n, len: 3 },
        scope: 0,
        limit: 0,
        offset: 0,
        plugin: empty_str(),
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        filter: empty_str(),
        cursor: empty_str(),
    };
    raw_call!(c, "search text", |e| flash_ffi::flash_search(
        core,
        &raw const req,
        &raw mut q,
        e
    ));
    raw_call!(c, "setting key", |e| flash_ffi::flash_setting_get(
        core, n, 4, &raw mut s, e
    ));
    raw_call!(c, "setting value", |e| flash_ffi::flash_setting_set(
        core,
        b"core.learning".as_ptr(),
        13,
        n,
        4,
        e
    ));
    raw_call!(c, "quicklink name", |e| flash_ffi::flash_quicklink_add(
        core,
        n,
        2,
        t.as_ptr(),
        1,
        &raw mut id,
        e
    ));
    raw_call!(c, "alias", |e| flash_ffi::flash_alias_add(
        core,
        b"apps:x".as_ptr(),
        6,
        n,
        2,
        e
    ));
    raw_call!(c, "combo", |e| flash_ffi::flash_hotkey_set(
        core,
        b"apps:x".as_ptr(),
        6,
        n,
        2,
        e
    ));
    raw_call!(c, "snippet text", |e| flash_ffi::flash_snippet_add(
        core,
        t.as_ptr(),
        1,
        b"@@nl".as_ptr(),
        4,
        n,
        3,
        &raw mut id,
        e
    ));
    raw_call!(c, "flash_key_typed keys", |e| flash_ffi::flash_key_typed(
        core,
        FlashKeyKind::Char as u32,
        u32::from('a'),
        ptr::null_mut(),
        e
    ));
    raw_call!(c, "flash_log msg", |e| flash_ffi::flash_log(2, 0, n, 3, e));
}

fn null_len_batches_and_items(c: &mut Case, core: *mut FlashCore) {
    let n: *const u8 = ptr::null();
    let rec = change(FlashFileChangeKind::Created as u8, 0, (0, 3), (0, 0));
    let mut b1 = batch(std::slice::from_ref(&rec), b"/ab");
    b1.records = ptr::null();
    let mut b2 = batch(std::slice::from_ref(&rec), b"/ab");
    b2.text = ptr::null();
    let mut skipped = 0;
    let removed = [FlashStr { ptr: n, len: 2 }];
    raw_call!(c, "flash_apps_sync records", |e| {
        flash_ffi::flash_apps_sync(core, ptr::null(), 2, size_of::<FlashAppRecord>(), e)
    });
    raw_call!(c, "flash_apps_changed removed", |e| {
        flash_ffi::flash_apps_changed(
            core,
            ptr::null(),
            0,
            size_of::<FlashAppRecord>(),
            ptr::null(),
            2,
            e,
        )
    });
    raw_call!(c, "flash_apps_changed removed id", |e| {
        flash_ffi::flash_apps_changed(
            core,
            ptr::null(),
            0,
            size_of::<FlashAppRecord>(),
            removed.as_ptr(),
            1,
            e,
        )
    });
    raw_call!(c, "FlashFileBatch.records", |e| {
        flash_ffi::flash_files_changed(core, &raw const b1, &raw mut skipped, e)
    });
    raw_call!(c, "FlashFileBatch.text", |e| {
        flash_ffi::flash_files_changed(core, &raw const b2, &raw mut skipped, e)
    });
    raw_call!(c, "flash_pin_set item_key", |e| flash_ffi::flash_pin_set(
        core, n, 2, 0, e
    ));
    raw_call!(c, "flash_pin_remove item_key", |e| {
        flash_ffi::flash_pin_remove(core, n, 2, e)
    });
    raw_call!(c, "flash_suggestion_hide item_key", |e| {
        flash_ffi::flash_suggestion_hide(core, n, 2, e)
    });
}
