//! Clipboard set v1: `tests/search/clipboard-v1.toml` through `Core::new` and the
//! public API, on a fake clock. Every failing case is printed with its section and the rows seen;
//! the test fails at the end if any case failed.

#[expect(dead_code, reason = "shared integration test helpers")]
mod common;

use std::sync::Arc;
use std::time::Duration;

use flash_core::abi::{CLIP_KINDS_FILES, CLIP_KINDS_IMAGE, CLIP_KINDS_TEXT, Scope};
use flash_core::settings::{Table, Value};
use flash_core::{ClipItem, ClipKind, Core, CoreClock, CoreConfig};

use crate::common::{Block, Live, load_set, titles_of};

const MINUTE_MS: i64 = 60_000;
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

fn start_live(name: &str, start_ms: i64) -> Live {
    let dir = flash_testkit::held(
        "clipboard-v1",
        &name.replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
    );
    Live::start_with(CoreConfig {
        data_dir: dir,
        clock: Some(Arc::new(CoreClock::fixed(start_ms))),
        ..CoreConfig::default()
    })
}

fn text_of(clip: &Table) -> String {
    if let Some(text) = clip.get("text").and_then(Value::as_str) {
        return text.to_owned();
    }
    let Some(repeat) = clip.get("text_repeat").and_then(Value::as_table) else {
        return String::new();
    };
    let unit = repeat.get("unit").and_then(Value::as_str).unwrap_or("");
    let times = repeat
        .get("times")
        .and_then(Value::as_integer)
        .and_then(|t| usize::try_from(t).ok())
        .unwrap_or(0);
    let then = repeat.get("then").and_then(Value::as_str).unwrap_or("");
    format!("{}{then}", unit.repeat(times))
}

fn copy(core: &Core, clip: &Table) {
    let kind = clip.get("kind").and_then(Value::as_str).unwrap_or("text");
    let text = text_of(clip);
    let paths: Vec<&str> = clip
        .get("paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let item = match kind {
        "image" => ClipItem {
            kind: ClipKind::Image,
            text: "",
            html: &[],
            rtf: &[],
            png: PNG,
            paths: &[],
            source_app: "",
        },
        "files" => ClipItem {
            kind: ClipKind::Files,
            text: "",
            html: &[],
            rtf: &[],
            png: &[],
            paths: &paths,
            source_app: "",
        },
        _ => ClipItem {
            kind: ClipKind::Text,
            text: &text,
            html: &[],
            rtf: &[],
            png: &[],
            paths: &[],
            source_app: clip.get("source_app").and_then(Value::as_str).unwrap_or(""),
        },
    };
    core.clipboard_changed(&item)
        .unwrap_or_else(|e| panic!("copy: {e}"));
}

use flash_testkit::SplitMix64;

const WORDS: &[&str] = &[
    "meeting",
    "notes",
    "budget",
    "project",
    "deadline",
    "server",
    "deploy",
    "review",
    "draft",
    "client",
    "toplantı",
    "şeker",
    "çağrı",
    "ılık",
    "güneş",
    "yemek",
    "hesap",
    "takvim",
    "liste",
];

fn synthetic(live: &Live, start_ms: i64, spec: &Table) -> i64 {
    let count = spec.get("count").and_then(Value::as_integer).unwrap_or(0);
    let mut rng = SplitMix64::new(
        spec.get("seed")
            .and_then(Value::as_integer)
            .and_then(|s| u64::try_from(s).ok())
            .unwrap_or(1),
    );
    let mut at = start_ms;
    if let Some(oldest) = spec.get("oldest").and_then(Value::as_str) {
        let mut clip = Table::new();
        clip.insert("text".into(), Value::String(oldest.to_owned()));
        copy(&live.core, &clip);
    }
    for n in 0..count {
        at += 1000;
        live.core
            .test_set_clock(at)
            .unwrap_or_else(|e| panic!("clock: {e}"));
        let words: Vec<&str> = (0..3 + rng.next_u64() % 8)
            .map(|_| WORDS[usize::try_from(rng.next_u64() % WORDS.len() as u64).unwrap_or(0)])
            .collect();
        let mut clip = Table::new();
        clip.insert(
            "text".into(),
            Value::String(format!("clip {n} {}", words.join(" "))),
        );
        copy(&live.core, &clip);
    }
    at
}

fn str_of<'a>(t: &'a Table, key: &str) -> Option<&'a str> {
    t.get(key).and_then(Value::as_str)
}

fn check(case: &Table, blocks: &[Block]) -> Result<(), String> {
    if let Some(absent) = str_of(case, "absent") {
        return match blocks
            .iter()
            .find(|b| b.rows.iter().any(|r| r.title == absent))
        {
            Some(b) => Err(format!(
                "{absent:?} should be absent, got {:?}",
                titles_of(b)
            )),
            None => Ok(()),
        };
    }
    let number = case.get("block").and_then(Value::as_integer).unwrap_or(1);
    let index = usize::try_from(number - 1).unwrap_or(0);
    let block = blocks
        .get(index)
        .ok_or_else(|| format!("block {number} never arrived ({} blocks)", blocks.len()))?;
    let first = block.rows.first().map_or("", |r| r.title.as_str());
    let top_ok = match (str_of(case, "top"), str_of(case, "top_prefix")) {
        (Some(top), _) => first == top,
        (None, Some(prefix)) => first.starts_with(prefix),
        (None, None) => return Err("a case needs top, top_prefix or absent".into()),
    };
    if !top_ok {
        let shown: Vec<&str> = block
            .rows
            .iter()
            .take(3)
            .map(|r| r.title.as_str())
            .collect();
        return Err(format!("block {number} starts {shown:?}"));
    }
    let in_ram = blocks
        .first()
        .is_some_and(|b| b.rows.iter().any(|r| r.title == first));
    match str_of(case, "via") {
        Some("fts") if in_ram => Err(format!("{first:?} came from RAM, not FTS")),
        Some("ram") if !in_ram => Err(format!("{first:?} was not in the RAM block")),
        Some("browse") if blocks.len() != 1 => Err(format!("browse gave {} blocks", blocks.len())),
        _ => Ok(()),
    }
}

fn clip_kinds_mask(case: &Table) -> u32 {
    let mut mask = 0;
    for kind in case
        .get("clip_kinds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        mask |= match kind {
            "text" => CLIP_KINDS_TEXT,
            "image" => CLIP_KINDS_IMAGE,
            "files" => CLIP_KINDS_FILES,
            other => panic!("unknown clip_kinds entry {other:?}"),
        };
    }
    mask
}

fn pin_marked_clips(live: &Live, pinned_titles: &[String]) {
    if pinned_titles.is_empty() {
        return;
    }
    let blocks = live.blocks("", Scope::Clipboard, 1);
    let block = blocks
        .first()
        .unwrap_or_else(|| panic!("browse block for pinning"));
    for title in pinned_titles {
        let row = block
            .rows
            .iter()
            .position(|r| &r.title == title)
            .unwrap_or_else(|| panic!("clip to pin {title:?} not in browse"));
        let key = live
            .core
            .row_item_key(
                block.query_no,
                block.block_no,
                u32::try_from(row).unwrap_or(0),
            )
            .unwrap_or_else(|e| panic!("row_item_key: {e}"));
        let id = key.strip_prefix("clipboard:").unwrap_or(&key);
        live.core
            .clip_set_pinned(id, true)
            .unwrap_or_else(|e| panic!("clip_set_pinned: {e}"));
    }
    live.core
        .flush(Duration::from_secs(30))
        .unwrap_or_else(|e| panic!("flush after pin: {e}"));
}

#[test]
fn clipboard_v1() {
    let file = load_set("clipboard-v1.toml");
    let start_ms = file
        .get("start_ms")
        .and_then(Value::as_integer)
        .unwrap_or_else(|| panic!("start_ms missing"));
    let sections = file
        .get("section")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no sections"));
    let mut failures = Vec::new();
    let mut cases = 0;
    for section in sections.iter().filter_map(Value::as_table) {
        let name = str_of(section, "name").unwrap_or("unnamed");
        let live = start_live(name, start_ms);
        let mut at = start_ms;
        if let Some(spec) = section.get("synthetic").and_then(Value::as_table) {
            at = synthetic(&live, start_ms, spec);
        }
        let mut pinned_titles = Vec::new();
        for clip in section
            .get("clip")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_table)
        {
            let offset = clip
                .get("at_offset_min")
                .and_then(Value::as_integer)
                .unwrap_or(0);
            live.core
                .test_set_clock(at.max(start_ms) + MINUTE_MS * (offset + 1))
                .unwrap_or_else(|e| panic!("clock: {e}"));
            copy(&live.core, clip);
            if clip.get("pinned").and_then(Value::as_bool).unwrap_or(false) {
                pinned_titles.push(text_of(clip));
            }
        }
        live.core
            .flush(Duration::from_secs(30))
            .unwrap_or_else(|e| panic!("flush: {e}"));
        pin_marked_clips(&live, &pinned_titles);
        let cap = section
            .get("mirror_cap")
            .and_then(Value::as_integer)
            .and_then(|c| usize::try_from(c).ok())
            .unwrap_or(2000);
        live.core
            .test_set_clip_mirror_cap(cap)
            .unwrap_or_else(|e| panic!("cap: {e}"));
        for case in section
            .get("case")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_table)
        {
            cases += 1;
            let query = str_of(case, "query").unwrap_or("");
            let wanted = if query.trim().is_empty() { 1 } else { 2 };
            let clip_kinds = clip_kinds_mask(case);
            let blocks = live.blocks_with_kinds(query, Scope::Clipboard, clip_kinds, wanted);
            if let Err(why) = check(case, &blocks) {
                failures.push(format!("  [{name}] {query:?}: {why}"));
            }
        }
    }
    println!(
        "clipboard-v1: {} of {cases} cases pass",
        cases - failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} of {cases} clipboard cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
