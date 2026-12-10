//! Per-keystroke search costs. Budgeted in tests/budgets/budgets.toml.

use crate::support;

use std::hint::black_box;

use criterion::{Criterion, criterion_group};
use flash_search::{DefaultMatcher, HighlightScratch, Highlighter, Sink, fold_into};
use support::{
    BENCH_SINK_CAP, Keystroke, LONG_MEASUREMENT_TIME, LONG_SAMPLE_SIZE, corpus_set, paths_set,
};

fn fold_names(c: &mut Criterion) {
    let corpus = corpus_set();
    let mut out = String::new();
    let mut group = c.benchmark_group("fold");
    group.bench_function("corpus_names", |b| {
        b.iter(|| {
            for name in &corpus.names {
                out.clear();
                fold_into(black_box(name), &mut out);
                black_box(out.len());
            }
        });
    });
    group.finish();
}

fn apps_corpus(c: &mut Criterion) {
    let mut group = c.benchmark_group("search");
    corpus_queries(
        &mut group,
        "apps_corpus",
        &["saf", "gc", "google chr", "chorme", "微信"],
    );
    // The typo tier with its edit distance: the four typo cases of v1.
    corpus_queries(
        &mut group,
        "apps_typo",
        &["chorme", "slakc", "telegarm", "fierfox"],
    );
    group.finish();
}

/// One budget over `queries` on the app corpus, each with the highlights of its rows.
fn corpus_queries(
    group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>,
    name: &str,
    queries: &[&str],
) {
    let corpus = corpus_set();
    let mut keystroke = Keystroke::new();
    let mut matcher = DefaultMatcher::new();
    let mut sink = Sink::new(BENCH_SINK_CAP);
    let mut scratch = HighlightScratch::new();
    let mut ranges = Vec::new();
    group.bench_function(name, |b| {
        b.iter(|| {
            for &query in queries {
                keystroke.run(&corpus.set, black_box(query), &mut matcher, &mut sink);
                for hit in sink.finish() {
                    let title = &corpus.titles[hit.slot as usize];
                    Highlighter {
                        matcher: &mut matcher,
                        scratch: &mut scratch,
                    }
                    .highlight(
                        &keystroke.folded,
                        hit.tier,
                        hit.key,
                        title,
                        &mut ranges,
                    );
                    black_box(ranges.len());
                }
            }
        });
    });
}

fn paths_1m(c: &mut Criterion) {
    let set = paths_set(1_000_000);
    let mut keystroke = Keystroke::new();
    let mut matcher = DefaultMatcher::new();
    let mut sink = Sink::new(BENCH_SINK_CAP);
    let mut group = c.benchmark_group("search");
    group.sample_size(LONG_SAMPLE_SIZE);
    group.measurement_time(LONG_MEASUREMENT_TIME);
    group.bench_function("paths_1m", |b| {
        b.iter(|| keystroke.run(&set, black_box("bdgt"), &mut matcher, &mut sink));
    });
    group.bench_function("paths_1m_multi", |b| {
        b.iter(|| keystroke.run(&set, black_box("bdgt xls"), &mut matcher, &mut sink));
    });
    group.finish();
}

criterion_group!(benches, fold_names, apps_corpus, paths_1m);
