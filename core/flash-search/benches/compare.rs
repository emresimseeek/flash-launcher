//! frizbee against nucleo-matcher on the same work. Not budgeted; feeds the owner's
//! comparison table. Run with `just bench-compare`.

#[path = "support/mod.rs"]
#[expect(
    dead_code,
    reason = "this bench uses the corpus and the path generator only"
)]
mod support;

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use flash_search::{FrizbeeMatcher, Matcher, NucleoMatcher, Sink};
use support::{
    BENCH_SINK_CAP, Keystroke, LONG_MEASUREMENT_TIME, LONG_SAMPLE_SIZE, corpus_set, paths_set,
};

fn compare(c: &mut Criterion) {
    let apps = corpus_set().set;
    let paths = paths_set(1_000_000);
    let mut matchers: [Box<dyn Matcher>; 2] = [
        Box::new(FrizbeeMatcher::new()),
        Box::new(NucleoMatcher::new()),
    ];
    let mut keystroke = Keystroke::new();
    let mut group = c.benchmark_group("compare");
    group.sample_size(LONG_SAMPLE_SIZE);
    group.measurement_time(LONG_MEASUREMENT_TIME);
    for matcher in &mut matchers {
        let name = matcher.name();
        let mut sink = Sink::new(BENCH_SINK_CAP);
        group.bench_function(format!("apps_corpus_{name}"), |b| {
            b.iter(|| {
                for query in ["saf", "gc", "google chr", "chorme", "微信"] {
                    black_box(keystroke.run(&apps, black_box(query), matcher.as_mut(), &mut sink));
                }
            });
        });
        let mut sink = Sink::new(BENCH_SINK_CAP);
        group.bench_function(format!("paths_1m_{name}"), |b| {
            b.iter(|| keystroke.run(&paths, black_box("bdgt"), matcher.as_mut(), &mut sink));
        });
    }
    group.finish();
}

criterion_group!(benches, compare);
criterion_main!(benches);
