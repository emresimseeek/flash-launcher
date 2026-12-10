//! Waits for events and conditions, each on its condition with a named deadline.

use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::abi::Scope;
use crate::core::Core;
use crate::notice::Notice;
use crate::search::SearchRequest;
use crate::test_support::events::Got;

/// Upper bound for waiting on a single event or barrier from the search thread.
pub(crate) const EVENT_WAIT: Duration = Duration::from_secs(5);
/// Upper bound for flushing the writer thread in tests.
pub(crate) const FLUSH_WAIT: Duration = Duration::from_secs(5);
/// Upper bound for polling a test condition (reloads, commits, worker state).
pub(crate) const CONDITION_WAIT: Duration = Duration::from_secs(5);
/// Polling interval inside `wait_until`.
const POLL_STEP: Duration = Duration::from_millis(1);
/// Marker section name that no real setting uses, for ordering notices behind a running query.
pub(crate) const NOTICE_BARRIER_SECTION: &str = "__test_barrier__";

/// Waits up to `CONDITION_WAIT` for `ready` to return `true`.
pub(crate) fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + CONDITION_WAIT;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(POLL_STEP);
    }
}

/// Waits up to `EVENT_WAIT` for an event that `want` accepts, discarding earlier events.
pub(crate) fn wait_for(rx: &Receiver<Got>, want: impl Fn(&Got) -> bool) -> Got {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(g) if want(&g) => return g,
            Ok(_) => {}
            Err(e) => panic!("expected event did not arrive: {e}"),
        }
    }
}

/// Every event up to the query barrier (flush, then one root search waited for): anything
/// posted before it has fired by then. Never call while a query under test is still running or
/// pending, because the barrier query supersedes it.
pub(crate) fn barrier(core: &Core, rx: &Receiver<Got>) -> Vec<Got> {
    core.flush(FLUSH_WAIT).unwrap();
    let n = core
        .search(&SearchRequest {
            text: "zq",
            scope: Scope::Root,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    let mut out = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Results { query_no, .. }) if query_no == n => return out,
            Ok(g) => out.push(g),
            Err(e) => panic!("barrier block did not arrive: {e}"),
        }
    }
}

/// Posts a marker notice after a running query has started and collects every event until the
/// marker fires (excluding the marker itself). Unlike `barrier`, this does not supersede the
/// running query or replace its kept block.
pub(crate) fn notice_barrier(core: &Core, rx: &Receiver<Got>) -> Vec<Got> {
    core.test_post(Notice::SettingsChanged(NOTICE_BARRIER_SECTION));
    let deadline = Instant::now() + EVENT_WAIT;
    let mut out = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Got::Settings(section)) if section == NOTICE_BARRIER_SECTION => return out,
            Ok(g) => out.push(g),
            Err(e) => panic!("notice barrier did not arrive: {e}"),
        }
    }
}
