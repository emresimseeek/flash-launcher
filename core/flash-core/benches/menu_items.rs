//! Benchmarks for the Search Menu Items feed and scope keystroke search.

use std::hint::black_box;
use std::sync::{Arc, Mutex, mpsc};

use criterion::{Criterion, criterion_group};
use flash_core::abi::{MENU_ITEM_FLAG_SUBMENU, MENU_ITEM_NO_PARENT, Scope};
use flash_core::plugins::menu_items::{MAX_MENU_ITEMS, MenuItemRecord};
use flash_core::{Core, CoreClock, CoreConfig, Event, EventSink, SearchRequest};

use crate::core_support::{BENCH_NOW_MS, Block, read_block, wait_for};

fn menu_core(name: &str) -> (Core, mpsc::Receiver<Block>) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(read_block(&block));
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(BENCH_NOW_MS))),
        menu_items: true,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    (core, rx)
}

fn sample_menu_items() -> Vec<MenuItemRecord> {
    let mut records = Vec::with_capacity(MAX_MENU_ITEMS);
    let top_menus = [
        "File", "Edit", "View", "Format", "Navigate", "Editor", "Debug", "Window",
    ];
    for (top_idx, &top_name) in top_menus.iter().enumerate() {
        if records.len() >= MAX_MENU_ITEMS {
            break;
        }
        let top_parent = u32::try_from(records.len()).unwrap_or(0);
        records.push(MenuItemRecord {
            token: format!("m{}", records.len()),
            title: top_name.to_owned(),
            shortcut: String::new(),
            parent: MENU_ITEM_NO_PARENT,
            flags: MENU_ITEM_FLAG_SUBMENU,
        });
        for sub1 in 0..8_u32 {
            if records.len() >= MAX_MENU_ITEMS {
                break;
            }
            let sub1_parent = u32::try_from(records.len()).unwrap_or(0);
            records.push(MenuItemRecord {
                token: format!("m{}", records.len()),
                title: format!("Section {top_idx}-{sub1}"),
                shortcut: String::new(),
                parent: top_parent,
                flags: MENU_ITEM_FLAG_SUBMENU,
            });
            for sub2 in 0..4_u32 {
                if records.len() >= MAX_MENU_ITEMS {
                    break;
                }
                let sub2_parent = u32::try_from(records.len()).unwrap_or(0);
                records.push(MenuItemRecord {
                    token: format!("m{}", records.len()),
                    title: format!("Group {sub2}"),
                    shortcut: String::new(),
                    parent: sub1_parent,
                    flags: MENU_ITEM_FLAG_SUBMENU,
                });
                for leaf in 0..14_u32 {
                    if records.len() >= MAX_MENU_ITEMS {
                        break;
                    }
                    let idx = records.len();
                    records.push(MenuItemRecord {
                        token: format!("m{idx}"),
                        title: format!("Action Item {top_idx}-{sub1}-{sub2}-{leaf}"),
                        shortcut: if leaf == 0 {
                            "\u{2318}F".to_owned()
                        } else {
                            String::new()
                        },
                        parent: sub2_parent,
                        flags: 0,
                    });
                }
            }
        }
    }
    while records.len() < MAX_MENU_ITEMS {
        let idx = records.len();
        records.push(MenuItemRecord {
            token: format!("m{idx}"),
            title: format!("Find Match {idx}"),
            shortcut: String::new(),
            parent: 0,
            flags: 0,
        });
    }
    records
}

fn bench_menu_items(c: &mut Criterion) {
    let mut group = c.benchmark_group("menu_items");
    let (core, rx) = menu_core("menu-items");
    let records = sample_menu_items();
    let mut alt_records = records.clone();
    "Find Updated".clone_into(&mut alt_records[MAX_MENU_ITEMS - 1].title);
    let mut toggle = false;

    group.bench_function("feed_4096", |b| {
        b.iter(|| {
            toggle = !toggle;
            let batch = if toggle {
                records.clone()
            } else {
                alt_records.clone()
            };
            let _ = black_box(core.set_menu_items("com.apple.TextEdit".to_owned(), batch));
        });
    });

    core.set_menu_items("com.apple.TextEdit".to_owned(), records)
        .unwrap_or_else(|e| panic!("feed: {e}"));
    let req = SearchRequest {
        text: "find",
        scope: Scope::MenuItems,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    group.bench_function("keystroke_scope", |b| {
        b.iter(|| {
            let q = core.search(&req).unwrap_or_else(|e| panic!("search: {e}"));
            let block = wait_for(&rx, q);
            black_box(block.titles.len());
        });
    });
    group.finish();
}

criterion_group!(benches, bench_menu_items);
