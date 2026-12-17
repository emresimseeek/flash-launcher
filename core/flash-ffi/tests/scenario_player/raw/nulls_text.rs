//! NULL out-parameter checks for text tools 2, arguments, QR, and import/export/backup exports.

use std::ptr;

use flash_ffi::{
    FlashCore, FlashImportCounts, FlashImportFile, FlashImportRequest, FlashListHeader,
    FlashQuicklinkInput, FlashSnippetInput, FlashSnippetRenderRequest, FlashStatus,
};

use super::{empty_str, fs};

#[expect(
    clippy::too_many_lines,
    reason = "checks every text-tools FFI null-out parameter"
)]
pub(super) fn null_outs_text_tools(
    core: *mut FlashCore,
    covered: &mut Vec<(&'static str, FlashStatus)>,
) {
    let e = ptr::null_mut();
    let sn_in = FlashSnippetInput {
        struct_size: u32::try_from(size_of::<FlashSnippetInput>()).unwrap(),
        reserved: 0,
        id: 0,
        name: fs(b"n"),
        keyword: fs(b";k"),
        text: fs(b"t"),
        tags: empty_str(),
    };
    let ql_in = FlashQuicklinkInput {
        struct_size: u32::try_from(size_of::<FlashQuicklinkInput>()).unwrap(),
        reserved: 0,
        id: 0,
        name: fs(b"n"),
        link: fs(b"https://example.com"),
        open_with: empty_str(),
        tags: empty_str(),
        opens_in: 0,
        reserved2: 0,
        flags: 0,
        reserved3: 0,
    };
    let render_req = FlashSnippetRenderRequest {
        struct_size: u32::try_from(size_of::<FlashSnippetRenderRequest>()).unwrap(),
        flags: 0,
        utc_offset_s: 0,
        reserved: 0,
        date_words: empty_str(),
        argument_values: ptr::null(),
        argument_count: 0,
        reserved2: 0,
    };
    let file = FlashImportFile {
        name: fs(b"a.json"),
        bytes: flash_ffi::FlashBytes {
            ptr: b"[]".as_ptr(),
            len: 2,
        },
    };
    let import_req = FlashImportRequest {
        struct_size: u32::try_from(size_of::<FlashImportRequest>()).unwrap(),
        source: flash_ffi::FlashImportSource::File as u32,
        files: &raw const file,
        file_count: 1,
    };
    let mut kind_out = 0_u32;
    let mut target_out = empty_str();
    let mut counts_out = FlashImportCounts::default();
    let mut list_out: *mut FlashListHeader = ptr::null_mut();

    // SAFETY: live core and valid inputs; each call passes a NULL out pointer under test.
    unsafe {
        covered.extend([
            (
                "flash_snippet_put.out_id",
                flash_ffi::flash_snippet_put(core, &raw const sn_in, ptr::null_mut(), e),
            ),
            (
                "flash_quicklink_put.out_id",
                flash_ffi::flash_quicklink_put(core, &raw const ql_in, ptr::null_mut(), e),
            ),
            (
                "flash_link_target.out_kind",
                flash_ffi::flash_link_target(
                    core,
                    b"https://x".as_ptr(),
                    9,
                    ptr::null_mut(),
                    &raw mut target_out,
                    e,
                ),
            ),
            (
                "flash_link_target.out_target",
                flash_ffi::flash_link_target(
                    core,
                    b"https://x".as_ptr(),
                    9,
                    &raw mut kind_out,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_item_arguments.out_list",
                flash_ffi::flash_item_arguments(
                    core,
                    b"commands:text.qr_code".as_ptr(),
                    21,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_quicklink_render.out_list",
                flash_ffi::flash_quicklink_render(
                    core,
                    1,
                    &raw const render_req,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_clip_recent_windows.out_list",
                flash_ffi::flash_clip_recent_windows(core, ptr::null_mut(), e),
            ),
            (
                "flash_clip_delete_recent.out_removed",
                flash_ffi::flash_clip_delete_recent(core, 60_000, ptr::null_mut(), e),
            ),
            (
                "flash_qr_encode.out_list",
                flash_ffi::flash_qr_encode(b"hi".as_ptr(), 2, ptr::null_mut(), e),
            ),
            (
                "flash_import_preview.out_counts",
                flash_ffi::flash_import_preview(
                    core,
                    &raw const import_req,
                    ptr::null_mut(),
                    &raw mut list_out,
                    e,
                ),
            ),
            (
                "flash_import_preview.out_list",
                flash_ffi::flash_import_preview(
                    core,
                    &raw const import_req,
                    &raw mut counts_out,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_import_apply.out_counts",
                flash_ffi::flash_import_apply(
                    core,
                    &raw const import_req,
                    ptr::null_mut(),
                    &raw mut list_out,
                    e,
                ),
            ),
            (
                "flash_import_apply.out_list",
                flash_ffi::flash_import_apply(
                    core,
                    &raw const import_req,
                    &raw mut counts_out,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_export.out_list",
                flash_ffi::flash_export(
                    core,
                    flash_ffi::FlashExportKind::SnippetsJson as u32,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_backup_restore.out_counts",
                flash_ffi::flash_backup_restore(core, b"{}".as_ptr(), 2, ptr::null_mut(), e),
            ),
            (
                "flash_web_check.out",
                flash_ffi::flash_web_check(
                    core,
                    b"https://example.com".as_ptr(),
                    19,
                    ptr::null_mut(),
                    24,
                    e,
                ),
            ),
            (
                "flash_web_actions.out_list",
                flash_ffi::flash_web_actions(core, 0, ptr::null_mut(), e),
            ),
            (
                "flash_web_history_clear.out_removed",
                flash_ffi::flash_web_history_clear(core, ptr::null_mut(), e),
            ),
            (
                "flash_address_bar_url.out_url",
                flash_ffi::flash_address_bar_url(
                    core,
                    b"example.com".as_ptr(),
                    11,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_screenshots_latest.out_action",
                flash_ffi::flash_screenshots_latest(
                    core,
                    ptr::null(),
                    0,
                    size_of::<flash_ffi::FlashScreenshotRecord>(),
                    b"paste".as_ptr(),
                    5,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_image_text_recognized.out_action",
                flash_ffi::flash_image_text_recognized(
                    core,
                    1,
                    flash_ffi::FlashImageTextStatus::Read as u32,
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    e,
                ),
            ),
            (
                "flash_calendar_accounts.out_list",
                flash_ffi::flash_calendar_accounts(core, ptr::null_mut(), e),
            ),
            (
                "flash_calendar_list.out_list",
                flash_ffi::flash_calendar_list(core, 0, ptr::null_mut(), e),
            ),
            (
                "flash_calendar_events.out_list",
                flash_ffi::flash_calendar_events(core, ptr::null_mut(), e),
            ),
            (
                "flash_notes_list.out_list",
                flash_ffi::flash_notes_list(core, ptr::null_mut(), e),
            ),
            (
                "flash_notes_save.out_id",
                flash_ffi::flash_notes_save(core, ptr::null(), ptr::null_mut(), e),
            ),
            (
                "flash_notes_export_md.out_md",
                flash_ffi::flash_notes_export_md(core, b"id".as_ptr(), 2, ptr::null_mut(), e),
            ),
            (
                "flash_tasks_list.out_list",
                flash_ffi::flash_tasks_list(core, 0, ptr::null_mut(), e),
            ),
            (
                "flash_tasks_save.out_id",
                flash_ffi::flash_tasks_save(core, ptr::null(), ptr::null_mut(), e),
            ),
            (
                "flash_tasks_toggle.out_completed",
                flash_ffi::flash_tasks_toggle(core, b"id".as_ptr(), 2, ptr::null_mut(), e),
            ),
            (
                "flash_focus_state_json.out_json",
                flash_ffi::flash_focus_state_json(core, ptr::null_mut(), e),
            ),
            (
                "flash_focus_command_json.out_json",
                flash_ffi::flash_focus_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_dictation_command_json.out_json",
                flash_ffi::flash_dictation_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_ai_state_json.out_json",
                flash_ffi::flash_ai_state_json(core, ptr::null_mut(), e),
            ),
            (
                "flash_ai_command_json.out_json",
                flash_ffi::flash_ai_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_mcp_state_json.out_json",
                flash_ffi::flash_mcp_state_json(core, ptr::null_mut(), e),
            ),
            (
                "flash_mcp_command_json.out_json",
                flash_ffi::flash_mcp_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_browser_state_json.out_json",
                flash_ffi::flash_browser_state_json(core, ptr::null_mut(), e),
            ),
            (
                "flash_browser_command_json.out_json",
                flash_ffi::flash_browser_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_studio_state_json.out_json",
                flash_ffi::flash_studio_state_json(core, ptr::null_mut(), e),
            ),
            (
                "flash_studio_command_json.out_json",
                flash_ffi::flash_studio_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_migrator_command_json.out_json",
                flash_ffi::flash_migrator_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
            (
                "flash_agents_state_json.out_json",
                flash_ffi::flash_agents_state_json(core, ptr::null_mut(), e),
            ),
            (
                "flash_agents_command_json.out_json",
                flash_ffi::flash_agents_command_json(core, fs(b"{}"), ptr::null_mut(), e),
            ),
        ]);
    }
}
