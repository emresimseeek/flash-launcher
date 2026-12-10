//! The fallback rows across the C bridge: `FlashConfig.flags`, `flash_block_sections`,
//! `flash_fallback_list`, the `SEARCH_LIST` action and `FlashHomeRequest.fill_rows`.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use crate::common;

use std::ptr;

use common::{
    Ev, Events, add_quicklink, block_no, collect_events, config, flash_str, fs, owned_app, search,
    status, sync, take_error, temp_dir, wait_results,
};
use flash_ffi::{
    FLASH_CONFIG_FLAG_FALLBACKS, FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES, FLASH_FALLBACK_FLAG_HIDDEN,
    FLASH_PLUGIN_FALLBACKS, FlashAction, FlashActionKind, FlashBlockSections, FlashConfig,
    FlashCore, FlashFallbackEdit, FlashFallbackRecord, FlashHomeRequest, FlashHomeSections,
    FlashListHeader, FlashListKind, FlashRecordKind, FlashResultHeader, FlashStatus, FlashTextRef,
    flash_activate, flash_block_sections, flash_core_free, flash_core_new, flash_fallback_edit,
    flash_fallback_list, flash_home, flash_list_free, flash_results_free, flash_string_free,
};

const INVALID: (FlashStatus, u32) = (FlashStatus::InvalidArgument, 1);

/// A core with `flags` whose events land in the returned receiver; free the core before the box.
fn flagged_core(
    name: &str,
    flags: u64,
) -> (*mut FlashCore, Box<Events>, std::sync::mpsc::Receiver<Ev>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(Events {
        tx: std::sync::Mutex::new(tx),
    });
    let dir = temp_dir(name);
    let dir = dir.to_str().unwrap();
    let mut cfg = config(
        dir,
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags = flags;
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: every pointer is valid for the call, `dir` outlives it.
    let s = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    (core, events, rx)
}

fn sections(core: *const FlashCore, q: u64, b: u64) -> Result<[u32; 4], (FlashStatus, u32)> {
    let mut out = FlashBlockSections {
        struct_size: 0xAAAA_AAAA,
        results: 0xAAAA_AAAA,
        files: 0xAAAA_AAAA,
        fallbacks: 0xAAAA_AAAA,
        pinned: 0xAAAA_AAAA,
    };
    let mut err = ptr::null_mut();
    // SAFETY: a live core and valid locals.
    let s = unsafe { flash_block_sections(core, q, b, &raw mut out, 16, &raw mut err) };
    let got = [out.struct_size, out.results, out.files, out.fallbacks];
    if s == FlashStatus::Ok {
        Ok(got)
    } else {
        assert_eq!(got, [0; 4], "a failed call leaves zeros");
        Err(status(s, err))
    }
}

/// The fallback list as `(item_key, title, kind, flags)`.
fn fallback_list(core: *const FlashCore) -> Vec<(String, String, u32, u32)> {
    let mut list: *mut FlashListHeader = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: a live core and valid locals.
    let s = unsafe { flash_fallback_list(core, &raw mut list, &raw mut err) };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    // SAFETY: the block the call wrote, read within its bounds and freed once below.
    unsafe {
        let h = &*list;
        assert_eq!(h.list_kind, FlashListKind::Fallbacks as u32);
        assert_eq!(h.record_size as usize, size_of::<FlashFallbackRecord>());
        let base = list.cast::<u8>();
        let text = |r: FlashTextRef| {
            let at = base.add(h.text_offset as usize + r.offset as usize);
            String::from_utf8(std::slice::from_raw_parts(at, r.len as usize).to_vec()).unwrap()
        };
        let out = (0..h.item_count as usize)
            .map(|i| {
                // Unaligned: a record is read where the block holds it.
                let rec = base
                    .add(size_of::<FlashListHeader>() + i * h.record_size as usize)
                    .cast::<FlashFallbackRecord>()
                    .read_unaligned();
                (text(rec.item_key), text(rec.title), rec.kind, rec.flags)
            })
            .collect();
        flash_list_free(list);
        out
    }
}

fn plugins(ev: &Ev) -> Vec<u16> {
    match ev {
        Ev::Results { plugins, .. } => plugins.clone(),
        _ => Vec::new(),
    }
}

#[test]
fn config_flags_are_read_from_56_bytes_and_unknown_bits_refused() {
    let dir = temp_dir("config-flags");
    let dir = dir.to_str().unwrap();
    let make = |size: u32, flags: u64, flags2: u64| {
        let mut cfg: FlashConfig = config(dir, None, ptr::null_mut());
        cfg.struct_size = size;
        cfg.flags = flags;
        cfg.flags2 = flags2;
        let mut core = ptr::null_mut();
        let mut err = ptr::null_mut();
        // SAFETY: valid locals that outlive the call.
        let s = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
        let got = status(s, err);
        if !core.is_null() {
            // SAFETY: a core this test made, freed once.
            unsafe { flash_core_free(core) };
        }
        got
    };
    assert_eq!(
        make(56, FLASH_CONFIG_FLAG_FALLBACKS, u64::MAX),
        (FlashStatus::Ok, 0)
    );
    assert_eq!(
        make(112, FLASH_CONFIG_FLAG_FALLBACKS, u64::MAX),
        (FlashStatus::Ok, 0)
    );
    assert_eq!(make(56, 1 << 63, 0), INVALID, "an unknown bit is refused");
    assert_eq!(
        make(120, 0, flash_ffi::FLASH_CONFIG_FLAG2_REMINDERS),
        (FlashStatus::Ok, 0)
    );
    assert_eq!(
        make(
            120,
            0,
            flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTES | flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTE_CREATE
        ),
        (FlashStatus::Ok, 0)
    );
    assert_eq!(
        make(120, 0, flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTE_CREATE),
        INVALID,
        "app_note_create without app_notes is refused"
    );
    assert_eq!(
        make(120, 0, 1 << 63),
        INVALID,
        "an unknown flags2 bit is refused"
    );
    // A 48-byte config reads no flags, whatever its memory holds past 48.
    assert_eq!(make(48, u64::MAX, u64::MAX), (FlashStatus::Ok, 0));
}

#[test]
fn a_root_block_ends_with_the_fallback_rows_and_reports_its_parts() {
    let (core, events, rx) = flagged_core("fallback-rows", FLASH_CONFIG_FLAG_FALLBACKS);
    sync(core, &[owned_app("com.example.zqx", "Zqxapp")]);
    let q = search(core, "zq").unwrap();
    let ev = wait_results(&rx, q);
    let b = block_no(&ev);
    assert_eq!(
        plugins(&ev),
        [1, FLASH_PLUGIN_FALLBACKS, FLASH_PLUGIN_FALLBACKS]
    );
    assert_eq!(sections(core, q, b), Ok([16, 1, 0, 2]));
    // The fallback row hands the text to the files scope.
    let mut action = FlashAction {
        kind: 0xAA,
        arg: fs(""),
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core and locals.
    let s = unsafe { flash_activate(core, q, b, 1, 0, &raw mut action, &raw mut err) };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    assert_eq!(action.kind, FlashActionKind::SearchList as u32);
    assert_eq!(flash_str(action.arg), "files\nzq");
    // SAFETY: the app owns the argument and frees it once.
    unsafe { flash_string_free(action.arg) };
    // A superseded block is not found.
    let q2 = search(core, "zqx").unwrap();
    let _ = wait_results(&rx, q2);
    assert_eq!(
        sections(core, q, b),
        Err((FlashStatus::NotFound, 2)),
        "a superseded query"
    );
    // SAFETY: freed once, before its events box.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn block_sections_refuses_bad_arguments_and_home_blocks() {
    let (core, events, _rx) = flagged_core("sections-bad", FLASH_CONFIG_FLAG_FALLBACKS);
    let mut out = [0xAA_u8; 16];
    let mut err = ptr::null_mut();
    // SAFETY: NULL on purpose; the other pointers are valid locals.
    let s = unsafe {
        flash_block_sections(ptr::null(), 1, 1, out.as_mut_ptr().cast(), 16, &raw mut err)
    };
    assert_eq!(status(s, err), INVALID);
    assert_eq!(out, [0; 16], "zeroed for out_size bytes");
    let mut out = [0xAA_u8; 16];
    // SAFETY: as above.
    let s = unsafe { flash_block_sections(core, 1, 1, out.as_mut_ptr().cast(), 15, &raw mut err) };
    assert_eq!(status(s, err), INVALID, "out_size 15");
    assert_eq!(&out[..15], &[0; 15]);
    assert_eq!(out[15], 0xAA, "nothing past out_size");
    // SAFETY: as above.
    let s = unsafe { flash_block_sections(core, 1, 1, ptr::null_mut(), 16, &raw mut err) };
    assert_eq!(status(s, err), INVALID);
    // An empty-window block gives its parts through flash_home.
    let req = FlashHomeRequest {
        struct_size: u32::try_from(size_of::<FlashHomeRequest>()).unwrap(),
        suggestion_limit: 0,
        flags: 0,
        fill_rows: 0,
    };
    let mut block: *mut FlashResultHeader = ptr::null_mut();
    let mut parts = FlashHomeSections::default();
    // SAFETY: valid locals.
    let s = unsafe {
        flash_home(
            core,
            &raw const req,
            &raw mut block,
            &raw mut parts,
            u32::try_from(size_of::<FlashHomeSections>()).unwrap(),
            &raw mut err,
        )
    };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    // SAFETY: the live block flash_home wrote.
    let (q, b) = unsafe { ((*block).query_no, (*block).block_no) };
    assert_eq!(sections(core, q, b), Err(INVALID));
    // SAFETY: each freed once, the core before its events box.
    unsafe {
        flash_results_free(block);
        flash_core_free(core);
    }
    drop(events);
}

#[test]
fn the_fallback_list_flags_hidden_entries_and_shows_every_returned_edit() {
    let (core, events, _rx) = flagged_core("fallback-list", 0);
    let id = add_quicklink(core, "Web", "https://web.test/?q={query}").unwrap();
    let _plain = add_quicklink(core, "Plain", "https://plain.test/").unwrap();
    let key = format!("quicklinks:{id}");
    let entries = fallback_list(core);
    let keys: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        keys,
        [
            "commands:files.search",
            "commands:clipboard.history",
            key.as_str()
        ],
        "listed without the flag, the new quicklink at once"
    );
    assert_eq!(entries[2].1, "Web");
    assert_eq!(entries[2].2, FlashRecordKind::Quicklink as u32);
    assert_eq!(entries[0].2, FlashRecordKind::Command as u32);
    let value = "[\"commands:files.search\"]";
    let path = "fallbacks.hidden";
    let mut err = ptr::null_mut();
    // SAFETY: a live core and valid locals.
    let s = unsafe {
        flash_ffi::flash_setting_set(
            core,
            path.as_ptr(),
            path.len(),
            value.as_ptr(),
            value.len(),
            &raw mut err,
        )
    };
    assert_eq!(status(s, err), (FlashStatus::Ok, 0));
    let after = fallback_list(core);
    let last = after.last().unwrap();
    assert_eq!(
        (last.0.as_str(), last.3),
        ("commands:files.search", FLASH_FALLBACK_FLAG_HIDDEN)
    );
    // SAFETY: NULL outs on purpose.
    let s = unsafe { flash_fallback_list(core, ptr::null_mut(), &raw mut err) };
    assert_eq!(status(s, err), INVALID);
    let mut out: *mut FlashListHeader = 0xAA as *mut FlashListHeader;
    // SAFETY: a NULL core on purpose.
    let s = unsafe { flash_fallback_list(ptr::null(), &raw mut out, &raw mut err) };
    assert_eq!(status(s, err), INVALID);
    assert!(out.is_null(), "reset on failure");
    // SAFETY: freed once, before its events box.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn the_home_commands_need_fill_rows() {
    let (core, events, _rx) = flagged_core("home-fill", 0);
    let home = |fill_rows: u32| {
        let req = FlashHomeRequest {
            struct_size: u32::try_from(size_of::<FlashHomeRequest>()).unwrap(),
            suggestion_limit: 0,
            flags: 0,
            fill_rows,
        };
        let mut block: *mut FlashResultHeader = ptr::null_mut();
        let mut parts = FlashHomeSections::default();
        let mut err = ptr::null_mut();
        // SAFETY: valid locals.
        let s = unsafe {
            flash_home(
                core,
                &raw const req,
                &raw mut block,
                &raw mut parts,
                20,
                &raw mut err,
            )
        };
        let got = status(s, err);
        if !block.is_null() {
            // SAFETY: freed once.
            unsafe { flash_results_free(block) };
        }
        (got, parts)
    };
    let (s, parts) = home(8);
    assert_eq!(s, (FlashStatus::Ok, 0));
    assert_eq!(
        (parts.struct_size, parts.flash_rows, parts.commands),
        (20, 1, 7)
    );
    let (_, parts) = home(0);
    assert_eq!(parts.commands, 0);
    assert_eq!(home(65).0, INVALID);
    // SAFETY: freed once, before its events box.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn seeding_needs_its_flag() {
    let open = |dir: &str, flags: u64| {
        let mut cfg = config(dir, None, ptr::null_mut());
        cfg.flags = flags;
        let mut core = ptr::null_mut();
        let mut err = ptr::null_mut();
        // SAFETY: valid locals.
        let s = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
        assert_eq!(status(s, err), (FlashStatus::Ok, 0));
        core
    };
    let titles = |core: *mut FlashCore| -> Vec<String> {
        fallback_list(core).into_iter().map(|e| e.1).collect()
    };
    let plain = temp_dir("seed-ffi-off");
    let core = open(plain.to_str().unwrap(), 0);
    assert_eq!(
        titles(core),
        ["Search Files", "Clipboard History"],
        "no flag, no seed"
    );
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
    let seeded = temp_dir("seed-ffi");
    let dir = seeded.to_str().unwrap();
    // Freeing joins the seed worker, so the next start reads what it wrote.
    // SAFETY: each core freed once.
    unsafe { flash_core_free(open(dir, FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES)) };
    let core = open(dir, 0);
    assert_eq!(
        titles(core),
        [
            "Search Files",
            "Clipboard History",
            "Google Search",
            "DuckDuckGo Search"
        ]
    );
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

fn edit(
    core: *const FlashCore,
    key: &str,
    kind: FlashFallbackEdit,
    position: u32,
) -> (FlashStatus, u32) {
    let mut err = ptr::null_mut();
    // SAFETY: a live (or NULL on purpose) core and valid locals.
    let s = unsafe {
        flash_fallback_edit(
            core,
            key.as_ptr(),
            key.len(),
            kind as u32,
            position,
            &raw mut err,
        )
    };
    status(s, err)
}

fn shown_keys(core: *const FlashCore) -> Vec<String> {
    fallback_list(core)
        .into_iter()
        .filter(|e| e.3 & FLASH_FALLBACK_FLAG_HIDDEN == 0)
        .map(|e| e.0)
        .collect()
}

#[test]
fn fallback_edits_move_remove_and_add_back_through_the_bridge() {
    let (core, events, _rx) = flagged_core("fallback-edit", 0);
    let id = add_quicklink(core, "Web", "https://web.test/?q={query}").unwrap();
    let web = format!("quicklinks:{id}");
    let ok = (FlashStatus::Ok, 0);
    assert_eq!(edit(core, &web, FlashFallbackEdit::Move, 0), ok);
    assert_eq!(
        shown_keys(core),
        [
            web.as_str(),
            "commands:files.search",
            "commands:clipboard.history"
        ]
    );
    assert_eq!(
        edit(core, "commands:files.search", FlashFallbackEdit::Remove, 0),
        ok
    );
    assert_eq!(
        shown_keys(core),
        [web.as_str(), "commands:clipboard.history"]
    );
    assert_eq!(
        edit(core, "commands:files.search", FlashFallbackEdit::Add, 0),
        ok
    );
    assert_eq!(
        shown_keys(core),
        [
            web.as_str(),
            "commands:files.search",
            "commands:clipboard.history"
        ]
    );
    // SAFETY: NULL core on purpose; the key is a valid local.
    let null = unsafe {
        let mut err = ptr::null_mut();
        let s = flash_fallback_edit(ptr::null(), web.as_ptr(), web.len(), 0, 0, &raw mut err);
        status(s, err)
    };
    assert_eq!(null, INVALID);
    let mut err = ptr::null_mut();
    // SAFETY: an edit number no FlashFallbackEdit has, on purpose.
    let s = unsafe { flash_fallback_edit(core, web.as_ptr(), web.len(), 3, 0, &raw mut err) };
    assert_eq!(status(s, err), INVALID);
    assert_eq!(edit(core, "apps:x", FlashFallbackEdit::Add, 0), INVALID);
    assert_eq!(
        edit(core, "quicklinks:999", FlashFallbackEdit::Add, 0),
        (FlashStatus::NotFound, 2)
    );
    // SAFETY: freed once, before its events box.
    unsafe { flash_core_free(core) };
    drop(events);
}
