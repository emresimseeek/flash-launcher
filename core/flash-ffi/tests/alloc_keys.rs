//! Allocation tests for `flash_key_typed` and snippet root searches through the C ABI.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use std::sync::atomic::Ordering;

use alloc_support::{
    ALLOCS, ALLOCS_PER_EXTRA_CHUNK, LIVE, SERIAL, allocs_of_one_search, chunks, free,
    settled_after_flush, store_writer,
};
use common::{empty_str, events_core_at};
use flash_ffi::{FlashDecisionKind, FlashExpandMode, FlashKeyDecision, FlashKeyKind, FlashStatus};

const CHAR: u32 = FlashKeyKind::Char as u32;
const BACKSPACE: u32 = FlashKeyKind::Backspace as u32;
const ENTER: u32 = FlashKeyKind::Enter as u32;
const OTHER: u32 = FlashKeyKind::Other as u32;

/// Writes `n` snippets straight into the database before the core starts, as an API add would
/// commit and rebuild once per snippet. Even ids type a short text back, odd ids paste two lines.
fn seed_snippets(dir: &std::path::Path, n: usize) -> Vec<(String, String)> {
    let mut writer = store_writer(dir);
    let rows: Vec<(String, String)> = (0..n)
        .map(|i| {
            let text = if i % 2 == 0 {
                format!("Text {i} typed back")
            } else {
                format!("Line {i}\nsecond line")
            };
            (format!(";k{i}x"), text)
        })
        .collect();
    let set = flash_search::KeywordSet::build(rows.iter().map(|(k, _)| k.as_str()));
    assert_eq!(set.disabled_count(), 0);
    let ops: Vec<flash_store::WriteOp> = (1_i64..)
        .zip(&rows)
        .map(|(id, (keyword, text))| flash_store::WriteOp::SnippetPut {
            id,
            name: format!("Snippet {id} note"),
            keyword: keyword.clone(),
            text: text.clone(),
            tags: String::new(),
            sync_id: None,
        })
        .collect();
    writer.apply(&ops).unwrap();
    rows
}

/// Types snippet `i`'s keyword, then feeds back the app's own keys: the erase backspaces and, in
/// Type mode, the text; in Paste mode the paste shortcut, which arrives as Other.
fn expand_with_echo(keys: &mut Vec<(u32, u32)>, keyword: &str, text: &str) {
    keys.extend(keyword.chars().map(|c| (CHAR, u32::from(c))));
    keys.extend(keyword.chars().map(|_| (BACKSPACE, 0)));
    if text.contains('\n') {
        keys.push((OTHER, 0));
    } else {
        keys.extend(text.chars().map(|c| (CHAR, u32::from(c))));
    }
}

#[test]
fn a_typed_key_allocates_nothing() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-keys");
    let rows = seed_snippets(&dir, 1000);
    let (core, events, rx) = events_core_at(&dir);
    // Built before anything is counted: prose, backspaces, Enter, Other and expansions in both
    // modes with their echoes.
    let mut keys: Vec<(u32, u32)> = Vec::with_capacity(12_000);
    let mut i = 0;
    while keys.len() < 10_000 {
        let (keyword, text) = &rows[(i * 7) % rows.len()];
        keys.extend("note ".chars().map(|c| (CHAR, u32::from(c))));
        keys.push((BACKSPACE, 0));
        keys.push(if i % 3 == 0 { (ENTER, 0) } else { (OTHER, 0) });
        expand_with_echo(&mut keys, keyword, text);
        i += 1;
    }
    keys.truncate(10_000);
    let mut decision = FlashKeyDecision {
        kind: 0,
        erase: 0,
        cursor_back: 0,
        mode: 0,
        text: empty_str(),
    };
    let mut press = |kind: u32, ch: u32| {
        // SAFETY: live core; the decision is a valid local; NULL out_err is allowed.
        let s = unsafe {
            flash_ffi::flash_key_typed(core, kind, ch, &raw mut decision, std::ptr::null_mut())
        };
        assert_eq!(s, FlashStatus::Ok);
        (decision.kind, decision.mode)
    };
    // One cycle of each mode first, so per-thread state the key path creates once (the arc-swap
    // debt slot of this thread) is not counted as a per-key cost.
    let mut warm = Vec::new();
    expand_with_echo(&mut warm, &rows[0].0, &rows[0].1);
    expand_with_echo(&mut warm, &rows[1].0, &rows[1].1);
    for &(kind, ch) in &warm {
        press(kind, ch);
    }
    drop(rx);
    let live = settled_after_flush(core, None);
    let allocs = ALLOCS.load(Ordering::SeqCst);
    let (mut typed, mut pasted) = (0_u32, 0_u32);
    let expand = FlashDecisionKind::Expand as u32;
    let mode_type = FlashExpandMode::Type as u32;
    let mode_paste = FlashExpandMode::Paste as u32;
    for &(kind, ch) in &keys {
        let got = press(kind, ch);
        if got == (expand, mode_type) {
            typed += 1;
        } else if got == (expand, mode_paste) {
            pasted += 1;
        }
    }
    let spent = ALLOCS.load(Ordering::SeqCst) - allocs;
    let after = LIVE.load(Ordering::SeqCst);
    println!("10 000 keys: {typed} typed and {pasted} pasted expansions, {spent} allocations");
    assert!(
        typed >= 50 && pasted >= 50,
        "{typed} typed, {pasted} pasted"
    );
    assert_eq!(spent, 0, "the key path allocated");
    assert_eq!(after, live, "the key path left live bytes");
    free(core, events);
}

#[test]
fn root_search_over_snippets_stays_per_chunk() {
    let _serial = SERIAL.lock().unwrap();
    let mut counts = Vec::new();
    for (name, n) in [("alloc-snippets-1k", 1000), ("alloc-snippets-10k", 10_000)] {
        let dir = common::temp_dir(name);
        seed_snippets(&dir, n);
        let (core, events, rx) = events_core_at(&dir);
        counts.push(allocs_of_one_search(core, &rx, "note"));
        free(core, events);
    }
    // A name key and a keyword key per snippet. One word, as the apps case "a": every extra
    // matcher pass grows its own result vector per chunk, so a two-word query doubles the
    // per-chunk count without any per-item cost.
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(2 * 10_000) - chunks(2 * 1000));
    println!(
        "root \"note\": {} allocations at 1k snippets, {} at 10k (allowed growth {allowed})",
        counts[0], counts[1]
    );
    assert!(
        counts[1] >= counts[0] + chunks(2 * 10_000) - chunks(2 * 1000),
        "{counts:?}: the larger search did not walk every chunk"
    );
    assert!(
        counts[1].saturating_sub(counts[0]) <= allowed,
        "{counts:?}, allowed growth {allowed}"
    );
}

fn seed_template_snippets(dir: &std::path::Path) -> Vec<(String, String, bool)> {
    let mut writer = store_writer(dir);
    let rows: Vec<(String, String, bool)> = (0..1000)
        .map(|i| {
            let is_tpl = i % 10 == 0;
            let text = if is_tpl {
                format!("Template {i} {{date}}")
            } else if i % 2 == 0 {
                format!("Text {i} typed back")
            } else {
                format!("Line {i}\nsecond line")
            };
            (format!(";t{i}x"), text, is_tpl)
        })
        .collect();
    let ops: Vec<_> = (1_i64..)
        .zip(&rows)
        .map(
            |(id, (keyword, text, _))| flash_store::WriteOp::SnippetPut {
                id,
                name: format!("Snippet {id} tpl"),
                keyword: keyword.clone(),
                text: text.clone(),
                tags: String::new(),
                sync_id: None,
            },
        )
        .collect();
    writer.apply(&ops).unwrap();
    rows
}

#[test]
fn a_typed_key_with_templates_allocates_nothing() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-keys-templates");
    let rows = seed_template_snippets(&dir);

    let dir_str = dir.to_str().unwrap();
    let cfg = flash_ffi::FlashConfig {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashConfig>()).unwrap(),
        data_dir: flash_ffi::FlashStr {
            ptr: dir_str.as_ptr(),
            len: dir_str.len(),
        },
        callback: None,
        ctx: std::ptr::null_mut(),
        decimal_separator: 0,
        flags: flash_ffi::FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
        box_helper: empty_str(),
        random_key: [0x5Au8; 32],
        host_services: std::ptr::null(),
        flags2: 0,
    };
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid locals.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    let mut keys: Vec<(u32, u32)> = Vec::with_capacity(12_000);
    let mut i = 0;
    while keys.len() < 10_000 {
        let (keyword, text, is_tpl) = &rows[(i * 3) % rows.len()];
        keys.extend("note ".chars().map(|c| (CHAR, u32::from(c))));
        keys.push((BACKSPACE, 0));
        keys.push((OTHER, 0));
        if *is_tpl {
            keys.extend(keyword.chars().map(|c| (CHAR, u32::from(c))));
            keys.extend(keyword.chars().map(|_| (BACKSPACE, 0)));
            keys.extend("rendered".chars().map(|c| (CHAR, u32::from(c))));
            keys.push((OTHER, 0));
        } else {
            expand_with_echo(&mut keys, keyword, text);
        }
        i += 1;
    }
    keys.truncate(10_000);

    let mut decision = FlashKeyDecision {
        kind: 0,
        erase: 0,
        cursor_back: 0,
        mode: 0,
        text: empty_str(),
    };
    let mut press = |kind: u32, ch: u32| {
        // SAFETY: live core; local decision.
        let s = unsafe {
            flash_ffi::flash_key_typed(core, kind, ch, &raw mut decision, std::ptr::null_mut())
        };
        assert_eq!(s, FlashStatus::Ok);
        decision.kind
    };
    // Warm up per-thread arc-swap debt slot.
    for c in rows[0].0.chars() {
        press(CHAR, u32::from(c));
    }
    press(OTHER, 0);

    let live = settled_after_flush(core, None);
    let allocs = ALLOCS.load(Ordering::SeqCst);
    let mut template_fires = 0_u32;
    let expand_tpl = FlashDecisionKind::ExpandTemplate as u32;
    for &(kind, ch) in &keys {
        if press(kind, ch) == expand_tpl {
            template_fires += 1;
        }
    }
    let spent = ALLOCS.load(Ordering::SeqCst) - allocs;
    let after = LIVE.load(Ordering::SeqCst);
    assert!(template_fires >= 20, "template_fires={template_fires}");
    assert_eq!(spent, 0, "template key path allocated");
    assert_eq!(after, live, "template key path left live bytes");
    // SAFETY: freed once.
    unsafe { flash_ffi::flash_core_free(core) };
}
