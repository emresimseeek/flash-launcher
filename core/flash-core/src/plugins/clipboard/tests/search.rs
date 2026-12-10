//! Clipboard scope rules, RAM + FTS5 search ordering, fallback, cancellation and error notices.

use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock, Weak};

use flash_store::ClipPut;

use super::super::DISK_SLOT;
use super::super::fts::CHECK_EVERY_ROWS;
use super::super::test_support::{T0, disk_put, fixture};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::core::Core;
use crate::error::ErrorKind;
use crate::search::SearchRequest;
use crate::test_support::records::db_writer;

#[test]
fn root_never_runs_the_clipboard_and_keeps_one_block() {
    let f = fixture("scope-root");
    f.copy_text("alpha clip");
    let n = f.search("alpha", Scope::Root, 0);
    let blocks = f.blocks(n);
    assert_eq!(blocks.len(), 1);
    assert!(
        blocks[0]
            .rows
            .iter()
            .all(|r| r.plugin != PluginId::CLIPBOARD)
    );
    let n = f.search("clipboard", Scope::Root, 0);
    let blocks = f.blocks(n);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].rows[0].title, "Clipboard History");
    assert_eq!(blocks[0].rows[0].kind, RecordKind::Command as u16);
    let action = f
        .core
        .activate(n, blocks[0].block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(action, Action::ShowList("clipboard".into()));
}

#[test]
fn the_clipboard_scope_browses_in_one_block_and_searches_in_two() {
    let f = fixture("scope-clip");
    for t in ["alpha", "beta", "gamma"] {
        f.copy_text(t);
    }
    let n = f.search("", Scope::Clipboard, 0);
    let browse = f.blocks(n);
    assert_eq!(browse.len(), 1, "browse is one block");
    assert_eq!(browse[0].titles(), ["gamma", "beta", "alpha"]);
    let n = f.search("beta", Scope::Clipboard, 0);
    let blocks = f.blocks(n);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[1].block_no, blocks[0].block_no + 1);
    for b in &blocks {
        assert_eq!(b.titles(), ["beta"]);
        assert!(b.rows.iter().all(|r| r.plugin == PluginId::CLIPBOARD));
        assert!(b.rows.iter().all(|r| r.kind == RecordKind::Clip as u16));
    }
}

#[test]
fn rows_order_by_tier_then_last_use_and_mark_the_words() {
    let f = fixture("search-order");
    f.copy_text("notes about the invoice");
    f.copy_text("invoice for march");
    f.copy_text("another invoice here");
    f.copy_text("the march invoice");
    let (first, _) = f.clip_blocks("invoice");
    assert_eq!(
        first.titles(),
        [
            "invoice for march",
            "the march invoice",
            "another invoice here",
            "notes about the invoice"
        ],
        "prefix first, then word starts newest first"
    );
    let row = &first.rows[1];
    assert_eq!(
        row.matches,
        [(10, 7)],
        "ranges come from where the word occurs"
    );
    assert!(first.rows.iter().all(|r| r.icon_key.is_empty()));
}

#[test]
fn the_fallback_runs_only_when_no_word_matches() {
    let f = fixture("search-fallback");
    f.copy_text("axlxpxhxa new");
    f.copy_text("alpha beta");
    let (first, _) = f.clip_blocks("alpha");
    assert_eq!(
        first.titles(),
        ["alpha beta"],
        "a substring hit means no fuzzy rows"
    );
    let (first, _) = f.clip_blocks("axph");
    assert_eq!(first.rows[0].title, "axlxpxhxa new");
    assert_eq!(
        first.rows[0].tier(),
        u32::from(flash_search::Tier::Fuzzy as u8)
    );
    assert_eq!(first.rows[0].matches, []);
}

#[test]
fn the_fallback_sees_only_the_first_256_bytes() {
    let f = fixture("search-fallback-head");
    let late = format!("{} zqvwk", "pad ".repeat(80));
    f.copy_text(&late);
    let (first, _) = f.clip_blocks("zqk");
    assert_eq!(
        first.rows.len(),
        0,
        "the fuzzy fallback never looks past 256 bytes"
    );
}

#[test]
fn a_word_past_the_mirror_key_is_found_by_fts_on_its_mirror_slot() {
    let f = fixture("search-past-key");
    let long = format!("{} needlework", "pad ".repeat(1200));
    f.copy_text(&long);
    f.copy_text("other");
    f.flush();
    let (first, second) = f.clip_blocks("needlework");
    assert_eq!(first.rows.len(), 0);
    assert_eq!(second.rows.len(), 1);
    assert!(
        second.rows[0].slot & DISK_SLOT == 0,
        "a mirror item keeps its mirror slot"
    );
    assert_eq!(
        second.rows[0].tier(),
        u32::from(flash_search::Tier::Substring as u8)
    );
}

#[test]
fn an_item_found_in_ram_and_by_fts_appears_once() {
    let f = fixture("search-once");
    f.copy_text("invoice march");
    f.flush();
    let (first, second) = f.clip_blocks("invoice");
    assert_eq!(first.titles(), ["invoice march"]);
    assert_eq!(second.titles(), ["invoice march"]);
    assert_eq!(
        first.rows[0].tier(),
        second.rows[0].tier(),
        "the RAM tier stays"
    );
}

#[test]
fn mirror_and_disk_slots_never_collide() {
    let f = fixture("search-slots");
    // Disk ids 1..=6, so disk id 5 exists; the mirror is cut to one item.
    for i in 0..6 {
        f.copy_text(&format!("shared word {i}"));
    }
    f.flush();
    f.core.test_set_clip_mirror_cap(1).unwrap();
    let (_, second) = f.clip_blocks("shared");
    let slots: Vec<u32> = second.rows.iter().map(|r| r.slot).collect();
    assert_eq!(second.rows.len(), 6, "{slots:?}");
    let disk: Vec<u32> = slots
        .iter()
        .filter(|s| *s & DISK_SLOT != 0)
        .map(|s| s & !DISK_SLOT)
        .collect();
    assert_eq!(disk.len(), 5);
    assert!(disk.contains(&5));
    assert!(slots.contains(&0), "the one mirror item is slot 0");
    let mut titles = second.titles();
    titles.sort_unstable();
    titles.dedup();
    assert_eq!(titles.len(), 6);
}

#[test]
fn a_newer_ram_clip_beats_an_older_disk_clip_with_the_same_word() {
    let f = fixture("search-ram-vs-disk");
    f.copy_text("old note: the zebra crossing");
    f.flush();
    f.core.test_set_clip_mirror_cap(1).unwrap();
    let padded = format!("{} zebra", "x".repeat(80));
    f.copy_text(&padded);
    let (first, second) = f.clip_blocks("zebra");
    assert_eq!(first.rows.len(), 1);
    assert_eq!(
        first.rows[0].tier(),
        u32::from(flash_search::Tier::Substring as u8)
    );
    assert_eq!(second.rows.len(), 2);
    assert_eq!(
        second.rows[0].title, padded,
        "both Substring: the newer wins"
    );
    assert_eq!(second.rows[1].title, "old note: the zebra crossing");
}

#[test]
fn an_fts_hit_raises_a_mirror_item_the_fallback_held() {
    let f = fixture("search-raise-fallback");
    f.copy_text("zebra old note");
    f.flush();
    f.core.test_set_clip_mirror_cap(1).unwrap();
    // The word sits past the 4096-byte key, and the head fuzzy-matches it, so the fast phase
    // holds this item through the fallback before FTS finds the real word.
    let long = format!("zxexbxrxa {} zebra", "pad ".repeat(1200));
    f.copy_text(&long);
    f.flush();
    let (first, second) = f.clip_blocks("zebra");
    assert_eq!(first.rows.len(), 1);
    assert!(first.rows[0].title.starts_with("zxexbxrxa"));
    assert!(first.rows[0].tier() < u32::from(flash_search::Tier::Substring as u8));
    assert_eq!(second.rows.len(), 2);
    assert!(
        second.rows[0].title.starts_with("zxexbxrxa"),
        "the newer clip with the word leads: {:?}",
        second.titles()
    );
    assert_eq!(second.rows[1].title, "zebra old note");
    assert_eq!(
        second.rows[0].tier(),
        u32::from(flash_search::Tier::Substring as u8)
    );
}

#[test]
fn a_newer_query_stops_the_fts_stream() {
    let f = fixture("search-cancel");
    let puts: Vec<ClipPut> = (0..100_000_i64)
        .map(|i| disk_put(&format!("common word {i}"), T0 - 1_000_000 + i))
        .collect();
    f.put_on_disk(&puts);
    let weak: Arc<OnceLock<Weak<Core>>> = Arc::new(OnceLock::new());
    let _ = weak.set(Arc::downgrade(&f.core));
    let plugin = f.plugin();
    let disk = plugin.test_disk();
    let hook_weak = Arc::clone(&weak);
    *disk.row_hook.lock().unwrap() = Some(Box::new(move |rows| {
        if rows == 300
            && let Some(core) = hook_weak.get().and_then(Weak::upgrade)
        {
            let _ = core.search(&SearchRequest {
                text: "zzz",
                scope: Scope::Root,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            });
        }
    }));
    disk.rows_streamed.store(0, Ordering::SeqCst);
    let n = f.search("common", Scope::Clipboard, 0);
    let first = f.block(n);
    assert_eq!(first.rows.len(), 0, "the rows are on disk only");
    let rest = f.more(n);
    assert_eq!(rest.len(), 0, "no second block for the superseded query");
    let streamed = disk.rows_streamed.load(Ordering::SeqCst);
    let max_streamed = usize::try_from(2 * CHECK_EVERY_ROWS).unwrap();
    assert!(
        streamed <= max_streamed,
        "stopped at the next checkpoint: {streamed}"
    );
    *disk.row_hook.lock().unwrap() = None;
}

#[test]
fn a_sink_full_of_better_rows_skips_the_fts_phase() {
    let f = fixture("search-skip");
    f.copy_text("alpha");
    f.flush();
    let plugin = f.plugin();
    let before = plugin.test_disk().skipped_phases.load(Ordering::SeqCst);
    let n = f.search("alpha", Scope::Clipboard, 1);
    let blocks = f.blocks(n);
    assert_eq!(blocks.len(), 2, "the second block still goes out");
    assert_eq!(
        plugin.test_disk().skipped_phases.load(Ordering::SeqCst),
        before + 1
    );
}

#[test]
fn no_old_mirror_snapshot_stays_pinned_after_a_query() {
    let f = fixture("search-pin");
    f.copy_text("alpha");
    let n = f.search("alpha", Scope::Clipboard, 0);
    let _ = f.blocks(n);
    let view = f.plugin().view_snapshot();
    // The plugin's current pointer and this handle; the boost cache keeps none.
    assert_eq!(Arc::strong_count(&view), 2);
}

#[test]
fn a_failing_fts_reader_gives_one_notice() {
    let f = fixture("search-broken");
    f.copy_text("alpha");
    f.flush();
    let other = db_writer(&f.dir);
    other.execute_batch("DROP TABLE clip_fts").unwrap();
    for q in ["alpha", "alph", "alpha"] {
        let n = f.search(q, Scope::Clipboard, 0);
        let blocks = f.blocks(n);
        assert_eq!(blocks.len(), 2, "the second block still goes out");
    }
    let errors = f.errors();
    assert_eq!(errors, [ErrorKind::Io]);
}
