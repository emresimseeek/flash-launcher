//! Real TypeScript plugins on the real runner and Node, with the scaled limits. `just check`
//! runs these in the `node` group, one at a time.
mod common;

use std::time::{Duration, Instant};

use common::{eventually, fixture, node, real};
use flash_plugin_host::fake::{Event, PATIENCE};
use flash_plugin_host::{HostState, ProcessHost};
use flash_plugin_protocol::Limits;

fn rows_of(event: &Event) -> Vec<String> {
    match event {
        Event::Rows(_, rows) => rows.rows.rows.iter().map(|r| r.title.clone()).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn node_normal_rows_arrive_with_their_ids_and_order() {
    let r = real("node-normal", Limits::tenth(), node());
    let ids = r.install(&[fixture("normal")]);
    r.host.want(&ids[0], 1, "x");
    let event = r.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    assert_eq!(rows_of(&event), ["z x", "a x", "m x"]);
    assert!(r.stop() < Duration::from_secs(2));
    assert_eq!(r.crashes(), 0);
}

#[test]
fn node_slow_query_is_cancelled_by_a_newer_text_and_the_final_rows_arrive() {
    let r = real("node-slow", Limits::tenth(), node());
    let ids = r.install(&[fixture("slow")]);
    r.host.want(&ids[0], 1, "slow");
    // Let the slow query reach the plugin before the newer text replaces it.
    std::thread::sleep(Duration::from_millis(300));
    r.host.want(&ids[0], 2, "final");
    let event = r
        .events
        .wait_for(|e| matches!(e, Event::Rows(_, rows) if rows.query_no == 2))
        .unwrap();
    assert_eq!(rows_of(&event), ["final"]);
    assert_eq!(
        r.events.rows().len(),
        1,
        "the cancelled query shows nothing"
    );
    assert_eq!(r.crashes(), 0);
    r.stop();
}

#[test]
fn node_cpu_loop_is_killed_at_the_soft_deadline_and_three_crashes_disable() {
    let r = real("node-cpu", Limits::tenth(), node());
    let ids = r.install(&[fixture("cpu")]);
    for round in 1..=3u64 {
        r.host.want(&ids[0], round, &format!("spin {round}"));
        eventually("the crash", Duration::from_secs(10), || {
            r.crashes() == round
        });
        std::thread::sleep(r.limits.backoff_second);
    }
    let state = r.host.states()[0].state.clone();
    assert_eq!(state, HostState::Crashed);
    r.stop();
}

#[test]
fn node_console_noise_leaves_the_protocol_intact() {
    let r = real("node-noise", Limits::tenth(), node());
    let ids = r.install(&[fixture("noise")]);
    r.host.want(&ids[0], 1, "q");
    let event = r.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    assert_eq!(rows_of(&event), ["q"]);
    assert_eq!(
        r.host
            .counts()
            .not_json
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    assert_eq!(r.crashes(), 0);
    r.stop();
}

#[test]
fn node_throwing_query_is_an_error_and_a_throwing_start_is_a_crash() {
    let r = real("node-throw", Limits::tenth(), node());
    let ids = r.install(&[fixture("throw"), fixture("throwstart")]);
    r.host.want(&ids[0], 1, "q");
    // One quiet retry, then the empty snapshot; never a crash.
    let event = r.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    assert_eq!(rows_of(&event).len(), 0);
    assert_eq!(r.crashes(), 0);
    r.host.prewarm(&ids[1]);
    eventually("the start crash", PATIENCE, || r.crashes() == 1);
    r.stop();
}

#[test]
fn node_exit_mid_line_is_a_crash_and_the_half_line_is_never_parsed() {
    let r = real("node-midline", Limits::tenth(), node());
    let ids = r.install(&[fixture("midline")]);
    r.host.want(&ids[0], 1, "q");
    eventually("the crash", PATIENCE, || r.crashes() >= 1);
    assert_eq!(
        r.host
            .counts()
            .not_json
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    r.stop();
}

#[test]
fn node_flood_and_a_line_over_one_mib_are_crashes() {
    let r = real("node-flood", Limits::tenth(), node());
    let ids = r.install(&[fixture("flood")]);
    r.host.want(&ids[0], 1, "flood");
    eventually("the flood crash", PATIENCE, || r.crashes() == 1);
    std::thread::sleep(r.limits.backoff_second);
    r.host.want(&ids[0], 2, "big");
    eventually("the size crash", PATIENCE, || r.crashes() == 2);
    r.stop();
}

#[test]
fn node_grandchild_is_gone_after_the_stop() {
    let r = real("node-grandchild", Limits::tenth(), node());
    let ids = r.install(&[fixture("grandchild")]);
    r.host.prewarm(&ids[0]);
    let watch = common::watch(&r.data_dir(&ids[0]));
    assert_eq!(watch.len(), 2);
    assert!(r.stop() < Duration::from_secs(2));
    // The grandchild lives a fixed 5 s on its own, so gone within 1 s means the tree kill ended it.
    assert!(
        watch.all_gone(Duration::from_secs(1)),
        "a plugin process outlived the stop"
    );
}

/// How many bytes a stalled plugin's stdin pipe takes before a write blocks, to one 4 KiB chunk.
#[test]
fn node_stalled_plugin_fills_the_pipe() {
    // Raised waits: the plugin must outlive the measurement.
    let limits = Limits {
        soft: Duration::from_secs(60),
        idle: Duration::from_secs(60),
        ..Limits::tenth()
    };
    let r = real("node-stalled", limits, node());
    let ids = r.install(&[fixture("stalled")]);
    r.host.want(&ids[0], 1, "q");
    eventually("the query reached the plugin", PATIENCE, || {
        r.host.states()[0].running
    });
    std::thread::sleep(Duration::from_millis(200));
    r.host.hooks().pad(&ids[0]);
    let mut last = 0;
    let mut stable_since = Instant::now();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let now = r.host.hooks().padded(&ids[0]);
        if now != last {
            last = now;
            stable_since = Instant::now();
        } else if last > 0 && stable_since.elapsed() >= Duration::from_millis(100) {
            break;
        }
        assert!(Instant::now() < end, "the pipe never filled");
        std::thread::sleep(Duration::from_millis(2));
    }
    println!(
        "pipe size on {}: about {last} bytes (4 KiB steps)",
        std::env::consts::OS
    );
    assert!(last >= 4096);
    r.stop();
}
