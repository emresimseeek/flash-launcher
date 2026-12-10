//! Live heap budget test for the 1000-entry calculator history mirror.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use flash_core::abi::Scope;
use flash_core::plugins::calc_history::MAX_HISTORY_ENTRIES;
use flash_core::{Core, CoreClock, CoreConfig, Event, EventSink, SearchRequest};
use flash_store::{CalcHistoryPut, CivilDate, WriteOp};

struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);

fn grow(by: usize) {
    LIVE.fetch_add(isize::try_from(by).unwrap_or(isize::MAX), Ordering::Relaxed);
}

fn shrink(by: usize) {
    LIVE.fetch_sub(isize::try_from(by).unwrap_or(isize::MAX), Ordering::Relaxed);
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged; the counters
// are side effects that never touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        // SAFETY: caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        shrink(layout.size());
        // SAFETY: `ptr` came from `System` with `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        shrink(layout.size());
        grow(new_size);
        // SAFETY: `ptr` and `layout` describe a block from `System`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn live() -> isize {
    LIVE.load(Ordering::Relaxed)
}

#[derive(serde::Deserialize)]
struct Budgets {
    #[serde(default)]
    heap: Vec<Heap>,
}

#[derive(serde::Deserialize)]
struct Heap {
    id: String,
    max_bytes: u64,
}

fn heap_budget(id: &str) -> u64 {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/budgets/budgets.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let budgets: Budgets = toml_edit::de::from_str(&text).unwrap();
    budgets
        .heap
        .into_iter()
        .find(|h| h.id == id)
        .unwrap_or_else(|| panic!("budgets.toml has no [[heap]] entry {id}"))
        .max_bytes
}

#[test]
fn calc_history_mirror_1000_within_heap_budget() {
    let dir = flash_testkit::held("flash-core", "calc_history_heap_1000");
    let db_dir = dir.join("db");
    std::fs::create_dir_all(&db_dir).unwrap();
    {
        let mut writer = flash_store::open(
            &db_dir,
            CivilDate {
                year: 2026,
                month: 12,
                day: 1,
            },
        )
        .unwrap()
        .writer;
        let ops: Vec<WriteOp> = (0..MAX_HISTORY_ENTRIES)
            .map(|i| {
                let expr = format!("{i} km in mi");
                let ans = format!(
                    "{:.4} mi",
                    f64::from(u32::try_from(i).unwrap_or(0)) * 0.621_371
                );
                let hash = *blake3::hash(expr.as_bytes()).as_bytes();
                WriteOp::CalcHistoryPut(CalcHistoryPut {
                    hash,
                    expression: expr,
                    answer: ans,
                    used_at: 1_796_103_120_000
                        - i64::try_from(MAX_HISTORY_ENTRIES - i).unwrap() * 1000,
                    max_entries: MAX_HISTORY_ENTRIES,
                })
            })
            .collect();
        writer.apply(&ops).unwrap();
    }

    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(block.len());
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(1_796_103_120_000))),
        calc_history: true,
        ..CoreConfig::default()
    })
    .unwrap();

    // Measure live heap delta from before first scope entry to after the 1000-entry mirror loads.
    let before = live();
    let _ = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Calculator,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let _ = rx.recv().unwrap();
    let _ = rx.recv().unwrap();
    let delta = (live() - before).max(0);
    let delta_u64 = u64::try_from(delta).unwrap_or(0);
    println!("calc_history mirror 1000 heap delta = {delta_u64} B");

    let max = heap_budget("calc_history/mirror_1000_heap");
    assert!(
        delta_u64 <= max,
        "calc_history/mirror_1000_heap: live heap {delta_u64} B over budget {max} B"
    );
    drop(core);
}
