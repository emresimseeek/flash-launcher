//! Benchmarks for the Switch Windows feed and scope keystroke search.

use std::hint::black_box;
use std::sync::{Arc, Mutex, mpsc};

use criterion::{Criterion, criterion_group};
use flash_core::abi::{
    OPEN_WINDOW_FLAG_CAN_CLOSE, OPEN_WINDOW_FLAG_CAN_FULL_SCREEN, OPEN_WINDOW_FLAG_CAN_HIDE_APP,
    OPEN_WINDOW_FLAG_CAN_MINIMIZE, Scope,
};
use flash_core::plugins::open_windows::OpenWindowRecord;
use flash_core::{Core, CoreClock, CoreConfig, Event, EventSink, SearchRequest};

use crate::core_support::{BENCH_NOW_MS, Block, read_block, wait_for};

fn windows_core(name: &str) -> (Core, mpsc::Receiver<Block>) {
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
        open_windows: true,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    (core, rx)
}

fn sample_open_windows() -> Vec<OpenWindowRecord> {
    let flags = OPEN_WINDOW_FLAG_CAN_MINIMIZE
        | OPEN_WINDOW_FLAG_CAN_CLOSE
        | OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
        | OPEN_WINDOW_FLAG_CAN_HIDE_APP;
    (0..300_u32)
        .map(|i| {
            let app_idx = i % 40;
            OpenWindowRecord {
                token: format!("w{i}"),
                title: format!("Document {i:03} — Quarterly Budget Review"),
                app_name: format!("App{app_idx:02}"),
                icon_key: format!("com.example.app{app_idx:02}"),
                flags,
            }
        })
        .collect()
}

fn bench_open_windows(c: &mut Criterion) {
    let mut group = c.benchmark_group("open_windows");
    let (core, rx) = windows_core("open-windows");
    let records = sample_open_windows();
    let mut alt_records = records.clone();
    "Document 000 — Updated Budget".clone_into(&mut alt_records[0].title);
    let mut toggle = false;

    group.bench_function("feed_300", |b| {
        b.iter(|| {
            toggle = !toggle;
            let batch = if toggle {
                records.clone()
            } else {
                alt_records.clone()
            };
            let _ = black_box(core.set_open_windows(batch));
        });
    });

    core.set_open_windows(records)
        .unwrap_or_else(|e| panic!("feed: {e}"));
    let req = SearchRequest {
        text: "bud",
        scope: Scope::OpenWindows,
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

criterion_group!(benches, bench_open_windows);
