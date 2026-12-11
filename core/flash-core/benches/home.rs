//! The empty window's block: one `Core::home` over 300 apps, the commands and 20 quicklinks, with
//! 200 frecency stamps spread over all three, 10 pins, 20 hidden items, six suggestions and the
//! release-notes row. It runs on every hide of the panel, so it must stay in the tens of µs.
//!
//! Beside it, the two lists the apps read synchronously on their main thread: one row's action
//! list (the footer asks for it once per delivered block) and the command list.

use crate::support;

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use criterion::{Criterion, criterion_group};
use flash_core::{
    AppRecord, Core, CoreClock, CoreConfig, DecimalSeparator, Event, EventSink, HomeRequest,
};

use crate::core_support::{BENCH_NOW_MS, Block, pick, read_block};

// The same ten commands under each OS's titles, so both platforms measure the same work.
const COMMAND_TITLES: [&str; 10] = [
    if cfg!(windows) { "Lock" } else { "Lock Screen" },
    "Sleep",
    "Clipboard History",
    "Start Screen Saver",
    if cfg!(windows) {
        "Turn Off Display"
    } else {
        "Sleep Displays"
    },
    "Flash Settings",
    "Reload Apps",
    // Never suggested: they cost a filter check like any other candidate.
    "Restart",
    "Shut Down",
    if cfg!(windows) { "Sign Out" } else { "Log Out" },
];

// `app_pins` apps are pinned ahead of the three commands and two quicklinks every core pins.
fn home_core(name: &str, app_pins: usize) -> Core {
    home_core_with(name, app_pins, false)
}

fn home_core_with(name: &str, app_pins: usize, app_actions: bool) -> Core {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let (tx, rx) = mpsc::channel::<Block>();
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
        developer_mode: None,
        decimal_separator: DecimalSeparator::Dot,
        file_search_threads: None,
        home_dir: None,
        fallbacks: false,
        seed_web_searches: false,
        app_actions,
        box_helper: None,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let generated = support::apps(300);
    let apps: Vec<AppRecord> = generated
        .iter()
        .map(|a| AppRecord {
            launch: a.id.clone(),
            stable_id: a.id.clone(),
            name: a.name.clone(),
            alt_names: a.alt.clone(),
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: a.id.clone(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    let links: Vec<i64> = (0..20)
        .map(|i| {
            core.quicklink_add(
                &format!("Docs Link {i}"),
                "https://docs.example.com/{query}",
            )
            .unwrap_or_else(|e| panic!("quicklink: {e}"))
        })
        .collect();
    // 170 app stamps, 10 command stamps and 20 quicklink stamps: 200 in all.
    for app in generated.iter().step_by(1).take(170) {
        pick(&core, &rx, &app.name, &app.name);
    }
    for title in COMMAND_TITLES {
        pick(&core, &rx, title, title);
    }
    for i in 0..20 {
        let name = format!("Docs Link {i}");
        pick(&core, &rx, &name, &name);
    }
    let mut pins: Vec<String> = generated
        .iter()
        .skip(200)
        .take(app_pins)
        .map(|a| format!("apps:{}", a.id))
        .collect();
    pins.extend(
        [
            "commands:system.lock",
            "commands:system.sleep",
            "commands:flash.settings",
        ]
        .map(String::from),
    );
    pins.extend(links.iter().take(2).map(|id| format!("quicklinks:{id}")));
    for key in &pins {
        core.pin_set(key, u32::MAX)
            .unwrap_or_else(|e| panic!("pin: {e}"));
    }
    for app in generated.iter().skip(10).take(20) {
        core.suggestion_hide(&format!("apps:{}", app.id))
            .unwrap_or_else(|e| panic!("hide: {e}"));
    }
    core.flush(Duration::from_secs(30))
        .unwrap_or_else(|e| panic!("flush: {e}"));
    core
}

fn home_build(c: &mut Criterion) {
    let core = home_core("home-build", 5);
    let req = HomeRequest {
        suggestion_limit: 6,
        whats_new: true,
        fill_rows: 0,
        ..HomeRequest::default()
    };
    let (_, sections) = core.home(&req).unwrap_or_else(|e| panic!("home: {e}"));
    assert_eq!(
        (sections.flash_rows, sections.pinned, sections.suggested),
        (1, 10, 6)
    );
    let mut group = c.benchmark_group("home");
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("build", |b| {
        b.iter(|| {
            core.home(black_box(&req))
                .unwrap_or_else(|e| panic!("home: {e}"))
        });
    });
    group.finish();
}

/// The empty window with Flash's own commands filling it to 8 rows, as the app asks for it: five
/// pins (the three commands and two quicklinks every bench core pins) and one suggestion leave room
/// for the commands.
fn home_build_fill(c: &mut Criterion) {
    let core = home_core("home-build-fill", 0);
    let req = HomeRequest {
        suggestion_limit: 1,
        whats_new: false,
        fill_rows: 8,
        ..HomeRequest::default()
    };
    let (_, sections) = core.home(&req).unwrap_or_else(|e| panic!("home: {e}"));
    assert!(sections.commands > 0, "{sections:?}");
    let mut group = c.benchmark_group("home");
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("build_fill", |b| {
        b.iter(|| {
            core.home(black_box(&req))
                .unwrap_or_else(|e| panic!("home: {e}"))
        });
    });
    group.finish();
}

criterion_group!(
    benches,
    home_build,
    home_build_fill,
    row_actions,
    row_actions_app_full,
    command_list,
    row_action_shortcuts
);

// The action list of one row, asked on every selection change and once per delivered block for
// the footer: a pinned app, the longest list, in a home block of 20 pins and 12 suggestions.
fn row_actions(c: &mut Criterion) {
    let core = home_core("home-row-actions", 15);
    let req = HomeRequest {
        suggestion_limit: 12,
        whats_new: true,
        fill_rows: 0,
        ..HomeRequest::default()
    };
    let (block, sections) = core.home(&req).unwrap_or_else(|e| panic!("home: {e}"));
    assert_eq!(
        (sections.flash_rows, sections.pinned, sections.suggested),
        (1, 20, 12)
    );
    let number = |at: usize| {
        u64::from_le_bytes(
            block[at..at + 8]
                .try_into()
                .unwrap_or_else(|e| panic!("header: {e}")),
        )
    };
    let (query_no, block_no) = (number(8), number(24));
    let row = sections.flash_rows;
    let key = core
        .row_item_key(query_no, block_no, row)
        .unwrap_or_else(|e| panic!("key: {e}"));
    assert!(key.starts_with("apps:"));
    let list = core
        .row_actions(query_no, block_no, row)
        .unwrap_or_else(|e| panic!("actions: {e}"));
    assert_eq!(list.len(), 8, "a pinned app has the longest list");
    let mut group = c.benchmark_group("home");
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("row_actions", |b| {
        b.iter(|| {
            core.row_actions(black_box(query_no), black_box(block_no), black_box(row))
                .unwrap_or_else(|e| panic!("actions: {e}"))
        });
    });
    group.finish();
}

// A pinned app with a reveal path and extended app actions enabled.
fn row_actions_app_full(c: &mut Criterion) {
    let core = home_core_with("home-row-actions-app-full", 15, true);
    let req = HomeRequest {
        suggestion_limit: 12,
        whats_new: true,
        fill_rows: 0,
        ..HomeRequest::default()
    };
    let (block, sections) = core.home(&req).unwrap_or_else(|e| panic!("home: {e}"));
    let number = |at: usize| {
        u64::from_le_bytes(
            block[at..at + 8]
                .try_into()
                .unwrap_or_else(|e| panic!("header: {e}")),
        )
    };
    let (query_no, block_no) = (number(8), number(24));
    let row = sections.flash_rows;
    let list = core
        .row_actions(query_no, block_no, row)
        .unwrap_or_else(|e| panic!("actions: {e}"));
    assert!(list.len() >= 15, "extended pinned app list has >= 15 rows");
    let mut group = c.benchmark_group("home");
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("row_actions_app_full", |b| {
        b.iter(|| {
            core.row_actions(black_box(query_no), black_box(block_no), black_box(row))
                .unwrap_or_else(|e| panic!("actions: {e}"))
        });
    });
    group.finish();
}

// The settings window's command list, read once per reload of the window.
fn command_list(c: &mut Criterion) {
    let core = home_core("home-command-list", 5);
    let mut group = c.benchmark_group("home");
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("command_list", |b| {
        b.iter(|| {
            core.command_list()
                .unwrap_or_else(|e| panic!("commands: {e}"))
        });
    });
    group.finish();
}

// The row-action shortcut list, read once per opening of the settings window for the recorders.
fn row_action_shortcuts(c: &mut Criterion) {
    let core = home_core("home-row-action-shortcuts", 5);
    let mut group = c.benchmark_group("home");
    group.sample_size(200);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("row_action_shortcuts", |b| {
        b.iter(|| {
            core.row_action_shortcuts()
                .unwrap_or_else(|e| panic!("shortcuts: {e}"))
        });
    });
    group.finish();
}
