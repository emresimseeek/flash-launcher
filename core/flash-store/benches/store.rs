//! Start-up cost of the store: open with pragmas and a no-op migration, the prune
//! that deletes nothing, then the read-only load of every ranking row.

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use flash_store::{CivilDate, WriteOp, open, start};

const TODAY: CivilDate = CivilDate {
    year: 2026,
    month: 11,
    day: 25,
};
// 2026-11-25 in days since the Unix epoch; every seeded stamp is recent, so nothing is pruned.
const NOW_DAYS: f64 = 20_782.0;

fn seeded_dir() -> PathBuf {
    // The db/ folder of a data folder, where the core keeps flash.db.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/bench-tmp/store/db");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("bench dir: {e}"));
    let mut writer = open(&dir, TODAY)
        .unwrap_or_else(|e| panic!("open: {e}"))
        .writer;
    let mut batch = Vec::with_capacity(20_000);
    for i in 0..10_000_u32 {
        let days = f64::from(i % 200);
        batch.push(WriteOp::Frecency {
            item_key: format!("files:/Users/someone/Documents/project-{i}/notes.md"),
            stamp: NOW_DAYS - days,
        });
        batch.push(WriteOp::Pick {
            query: format!("q{}", i % 2000),
            item_key: format!("apps:com.example.app{i}"),
            stamp: NOW_DAYS - days,
        });
    }
    writer.apply(&batch).unwrap_or_else(|e| panic!("seed: {e}"));
    dir
}

fn open_load_10k(c: &mut Criterion) {
    let dir = seeded_dir();
    let mut group = c.benchmark_group("store");
    // File opens and a WAL checkpoint per iteration swing more than pure compute does.
    group.sample_size(50);
    group.measurement_time(Duration::from_secs(8));
    group.bench_function("open_load_10k", |b| {
        b.iter(|| {
            let started =
                start(&dir, TODAY, NOW_DAYS, 300.0).unwrap_or_else(|e| panic!("start: {e}"));
            assert_eq!(started.pruned, (0, 0));
            assert_eq!(
                started.rows.frecency.len() + started.rows.picks.len(),
                20_000
            );
            black_box(started);
        });
    });
    group.finish();
}

criterion_group!(benches, open_load_10k);
criterion_main!(benches);
