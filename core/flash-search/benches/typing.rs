//! The per-key snippet matcher. Budgeted in
//! tests/budgets/budgets.toml.

use crate::typing_support as typing;

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group};
use flash_search::{Key, KeyWindow, KeywordSet, MAX_KEYWORD_CHARS};

fn stream_1k(c: &mut Criterion) {
    let stream = typing::stream_1k();
    let set = KeywordSet::build(stream.snippets.iter().map(|s| s.keyword.as_str()));
    assert_eq!(set.disabled_count(), 0);
    let texts: Vec<(Arc<str>, bool)> = stream
        .snippets
        .iter()
        .map(|s| (Arc::from(s.text.as_str()), typing::pastes(&s.text)))
        .collect();
    let mut group = c.benchmark_group("typing");
    group.bench_function("stream_1k", |b| {
        b.iter(|| {
            let mut window = KeyWindow::new();
            let mut fired = 0_u32;
            for &key in &stream.keys {
                if let Some(f) = window.key(&set, black_box(key)) {
                    let (text, paste) = &texts[f.index as usize];
                    window.arm_echo(f.erase, (!paste).then(|| Arc::clone(text)));
                    fired += 1;
                }
            }
            black_box(fired)
        });
    });
    group.finish();
}

fn worst_1k(c: &mut Criterion) {
    let keywords = typing::worst_keywords();
    let set = KeywordSet::build(keywords.iter().map(String::as_str));
    assert_eq!(set.disabled_count(), 0);
    let mut window = KeyWindow::new();
    for _ in 0..MAX_KEYWORD_CHARS - 1 {
        window.key(&set, Key::Char('a'));
    }
    let mut group = c.benchmark_group("typing");
    group.bench_function("worst_1k", |b| {
        b.iter(|| {
            for _ in 0..typing::STREAM_KEYS {
                black_box(window.key(&set, black_box(Key::Char('a'))));
            }
        });
    });
    group.finish();
}

criterion_group!(benches, stream_1k, worst_1k);
