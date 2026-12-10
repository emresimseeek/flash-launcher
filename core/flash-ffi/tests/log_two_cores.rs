//! Two cores share one log; freeing one leaves the other logging. Own binary, so the
//! core ids are exactly 1 and 2.

#[expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use std::ptr;

use common::{log_init, log_line, new_core, temp_dir, wait_for_logs};
use flash_ffi::{FlashStatus, flash_core_free, flash_test_fire_event};

#[test]
fn freeing_one_core_keeps_the_other_logging() {
    let root = temp_dir("two-cores");
    let logs = root.join("logs");
    assert_eq!(log_init(logs.to_str().unwrap(), 2), FlashStatus::Ok);
    let a = new_core(root.join("a").to_str().unwrap(), None, ptr::null_mut());
    let b = new_core(root.join("b").to_str().unwrap(), None, ptr::null_mut());
    // SAFETY: `a` is live and freed once.
    unsafe { flash_core_free(a) };
    // SAFETY: `b` is live.
    let status = unsafe { flash_test_fire_event(b, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    let marker = format!("after-free-{}", std::process::id());
    assert_eq!(log_line(2, 0, &marker), FlashStatus::Ok);

    let text = wait_for_logs(&logs, |t| {
        t.contains(&marker) && t.contains("test event fired")
    });
    let lines: Vec<&str> = text.lines().collect();
    let find = |what: &str, id: u64| {
        lines
            .iter()
            .position(|l| l.contains(what) && l.contains(&format!("core_id={id}")))
    };
    let created_a = find("core created", 1).expect(&text);
    let created_b = find("core created", 2).expect(&text);
    let freed_a = find("core freed", 1).expect(&text);
    let fired_b = find("test event fired", 2).expect(&text);
    let marker_at = lines.iter().position(|l| l.contains(&marker)).expect(&text);
    assert!(created_a < freed_a && created_b < freed_a, "{text}");
    assert!(freed_a < fired_b && fired_b < marker_at, "{text}");
    assert!(
        lines[freed_a + 1..]
            .iter()
            .all(|l| !l.contains("core_id=1")),
        "core 1 logged after it was freed:\n{text}"
    );
    // SAFETY: `b` is live and freed once.
    unsafe { flash_core_free(b) };
}
