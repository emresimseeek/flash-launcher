//! Placement benchmarks for built-in window commands and saved layout entries.

use std::hint::black_box;

use criterion::{Criterion, criterion_group};
use flash_core::plugins::windows::{
    LAYOUT_OTHERS_LEAVE, PlaceTarget, WindowLayoutDraft, WindowLayoutDraftWindow,
    WindowPlaceRequest, WindowRect, WindowScreen,
};
use flash_core::{Core, CoreConfig};

fn three_screens() -> [WindowScreen; 3] {
    [
        WindowScreen {
            frame: WindowRect {
                x: -1920.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            visible: WindowRect {
                x: -1920.0,
                y: 25.0,
                width: 1920.0,
                height: 1055.0,
            },
            scale: 1.0,
        },
        WindowScreen {
            frame: WindowRect {
                x: 0.0,
                y: 0.0,
                width: 1440.0,
                height: 900.0,
            },
            visible: WindowRect {
                x: 0.0,
                y: 25.0,
                width: 1440.0,
                height: 875.0,
            },
            scale: 1.0,
        },
        WindowScreen {
            frame: WindowRect {
                x: 1440.0,
                y: 0.0,
                width: 2560.0,
                height: 1440.0,
            },
            visible: WindowRect {
                x: 1440.0,
                y: 25.0,
                width: 2560.0,
                height: 1415.0,
            },
            scale: 1.0,
        },
    ]
}

fn bench_windows(c: &mut Criterion) {
    let dir = flash_testkit::held("flash-bench", "windows");
    let core = Core::new(CoreConfig {
        data_dir: dir,
        windows: true,
        window_layouts: true,
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let screens = three_screens();
    let window = WindowRect {
        x: 100.0,
        y: 100.0,
        width: 500.0,
        height: 400.0,
    };
    let (layout_id, _) = core
        .window_layout_save(&WindowLayoutDraft {
            layout_id: 0,
            name: "Bench".into(),
            others: LAYOUT_OTHERS_LEAVE,
            screens: screens.to_vec(),
            windows: vec![WindowLayoutDraftWindow {
                app: "com.apple.Terminal".into(),
                frame: WindowRect {
                    x: 1440.0,
                    y: 25.0,
                    width: 1280.0,
                    height: 1415.0,
                },
            }],
        })
        .unwrap_or_else(|e| panic!("save layout: {e}"));

    // Warm up the placement memory.
    let place_req = WindowPlaceRequest {
        screens: &screens,
        window,
        window_token: 1,
        target: PlaceTarget::Command("left_half"),
    };
    let _ = core.window_place(&place_req);

    let layout_req = WindowPlaceRequest {
        screens: &screens,
        window,
        window_token: 2,
        target: PlaceTarget::LayoutEntry {
            layout_id,
            entry: 0,
        },
    };
    let _ = core.window_place(&layout_req);

    let mut group = c.benchmark_group("windows");
    group.bench_function("place", |b| {
        b.iter(|| core.window_place(black_box(&place_req)));
    });
    group.bench_function("place_layout_entry", |b| {
        b.iter(|| core.window_place(black_box(&layout_req)));
    });
    group.finish();
}

criterion_group!(benches, bench_windows);
