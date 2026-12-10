//! One keystroke end to end inside the core: `Core::search` to the block arriving at the event
//! sink, through the search thread, without and with ranking data.

use crate::core_support;
use crate::support;

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group};
use flash_core::CoreClock;

use crate::core_support::{BENCH_NOW_MS, apps_core, request, search, seed_ranking, wait_for};

fn keystroke_apps(c: &mut Criterion) {
    // Empty ranking data: the boost lookups run, but every one of them misses.
    let (core, rx) = apps_core("keystroke", None);
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    // A thread hand-off per iteration is noisier than pure compute; more samples steady it.
    group.sample_size(200);
    group.bench_function("keystroke_apps", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

fn keystroke_apps_ranked(c: &mut Criterion) {
    let clock = Arc::new(CoreClock::fixed(BENCH_NOW_MS));
    let (core, rx) = apps_core("keystroke-ranked", Some(clock));
    seed_ranking(&core, &rx);
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_apps_ranked", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// Every built-in has data and the shortcuts are set: the query still runs over
/// the apps, and the other plugins' early-outs and the alias lookup are what is measured on top.
fn keystroke_all(c: &mut Criterion) {
    let (core, rx) = apps_core("keystroke-all", None);
    for i in 0..50 {
        core.quicklink_add(&format!("link {i}"), "https://example.com/search?q={query}")
            .unwrap_or_else(|e| panic!("quicklink: {e}"));
    }
    let apps = support::apps(1000);
    for (i, app) in apps.iter().take(10).enumerate() {
        core.alias_add(&format!("apps:{}", app.id), &format!("al{i}"))
            .unwrap_or_else(|e| panic!("alias: {e}"));
        core.alias_add(&format!("quicklinks:{}", i + 1), &format!("ql{i}"))
            .unwrap_or_else(|e| panic!("alias: {e}"));
        core.hotkey_set(&format!("apps:{}", app.id), &format!("ctrl+alt+Digit{i}"))
            .unwrap_or_else(|e| panic!("hotkey: {e}"));
    }
    // The settings notices and stale events of the setup are drained by the first search.
    let _ = search(&core, &rx, "gc");
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_all", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// A calculation typed over the apps: the calc row leads the block.
fn keystroke_calc(c: &mut Criterion) {
    let (core, rx) = apps_core("keystroke-calc", None);
    let first = search(&core, &rx, "12*(3+4)");
    assert_eq!(first.titles.first().map(String::as_str), Some("84"));
    let req = request("12*(3+4)");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_calc", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// A unit conversion typed over the apps: the calc row leads the block.
fn keystroke_units(c: &mut Criterion) {
    let (core, rx) = apps_core("keystroke-units", None);
    let first = search(&core, &rx, "5 km in mi");
    assert_eq!(
        first.titles.first().map(String::as_str),
        Some("3.10685596119 mi")
    );
    let req = request("5 km in mi");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_units", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// A time-zone query typed over the apps: the calc row leads the block.
fn keystroke_time(c: &mut Criterion) {
    let (core, rx) = apps_core("keystroke-time", None);
    let first = search(&core, &rx, "time in tokyo");
    assert!(
        first.titles.first().is_some_and(|t| t.contains("(UTC+9)")),
        "expected Tokyo time row, got {:?}",
        first.titles.first()
    );
    let req = request("time in tokyo");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_time", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// A root keystroke on a core with the fallback rows on: 1000 apps, the two list entries and 10
/// `{query}` quicklinks in the section that ends the block.
fn keystroke_root_fallbacks(c: &mut Criterion) {
    let (core, rx) = core_support::apps_core_with("keystroke-fallbacks", None, |_| {}, true);
    for i in 0..10 {
        core.quicklink_add(&format!("site {i}"), "https://example.com/?q={query}")
            .unwrap_or_else(|e| panic!("quicklink: {e}"));
    }
    let first = search(&core, &rx, "gc");
    assert!(
        first.titles.iter().any(|t| t == "Search Files"),
        "the section ends the block"
    );
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_root_fallbacks", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// A root keystroke with every command group enabled (25 built-in commands).
fn keystroke_all_commands(c: &mut Criterion) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp/keystroke-all-commands");
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let sink: flash_core::EventSink = std::sync::Arc::new(move |event: flash_core::Event| {
        if let flash_core::Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(core_support::read_block(&block));
        }
    });
    let core = flash_core::Core::new(flash_core::CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(std::sync::Arc::new(flash_core::CoreClock::fixed(
            core_support::BENCH_NOW_MS,
        ))),
        media_commands: true,
        app_commands: true,
        hidden_files_command: true,
        dark_mode_command: true,
        processes: true,
        audio_devices: true,
        timers: true,
        ..flash_core::CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let apps: Vec<flash_core::AppRecord> = support::apps(1000)
        .into_iter()
        .map(|a| flash_core::AppRecord {
            launch: a.id.clone(),
            stable_id: a.id,
            name: a.name,
            alt_names: a.alt,
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_all_commands", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    let timer_req = request("timer 10m tea");
    group.bench_function("keystroke_root_timers", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&timer_req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// Root keystroke with fallbacks and settings panes enabled (1000 apps + panes + fallbacks).
fn keystroke_root_panes(c: &mut Criterion) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp/keystroke-root-panes");
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let sink: flash_core::EventSink = std::sync::Arc::new(move |event: flash_core::Event| {
        if let flash_core::Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(core_support::read_block(&block));
        }
    });
    let core = flash_core::Core::new(flash_core::CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(std::sync::Arc::new(flash_core::CoreClock::fixed(
            core_support::BENCH_NOW_MS,
        ))),
        fallbacks: true,
        settings_panes: true,
        ..flash_core::CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let apps: Vec<flash_core::AppRecord> = support::apps(1000)
        .into_iter()
        .map(|a| flash_core::AppRecord {
            launch: a.id.clone(),
            stable_id: a.id,
            name: a.name,
            alt_names: a.alt,
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    for i in 0..10 {
        core.quicklink_add(&format!("site {i}"), "https://example.com/?q={query}")
            .unwrap_or_else(|e| panic!("quicklink: {e}"));
    }
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_root_panes", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

/// Root keystroke with fallbacks, settings panes, and 200 Apple Shortcuts (macOS) enabled.
fn keystroke_root_catalogs(c: &mut Criterion) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp/keystroke-root-catalogs");
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let (stale_tx, stale_rx) = std::sync::mpsc::channel();
    let stale_tx = std::sync::Mutex::new(stale_tx);
    let sink: flash_core::EventSink =
        std::sync::Arc::new(move |event: flash_core::Event| match event {
            flash_core::Event::Results(block) => {
                if let Ok(tx) = tx.lock() {
                    let _ = tx.send(core_support::read_block(&block));
                }
            }
            flash_core::Event::ResultsStale => {
                if let Ok(tx) = stale_tx.lock() {
                    let _ = tx.send(());
                }
            }
            _ => {}
        });
    let core = flash_core::Core::new(flash_core::CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(std::sync::Arc::new(flash_core::CoreClock::fixed(
            core_support::BENCH_NOW_MS,
        ))),
        fallbacks: true,
        settings_panes: true,
        apple_shortcuts: cfg!(target_os = "macos"),
        ..flash_core::CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let apps: Vec<flash_core::AppRecord> = support::apps(1000)
        .into_iter()
        .map(|a| flash_core::AppRecord {
            launch: a.id.clone(),
            stable_id: a.id,
            name: a.name,
            alt_names: a.alt,
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    for i in 0..10 {
        core.quicklink_add(&format!("site {i}"), "https://example.com/?q={query}")
            .unwrap_or_else(|e| panic!("quicklink: {e}"));
    }
    if cfg!(target_os = "macos") {
        use std::fmt::Write;
        let mut list = String::new();
        for i in 0..200_u32 {
            let _ = writeln!(
                list,
                "Fixture Shortcut {i} ({i:08x}-1111-1111-1111-111111111111)"
            );
        }
        core.test_set_apple_shortcuts_fake(list.as_bytes())
            .unwrap_or_else(|e| panic!("fake shortcuts: {e}"));
        core.refresh_apple_shortcuts()
            .unwrap_or_else(|e| panic!("refresh shortcuts: {e}"));
        let _ = stale_rx.recv_timeout(std::time::Duration::from_secs(3));
    }
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function("keystroke_root_catalogs", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

fn bench_windows_keystroke(
    c: &mut Criterion,
    bench_name: &str,
    custom_count: usize,
    layout_count: usize,
) {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(bench_name);
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let sink: flash_core::EventSink = std::sync::Arc::new(move |event: flash_core::Event| {
        if let flash_core::Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(core_support::read_block(&block));
        }
    });
    let core = flash_core::Core::new(flash_core::CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(std::sync::Arc::new(flash_core::CoreClock::fixed(
            core_support::BENCH_NOW_MS,
        ))),
        windows: true,
        window_layouts: layout_count > 0,
        ..flash_core::CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let apps: Vec<flash_core::AppRecord> = support::apps(1000)
        .into_iter()
        .map(|a| flash_core::AppRecord {
            launch: a.id.clone(),
            stable_id: a.id,
            name: a.name,
            alt_names: a.alt,
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: String::new(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    seed_windows_bench(&core, custom_count, layout_count);
    let req = request("gc");
    let mut group = c.benchmark_group("core");
    group.sample_size(200);
    group.bench_function(bench_name, |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

fn seed_windows_bench(core: &flash_core::Core, custom_count: usize, layout_count: usize) {
    for i in 0..custom_count {
        core.window_command_add(&flash_core::plugins::windows::WindowCommandSpec {
            name: format!("Custom Window {i}"),
            anchor: flash_core::plugins::windows::WindowAnchor::Left,
            width: flash_core::plugins::windows::WindowLength {
                value: 60.0,
                unit: flash_core::plugins::windows::WindowUnit::Percent,
            },
            height: flash_core::plugins::windows::WindowLength {
                value: 100.0,
                unit: flash_core::plugins::windows::WindowUnit::Percent,
            },
            offset_x: flash_core::plugins::windows::WindowLength {
                value: 0.0,
                unit: flash_core::plugins::windows::WindowUnit::Percent,
            },
            offset_y: flash_core::plugins::windows::WindowLength {
                value: 0.0,
                unit: flash_core::plugins::windows::WindowUnit::Percent,
            },
        })
        .unwrap_or_else(|e| panic!("add custom {i}: {e}"));
    }
    let screen = flash_core::plugins::windows::WindowScreen {
        frame: flash_core::plugins::windows::WindowRect {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        },
        visible: flash_core::plugins::windows::WindowRect {
            x: 0.0,
            y: 25.0,
            width: 1440.0,
            height: 875.0,
        },
        scale: 1.0,
    };
    for i in 0..layout_count {
        core.window_layout_save(&flash_core::plugins::windows::WindowLayoutDraft {
            layout_id: 0,
            name: format!("Workspace Layout {i}"),
            others: flash_core::plugins::windows::LAYOUT_OTHERS_LEAVE,
            screens: vec![screen],
            windows: vec![flash_core::plugins::windows::WindowLayoutDraftWindow {
                app: "com.apple.Terminal".into(),
                frame: flash_core::plugins::windows::WindowRect {
                    x: 0.0,
                    y: 25.0,
                    width: 720.0,
                    height: 875.0,
                },
            }],
        })
        .unwrap_or_else(|e| panic!("save layout {i}: {e}"));
    }
}

fn keystroke_root_windows(c: &mut Criterion) {
    bench_windows_keystroke(c, "keystroke_root_windows", 0, 0);
}

fn keystroke_root_window_commands_50(c: &mut Criterion) {
    bench_windows_keystroke(c, "keystroke_root_window_commands_50", 50, 0);
}

fn keystroke_root_windows_layouts_20(c: &mut Criterion) {
    bench_windows_keystroke(c, "keystroke_root_windows_layouts_20", 0, 20);
}

criterion_group!(
    benches,
    keystroke_apps,
    keystroke_apps_ranked,
    keystroke_all,
    keystroke_calc,
    keystroke_units,
    keystroke_time,
    keystroke_root_fallbacks,
    keystroke_all_commands,
    keystroke_root_panes,
    keystroke_root_catalogs,
    keystroke_root_windows,
    keystroke_root_window_commands_50,
    keystroke_root_windows_layouts_20
);
