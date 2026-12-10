//! Picks, the fake clock and the flush barrier through the C ABI.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use common::{
    Events, block_no, collect_events, new_core, owned_app, search, sync, take_error, temp_path,
    titles, wait_results, wait_stale,
};
use flash_ffi::{
    FlashAction, FlashCore, FlashStatus, FlashStr, flash_activate, flash_core_flush,
    flash_core_free, flash_string_free, flash_test_set_clock,
};

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn core_at(
    name: &str,
) -> (
    *mut FlashCore,
    Box<Events>,
    std::sync::mpsc::Receiver<common::Ev>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(Events {
        tx: std::sync::Mutex::new(tx),
    });
    let dir = temp_path(name);
    let core = new_core(
        dir.to_str().unwrap(),
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    (core, events, rx)
}

fn activate(core: *const FlashCore, query_no: u64, block_no: u64, row: u32) {
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core and valid locals; the arg is freed once.
    unsafe {
        let status = flash_activate(
            core,
            query_no,
            block_no,
            row,
            0,
            &raw mut action,
            &raw mut err,
        );
        assert_eq!(status, FlashStatus::Ok, "{:?}", take_error(err));
        flash_string_free(action.arg);
    }
}

fn first_for(
    core: *const FlashCore,
    rx: &std::sync::mpsc::Receiver<common::Ev>,
    q: &str,
) -> String {
    let n = search(core, q).unwrap();
    titles(&wait_results(rx, n))
        .first()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_pick_survives_free_and_a_new_core_on_the_same_folder() {
    let name = "ffi-storage-restart";
    let _ = std::fs::remove_dir_all(temp_path(name));
    let apps = [
        owned_app("com.tinyspeck.slackmacgap", "Slack"),
        owned_app("com.apple.Safari", "Safari"),
    ];
    let (core, events, rx) = core_at(name);
    // At or after the real time, so the next start's real-time prune keeps the rows.
    // SAFETY: live core; NULL out_err is allowed.
    let status = unsafe { flash_test_set_clock(core, now_ms() + 60_000, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(sync(core, &apps).0, FlashStatus::Ok);
    wait_stale(&rx);
    let n = search(core, "s").unwrap();
    let ev = wait_results(&rx, n);
    let shown = titles(&ev);
    assert_eq!(
        shown[0], "Slack",
        "the shorter title wins without ranking data"
    );
    let row = shown.iter().position(|t| t == "Safari").unwrap();
    activate(core, n, block_no(&ev), u32::try_from(row).unwrap());
    assert_eq!(first_for(core, &rx, "s"), "Safari");
    let mut err = ptr::null_mut();
    // SAFETY: live core and a valid out_err local.
    let status = unsafe { flash_core_flush(core, 5000, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{:?}", take_error(err));
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);

    let (core, events, rx) = core_at(name);
    assert_eq!(sync(core, &apps).0, FlashStatus::Ok);
    wait_stale(&rx);
    assert_eq!(first_for(core, &rx, "s"), "Safari");
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}
