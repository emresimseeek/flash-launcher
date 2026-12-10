//! File index costs. Budgeted in tests/budgets/budgets.toml.

#[path = "../tests/support/mod.rs"]
#[expect(dead_code, reason = "the bench reads the trees, not their statistics")]
mod support;

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use flash_index::{
    Base, Blocked, DIR, IndexView, Journal, Op, Overlay, WalkCounters, WalkRules, base_path,
    journal_path, walk,
};
use flash_search::Sink;
use support::{SEARCH_SINK_CAP, SearchBuffers, SplitMix64, search_once};

fn bench_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp/index")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("bench dir: {e}"));
    d
}

fn long(c: &mut Criterion) -> criterion::BenchmarkGroup<'_, criterion::measurement::WallTime> {
    let mut group = c.benchmark_group("index");
    // Each iteration touches a million entries; ten samples keep the gate to a few seconds.
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(8));
    group
}

fn base_1m() -> (Arc<Base>, support::Tree, PathBuf) {
    let tree = support::tree(1_000_000);
    let d = bench_dir("base_1m");
    support::builder(&tree)
        .finish(0, 0, 1)
        .write_atomic(&d)
        .unwrap_or_else(|e| panic!("write: {e}"));
    let file = base_path(&d);
    let base = Base::open(&file).unwrap_or_else(|e| panic!("open: {e}"));
    (Arc::new(base), tree, file)
}

fn build_1m(c: &mut Criterion) {
    let tree = support::tree(1_000_000);
    let mut group = c.benchmark_group("index");
    // Building moves about 70 MB through the allocator, so its timing follows memory pressure from
    // the rest of the machine; more samples over a longer window steady the median.
    group.sample_size(20);
    group.measurement_time(Duration::from_secs(20));
    group.bench_function("build_1m", |b| {
        b.iter_batched(
            || support::builder(&tree),
            // Returned, so criterion frees the 30 MB result outside the timed part.
            |builder| builder.finish(0, 0, 1),
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

fn shared_base_1m() -> &'static (Arc<Base>, support::Tree, PathBuf) {
    static SHARED: OnceLock<(Arc<Base>, support::Tree, PathBuf)> = OnceLock::new();
    SHARED.get_or_init(base_1m)
}

fn open_1m(c: &mut Criterion) {
    let (_base, _tree, file) = shared_base_1m();
    let mut group = long(c);
    group.bench_function("open_1m", |b| {
        b.iter(|| black_box(Base::open(file).map_or(0, |b| b.len())));
    });
    group.finish();
}

fn search_1m(c: &mut Criterion) {
    let (base, _tree, _file) = shared_base_1m();
    let view = IndexView::new(Arc::clone(base), Arc::new(Overlay::new(base.len())));
    let mut buffers = SearchBuffers::new();
    let mut sink = Sink::new(SEARCH_SINK_CAP);
    let mut group = long(c);
    group.bench_function("search_1m", |b| {
        b.iter(|| {
            let keys = view.keys(&[]);
            black_box(search_once(
                &keys,
                view.len(),
                black_box("bdgt"),
                &mut buffers,
                &mut sink,
            ))
        });
    });
    group.finish();
}

fn resolve_depth8(c: &mut Criterion) {
    let (base, tree, _file) = shared_base_1m();
    let view = IndexView::new(Arc::clone(base), Arc::new(Overlay::new(base.len())));
    // A depth-8 path of the same base.
    let deep = (0..tree.entries.len())
        .find(|&i| tree.entries[i].depth == 8)
        .unwrap_or(1);
    let deep_path = support::path_of(tree, deep, support::ROOT);
    let mut group = c.benchmark_group("index");
    group.bench_function("resolve_depth8", |b| {
        b.iter(|| black_box(view.resolve(black_box(&deep_path))));
    });
    group.finish();
}

// The same search over a base whose second root (about 3 % of the entries, with their own hits)
// is hidden: every candidate pays the hidden-set bit test and that root's hits are refused.
fn search_1m_hidden_root(c: &mut Criterion) {
    let (_base, tree, _file) = shared_base_1m();
    let d = bench_dir("base_1m_hidden");
    support::builder_two_roots(tree)
        .finish(0, 0, 1)
        .write_atomic(&d)
        .unwrap_or_else(|e| panic!("write: {e}"));
    let base = Arc::new(Base::open(&base_path(&d)).unwrap_or_else(|e| panic!("open: {e}")));
    let view = IndexView::new(Arc::clone(&base), Arc::new(Overlay::new(base.len())));
    let hidden = view.hidden_ids(0b10);
    assert!(hidden.hidden_live() > 0, "the second root hides entries");
    let mut buffers = SearchBuffers::new();
    let mut sink = Sink::new(SEARCH_SINK_CAP);
    let mut group = long(c);
    group.bench_function("search_1m_hidden_root", |b| {
        b.iter(|| {
            let keys = view.keys(&[]).hiding(Some(&hidden));
            black_box(search_once(
                &keys,
                view.len(),
                black_box("bdgt"),
                &mut buffers,
                &mut sink,
            ))
        });
    });
    group.finish();
}

fn apply_100(c: &mut Criterion) {
    let (base, _tree, _file) = shared_base_1m();
    let view = IndexView::new(Arc::clone(base), Arc::new(Overlay::new(base.len())));
    // A 10 000-entry overlay first: adds, kills and moves spread over the base.
    let mut overlay = Overlay::new(base.len());
    let mut rng = SplitMix64::new(5);
    let len = base.len();
    for i in 0..10_000_u32 {
        let id = 1 + u32::try_from(rng.below(len as usize - 1)).unwrap_or(1);
        let op = match i % 3 {
            0 => Op::Add {
                parent: view.parent(id).min(len - 1),
                name: format!("added-{i}.txt"),
                flags: 0,
            },
            1 => Op::Kill { id },
            _ => Op::Move {
                id,
                parent: view.parent(id).min(len - 1),
                name: format!("moved-{i}.md"),
            },
        };
        overlay.apply_op(&op);
    }
    let overlay = Arc::new(overlay);
    // 40 Created, 30 Removed, 30 Renamed, 5 of them folders.
    let mut batch = Vec::new();
    for i in 0..100_u32 {
        let id = 1 + u32::try_from(rng.below(len as usize - 1)).unwrap_or(1);
        let dir = i % 20 == 0;
        batch.push(match i % 10 {
            0..=3 => Op::Add {
                parent: view.parent(id).min(len - 1),
                name: format!("new-{i}"),
                flags: if dir { DIR } else { 0 },
            },
            4..=6 => Op::Kill { id },
            _ => Op::Move {
                id,
                parent: view.parent(id).min(len - 1),
                name: format!("renamed-{i}"),
            },
        });
    }
    let d = bench_dir("apply_100");
    let mut journal =
        Journal::create(&journal_path(&d), 1).unwrap_or_else(|e| panic!("journal: {e}"));
    let mut group = c.benchmark_group("index");
    group.bench_function("apply_100", |b| {
        b.iter(|| {
            let next = overlay.apply(black_box(&batch));
            journal
                .append(9, &batch)
                .unwrap_or_else(|e| panic!("append: {e}"));
            black_box(next.entries())
        });
    });
    group.finish();
}

fn walk_10k(c: &mut Criterion) {
    let tree = support::tree(10_000);
    let root = bench_dir("walk_10k").join("tree");
    support::write_to(&tree, &root);
    let roots = vec![root.to_str().unwrap_or("").to_owned()];
    let rules = WalkRules {
        skip: vec!["node_modules".to_owned()],
        skips_hidden: true,
        ..WalkRules::default()
    };
    let cancel = AtomicBool::new(false);
    let mut group = c.benchmark_group("index");
    // File system timing varies more than RAM work; a longer window steadies the median.
    group.sample_size(60);
    group.measurement_time(Duration::from_secs(20));
    group.bench_function("walk_10k", |b| {
        b.iter(|| {
            let counters = WalkCounters::default();
            let built =
                walk(&roots, &rules, 4, &cancel, &counters).unwrap_or_else(|e| panic!("walk: {e}"));
            black_box(built.len())
        });
    });
    group.finish();
}

fn walk_10k_exclude_256(c: &mut Criterion) {
    let tree = support::tree(10_000);
    let root = bench_dir("walk_10k_exclude_256").join("tree");
    support::write_to(&tree, &root);
    let roots = vec![root.to_str().unwrap_or("").to_owned()];
    let excluded: Vec<String> = (0..256)
        .map(|i| format!("{}/does-not-exist-{i:03}", roots[0]))
        .collect();
    let rules = WalkRules {
        skip: vec!["node_modules".to_owned()],
        skips_hidden: true,
        exclude: Blocked::new(excluded),
        ..WalkRules::default()
    };
    let cancel = AtomicBool::new(false);
    let mut group = c.benchmark_group("index");
    group.sample_size(60);
    group.measurement_time(Duration::from_secs(20));
    group.bench_function("walk_10k_exclude_256", |b| {
        b.iter(|| {
            let counters = WalkCounters::default();
            let built =
                walk(&roots, &rules, 4, &cancel, &counters).unwrap_or_else(|e| panic!("walk: {e}"));
            black_box(built.len())
        });
    });
    group.finish();
}

// Search over 1M entries after killing a 10 000-entry excluded subtree in the overlay.
fn search_1m_excluded(c: &mut Criterion) {
    let (base, _tree, _file) = shared_base_1m();
    let mut overlay = Overlay::new(base.len());
    for id in 1..=10_000_u32.min(base.len().saturating_sub(1)) {
        overlay.apply_op(&Op::Kill { id });
    }
    let view = IndexView::new(Arc::clone(base), Arc::new(overlay));
    let mut buffers = SearchBuffers::new();
    let mut sink = Sink::new(SEARCH_SINK_CAP);
    let mut group = long(c);
    group.bench_function("search_1m_excluded", |b| {
        b.iter(|| {
            let keys = view.keys(&[]);
            black_box(search_once(
                &keys,
                view.len(),
                black_box("bdgt"),
                &mut buffers,
                &mut sink,
            ))
        });
    });
    group.finish();
}

criterion_group!(
    benches,
    build_1m,
    open_1m,
    search_1m,
    search_1m_hidden_root,
    search_1m_excluded,
    resolve_depth8,
    apply_100,
    walk_10k,
    walk_10k_exclude_256
);
criterion_main!(benches);
