//! Benchmarks for Calculator History scope browse, search, and slow-phase load at 1000 entries.

use std::hint::black_box;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use criterion::{BatchSize, Criterion, criterion_group};
use flash_core::abi::Scope;
use flash_core::plugins::calc_history::MAX_HISTORY_ENTRIES;
use flash_core::{Core, CoreClock, CoreConfig, Event, EventSink, SearchRequest};
use flash_store::{CalcHistoryPut, CivilDate, WriteOp};

use crate::core_support::{BENCH_NOW_MS, Block, read_block, wait_for};

fn seed_db(dir: &Path, count: usize) {
    let _ = std::fs::remove_dir_all(dir);
    let db_dir = dir.join("db");
    std::fs::create_dir_all(&db_dir).unwrap_or_else(|e| panic!("mkdir: {e}"));
    let mut writer = flash_store::open(
        &db_dir,
        CivilDate {
            year: 2026,
            month: 12,
            day: 1,
        },
    )
    .unwrap_or_else(|e| panic!("open: {e}"))
    .writer;
    let ops: Vec<WriteOp> = (0..count)
        .map(|i| {
            let expr = format!("{i} km in mi");
            let ans = format!(
                "{:.4} mi",
                f64::from(u32::try_from(i).unwrap_or(0)) * 0.621_371
            );
            let hash = *blake3::hash(expr.as_bytes()).as_bytes();
            WriteOp::CalcHistoryPut(CalcHistoryPut {
                hash,
                expression: expr,
                answer: ans,
                used_at: BENCH_NOW_MS - i64::try_from(count - i).unwrap_or(0) * 1000,
                max_entries: MAX_HISTORY_ENTRIES,
            })
        })
        .collect();
    writer.apply(&ops).unwrap_or_else(|e| panic!("apply: {e}"));
}

fn open_core(dir: &Path) -> (Core, mpsc::Receiver<Block>) {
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
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(BENCH_NOW_MS))),
        calc_history: true,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    (core, rx)
}

fn req(text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Calculator,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn bench_calc_history(c: &mut Criterion) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp/calc_history_1000");
    seed_db(&dir, MAX_HISTORY_ENTRIES);

    let (core, rx) = open_core(&dir);
    // Warm load the 1000-entry mirror once (2 blocks: empty fast, loaded slow).
    let q0 = core
        .search(&req(""))
        .unwrap_or_else(|e| panic!("search: {e}"));
    let _ = wait_for(&rx, q0);
    let warm = wait_for(&rx, q0);
    assert_eq!(warm.titles.len(), 50);

    let mut group = c.benchmark_group("calc_history");
    group.measurement_time(Duration::from_secs(5));

    group.bench_function("browse_1000", |b| {
        b.iter(|| {
            let q = core
                .search(&req(black_box("")))
                .unwrap_or_else(|e| panic!("search: {e}"));
            let block = wait_for(&rx, q);
            black_box(block.titles.len());
        });
    });

    group.bench_function("search_1000", |b| {
        b.iter(|| {
            let q = core
                .search(&req(black_box("99 km")))
                .unwrap_or_else(|e| panic!("search: {e}"));
            // Typed query on FastThenSlow emits fast + slow blocks; drain both.
            let b1 = wait_for(&rx, q);
            let b2 = wait_for(&rx, q);
            black_box((b1.titles.len(), b2.titles.len()));
        });
    });

    drop(core);

    group.bench_function("load_1000", |b| {
        b.iter_batched(
            || open_core(&dir),
            |(fresh, fresh_rx)| {
                let q = fresh
                    .search(&req(""))
                    .unwrap_or_else(|e| panic!("search: {e}"));
                let _ = wait_for(&fresh_rx, q);
                let loaded = wait_for(&fresh_rx, q);
                black_box(loaded.titles.len());
                drop(fresh);
            },
            BatchSize::PerIteration,
        );
    });

    group.finish();
}

criterion_group!(benches, bench_calc_history);
