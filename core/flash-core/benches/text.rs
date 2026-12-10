//! Criterion benchmarks for text input, text-scope entry/keystroke, heavy transforms, and root
//! keystroke with `selected_text` enabled.

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use criterion::{Criterion, criterion_group};
use flash_core::abi::{Pick, Scope, TEXT_INPUT_MAX_BYTES, TextSource};
use flash_core::{Core, CoreConfig, Event, SearchRequest};

use crate::core_support::read_block;

fn bench_core(
    name: &str,
    selected_text: bool,
    dev_tools: bool,
) -> (Core, mpsc::Receiver<flash_core::AlignedBytes>) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = mpsc::channel();
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(Arc::new(move |ev| {
            if let Event::Results(block) = ev {
                let _ = tx.send(block);
            }
        })),
        selected_text,
        dev_tools,
        random_key: dev_tools.then_some([0x42; 32]),
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core start failed: {e}"));
    (core, rx)
}

fn search_sync(
    core: &Core,
    rx: &mpsc::Receiver<flash_core::AlignedBytes>,
    text: &str,
    scope: Scope,
) -> (u64, u64) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_or_else(|e| panic!("search failed: {e}"));
    loop {
        let block = rx.recv().unwrap_or_else(|e| panic!("recv failed: {e}"));
        let parsed = read_block(&block);
        if parsed.query_no == q {
            return (parsed.query_no, parsed.number);
        }
    }
}

fn text_benches(c: &mut Criterion) {
    let text_64k_line = "hello world ".repeat(65_536 / 12);
    let text_64k_lines = "a\n".repeat(65_536 / 2);
    let text_1mib_line = "hello world ".repeat(TEXT_INPUT_MAX_BYTES / 12);
    let text_1mib_lines = "a\n".repeat(TEXT_INPUT_MAX_BYTES / 2);
    let text_1mib_growth = "\u{0390}".repeat(TEXT_INPUT_MAX_BYTES / 2);

    let (core, rx) = bench_core("text-benches", true, false);

    let mut text_group = c.benchmark_group("text");

    text_group.bench_function("set_64k", |b| {
        b.iter(|| {
            core.text_input_set(black_box(&text_64k_line), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
        });
    });

    text_group.bench_function("set_1mib", |b| {
        b.iter(|| {
            core.text_input_set(black_box(&text_1mib_line), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
        });
    });

    text_group.bench_function("scope_entry_64k_single_line", |b| {
        b.iter(|| {
            core.text_input_set(black_box(&text_64k_line), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(search_sync(&core, &rx, "", Scope::Text));
        });
    });

    text_group.bench_function("scope_entry_64k_many_lines", |b| {
        b.iter(|| {
            core.text_input_set(black_box(&text_64k_lines), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(search_sync(&core, &rx, "", Scope::Text));
        });
    });

    text_group.bench_function("scope_entry_1mib_single_line", |b| {
        b.iter(|| {
            core.text_input_set(black_box(&text_1mib_line), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(search_sync(&core, &rx, "", Scope::Text));
        });
    });

    text_group.bench_function("scope_entry_1mib_many_lines", |b| {
        b.iter(|| {
            core.text_input_set(black_box(&text_1mib_lines), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(search_sync(&core, &rx, "", Scope::Text));
        });
    });

    core.text_input_set(&text_64k_line, TextSource::Selection, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = search_sync(&core, &rx, "", Scope::Text);
    text_group.bench_function("keystroke_64k", |b| {
        b.iter(|| {
            black_box(search_sync(&core, &rx, black_box("snake"), Scope::Text));
        });
    });

    core.text_input_set(&text_1mib_lines, TextSource::Selection, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (q_sort, b_sort) = search_sync(&core, &rx, "sort lines", Scope::Text);
    text_group.bench_function("activate_sort_1mib", |b| {
        b.iter(|| {
            let act = core
                .activate(q_sort, b_sort, 0, Pick::Primary)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(act);
        });
    });

    core.text_input_set(&text_1mib_growth, TextSource::Selection, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (q_up, b_up) = search_sync(&core, &rx, "upper", Scope::Text);
    text_group.bench_function("activate_upper_1mib", |b| {
        b.iter(|| {
            let act = core
                .activate(q_up, b_up, 0, Pick::Primary)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(act);
        });
    });

    devtools_text_benches(&mut text_group, &text_64k_line, &text_1mib_line);
    text_group.finish();

    let mut core_group = c.benchmark_group("core");
    core_group.bench_function("keystroke_root_selected_text", |b| {
        b.iter(|| {
            black_box(search_sync(&core, &rx, black_box("sel"), Scope::Root));
        });
    });
    core_group.finish();
}

fn devtools_text_benches(
    text_group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>,
    text_64k_line: &str,
    text_1mib_line: &str,
) {
    let (dev_core, dev_rx) = bench_core("text-benches-devtools", true, true);
    text_group.bench_function("scope_entry_64k_devtools", |b| {
        b.iter(|| {
            dev_core
                .text_input_set(black_box(text_64k_line), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(search_sync(&dev_core, &dev_rx, "", Scope::Text));
        });
    });

    text_group.bench_function("scope_entry_1mib_devtools", |b| {
        b.iter(|| {
            dev_core
                .text_input_set(black_box(text_1mib_line), TextSource::Selection, 0)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(search_sync(&dev_core, &dev_rx, "", Scope::Text));
        });
    });

    let mut json_1mib = String::with_capacity(TEXT_INPUT_MAX_BYTES);
    json_1mib.push('[');
    while json_1mib.len() + 6 < TEXT_INPUT_MAX_BYTES {
        if json_1mib.len() > 1 {
            json_1mib.push(',');
        }
        json_1mib.push_str("12345");
    }
    json_1mib.push(']');
    dev_core
        .text_input_set(&json_1mib, TextSource::Selection, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (q_jf, b_jf) = search_sync(&dev_core, &dev_rx, "format json", Scope::Text);
    text_group.bench_function("activate_json_format_1mib", |b| {
        b.iter(|| {
            let act = dev_core
                .activate(q_jf, b_jf, 0, Pick::Primary)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(act);
        });
    });

    dev_core
        .text_input_set(text_1mib_line, TextSource::Selection, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (q_sha, b_sha) = search_sync(&dev_core, &dev_rx, "sha-256", Scope::Text);
    text_group.bench_function("activate_sha256_1mib", |b| {
        b.iter(|| {
            let act = dev_core
                .activate(q_sha, b_sha, 0, Pick::Primary)
                .unwrap_or_else(|e| panic!("{e}"));
            black_box(act);
        });
    });
}

criterion_group!(benches, text_benches);
