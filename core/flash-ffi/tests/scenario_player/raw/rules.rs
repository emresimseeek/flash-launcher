//! UTF-8, limit, enum, file-batch, app-record, call-range and log misuse cases.

use std::path::MAIN_SEPARATOR;
use std::ptr;

use flash_core::abi::{MAX_ALT_NAMES, MAX_LIMIT, MAX_QUERY_BYTES, MAX_WINDOW};
use flash_core::plugins::files::MAX_CHANGE_PATH_BYTES;
use flash_ffi::{
    FlashAppRecord, FlashAppRecordV2, FlashClipClear, FlashCore, FlashFileChange,
    FlashFileChangeKind, FlashKeyKind, FlashLogLevel, FlashLogSource, FlashSearchRequest,
    FlashStatus, FlashStr,
};

use super::super::bridge::{self, CoreStart, fs};
use super::super::player::{Out, Player};
use super::{BAD, Case, INVALID, OK, app, batch, change, clip_item, drop_err, request};

const MAX_FLUSH_MS: u32 = 60_000;

pub(super) fn bad_utf8(c: &mut Case, core: *mut FlashCore) {
    let ok_key = b"core.learning";
    c.check("search text", bridge::search(core, BAD, 0, 0, 0), INVALID);
    c.check("setting key", bridge::setting_get(core, BAD), INVALID);
    c.check(
        "setting value",
        bridge::setting_set(core, ok_key, BAD),
        INVALID,
    );
    c.check(
        "quicklink name",
        bridge::quicklink_add(core, BAD, b"https://x/{query}"),
        INVALID,
    );
    c.check(
        "alias",
        bridge::alias_add(core, b"apps:com.apple.Safari", BAD),
        INVALID,
    );
    c.check(
        "hotkey combo",
        bridge::hotkey_set(core, b"apps:com.apple.Safari", BAD),
        INVALID,
    );
    let apps = [app(b"com.x", BAD)];
    c.check(
        "app record name",
        bridge::apps_sync_at(core, &apps, size_of::<FlashAppRecord>()),
        INVALID,
    );
    c.check("pin key", bridge::pin_set(core, BAD, 0), INVALID);
    c.check("pin remove key", bridge::pin_remove(core, BAD), INVALID);
    c.check("hidden key", bridge::suggestion_hide(core, BAD), INVALID);
    let mut item = clip_item(b"text");
    item.source_app = fs(BAD);
    c.check(
        "clip source_app",
        bridge::clipboard_changed(core, &item),
        INVALID,
    );
    c.check(
        "data_dir",
        bridge::core_new(&CoreStart::new(48, BAD)),
        INVALID,
    );
}

pub(super) fn limits(c: &mut Case, core: *mut FlashCore, p: &Player<'_>, label: usize) -> Out {
    let mut req = request(
        b"a",
        u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
    );
    for (limit, offset, want) in [
        (MAX_LIMIT + 1, 0, INVALID),
        (MAX_LIMIT, MAX_WINDOW - MAX_LIMIT + 1, INVALID),
    ] {
        req.limit = limit;
        req.offset = offset;
        let mut q = 0;
        let mut e = ptr::null_mut();
        // SAFETY: valid request and outs.
        let st = unsafe { flash_ffi::flash_search(core, &raw const req, &raw mut q, &raw mut e) };
        drop_err(e);
        c.want(&format!("limit {limit} offset {offset}"), st, want);
    }
    let rows = p.titles_now(label, b"a")?;
    if rows.len() > MAX_LIMIT as usize {
        c.failures.push(format!("limit 0 gave {} rows", rows.len()));
    }
    // Byte MAX_QUERY_BYTES falls inside a two-byte "ç": the core cuts at the last whole character.
    let mut long = "a".repeat(MAX_QUERY_BYTES - 1).into_bytes();
    long.extend_from_slice("ç".repeat(240).as_bytes());
    c.check("over-limit query", bridge::search(core, &long, 0, 0, 0), OK);
    Ok(())
}

pub(super) fn unknown_enums(c: &mut Case, core: *mut FlashCore) {
    c.check("scope 99", bridge::search(core, b"a", 99, 0, 0), INVALID);
    c.check("pick 15", bridge::activate(core, 1, 1, 0, 15), INVALID);
    c.check("key kind 0", bridge::key_typed(core, 0, 0), INVALID);
    c.check("key kind 9", bridge::key_typed(core, 9, 0), INVALID);
    let mut item = clip_item(b"kind nine");
    item.kind = 9;
    c.check(
        "clip kind 9",
        bridge::clipboard_changed(core, &item),
        INVALID,
    );
    c.check("clear mode 5", bridge::clip_clear(core, 5, 1), INVALID);
    let text = b"/x/y.txt";
    let rec = [change(9, 0, (0, 8), (0, 0))];
    c.check(
        "file change kind 9",
        bridge::files_changed(core, &batch(&rec, text)),
        INVALID,
    );
    let rec = [change(
        FlashFileChangeKind::Created as u8,
        2,
        (0, 8),
        (0, 0),
    )];
    c.check(
        "is_dir 2",
        bridge::files_changed(core, &batch(&rec, text)),
        INVALID,
    );
}

pub(super) fn files_batch_rules(c: &mut Case, core: *mut FlashCore, p: &Player<'_>) {
    let root = p.scratch_dir().join("root");
    let good = root.join("fresh.txt").to_string_lossy().into_owned();
    let long = root
        .join("x".repeat(MAX_CHANGE_PATH_BYTES + 1))
        .to_string_lossy()
        .into_owned();
    let dots = format!(
        "{}{MAIN_SEPARATOR}a{MAIN_SEPARATOR}..{MAIN_SEPARATOR}b.txt",
        root.to_string_lossy()
    );
    let created = FlashFileChangeKind::Created as u8;
    let renamed = FlashFileChangeKind::Renamed as u8;
    let rescan_all = FlashFileChangeKind::RescanAll as u8;
    let cases: Vec<(&str, Vec<FlashFileChange>, String)> = {
        let g = u32::try_from(good.len()).unwrap();
        vec![
            (
                "reserved != 0",
                vec![FlashFileChange {
                    reserved: 1,
                    ..change(created, 0, (0, g), (0, 0))
                }],
                good.clone(),
            ),
            (
                "path past text_len",
                vec![change(created, 0, (0, g + 1), (0, 0))],
                good.clone(),
            ),
            (
                "old_path on CREATED",
                vec![change(created, 0, (0, g), (0, g))],
                good.clone(),
            ),
            (
                "RENAMED without old_path",
                vec![change(renamed, 0, (0, g), (0, 0))],
                good.clone(),
            ),
            (
                "RESCAN_ALL with a path",
                vec![change(rescan_all, 0, (0, g), (0, 0))],
                good.clone(),
            ),
            (
                "a .. component",
                vec![change(
                    created,
                    0,
                    (0, u32::try_from(dots.len()).unwrap()),
                    (0, 0),
                )],
                dots,
            ),
            (
                "a path over MAX_CHANGE_PATH_BYTES",
                vec![change(
                    created,
                    0,
                    (0, u32::try_from(long.len()).unwrap()),
                    (0, 0),
                )],
                long,
            ),
        ]
    };
    for (what, recs, text) in cases {
        c.check(
            what,
            bridge::files_changed(core, &batch(&recs, text.as_bytes())),
            INVALID,
        );
    }
}

pub(super) fn apps_record_rules(c: &mut Case, core: *mut FlashCore, p: &Player<'_>, label: usize) {
    let too_many = MAX_ALT_NAMES + 1;
    let alts: Vec<FlashStr> = (0..too_many).map(|_| fs(b"alt")).collect();
    let mut many = app(b"com.many", b"Many");
    many.alt_names = alts.as_ptr();
    many.alt_count = too_many;
    c.check(
        "too many alt names",
        bridge::apps_sync_at(core, &[many], size_of::<FlashAppRecord>()),
        INVALID,
    );
    let mut null_alts = app(b"com.null", b"Null");
    null_alts.alt_count = 2;
    c.check(
        "NULL alt_names with alt_count 2",
        bridge::apps_sync_at(core, &[null_alts], size_of::<FlashAppRecord>()),
        INVALID,
    );
    let id = fs(b"com.both");
    c.check(
        "an id in added and removed",
        bridge::apps_changed(
            core,
            &[FlashAppRecordV2 {
                v1: app(b"com.both", b"Both"),
                reveal_path: fs(b""),
            }],
            std::slice::from_ref(&id),
        ),
        INVALID,
    );
    c.check(
        "a repeated stable_id",
        bridge::apps_sync_at(
            core,
            &[app(b"com.twice", b"First"), app(b"com.twice", b"Second")],
            size_of::<FlashAppRecord>(),
        ),
        OK,
    );
    match p.titles_now(label, b"first") {
        Ok(t) if t.first().is_some_and(|t| t == "First") => {}
        other => c.failures.push(format!(
            "the first record of a repeated id is kept: {other:?}"
        )),
    }
}

pub(super) fn call_ranges(c: &mut Case, core: *mut FlashCore) {
    let last_used_before = FlashClipClear::LastUsedBefore as u32;
    let char_kind = FlashKeyKind::Char as u32;
    let backspace = FlashKeyKind::Backspace as u32;
    c.check("flush 0 ms", bridge::flush(core, 0), INVALID);
    c.check(
        "flush over max ms",
        bridge::flush(core, MAX_FLUSH_MS + 1),
        INVALID,
    );
    c.check(
        "clip_clear before 0",
        bridge::clip_clear(core, last_used_before, 0),
        INVALID,
    );
    c.check(
        "clip_clear before -1",
        bridge::clip_clear(core, last_used_before, -1),
        INVALID,
    );
    c.check(
        "clip_get 63 chars",
        bridge::clip_get(core, &[b'a'; 63]),
        INVALID,
    );
    c.check(
        "clip_get uppercase",
        bridge::clip_get(core, &[b'A'; 64]),
        INVALID,
    );
    c.check(
        "clip_get unknown id",
        bridge::clip_get(core, &[b'a'; 64]),
        FlashStatus::NotFound,
    );
    c.check(
        "CHAR 0xD800",
        bridge::key_typed(core, char_kind, 0xD800),
        INVALID,
    );
    c.check(
        "CHAR 0x110000",
        bridge::key_typed(core, char_kind, 0x11_0000),
        INVALID,
    );
    c.check(
        "BACKSPACE with ch",
        bridge::key_typed(core, backspace, u32::from('a')),
        INVALID,
    );
}

pub(super) fn log_arguments(c: &mut Case) {
    let info = FlashLogLevel::Info as u32;
    let core_src = FlashLogSource::Core as u32;
    let log = |level: u32, source: u32, msg: &[u8]| {
        let mut e = ptr::null_mut();
        // SAFETY: `msg` outlives the call.
        let st =
            unsafe { flash_ffi::flash_log(level, source, msg.as_ptr(), msg.len(), &raw mut e) };
        drop_err(e);
        st
    };
    let init = |dir: &[u8], level: u32| {
        let mut e = ptr::null_mut();
        // SAFETY: `dir` outlives the call.
        let st = unsafe { flash_ffi::flash_log_init(dir.as_ptr(), dir.len(), level, &raw mut e) };
        drop_err(e);
        st
    };
    c.want("flash_log_init empty dir", init(b"", info), INVALID);
    c.want("flash_log_init non-UTF-8 dir", init(BAD, info), INVALID);
    c.want(
        "flash_log_init level 9",
        init(b"/nonexistent-flash-log-dir", 9),
        INVALID,
    );
    c.want("flash_log level 9", log(9, core_src, b"m"), INVALID);
    c.want("flash_log source 9", log(info, 9, b"m"), INVALID);
    c.want(
        "flash_log non-UTF-8 message",
        log(info, core_src, BAD),
        INVALID,
    );
    c.want(
        "flash_log valid",
        log(info, core_src, b"scenario misuse.log_arguments"),
        OK,
    );
}
