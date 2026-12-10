//! Per-keystroke cost of writing a full result block (the row cap of 50).

use std::hint::black_box;

use criterion::{Criterion, criterion_group};
use flash_core::abi::{PluginId, RecordKind};
use flash_core::results::{BlockBuilder, RecordIn};

fn build_50(c: &mut Criterion) {
    let rows: Vec<(String, String, String)> = (0..50)
        .map(|i| {
            (
                format!("Application {i}"),
                format!("/Applications/Application {i}.app"),
                format!("apps:com.example.app{i}"),
            )
        })
        .collect();
    let mut builder = BlockBuilder::new();
    let mut group = c.benchmark_group("result_block");
    group.bench_function("build_50", |b| {
        b.iter(|| {
            builder.begin(black_box(7), black_box(1));
            for (slot, (title, subtitle, icon_key)) in (0_u32..).zip(&rows) {
                let pushed = builder.push(&RecordIn {
                    slot,
                    plugin: PluginId::APPS,
                    kind: RecordKind::App,
                    score: 1.0,
                    title,
                    subtitle,
                    icon_key,
                    matches: &[(0, 1), (12, 1)],
                    accessory: "",
                });
                black_box(pushed.is_ok());
            }
            black_box(builder.finish().map_or(0, |block| block.len()))
        });
    });
    group.finish();
}

criterion_group!(benches, build_50);
