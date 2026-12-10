//! List blocks, plugin, home and fallback exports for the scenario player.

use std::ptr;
use std::sync::atomic::Ordering;

use flash_ffi::{
    FLASH_HOME_SECTIONS_V1_SIZE, FlashBlockSections, FlashCore, FlashError, FlashHomeRequest,
    FlashHomeSections, FlashListHeader, FlashListKind, FlashResultHeader, FlashStatus, FlashStr,
    FlashTextRef,
};

use super::{LISTS, Res, failed_value, finish, sentinel, str_pair, take_string};

/// A list block read in place: its records' text refs resolved and checked, then freed.
pub struct List {
    pub records: Vec<Vec<u8>>,
    bytes: Vec<u8>,
    text_offset: usize,
}

impl List {
    pub fn text(&self, r: FlashTextRef) -> String {
        let start = self.text_offset + r.offset as usize;
        String::from_utf8_lossy(&self.bytes[start..start + r.len as usize]).into_owned()
    }

    pub fn record<T: Copy>(&self, i: usize) -> T {
        assert!(self.records[i].len() >= size_of::<T>());
        // SAFETY: the record has at least `size_of::<T>()` bytes; read unaligned from a copy.
        unsafe { ptr::read_unaligned(self.records[i].as_ptr().cast::<T>()) }
    }
}

fn take_list(list: *mut FlashListHeader, want_kind: FlashListKind) -> Result<List, String> {
    LISTS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: a live list from the library, read before it is freed below.
    let (header, bytes) = unsafe {
        let h = &*list;
        (
            *h,
            std::slice::from_raw_parts(list.cast::<u8>(), h.total_len as usize).to_vec(),
        )
    };
    // SAFETY: freed exactly once.
    unsafe { flash_ffi::flash_list_free(list) };
    LISTS.fetch_sub(1, Ordering::Relaxed);
    if header.layout_version != flash_core::lists::LIST_LAYOUT_VERSION {
        return Err(format!("list layout_version {}", header.layout_version));
    }
    let head = size_of::<FlashListHeader>();
    let rs = header.record_size as usize;
    let end = head + rs * header.item_count as usize;
    if end > header.total_len as usize || (header.text_offset as usize) < end {
        return Err("list records run past the text area".into());
    }
    let mut records = Vec::new();
    for i in 0..header.item_count as usize {
        records.push(bytes[head + i * rs..head + (i + 1) * rs].to_vec());
    }
    let list = List {
        records,
        bytes,
        text_offset: header.text_offset as usize,
    };
    let want = want_kind as u32;
    if header.list_kind != want {
        return Err(format!("list kind {}, expected {want}", header.list_kind));
    }
    Ok(list)
}

/// A text ref lies inside the block's text area.
pub fn ref_ok(list: &List, r: FlashTextRef) -> Result<(), String> {
    if list.text_offset + r.offset as usize + r.len as usize > list.bytes.len() {
        return Err("a list text ref runs past total_len".into());
    }
    std::str::from_utf8(&list.bytes[list.text_offset + r.offset as usize..][..r.len as usize])
        .map_err(|_| "a list text is not UTF-8".to_owned())?;
    Ok(())
}

macro_rules! list_call {
    ($name:ident, $export:ident, $kind:expr) => {
        pub fn $name(core: *const FlashCore) -> Res<Option<List>> {
            let mut out: *mut FlashListHeader = sentinel();
            let mut err = ptr::null_mut();
            // SAFETY: valid outs.
            let status = unsafe { flash_ffi::$export(core, &raw mut out, &raw mut err) };
            let c = finish(status, err, stringify!($export))?;
            failed_value(
                &c,
                &(out as usize),
                &0,
                concat!(stringify!($export), " *out_list"),
            )?;
            if c.status != FlashStatus::Ok {
                return Ok((c, None));
            }
            Ok((c, Some(take_list(out, $kind)?)))
        }
    };
}

list_call!(
    quicklink_list,
    flash_quicklink_list,
    FlashListKind::Quicklinks
);
list_call!(alias_list, flash_alias_list, FlashListKind::Aliases);
list_call!(hotkey_list, flash_hotkey_list, FlashListKind::Hotkeys);
list_call!(snippet_list, flash_snippet_list, FlashListKind::Snippets);
list_call!(pin_list, flash_pin_list, FlashListKind::Pins);
list_call!(command_list, flash_command_list, FlashListKind::Commands);
list_call!(
    row_action_shortcuts,
    flash_row_action_shortcuts,
    FlashListKind::Shortcuts
);
list_call!(index_roots, flash_index_roots, FlashListKind::Roots);
list_call!(fallback_list, flash_fallback_list, FlashListKind::Fallbacks);
list_call!(plugin_list, flash_plugin_list, FlashListKind::Plugins);
list_call!(timer_list, flash_timer_list, FlashListKind::Timers);
list_call!(disabled_list, flash_disabled_list, FlashListKind::Disabled);
list_call!(root_sources, flash_root_sources, FlashListKind::RootSources);
list_call!(
    query_history,
    flash_query_history,
    FlashListKind::QueryHistory
);

pub fn processes_set(core: *const FlashCore, records: &[flash_ffi::FlashProcessRecord]) -> Res<()> {
    let mut err = ptr::null_mut();
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    // SAFETY: `records` lives for the call.
    let status = unsafe {
        flash_ffi::flash_processes_set(
            core,
            ptr,
            records.len(),
            size_of::<flash_ffi::FlashProcessRecord>(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_processes_set")?, ()))
}

pub fn snippet_render(
    core: *const FlashCore,
    text: &[u8],
    flags: u32,
    utc_offset_s: i32,
    date_words: &[u8],
) -> Res<Option<List>> {
    let mut err = ptr::null_mut();
    let mut block: *mut FlashListHeader = sentinel();
    let req = flash_ffi::FlashSnippetRenderRequest {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashSnippetRenderRequest>()).unwrap(),
        flags,
        utc_offset_s,
        reserved: 0,
        date_words: flash_ffi::FlashStr {
            ptr: if date_words.is_empty() {
                ptr::null()
            } else {
                date_words.as_ptr()
            },
            len: date_words.len(),
        },
        argument_values: ptr::null(),
        argument_count: 0,
        reserved2: 0,
    };
    // SAFETY: `text` and `date_words` live for the call; `block` and `err` are valid locals.
    let status = unsafe {
        flash_ffi::flash_snippet_render(
            core,
            text.as_ptr(),
            text.len(),
            &raw const req,
            &raw mut block,
            &raw mut err,
        )
    };
    let called = finish(status, err, "flash_snippet_render")?;
    let list = if called.status == FlashStatus::Ok {
        Some(take_list(block, FlashListKind::SnippetRender)?)
    } else {
        if !block.is_null() {
            return Err("flash_snippet_render failed without clearing *out_list".into());
        }
        None
    };
    Ok((called, list))
}

pub fn link_parse(core: *const FlashCore, url: &[u8]) -> Res<Option<List>> {
    let mut err = ptr::null_mut();
    let mut out: *mut FlashListHeader = sentinel();
    // SAFETY: `url` outlives the call; `out` and `err` are valid locals.
    let status = unsafe {
        flash_ffi::flash_link_parse(core, url.as_ptr(), url.len(), &raw mut out, &raw mut err)
    };
    let c = finish(status, err, "flash_link_parse")?;
    failed_value(&c, &(out as usize), &0, "flash_link_parse *out_list")?;
    if c.status != FlashStatus::Ok {
        return Ok((c, None));
    }
    Ok((c, Some(take_list(out, FlashListKind::Link)?)))
}

pub fn link_item_block(
    core: *const FlashCore,
    item_key: &[u8],
    text: &[u8],
) -> Res<Option<crate::scenario_player::recorder::Block>> {
    let mut err = ptr::null_mut();
    let mut block: *mut FlashResultHeader = sentinel();
    let text_ptr = if text.is_empty() {
        ptr::null()
    } else {
        text.as_ptr()
    };
    // SAFETY: `item_key` and `text` outlive the call; `block` and `err` are valid locals.
    let status = unsafe {
        flash_ffi::flash_link_item_block(
            core,
            item_key.as_ptr(),
            item_key.len(),
            text_ptr,
            text.len(),
            &raw mut block,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_link_item_block")?;
    failed_value(
        &c,
        &(block as usize),
        &0,
        "flash_link_item_block *out_block",
    )?;
    if c.status != FlashStatus::Ok {
        return Ok((c, None));
    }
    let taken = crate::scenario_player::recorder::take_block(block.cast())?;
    Ok((c, Some(taken)))
}

pub fn link_for(core: *const FlashCore, item_key: &[u8]) -> Res<String> {
    let mut out: FlashStr = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: `item_key` outlives the call; `out` and `err` are valid locals.
    let status = unsafe {
        flash_ffi::flash_link_for(
            core,
            item_key.as_ptr(),
            item_key.len(),
            &raw mut out,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_link_for")?;
    failed_value(&c, &str_pair(out), &(0, 0), "flash_link_for *out_link")?;
    Ok((c, take_string(out)?))
}

pub fn open_windows_set(
    core: *const FlashCore,
    records: &[flash_ffi::FlashOpenWindowRecord],
) -> Res<()> {
    let mut err = ptr::null_mut();
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    // SAFETY: `records` lives for the call.
    let status = unsafe {
        flash_ffi::flash_open_windows_set(
            core,
            ptr,
            records.len(),
            size_of::<flash_ffi::FlashOpenWindowRecord>(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_open_windows_set")?, ()))
}

pub fn contacts_set(core: *const FlashCore, records: &[flash_ffi::FlashContactRecord]) -> Res<()> {
    let mut err = ptr::null_mut();
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    // SAFETY: `records` and its `FlashStr` targets live for the call.
    let status = unsafe {
        flash_ffi::flash_contacts_set(
            core,
            ptr,
            records.len(),
            size_of::<flash_ffi::FlashContactRecord>(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_contacts_set")?, ()))
}

pub fn reminders_set(
    core: *const FlashCore,
    today_local_day: i32,
    now_local_minute: u32,
    default_list: &[u8],
    records: &[flash_ffi::FlashReminderRecord],
) -> Res<()> {
    let mut err = ptr::null_mut();
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    let feed = flash_ffi::FlashReminderFeed {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashReminderFeed>()).unwrap(),
        today_local_day,
        now_local_minute,
        default_list: flash_ffi::FlashStr {
            ptr: if default_list.is_empty() {
                ptr::null()
            } else {
                default_list.as_ptr()
            },
            len: default_list.len(),
        },
        records: ptr,
        count: records.len(),
        record_size: size_of::<flash_ffi::FlashReminderRecord>(),
    };
    // SAFETY: `feed`, `default_list`, and `records` outlive the call.
    let status = unsafe { flash_ffi::flash_reminders_set(core, &raw const feed, &raw mut err) };
    Ok((finish(status, err, "flash_reminders_set")?, ()))
}

pub fn app_notes_set(
    core: *const FlashCore,
    today_local_day: i32,
    now_local_minute: u32,
    default_folder: &[u8],
    records: &[flash_ffi::FlashAppNoteRecord],
) -> Res<()> {
    let mut err = ptr::null_mut();
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    let feed = flash_ffi::FlashAppNoteFeed {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashAppNoteFeed>()).unwrap(),
        today_local_day,
        now_local_minute,
        default_folder: flash_ffi::FlashStr {
            ptr: if default_folder.is_empty() {
                ptr::null()
            } else {
                default_folder.as_ptr()
            },
            len: default_folder.len(),
        },
        records: ptr,
        count: records.len(),
        record_size: size_of::<flash_ffi::FlashAppNoteRecord>(),
    };
    // SAFETY: `feed`, `default_folder`, and `records` outlive the call.
    let status = unsafe { flash_ffi::flash_app_notes_set(core, &raw const feed, &raw mut err) };
    Ok((finish(status, err, "flash_app_notes_set")?, ()))
}

pub fn menu_items_set(
    core: *const FlashCore,
    icon_key: &[u8],
    records: &[flash_ffi::FlashMenuItemRecord],
) -> Res<()> {
    let mut err = ptr::null_mut();
    let icon_ptr = if icon_key.is_empty() {
        ptr::null()
    } else {
        icon_key.as_ptr()
    };
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    // SAFETY: `icon_key` and `records` live for the call.
    let status = unsafe {
        flash_ffi::flash_menu_items_set(
            core,
            icon_ptr,
            icon_key.len(),
            ptr,
            records.len(),
            size_of::<flash_ffi::FlashMenuItemRecord>(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_menu_items_set")?, ()))
}

pub fn lookup_answer(core: *const FlashCore, answer: &flash_ffi::FlashLookupAnswer) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: `answer` and its slices live for the call.
    let status = unsafe { flash_ffi::flash_lookup_answer(core, answer, &raw mut err) };
    Ok((finish(status, err, "flash_lookup_answer")?, ()))
}

pub fn lookup_clear(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid core pointer.
    let status = unsafe { flash_ffi::flash_lookup_clear(core, &raw mut err) };
    Ok((finish(status, err, "flash_lookup_clear")?, ()))
}

pub fn audio_devices_set(
    core: *const FlashCore,
    records: &[flash_ffi::FlashAudioDeviceRecord],
) -> Res<()> {
    let mut err = ptr::null_mut();
    let ptr = if records.is_empty() {
        ptr::null()
    } else {
        records.as_ptr()
    };
    // SAFETY: `records` lives for the call.
    let status = unsafe {
        flash_ffi::flash_audio_devices_set(
            core,
            ptr,
            records.len(),
            size_of::<flash_ffi::FlashAudioDeviceRecord>(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_audio_devices_set")?, ()))
}

pub fn timer_edit(core: *const FlashCore, id: u64, edit: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid core and out_err.
    let status = unsafe { flash_ffi::flash_timer_edit(core, id, edit, &raw mut err) };
    Ok((finish(status, err, "flash_timer_edit")?, ()))
}

/// One of the calls that take a text and an error out: install a folder, remove a plugin.
pub fn plugin_text_call(
    core: *const FlashCore,
    text: &[u8],
    call: unsafe extern "C" fn(
        *const FlashCore,
        *const u8,
        usize,
        *mut *mut FlashError,
    ) -> FlashStatus,
    name: &str,
) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the text outlives the call.
    let status = unsafe { call(core, text.as_ptr(), text.len(), &raw mut err) };
    Ok((finish(status, err, name)?, ()))
}

pub fn plugin_set_enabled(core: *const FlashCore, id: &[u8], enabled: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the id outlives the call.
    let status = unsafe {
        flash_ffi::flash_plugin_set_enabled(core, id.as_ptr(), id.len(), enabled, &raw mut err)
    };
    Ok((finish(status, err, "flash_plugin_set_enabled")?, ()))
}

/// `flash_block_sections` for one delivered block: `[struct_size, results, files, fallbacks, pinned]`. On
/// failure every byte must be zero.
pub fn block_sections(core: *const FlashCore, query_no: u64, block_no: u64) -> Res<[u32; 5]> {
    let mut out: FlashBlockSections = sentinel();
    let mut err = ptr::null_mut();
    let out_size = u32::try_from(size_of::<FlashBlockSections>()).unwrap();
    // SAFETY: valid outs.
    let status = unsafe {
        flash_ffi::flash_block_sections(
            core,
            query_no,
            block_no,
            &raw mut out,
            out_size,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_block_sections")?;
    let numbers = [
        out.struct_size,
        out.results,
        out.files,
        out.fallbacks,
        out.pinned,
    ];
    failed_value(&c, &numbers, &[0; 5], "flash_block_sections *out")?;
    Ok((c, numbers))
}

/// One row's action list, copied and freed.
pub fn row_actions(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
) -> Res<Option<List>> {
    let mut out: *mut FlashListHeader = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe {
        flash_ffi::flash_row_actions(core, query_no, block_no, row, &raw mut out, &raw mut err)
    };
    let c = finish(status, err, "flash_row_actions")?;
    failed_value(&c, &(out as usize), &0, "flash_row_actions *out_list")?;
    if c.status != FlashStatus::Ok {
        return Ok((c, None));
    }
    Ok((c, Some(take_list(out, FlashListKind::RowActions)?)))
}

pub fn clip_get(core: *const FlashCore, id: &[u8]) -> Res<Option<List>> {
    let mut out: *mut FlashListHeader = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs; `id` outlives the call.
    let status = unsafe {
        flash_ffi::flash_clip_get(core, id.as_ptr(), id.len(), &raw mut out, &raw mut err)
    };
    let c = finish(status, err, "flash_clip_get")?;
    failed_value(&c, &(out as usize), &0, "flash_clip_get *out_list")?;
    if c.status != FlashStatus::Ok {
        return Ok((c, None));
    }
    Ok((c, Some(take_list(out, FlashListKind::Clip)?)))
}

/// `FlashHomeRequest` without `fill_rows`: the first version's byte size.
const HOME_REQUEST_V1_SIZE: u32 = 12;

/// One `flash_home` call: the copied block (freed) and the five section numbers. On failure the
/// block out must be NULL and all section bytes zero.
pub fn home(
    core: *const FlashCore,
    suggestion_limit: u32,
    flags: u32,
    fill_rows: Option<u32>,
) -> Res<Option<(crate::scenario_player::recorder::Block, [u32; 5])>> {
    // Without fill_rows the request and the sections are the first versions' sizes, so an older
    // app's call is what every other scenario plays.
    let (req_size, out_size) = if fill_rows.is_some() {
        (
            u32::try_from(size_of::<FlashHomeRequest>()).unwrap(),
            u32::try_from(size_of::<FlashHomeSections>()).unwrap(),
        )
    } else {
        (HOME_REQUEST_V1_SIZE, FLASH_HOME_SECTIONS_V1_SIZE)
    };
    let req = FlashHomeRequest {
        struct_size: req_size,
        suggestion_limit,
        flags,
        fill_rows: fill_rows.unwrap_or(0),
    };
    let mut block: *mut FlashResultHeader = sentinel();
    let mut sections: FlashHomeSections = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: a valid request and outs; the sections out holds `out_size` bytes.
    let status = unsafe {
        flash_ffi::flash_home(
            core,
            &raw const req,
            &raw mut block,
            &raw mut sections,
            out_size,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_home")?;
    let numbers = [
        sections.struct_size,
        sections.flash_rows,
        sections.pinned,
        sections.suggested,
        if out_size == u32::try_from(size_of::<FlashHomeSections>()).unwrap() {
            sections.commands
        } else {
            0
        },
    ];
    failed_value(&c, &(block as usize), &0, "flash_home *out_block")?;
    failed_value(
        &c,
        &[numbers[0], numbers[1], numbers[2], numbers[3]],
        &[0; 4],
        "flash_home *out_sections",
    )?;
    if c.status != FlashStatus::Ok {
        return Ok((c, None));
    }
    if numbers[0] != out_size {
        return Err(format!("flash_home wrote struct_size {}", numbers[0]));
    }
    let taken = crate::scenario_player::recorder::take_block(block.cast())?;
    Ok((c, Some((taken, numbers))))
}

/// The item key behind one row, copied and freed.
pub fn row_item_key(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) -> Res<String> {
    let mut out: FlashStr = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe {
        flash_ffi::flash_row_item_key(core, query_no, block_no, row, &raw mut out, &raw mut err)
    };
    let c = finish(status, err, "flash_row_item_key")?;
    failed_value(&c, &str_pair(out), &(0, 0), "flash_row_item_key *out_key")?;
    if c.status != FlashStatus::Ok {
        return Ok((c, String::new()));
    }
    Ok((c, take_string(out)?))
}

pub fn pin_set(core: *const FlashCore, item_key: &[u8], position: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the key outlives the call.
    let status = unsafe {
        flash_ffi::flash_pin_set(
            core,
            item_key.as_ptr(),
            item_key.len(),
            position,
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_pin_set")?, ()))
}

pub fn fallback_edit(core: *const FlashCore, item_key: &[u8], edit: u32, position: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the key outlives the call.
    let status = unsafe {
        flash_ffi::flash_fallback_edit(
            core,
            item_key.as_ptr(),
            item_key.len(),
            edit,
            position,
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_fallback_edit")?, ()))
}

pub fn suggestion_unhide_all(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_suggestion_unhide_all(core, &raw mut err) };
    Ok((finish(status, err, "flash_suggestion_unhide_all")?, ()))
}

pub fn calc_history_delete(core: *const FlashCore, item_key: &[u8]) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: `item_key` lives for the call.
    let status = unsafe {
        flash_ffi::flash_calc_history_delete(core, item_key.as_ptr(), item_key.len(), &raw mut err)
    };
    Ok((finish(status, err, "flash_calc_history_delete")?, ()))
}

pub fn calc_history_clear(core: *const FlashCore) -> Res<u64> {
    let mut out = 0xAA55_AA55_AA55_AA55_u64;
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_calc_history_clear(core, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_calc_history_clear")?;
    failed_value(&c, &out, &0, "flash_calc_history_clear *out_removed")?;
    Ok((c, out))
}
