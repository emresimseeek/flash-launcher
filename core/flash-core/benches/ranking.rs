//! A pick on a delivered block: resolve, the plugin's action, the ranking record and the hand-off
//! to the writer thread.

use std::hint::black_box;
use std::sync::Arc;
use std::time::Duration;

use criterion::{Criterion, criterion_group};
use flash_core::CoreClock;
use flash_core::abi::Pick;

use crate::core_support::{BENCH_NOW_MS, apps_core, search, seed_queries, seed_ranking};

fn activate_ranked(c: &mut Criterion) {
    let clock = Arc::new(CoreClock::fixed(BENCH_NOW_MS));
    let (core, rx) = apps_core("activate-ranked", Some(clock));
    seed_ranking(&core, &rx);
    seed_queries(&core, &rx, 2000);
    let block = search(&core, &rx, "gc");
    let mut group = c.benchmark_group("core");
    // Each pick also queues two writes, so the writer commits in the background while this runs.
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(8));
    group.bench_function("activate_ranked", |b| {
        b.iter(|| {
            core.activate(black_box(block.query_no), block.number, 0, Pick::Primary)
                .unwrap_or_else(|e| panic!("activate: {e}"))
        });
    });
    group.finish();
}

criterion_group!(benches, activate_ranked);
