//! Snippets through the C bridge: the list block read in place and freed with
//! `flash_list_free`, and the borrowed expansion text of `flash_key_typed`.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ptr;

use common::{
    Ev, empty_str, events_core, key_typed, search, snippet_add, take_error, temp_dir, type_text,
    wait_results,
};
use flash_ffi::{
    FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES, FLASH_SNIPPET_FLAG_DISABLED, FlashConfig,
    FlashDecisionKind, FlashExpandMode, FlashKeyKind, FlashListHeader, FlashListKind,
    FlashSnippetRecord, FlashSnippetRenderRecord, FlashSnippetRenderRequest, FlashStatus, FlashStr,
    FlashTextRef, flash_core_free, flash_core_new, flash_list_free, flash_snippet_list,
    flash_snippet_remove, flash_snippet_render, flash_test_set_clock,
};

struct Listed {
    id: i64,
    flags: u32,
    name: String,
    keyword: String,
    text: String,
}

fn list(core: *const flash_ffi::FlashCore) -> Vec<Listed> {
    let mut block: *mut FlashListHeader = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: live core; `block` and `err` are valid locals.
    let s = unsafe { flash_snippet_list(core, &raw mut block, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    // SAFETY: a live list block from the call above, read before it is freed.
    let out = unsafe {
        let h = *block;
        assert_eq!(h.layout_version, 1);
        assert_eq!(h.list_kind, FlashListKind::Snippets as u32);
        assert_eq!(
            h.record_size as usize,
            size_of::<flash_ffi::FlashSnippetRecordV2>()
        );
        let base = block.cast::<u8>();
        let text = |r: FlashTextRef| {
            assert!(h.text_offset + r.offset + r.len <= h.total_len);
            let bytes = std::slice::from_raw_parts(
                base.add((h.text_offset + r.offset) as usize),
                r.len as usize,
            );
            String::from_utf8(bytes.to_vec()).unwrap()
        };
        (0..h.item_count as usize)
            .map(|i| {
                // Strides by record_size, as an app reading a newer, longer record must.
                let r = base
                    .add(size_of::<FlashListHeader>() + i * h.record_size as usize)
                    .cast::<FlashSnippetRecord>()
                    .read_unaligned();
                assert_eq!(r.reserved, 0);
                Listed {
                    id: r.id,
                    flags: r.flags,
                    name: text(r.name),
                    keyword: text(r.keyword),
                    text: text(r.text),
                }
            })
            .collect()
    };
    // SAFETY: freed once, after the last read.
    unsafe { flash_list_free(block) };
    out
}

fn new_core(name: &str) -> *mut flash_ffi::FlashCore {
    let dir = temp_dir(name);
    common::new_core(dir.to_str().unwrap(), None, ptr::null_mut())
}

#[test]
fn the_list_block_round_trips_every_field() {
    let core = new_core("ffi-snippet-list");
    assert_eq!(list(core).len(), 0);
    let a = snippet_add(core, "Mail address", "@@mail", "someone@example.com");
    let b = snippet_add(core, "İmza", ";imza", "Saygılarımla,\nAlex");
    let got = list(core);
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].id, got[1].id), (a, b));
    assert_eq!(got[0].name, "Mail address");
    assert_eq!(got[0].keyword, "@@mail");
    assert_eq!(got[0].text, "someone@example.com");
    assert_eq!(got[1].name, "İmza");
    assert_eq!(got[1].text, "Saygılarımla,\nAlex");
    assert!(
        got.iter()
            .all(|s| s.flags & FLASH_SNIPPET_FLAG_DISABLED == 0)
    );
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn the_expansion_text_stays_readable_until_the_next_key() {
    let core = new_core("ffi-snippet-borrow");
    // Paste mode (two lines), so no echo holds a second reference: the pin is the only one.
    let id = snippet_add(core, "Two lines", ";two", "line one\nline two");
    for c in ";tw".chars() {
        let d = key_typed(core, FlashKeyKind::Char as u32, u32::from(c));
        assert_eq!(d.kind, FlashDecisionKind::None as u32);
    }
    let d = key_typed(core, FlashKeyKind::Char as u32, u32::from('o'));
    assert_eq!(d.kind, FlashDecisionKind::Expand as u32);
    assert_eq!(d.mode, FlashExpandMode::Paste as u32);
    assert_eq!((d.erase, d.cursor_back), (4, 0));
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_snippet_remove(core, id, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    snippet_add(core, "Other", ";oth", "something else entirely");
    // SAFETY: the decision's text is borrowed until the next flash_key_typed, which has not
    // happened yet, even though its snippet is gone.
    let text = unsafe { std::slice::from_raw_parts(d.text.ptr, d.text.len) };
    assert_eq!(text, b"line one\nline two");
    let next = key_typed(core, FlashKeyKind::Backspace as u32, 0);
    assert_eq!(next.kind, FlashDecisionKind::None as u32);
    assert_eq!(
        type_text(core, ";two").len(),
        0,
        "the removed snippet is gone"
    );
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn a_keyword_hit_highlights_nothing_and_a_name_hit_does() {
    let (core, events, rx) = events_core("ffi-snippet-ranges");
    snippet_add(core, "Mail address", "@@mail", "someone@example.com");
    let first = |query: &str| match wait_results(&rx, search(core, query).unwrap()) {
        Ev::Results {
            titles,
            matches,
            kinds,
            ..
        } => (titles[0].clone(), matches[0].clone(), kinds[0]),
        _ => unreachable!(),
    };
    let (title, ranges, kind) = first("@@mail");
    assert_eq!(
        (title.as_str(), kind),
        ("Mail address", flash_ffi::FlashRecordKind::Snippet as u16)
    );
    // The keyword is the row's accessory, not its title, so there is nothing to mark.
    assert!(ranges.is_empty(), "{ranges:?}");
    let (title, ranges, _) = first("mail address");
    assert_eq!(title, "Mail address");
    assert_eq!(ranges, [(0, 12)]);
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

const TEST_KEY: [u8; 32] = [
    0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
];

fn fstr(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn new_template_core(name: &str) -> *mut flash_ffi::FlashCore {
    let dir = temp_dir(name);
    let path = dir.to_str().unwrap();
    let cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap(),
        data_dir: fstr(path),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
        box_helper: empty_str(),
        random_key: TEST_KEY,
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg`, `core` and `err` are valid locals.
    let s = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    core
}

fn default_render_req() -> FlashSnippetRenderRequest {
    FlashSnippetRenderRequest {
        struct_size: u32::try_from(size_of::<FlashSnippetRenderRequest>()).unwrap(),
        flags: 0,
        utc_offset_s: 0,
        reserved: 0,
        date_words: empty_str(),
        argument_values: ptr::null(),
        argument_count: 0,
        reserved2: 0,
    }
}

fn render_ok(
    core: *const flash_ffi::FlashCore,
    text: &str,
    req: &FlashSnippetRenderRequest,
) -> (String, u32, u32) {
    let mut block: *mut FlashListHeader = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: live core, valid text, request and out pointers.
    let s = unsafe {
        flash_snippet_render(
            core,
            text.as_ptr(),
            text.len(),
            ptr::from_ref(req),
            &raw mut block,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    // SAFETY: live list block returned by `flash_snippet_render`.
    let out = unsafe {
        let h = *block;
        assert_eq!(h.layout_version, 1);
        assert_eq!(h.list_kind, FlashListKind::SnippetRender as u32);
        assert_eq!(h.item_count, 1);
        assert_eq!(
            h.record_size as usize,
            size_of::<FlashSnippetRenderRecord>()
        );
        let base = block.cast::<u8>();
        let r = base
            .add(size_of::<FlashListHeader>())
            .cast::<FlashSnippetRenderRecord>()
            .read_unaligned();
        assert!(h.text_offset + r.text.offset + r.text.len <= h.total_len);
        let bytes = std::slice::from_raw_parts(
            base.add((h.text_offset + r.text.offset) as usize),
            r.text.len as usize,
        );
        (
            String::from_utf8(bytes.to_vec()).unwrap(),
            r.cursor_at,
            r.mode,
        )
    };
    // SAFETY: freed once after reading.
    unsafe { flash_list_free(block) };
    out
}

#[test]
fn snippet_templates_config_requires_non_zero_random_key() {
    let dir = temp_dir("ffi-snippet-key-req");
    let path = dir.to_str().unwrap();
    // Zero key is refused.
    let zero_cfg = FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap(),
        data_dir: fstr(path),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
        box_helper: empty_str(),
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: valid locals.
    let s = unsafe { flash_core_new(&raw const zero_cfg, &raw mut core, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(core.is_null());
    let _ = take_error(err);

    // Config too short to cover random_key is refused.
    let short_cfg = FlashConfig {
        struct_size: 72,
        ..zero_cfg
    };
    // SAFETY: valid locals; struct_size is 72 <= sizeof(FlashConfig).
    let s = unsafe { flash_core_new(&raw const short_cfg, &raw mut core, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(core.is_null());
    let _ = take_error(err);

    // With non-zero key it starts.
    let ok_core = new_template_core("ffi-snippet-key-ok");
    // SAFETY: freed once.
    unsafe { flash_core_free(ok_core) };
}

fn assert_render_refused(
    core: *mut flash_ffi::FlashCore,
    text: *const u8,
    text_len: usize,
    req: *const FlashSnippetRenderRequest,
) {
    let sentinel = 0xAA_usize as *mut FlashListHeader;
    let mut out = sentinel;
    let mut err = ptr::null_mut();
    // SAFETY: caller passes live core and either NULL or valid `text`/`req` for refusal testing.
    let s = unsafe { flash_snippet_render(core, text, text_len, req, &raw mut out, &raw mut err) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(out.is_null());
    let _ = take_error(err);
}

#[test]
fn snippet_render_round_trips_and_accepts_offset_edges() {
    let core = new_template_core("ffi-snippet-render-ok");
    let mut err = ptr::null_mut();
    // SAFETY: live core, fixed 2100-01-01T00:00:00Z instant.
    let s = unsafe { flash_test_set_clock(core, 4_102_444_800_000, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);

    let req = default_render_req();
    let (rendered, cursor_at, mode) =
        render_ok(core, "D:{date format=\"yyyy-MM-dd\"}[{cursor}]", &req);
    assert_eq!(rendered, "D:2100-01-01[]");
    assert_eq!(cursor_at, 13);
    assert_eq!(mode, FlashExpandMode::Type as u32);

    // Boundary utc_offset_s +/-86399 accepted.
    for edge in [-86_399, 86_399] {
        let edge_req = FlashSnippetRenderRequest {
            utc_offset_s: edge,
            ..req
        };
        let (text, _, _) = render_ok(core, "{date}", &edge_req);
        assert_ne!(text, "");
    }
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn snippet_render_refuses_bad_arguments_and_clears_out_list() {
    let core = new_template_core("ffi-snippet-render-bad");
    let req = default_render_req();

    assert_render_refused(core, b"a".as_ptr(), 1, ptr::null());
    for bad_req in [
        FlashSnippetRenderRequest {
            struct_size: 31,
            ..req
        },
        FlashSnippetRenderRequest { reserved: 1, ..req },
        FlashSnippetRenderRequest { flags: 2, ..req },
        FlashSnippetRenderRequest {
            utc_offset_s: 86_400,
            ..req
        },
        FlashSnippetRenderRequest {
            utc_offset_s: -86_400,
            ..req
        },
    ] {
        assert_render_refused(core, b"a".as_ptr(), 1, &raw const bad_req);
    }

    // text_len 65537 refused before any read (NULL pointer is never dereferenced).
    assert_render_refused(core, ptr::null(), 65_537, &raw const req);

    // Invalid UTF-8 refused.
    let bad_utf8 = [0xFFu8, 0xFEu8];
    assert_render_refused(core, bad_utf8.as_ptr(), bad_utf8.len(), &raw const req);

    // Core without SNIPPET_TEMPLATES refuses flash_snippet_render.
    let plain_core = new_core("ffi-snippet-render-no-flag");
    assert_render_refused(plain_core, b"{date}".as_ptr(), 6, &raw const req);

    // SAFETY: freed once.
    unsafe { flash_core_free(plain_core) };
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}

#[test]
fn expand_template_decision_borrows_unrendered_template_with_mode_none() {
    let core = new_template_core("ffi-snippet-expand-tpl");
    let id = snippet_add(core, "Date", ";dt", "On {date}");
    for c in ";d".chars() {
        let d = key_typed(core, FlashKeyKind::Char as u32, u32::from(c));
        assert_eq!(d.kind, FlashDecisionKind::None as u32);
    }
    let d = key_typed(core, FlashKeyKind::Char as u32, u32::from('t'));
    assert_eq!(d.kind, FlashDecisionKind::ExpandTemplate as u32);
    assert_eq!(d.erase, 3);
    assert_eq!(d.cursor_back, 0);
    assert_eq!(d.mode, FlashExpandMode::None as u32);
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let rm = unsafe { flash_snippet_remove(core, id, &raw mut err) };
    assert_eq!(rm, FlashStatus::Ok);
    // SAFETY: borrowed until next key even after snippet removal.
    let text = unsafe { std::slice::from_raw_parts(d.text.ptr, d.text.len) };
    assert_eq!(text, b"On {date}");
    let _ = key_typed(core, FlashKeyKind::Other as u32, 0);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
}
