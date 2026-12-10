//! Benchmarks for processes, audio devices, and timers scopes and feeds.

use std::hint::black_box;
use std::sync::{Arc, Mutex, mpsc};

use criterion::{Criterion, criterion_group};
use flash_core::abi::Scope;
use flash_core::plugins::audio::{
    AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT, AUDIO_DIRECTION_INPUT, AUDIO_DIRECTION_OUTPUT,
    AudioDeviceRecord, AudioTransport,
};
use flash_core::plugins::processes::ProcessRecord;
use flash_core::{Core, CoreClock, CoreConfig, Event, EventSink, SearchRequest};

use crate::core_support::{BENCH_NOW_MS, Block, read_block, wait_for};

fn sys_core(name: &str) -> (Core, mpsc::Receiver<Block>) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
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
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(BENCH_NOW_MS))),
        processes: true,
        audio_devices: true,
        timers: true,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    (core, rx)
}

fn sample_processes() -> Vec<ProcessRecord> {
    (0..800_u32)
        .map(|i| ProcessRecord {
            pid: i + 100,
            start_us: 1_000_000 + u64::from(i),
            footprint_bytes: u64::from(800 - i) * 1024 * 1024,
            name: format!("process-{i:03}"),
            icon_key: if i % 5 == 0 {
                format!("com.example.app{i}")
            } else {
                String::new()
            },
            ports: if i < 40 {
                vec![3000 + u16::try_from(i).unwrap_or(0)]
            } else {
                Vec::new()
            },
        })
        .collect()
}

fn sample_audio() -> Vec<AudioDeviceRecord> {
    (0..32_u32)
        .map(|i| AudioDeviceRecord {
            uid: format!("uid-{i:02}"),
            name: format!("Audio Device {i:02}"),
            directions: if i % 3 == 0 {
                AUDIO_DIRECTION_OUTPUT | AUDIO_DIRECTION_INPUT
            } else if i % 3 == 1 {
                AUDIO_DIRECTION_OUTPUT
            } else {
                AUDIO_DIRECTION_INPUT
            },
            transport: AudioTransport::from_u32((i % 8) + 1),
            flags: if i == 0 {
                AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT
            } else {
                0
            },
        })
        .collect()
}

fn bench_processes(c: &mut Criterion) {
    let (core, rx) = sys_core("sys-processes");
    let records = sample_processes();
    let mut group = c.benchmark_group("processes");
    group.bench_function("feed_800", |b| {
        b.iter(|| {
            core.set_processes(black_box(records.clone()))
                .unwrap_or_else(|e| panic!("feed: {e}"));
        });
    });
    core.set_processes(records)
        .unwrap_or_else(|e| panic!("feed: {e}"));
    let req = SearchRequest {
        text: "3012",
        scope: Scope::Processes,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    group.sample_size(200);
    group.bench_function("keystroke_scope", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

fn bench_audio(c: &mut Criterion) {
    let (core, rx) = sys_core("sys-audio");
    let records = sample_audio();
    let browse = SearchRequest {
        text: "",
        scope: Scope::AudioOutput,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let query = SearchRequest {
        text: "dev",
        scope: Scope::AudioOutput,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let mut group = c.benchmark_group("audio");
    group.bench_function("feed_and_browse", |b| {
        b.iter(|| {
            core.set_audio_devices(black_box(&records))
                .unwrap_or_else(|e| panic!("feed: {e}"));
            let n = core
                .search(black_box(&browse))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    core.set_audio_devices(&records)
        .unwrap_or_else(|e| panic!("feed: {e}"));
    group.sample_size(200);
    group.bench_function("keystroke_scope", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&query))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

fn bench_timers(c: &mut Criterion) {
    let (core, rx) = sys_core("sys-timers");
    for i in 0..20 {
        let q = format!("timer {}m label{i}", i + 5);
        let n = core
            .search(&SearchRequest {
                text: &q,
                scope: Scope::Root,
                limit: 10,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap_or_else(|e| panic!("search: {e}"));
        let b = wait_for(&rx, n);
        let _ = core
            .activate(n, b.number, 0, flash_core::abi::Pick::Primary)
            .unwrap_or_else(|e| panic!("activate: {e}"));
    }
    let browse = SearchRequest {
        text: "",
        scope: Scope::Timers,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let query = SearchRequest {
        text: "lab",
        scope: Scope::Timers,
        limit: 50,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let mut group = c.benchmark_group("timers");
    group.bench_function("list_20", |b| {
        b.iter(|| {
            let block = core.timer_list().unwrap_or_else(|e| panic!("list: {e}"));
            black_box(block);
        });
    });
    group.sample_size(200);
    group.bench_function("browse_scope", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&browse))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.bench_function("keystroke_scope", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&query))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

criterion_group!(benches, bench_processes, bench_audio, bench_timers);
