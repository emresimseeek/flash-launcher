//! Allocation tests for search, ranking, calculator, fallbacks and row actions through the C ABI.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod alloc_support;
mod common;

use std::sync::atomic::Ordering;

use alloc_support::{
    ALLOCS, ALLOCS_PER_EXTRA_CHUNK, ROLE_CALLER, SERIAL, allocs_of, allocs_of_one_search, by_role,
    chunks, free, roles_text, settled_after_flush, since, store_writer, synthetic, watched,
};
use common::{
    OwnedApp, add_alias, add_quicklink, block_no, empty_action, events_core, events_core_at,
    search, sync, wait_results, wait_stale,
};
use flash_ffi::{
    FlashBlockSections, FlashHomeRequest, FlashHomeSections, FlashStatus, flash_activate,
    flash_core_free, flash_string_free,
};

#[test]
fn allocations_grow_per_chunk_not_per_item() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-growth");
    let small = synthetic("App", 2_000);
    let large = synthetic("App", 20_000);
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(large.len()) - chunks(small.len()));
    for query in ["a", "chorme"] {
        assert_eq!(sync(core, &small).0, FlashStatus::Ok);
        wait_stale(&rx);
        let a_small = allocs_of_one_search(core, &rx, query);
        assert_eq!(sync(core, &large).0, FlashStatus::Ok);
        wait_stale(&rx);
        let a_large = allocs_of_one_search(core, &rx, query);
        println!(
            "{query:?}: {a_small} allocations at 2k apps, {a_large} at 20k (allowed growth {allowed})"
        );
        // At least one buffer per extra chunk, so a search cut short by its time budget cannot pass.
        assert!(
            a_large >= a_small + chunks(large.len()) - chunks(small.len()),
            "{query:?}: {a_small} -> {a_large}: the larger search did not walk every chunk"
        );
        assert!(
            a_large.saturating_sub(a_small) <= allowed,
            "{query:?}: {a_small} allocations at 2k apps, {a_large} at 20k; allowed growth {allowed}"
        );
    }
    free(core, events);
}

#[test]
fn the_typo_distance_allocates_nothing_per_item() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-typo");
    // Every name is a typo-tier candidate for "chorme", so the edit distance runs for each.
    let named = |n: usize| -> Vec<OwnedApp> {
        (0..n)
            .map(|i| OwnedApp {
                id: format!("synthetic.chrome{i}"),
                name: format!("Chrome {i}"),
                alts: Vec::new(),
                launch: format!("/Applications/Chrome {i}.app"),
                icon: String::new(),
            })
            .collect()
    };
    let (small, large) = (named(2_000), named(20_000));
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(large.len()) - chunks(small.len()));
    assert_eq!(sync(core, &small).0, FlashStatus::Ok);
    wait_stale(&rx);
    let a_small = allocs_of_one_search(core, &rx, "chorme");
    assert_eq!(sync(core, &large).0, FlashStatus::Ok);
    wait_stale(&rx);
    let a_large = allocs_of_one_search(core, &rx, "chorme");
    println!(
        "\"chorme\" over typo names: {a_small} at 2k, {a_large} at 20k (allowed growth {allowed})"
    );
    assert!(
        a_large.saturating_sub(a_small) <= allowed,
        "{a_small} allocations at 2k apps, {a_large} at 20k; allowed growth {allowed}"
    );
    free(core, events);
}

#[test]
fn activate_and_string_free_leave_no_live_bytes() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-activate");
    sync(core, &synthetic("App", 10));
    wait_stale(&rx);
    let n = search(core, "app 1").unwrap();
    let b = block_no(&wait_results(&rx, n));
    let mut action = empty_action();
    // Each pick also queues two writes for the writer thread. The warm-up runs enough picks
    // to fill whole write batches, so state created lazily on that path is not counted as a leak.
    for _ in 0..200 {
        // SAFETY: live core and valid out pointer; the arg is freed once.
        unsafe {
            assert_eq!(
                flash_activate(core, n, b, 0, 0, &raw mut action, std::ptr::null_mut()),
                FlashStatus::Ok
            );
            flash_string_free(action.arg);
        }
    }
    let before = settled_after_flush(core, None);
    for _ in 0..10_000 {
        // SAFETY: as above.
        unsafe {
            assert_eq!(
                flash_activate(core, n, b, 0, 0, &raw mut action, std::ptr::null_mut()),
                FlashStatus::Ok
            );
            assert_ne!(action.arg.len, 0);
            flash_string_free(action.arg);
        }
    }
    assert_eq!(settled_after_flush(core, Some(before)), before);
    free(core, events);
}

/// Writes frecency for every second synthetic app and three picks for `query` straight into the
/// database, so the core starts with ranking data without thousands of activations.
fn seed_ranking(dir: &std::path::Path, apps: usize, query: &str) {
    let mut writer = store_writer(dir);
    // The real current day: the bridge core prunes on the system clock at start-up, so any fixed
    // day would be pruned away once it is 300 days in the past.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        / 86_400.0;
    let mut ops: Vec<flash_store::WriteOp> = (0..apps)
        .step_by(2)
        .map(|i| flash_store::WriteOp::Frecency {
            item_key: format!("apps:synthetic.App{i}"),
            stamp: now,
        })
        .collect();
    for i in [1, 3, 5] {
        ops.push(flash_store::WriteOp::Pick {
            query: query.to_owned(),
            item_key: format!("apps:synthetic.App{i}"),
            stamp: now,
        });
    }
    writer.apply(&ops).unwrap();
}

#[test]
fn ranking_data_keeps_allocations_per_chunk() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-ranked");
    let large = synthetic("App", 20_000);
    let small = synthetic("App", 2_000);
    seed_ranking(&dir, large.len(), "a");
    let (core, events, rx) = events_core_at(&dir);
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(large.len()) - chunks(small.len()));
    assert_eq!(sync(core, &small).0, FlashStatus::Ok);
    wait_stale(&rx);
    // The warm-up searches inside rebuild the boost cache for the new view; only the fourth counts.
    let a_small = allocs_of_one_search(core, &rx, "a");
    assert_eq!(sync(core, &large).0, FlashStatus::Ok);
    wait_stale(&rx);
    let a_large = allocs_of_one_search(core, &rx, "a");
    println!(
        "ranked \"a\": {a_small} allocations at 2k apps, {a_large} at 20k (allowed growth {allowed})"
    );
    assert!(
        a_large >= a_small + chunks(large.len()) - chunks(small.len()),
        "{a_small} -> {a_large}: the larger search did not walk every chunk"
    );
    assert!(
        a_large.saturating_sub(a_small) <= allowed,
        "ranked: {a_small} allocations at 2k apps, {a_large} at 20k; allowed growth {allowed}"
    );
    // The seeded picks really reached the ranking: a picked app leads the "a" block.
    let n = search(core, "a").unwrap();
    let first = common::titles(&wait_results(&rx, n))
        .first()
        .cloned()
        .unwrap();
    assert!(
        ["App 1 Studio", "App 3 Studio", "App 5 Studio"].contains(&first.as_str()),
        "{first}"
    );
    free(core, events);
}

#[test]
fn every_built_in_with_quicklinks_and_aliases_stays_per_chunk() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-all-built-ins");
    let url = "https://example.com/search?q={query}";
    for i in 0..50 {
        add_quicklink(core, &format!("link {i}"), url).unwrap();
    }
    for i in 0..10 {
        add_alias(core, &format!("apps:synthetic.App{i}"), &format!("app{i}x"));
        add_alias(core, &format!("quicklinks:{}", i + 1), &format!("ali{i}"));
    }
    let small = synthetic("App", 2_000);
    let large = synthetic("App", 20_000);
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(large.len()) - chunks(small.len()));
    for query in ["a", "app1", "link 1 x"] {
        assert_eq!(sync(core, &small).0, FlashStatus::Ok);
        wait_stale(&rx);
        let a_small = allocs_of_one_search(core, &rx, query);
        assert_eq!(sync(core, &large).0, FlashStatus::Ok);
        wait_stale(&rx);
        let a_large = allocs_of_one_search(core, &rx, query);
        println!("all built-ins {query:?}: {a_small} at 2k apps, {a_large} at 20k");
        assert!(
            a_large.saturating_sub(a_small) <= allowed,
            "{query:?}: {a_small} allocations at 2k apps, {a_large} at 20k; allowed growth {allowed}"
        );
    }
    free(core, events);
}

#[test]
fn a_calculation_costs_the_same_at_any_number_of_apps() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-calc");
    let small = synthetic("App", 2_000);
    let large = synthetic("App", 20_000);
    let mut growth = Vec::new();
    // The same shape twice: once a calculation, once text the calculator refuses. Neither matches
    // any synthetic name, so the apps plugin does the same per-chunk work for both, and any
    // difference in growth would be calculator work per item.
    for query in ["12*(3+4)", "12x(3y4)"] {
        assert_eq!(sync(core, &small).0, FlashStatus::Ok);
        wait_stale(&rx);
        let a_small = allocs_of_one_search(core, &rx, query);
        assert_eq!(sync(core, &large).0, FlashStatus::Ok);
        wait_stale(&rx);
        let a_large = allocs_of_one_search(core, &rx, query);
        println!("{query:?}: {a_small} allocations at 2k apps, {a_large} at 20k");
        growth.push(a_large - a_small);
    }
    assert_eq!(
        growth[0], growth[1],
        "the calculation grew with the app count"
    );
    let n = search(core, "12*(3+4)").unwrap();
    assert_eq!(common::titles(&wait_results(&rx, n))[0], "84");
    free(core, events);
}

#[test]
fn the_calculator_refuses_words_without_allocating() {
    use flash_core::DecimalSeparator;
    use flash_core::plugins::calculator::{evaluate, precheck};

    let _serial = SERIAL.lock().unwrap();
    let before = ALLOCS.load(Ordering::SeqCst);
    for word in [
        "gc",
        "slack",
        "vs code",
        "1password",
        "42",
        "(2+",
        "3d",
        "1 password",
        "4k video downloader",
        "7 days to die",
        "10x",
        "x86",
    ] {
        let calculation = precheck(word, DecimalSeparator::Dot)
            && evaluate(word, DecimalSeparator::Dot).is_some();
        assert!(!calculation, "{word:?}");
    }
    assert_eq!(ALLOCS.load(Ordering::SeqCst) - before, 0);
}

#[test]
fn a_unit_conversion_costs_the_same_at_any_number_of_apps() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-calc-units");
    let small = synthetic("App", 2_000);
    let large = synthetic("App", 20_000);
    let allowed = ALLOCS_PER_EXTRA_CHUNK * (chunks(large.len()) - chunks(small.len()));
    assert_eq!(sync(core, &small).0, FlashStatus::Ok);
    wait_stale(&rx);
    let a_small = allocs_of_one_search(core, &rx, "5 km in mi");
    assert_eq!(sync(core, &large).0, FlashStatus::Ok);
    wait_stale(&rx);
    let a_large = allocs_of_one_search(core, &rx, "5 km in mi");
    println!(
        "\"5 km in mi\": {a_small} allocations at 2k apps, {a_large} at 20k (allowed growth {allowed})"
    );
    assert!(
        a_large.saturating_sub(a_small) <= allowed,
        "{a_small} allocations at 2k apps, {a_large} at 20k; allowed growth {allowed}"
    );
    let n = search(core, "5 km in mi").unwrap();
    assert_eq!(common::titles(&wait_results(&rx, n))[0], "3.10685596119 mi");
    free(core, events);
}

/// The ctx of `count_blocks`: a bounded channel, whose buffer is allocated once, so a send costs
/// no allocation and the counters see only the core's own.
struct Blocks {
    tx: std::sync::mpsc::SyncSender<(u64, u64)>,
}

/// Frees every result block and sends its query number; copies nothing.
unsafe extern "C" fn count_blocks(
    ctx: *mut std::ffi::c_void,
    kind: u32,
    payload: *const std::ffi::c_void,
) {
    if kind != flash_ffi::FlashEventKind::Results as u32 || payload.is_null() {
        return;
    }
    let block = payload.cast::<flash_ffi::FlashResultHeader>();
    // SAFETY: a RESULTS payload is a live block whose ownership moved here.
    let numbers = unsafe { ((*block).query_no, (*block).block_no) };
    // SAFETY: owned and freed once.
    unsafe { flash_ffi::flash_results_free(block.cast_mut()) };
    // SAFETY: ctx is the boxed `Blocks` the test keeps alive until the core is freed.
    let blocks = unsafe { &*ctx.cast::<Blocks>() };
    let _ = blocks.tx.try_send(numbers);
}

fn fallback_core(
    name: &str,
) -> (
    *mut flash_ffi::FlashCore,
    Box<Blocks>,
    std::sync::mpsc::Receiver<(u64, u64)>,
) {
    let (tx, rx) = std::sync::mpsc::sync_channel(64);
    let blocks = Box::new(Blocks { tx });
    let dir = common::temp_dir(name);
    let dir = dir.to_str().unwrap();
    let mut cfg = common::config(
        dir,
        Some(count_blocks),
        (&raw const *blocks).cast_mut().cast(),
    );
    cfg.flags = flash_ffi::FLASH_CONFIG_FLAG_FALLBACKS;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid locals that outlive the call.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    (core, blocks, rx)
}

/// Allocations of one warm search whose block holds only the fallback rows.
fn allocs_of_one_fallback_search(
    core: *mut flash_ffi::FlashCore,
    rx: &std::sync::mpsc::Receiver<(u64, u64)>,
) -> usize {
    allocs_of(|| {
        let n = search(core, "zz").unwrap();
        while rx.recv_timeout(common::WAIT).unwrap().0 != n {}
    })
}

#[test]
fn fallback_rows_allocate_nothing_per_key() {
    let _serial = SERIAL.lock().unwrap();
    let (core, blocks, rx) = fallback_core("alloc-fallbacks");
    let url = "https://example.com/search?q={query}";
    // One quicklink first, so the quicklinks plugin searches in both measurements.
    add_quicklink(core, "site 0", url).unwrap();
    let three = allocs_of_one_fallback_search(core, &rx);
    for i in 1..10 {
        add_quicklink(core, &format!("site {i}"), url).unwrap();
    }
    let twelve = allocs_of_one_fallback_search(core, &rx);
    println!("fallback search: {three} allocations with 3 rows, {twelve} with 12");
    assert_eq!(twelve, three, "nine more fallback rows cost no allocation");
    // SAFETY: freed once, before `blocks`.
    unsafe { flash_core_free(core) };
    drop(blocks);
}

#[test]
fn block_sections_allocates_nothing() {
    let _serial = SERIAL.lock().unwrap();
    let (core, blocks, rx) = fallback_core("alloc-block-sections");
    let n = search(core, "zz").unwrap();
    let (q, b) = loop {
        let got = rx.recv_timeout(common::WAIT).unwrap();
        if got.0 == n {
            break got;
        }
    };
    let mut out = FlashBlockSections::default();
    let before = by_role();
    let status = watched(|| {
        // SAFETY: live core, a delivered block, a valid local and a NULL out_err.
        unsafe {
            flash_ffi::flash_block_sections(
                core,
                q,
                b,
                &raw mut out,
                u32::try_from(size_of::<FlashBlockSections>()).unwrap(),
                std::ptr::null_mut(),
            )
        }
    });
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(out.fallbacks, 2, "Search Files and Clipboard History");
    assert_eq!(
        since(before)[usize::from(ROLE_CALLER)],
        0,
        "{}",
        roles_text(since(before))
    );
    // SAFETY: freed once, before `blocks`.
    unsafe { flash_core_free(core) };
    drop(blocks);
}

/// Caller-thread allocations of one `flash_row_actions` call and its `flash_list_free`.
fn allocs_of_row_actions(core: *mut flash_ffi::FlashCore, query_no: u64, block_no: u64) -> usize {
    let mut list = std::ptr::null_mut();
    let before = by_role();
    let status = watched(|| {
        // SAFETY: live core, a delivered block, a valid local and a NULL out_err.
        let status = unsafe {
            flash_ffi::flash_row_actions(
                core,
                query_no,
                block_no,
                0,
                &raw mut list,
                std::ptr::null_mut(),
            )
        };
        // SAFETY: the list came from flash_row_actions and is freed once.
        unsafe { flash_ffi::flash_list_free(list) };
        status
    });
    assert_eq!(status, FlashStatus::Ok);
    since(before)[usize::from(ROLE_CALLER)]
}

#[test]
fn built_in_row_actions_allocate_what_they_did_before_dynamic_titles() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-row-actions");
    sync(core, &[common::owned_app("com.apple.Safari", "Safari")]);
    let n = search(core, "safari").unwrap();
    let block = wait_results(&rx, n);
    let app_row = allocs_of_row_actions(core, n, block_no(&block));
    let key = "apps:com.apple.Safari";
    // SAFETY: live core; `key` outlives the call.
    let s = unsafe {
        flash_ffi::flash_pin_set(
            core,
            key.as_ptr(),
            key.len(),
            u32::MAX,
            std::ptr::null_mut(),
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    let req = FlashHomeRequest {
        struct_size: u32::try_from(size_of::<FlashHomeRequest>()).unwrap(),
        suggestion_limit: 0,
        flags: 0,
        fill_rows: 0,
    };
    let mut home = std::ptr::null_mut();
    let mut sections = FlashHomeSections::default();
    // SAFETY: valid locals; a live core.
    let s = unsafe {
        flash_ffi::flash_home(
            core,
            &raw const req,
            &raw mut home,
            &raw mut sections,
            flash_ffi::FLASH_HOME_SECTIONS_V1_SIZE,
            std::ptr::null_mut(),
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: a live block from flash_home.
    let (hq, hb) = unsafe { ((*home).query_no, (*home).block_no) };
    let pinned_row = allocs_of_row_actions(core, hq, hb);
    println!("row actions: app row {app_row}, pinned row {pinned_row}");
    // SAFETY: the block came from flash_home and is freed once.
    unsafe { flash_ffi::flash_results_free(home) };
    // The counts the built-in tables cost before plugin rows made titles dynamic, minus one
    // allocation eliminated by writing ListBlock directly into AlignedBytes.
    let want_pinned = if cfg!(target_os = "windows") { 16 } else { 15 };
    assert_eq!((app_row, pinned_row), (14, want_pinned));
    free(core, events);
}

#[test]
fn a_root_search_with_no_plugin_installed_allocates_what_it_did_before_plugins() {
    let _serial = SERIAL.lock().unwrap();
    let (core, events, rx) = events_core("alloc-root-no-plugins");
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search with no plugin installed: {allocs} allocations");
    assert_eq!(
        allocs, 164,
        "nothing installed costs one call per query and no block"
    );
    free(core, events);
}

#[test]
fn root_search_with_contacts_loaded_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-contacts");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags = flash_ffi::FLASH_CONFIG_FLAG_CONTACTS;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    common::setting_set(core, "contacts.enabled", "true").unwrap();
    common::wait_event(
        &rx,
        "contacts settings",
        |ev| matches!(ev, common::Ev::Settings { section, .. } if section == "contacts"),
    );

    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let tokens: Vec<String> = (0..500).map(|i| format!("c{i}.e0")).collect();
    let names: Vec<String> = (0..500).map(|i| format!("Contact {i}")).collect();
    let values: Vec<String> = (0..500).map(|i| format!("c{i}@example.com")).collect();
    let records: Vec<flash_ffi::FlashContactRecord> = (0..500)
        .map(|i| flash_ffi::FlashContactRecord {
            token: flash_ffi::FlashStr {
                ptr: tokens[i].as_ptr(),
                len: tokens[i].len(),
            },
            name: flash_ffi::FlashStr {
                ptr: names[i].as_ptr(),
                len: names[i].len(),
            },
            organization: flash_ffi::FlashStr {
                ptr: b"Acme".as_ptr(),
                len: 4,
            },
            nickname: flash_ffi::FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            value: flash_ffi::FlashStr {
                ptr: values[i].as_ptr(),
                len: values[i].len(),
            },
            label: flash_ffi::FlashStr {
                ptr: b"Work".as_ptr(),
                len: 4,
            },
            value_kind: flash_ffi::FLASH_CONTACT_VALUE_EMAIL,
        })
        .collect();
    // SAFETY: all strings and records outlive the call.
    let set_status = unsafe {
        flash_ffi::flash_contacts_set(
            core,
            records.as_ptr(),
            records.len(),
            size_of::<flash_ffi::FlashContactRecord>(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(set_status, FlashStatus::Ok);
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search with 500 contacts loaded: {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_reminders_loaded_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-reminders");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_REMINDERS;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    common::setting_set(core, "reminders.enabled", "true").unwrap();
    common::wait_event(
        &rx,
        "reminders settings",
        |ev| matches!(ev, common::Ev::Settings { section, .. } if section == "reminders"),
    );

    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let tokens: Vec<String> = (0..500).map(|i| format!("r.{i}")).collect();
    let titles: Vec<String> = (0..500).map(|i| format!("Reminder task {i}")).collect();
    let records: Vec<flash_ffi::FlashReminderRecord> = (0..500)
        .map(|i| flash_ffi::FlashReminderRecord {
            token: flash_ffi::FlashStr {
                ptr: tokens[i].as_ptr(),
                len: tokens[i].len(),
            },
            title: flash_ffi::FlashStr {
                ptr: titles[i].as_ptr(),
                len: titles[i].len(),
            },
            list_name: flash_ffi::FlashStr {
                ptr: b"Inbox".as_ptr(),
                len: 5,
            },
            due_local_day: 20_500,
            due_local_minute: u16::try_from(flash_ffi::FLASH_NO_LOCAL_MINUTE).unwrap(),
            flags: 0,
        })
        .collect();
    let feed = flash_ffi::FlashReminderFeed {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashReminderFeed>()).unwrap(),
        today_local_day: 20_500,
        now_local_minute: 720,
        default_list: flash_ffi::FlashStr {
            ptr: b"Inbox".as_ptr(),
            len: 5,
        },
        records: records.as_ptr(),
        count: records.len(),
        record_size: size_of::<flash_ffi::FlashReminderRecord>(),
    };
    // SAFETY: feed and records outlive the call.
    let set_status =
        unsafe { flash_ffi::flash_reminders_set(core, &raw const feed, std::ptr::null_mut()) };
    assert_eq!(set_status, FlashStatus::Ok);
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search with 500 reminders loaded: {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_app_notes_loaded_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-app-notes");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 =
        flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTES | flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTE_CREATE;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    common::setting_set(core, "app_notes.enabled", "true").unwrap();
    common::wait_event(
        &rx,
        "app_notes settings",
        |ev| matches!(ev, common::Ev::Settings { section, .. } if section == "app_notes"),
    );

    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let tokens: Vec<String> = (0..500).map(|i| format!("n.{i}")).collect();
    let titles: Vec<String> = (0..500).map(|i| format!("Design note {i}")).collect();
    let records: Vec<flash_ffi::FlashAppNoteRecord> = (0..500)
        .map(|i| flash_ffi::FlashAppNoteRecord {
            token: flash_ffi::FlashStr {
                ptr: tokens[i].as_ptr(),
                len: tokens[i].len(),
            },
            title: flash_ffi::FlashStr {
                ptr: titles[i].as_ptr(),
                len: titles[i].len(),
            },
            folder: flash_ffi::FlashStr {
                ptr: b"Notes".as_ptr(),
                len: 5,
            },
            modified_local_day: 20_500,
            modified_local_minute: u16::try_from(flash_ffi::FLASH_NO_LOCAL_MINUTE).unwrap(),
            flags: 0,
        })
        .collect();
    let feed = flash_ffi::FlashAppNoteFeed {
        struct_size: u32::try_from(size_of::<flash_ffi::FlashAppNoteFeed>()).unwrap(),
        today_local_day: 20_500,
        now_local_minute: 720,
        default_folder: flash_ffi::FlashStr {
            ptr: b"Notes".as_ptr(),
            len: 5,
        },
        records: records.as_ptr(),
        count: records.len(),
        record_size: size_of::<flash_ffi::FlashAppNoteRecord>(),
    };
    // SAFETY: feed and records outlive the call.
    let set_status =
        unsafe { flash_ffi::flash_app_notes_set(core, &raw const feed, std::ptr::null_mut()) };
    assert_eq!(set_status, FlashStatus::Ok);
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search with 500 notes loaded: {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_emoji_enabled_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-emoji");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_EMOJI;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search with emoji enabled: {allocs} allocations");
    assert_eq!(allocs, 164);

    let emoji_allocs = allocs_of(|| {
        let query = "fire";
        let req = flash_ffi::FlashSearchRequest {
            struct_size: u32::try_from(size_of::<flash_ffi::FlashSearchRequest>()).unwrap(),
            scope: flash_ffi::FlashScope::Emoji as u32,
            text: flash_ffi::FlashStr {
                ptr: query.as_ptr(),
                len: query.len(),
            },
            limit: 50,
            offset: 0,
            plugin: flash_ffi::FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            clip_kinds: 0,
            reserved: 0,
            tag: flash_ffi::FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            filter: flash_ffi::FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            cursor: flash_ffi::FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
        };
        let mut q = 0u64;
        // SAFETY: valid core and request.
        let s = unsafe { flash_ffi::flash_search(core, &raw const req, &raw mut q, &raw mut err) };
        assert_eq!(s, FlashStatus::Ok);
        common::wait_results(&rx, q);
    });
    println!("emoji scope search: {emoji_allocs} allocations");
    assert!(
        emoji_allocs <= 164,
        "emoji scope search exceeded allocation budget: {emoji_allocs}"
    );
    free(core, events);
}

#[test]
fn root_search_without_bang_with_small_wins_enabled_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-small-wins");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_SMALL_WINS;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search without bang (small_wins enabled): {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_pack16_a_enabled_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-pack16a");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_PACK16_A;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search (pack16_a enabled): {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_pack16_b_enabled_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-pack16b");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_PACK16_B;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search (pack16_b enabled): {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_pack16_e_enabled_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-pack16e");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_PACK16_E;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search (pack16_e enabled): {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}

#[test]
fn root_search_with_pack16_g_enabled_allocates_the_same_as_without() {
    let _serial = SERIAL.lock().unwrap();
    let dir = common::temp_dir("alloc-root-with-pack16g");
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(common::Events {
        tx: std::sync::Mutex::new(tx),
    });
    let mut cfg = common::config(
        dir.to_str().unwrap(),
        Some(common::collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    cfg.flags2 = flash_ffi::FLASH_CONFIG_FLAG2_PACK16_G;
    let mut core = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    sync(core, &synthetic("App", 100));
    wait_stale(&rx);
    let allocs = allocs_of_one_search(core, &rx, "studio");
    println!("root search (pack16_g enabled): {allocs} allocations");
    assert_eq!(allocs, 164);
    free(core, events);
}
