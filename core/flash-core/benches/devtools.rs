//! Developer tools benchmarks: non-matching word rejection, `#hex` colour rows, and `2d6` dice draw.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group};
use flash_core::devtools::random::RandomStream;
use flash_core::plugin::{PluginView, RowInput, RowScratch};
use flash_core::plugins::devtools::DevToolsView;
use flash_search::{Boosts, Candidate, DefaultMatcher, FoldedQuery, Query, Sink};

const WORDS: [&str; 10] = [
    "gc",
    "7-zip",
    "notepad++",
    "slack",
    "1password",
    "c++",
    "42",
    "vs code",
    "saf",
    "(2+",
];

const BENCH_KEY: [u8; 32] = [
    0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
];

fn folded(text: &str) -> FoldedQuery {
    let mut fq = FoldedQuery::new();
    fq.set(text);
    fq
}

fn run_query(
    view: &DevToolsView,
    raw: &str,
    folded: &FoldedQuery,
    matcher: &mut DefaultMatcher,
    candidates: &mut Vec<Candidate>,
    scratch: &mut RowScratch,
) {
    let boosts = Boosts::default();
    let mut q = Query {
        raw,
        folded,
        matcher,
        candidates,
        chunk: 2048,
        boosts: &boosts,
    };
    let mut sink = Sink::new(10);
    view.search(&mut q, &mut sink);
    let input = RowInput {
        raw,
        folded,
        query_no: 1,
    };
    for hit in sink.finish() {
        scratch.clear();
        black_box(view.row(hit, &input, scratch).is_some());
    }
}

fn devtools(c: &mut Criterion) {
    let view = DevToolsView::new(Some(Arc::new(RandomStream::new(BENCH_KEY))), 20, true);
    let folded_words: Vec<FoldedQuery> = WORDS.iter().map(|w| folded(w)).collect();
    let folded_color = folded("#ff8800");
    let folded_dice = folded("2d6");

    let mut group = c.benchmark_group("devtools");
    group.bench_function("reject_words", |b| {
        let mut matcher = DefaultMatcher::default();
        let mut candidates = Vec::new();
        let mut scratch = RowScratch::default();
        b.iter(|| {
            for (raw, folded) in WORDS.iter().zip(&folded_words) {
                run_query(
                    &view,
                    black_box(raw),
                    folded,
                    &mut matcher,
                    &mut candidates,
                    &mut scratch,
                );
            }
        });
    });
    group.bench_function("keystroke_color", |b| {
        let mut matcher = DefaultMatcher::default();
        let mut candidates = Vec::new();
        let mut scratch = RowScratch::default();
        b.iter(|| {
            run_query(
                &view,
                black_box("#ff8800"),
                &folded_color,
                &mut matcher,
                &mut candidates,
                &mut scratch,
            );
        });
    });
    group.bench_function("keystroke_dice", |b| {
        let mut matcher = DefaultMatcher::default();
        let mut candidates = Vec::new();
        let mut scratch = RowScratch::default();
        b.iter(|| {
            run_query(
                &view,
                black_box("2d6"),
                &folded_dice,
                &mut matcher,
                &mut candidates,
                &mut scratch,
            );
        });
    });
    group.finish();
}

criterion_group!(benches, devtools);
