//! Time-zone heap RAM, measured rather than estimated: verifies the calculator holds no zone
//! data before the first time query and pins live heap after 1, 10 and 50 distinct zones against
//! `[[heap]]` budgets in `tests/budgets/budgets.toml`.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};

use flash_core::plugins::calculator::{DEFAULT_REM_PX, evaluate, evaluate_at};
use flash_core::{DecimalSeparator, HourCycle, Locale};

struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);
static TOTAL_ALLOCS: AtomicIsize = AtomicIsize::new(0);

fn grow(by: usize) {
    let by = isize::try_from(by).unwrap_or(isize::MAX);
    LIVE.fetch_add(by, Ordering::Relaxed);
    TOTAL_ALLOCS.fetch_add(1, Ordering::Relaxed);
}

fn shrink(by: usize) {
    LIVE.fetch_sub(isize::try_from(by).unwrap_or(isize::MAX), Ordering::Relaxed);
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged; the counters
// are side effects that never touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract, which `System` shares.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        shrink(layout.size());
        // SAFETY: `ptr` came from this allocator, which got it from `System` with `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        shrink(layout.size());
        grow(new_size);
        // SAFETY: `ptr` and `layout` describe a block from `System`; the caller upholds the rest.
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

const FIXED_NOW_MS: i64 = 1_796_103_120_000;

const FIFTY_ZONES: [&str; 50] = [
    "time in tokyo",
    "time in london",
    "time in new york",
    "time in paris",
    "time in berlin",
    "time in sydney",
    "time in singapore",
    "time in istanbul",
    "time in dubai",
    "time in seoul",
    "time in chicago",
    "time in los angeles",
    "time in toronto",
    "time in vancouver",
    "time in mexico city",
    "time in sao paulo",
    "time in buenos aires",
    "time in santiago",
    "time in bogota",
    "time in lima",
    "time in madrid",
    "time in rome",
    "time in amsterdam",
    "time in zurich",
    "time in vienna",
    "time in warsaw",
    "time in prague",
    "time in stockholm",
    "time in oslo",
    "time in helsinki",
    "time in athens",
    "time in cairo",
    "time in johannesburg",
    "time in lagos",
    "time in nairobi",
    "time in riyadh",
    "time in tehran",
    "time in karachi",
    "time in kolkata",
    "time in kathmandu",
    "time in dhaka",
    "time in bangkok",
    "time in jakarta",
    "time in manila",
    "time in shanghai",
    "time in hong kong",
    "time in taipei",
    "time in auckland",
    "time in honolulu",
    "time in anchorage",
];

#[test]
fn zone_heap_stays_lazy_and_within_budget() {
    // Non-time calculations must retain zero zone data on the heap.
    let before_non_time = live();
    let arith = evaluate("12*(3+4)", DecimalSeparator::Dot).unwrap();
    assert_eq!(arith.copy, "84");
    drop(arith);
    let unit = evaluate("5 km in mi", DecimalSeparator::Dot).unwrap();
    assert!(unit.copy.ends_with(" mi"));
    drop(unit);
    let after_non_time = live();
    assert_eq!(
        after_non_time - before_non_time,
        0,
        "non-time queries retained {} B on the heap before any time query",
        after_non_time - before_non_time
    );

    let locale = Locale {
        time_zone: None,
        hour_cycle: HourCycle::TwentyFour,
        currency: None,
    };
    let start = live();
    let mut held_1 = 0_isize;
    let mut held_10 = 0_isize;
    for (idx, query) in FIFTY_ZONES.iter().enumerate() {
        let res = evaluate_at(
            query,
            DecimalSeparator::Dot,
            DEFAULT_REM_PX,
            FIXED_NOW_MS,
            &locale,
        );
        assert!(res.is_some(), "expected time result for {query}");
        drop(res);
        if idx == 0 {
            held_1 = live() - start;
        } else if idx == 9 {
            held_10 = live() - start;
        }
    }
    let held_50 = live() - start;

    // Repeated lookup of an already-cached zone should not grow retained heap.
    let before_repeat = live();
    let repeat = evaluate_at(
        "time in anchorage",
        DecimalSeparator::Dot,
        DEFAULT_REM_PX,
        FIXED_NOW_MS,
        &locale,
    )
    .unwrap();
    drop(repeat);
    let repeat_retained = live() - before_repeat;

    println!(
        "zone heap: 1 zone = {held_1} B, 10 zones = {held_10} B, 50 zones = {held_50} B, repeat retained = {repeat_retained} B"
    );

    assert_eq!(
        repeat_retained, 0,
        "repeated zone lookup retained {repeat_retained} B"
    );

    for (id, held) in [
        ("calc/zones_heap_1", held_1),
        ("calc/zones_heap_10", held_10),
        ("calc/zones_heap_50", held_50),
    ] {
        let max = heap_budget(id);
        let held_u64 = u64::try_from(held.max(0)).unwrap_or(0);
        assert!(
            held_u64 <= max,
            "{id}: live heap {held} B over its budget {max} B"
        );
    }
}
