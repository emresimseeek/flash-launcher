//! The host against in-memory processes and a clock the test moves: every deadline, the crash
//! policy, the query slot, the threads and the stop, with no real waits for production values.
#![expect(
    clippy::unwrap_used,
    reason = "the helpers fail the test loudly when the host does not do what it should"
)]

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flash_plugin_host::fake::{
    Event, FakeClock, FakeProcess, FakeSpawn, FixedFolders, FixedManifests, Recorder, ScriptedNode,
};
use flash_plugin_host::{
    Deps, FolderVerdict, HostConfig, HostState, Installed, NodeFound, ProcessHost, RichQuery,
    ThreadHost, UtcNow,
};
use flash_plugin_protocol::limits::{QUERY_TEXT_BYTES, QUERY_TEXT_MULTILINE_BYTES};
use flash_plugin_protocol::{Limits, manifest::Manifest, message::API_VERSION};
use flash_testkit::Scratch;
use serde_json::{Value, json};

struct Harness {
    host: ThreadHost,
    clock: Arc<FakeClock>,
    spawn: Arc<FakeSpawn>,
    events: Arc<Recorder>,
    folders: Arc<FixedFolders>,
    manifests: Arc<FixedManifests>,
    limits: Limits,
    scratch: Scratch,
}

fn manifest(id: &str) -> Manifest {
    serde_json::from_value(json!({
        "id": id, "name": "Test", "version": "1", "api": "1.0",
        "exec": {"macos": "bin/p", "windows": "bin/p.exe"}
    }))
    .unwrap()
}

fn installed(id: &str) -> Installed {
    let m = manifest(id);
    let settings = Arc::new(m.default_settings());
    Installed {
        id: id.to_owned(),
        folder: std::env::temp_dir().join(id.replace('/', "_")),
        pin: "blake3:x".to_owned(),
        manifest: Arc::new(m),
        enabled: true,
        kind: flash_plugin_host::InstalledKind::Local,
        settings,
        is_dev: false,
        menu_bar_on: false,
    }
}

fn harness_with(name: &str, node: ScriptedNode) -> Harness {
    let scratch = Scratch::new("plugin-host", name);
    let clock = Arc::new(FakeClock::default());
    let spawn = Arc::new(FakeSpawn::default());
    let events = Arc::new(Recorder::default());
    let folders = Arc::new(FixedFolders::new(FolderVerdict::Matches));
    let limits = Limits::default();
    let manifests = Arc::new(FixedManifests(std::sync::Mutex::new(Ok(manifest("t/a")))));
    let host = ThreadHost::new(
        HostConfig {
            data_root: scratch.path().to_owned(),
            flash_version: "test".to_owned(),
            limits: limits.clone(),
            box_helper: None,
            secrets_enabled: false,
            views_enabled: false,
            menu_bar_enabled: false,
            commands_enabled: false,
            rich_ui_enabled: false,
        },
        Deps {
            spawn: Arc::clone(&spawn) as _,
            clock: Arc::clone(&clock) as _,
            folders: Arc::clone(&folders) as _,
            manifests: Arc::clone(&manifests) as _,
            node: Arc::new(node),
        },
        Arc::clone(&events) as _,
    );
    Harness {
        host,
        clock,
        spawn,
        events,
        folders,
        manifests,
        limits,
        scratch,
    }
}

fn harness(name: &str) -> Harness {
    harness_with(name, ScriptedNode::at(std::env::temp_dir()))
}

/// Polls a host fact that has no event of its own, for at most five seconds.
fn eventually(what: &str, mut fact: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !fact() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Harness {
    fn install(&self, ids: &[&str]) {
        self.host
            .set_installed(ids.iter().map(|id| installed(id)).collect());
    }

    fn state(&self, id: &str) -> (HostState, bool) {
        let status = self.host.states().into_iter().find(|s| s.id == id).unwrap();
        (status.state, status.running)
    }

    /// Answers `start` on the next spawned process.
    fn started(&self) -> Arc<FakeProcess> {
        let process = self.spawn.next().unwrap();
        let start = process.read_json().unwrap();
        assert_eq!(start["method"], "start");
        assert_eq!(start["id"], "start");
        process.write_line(r#"{"jsonrpc":"2.0","id":"start","result":{}}"#);
        process
    }

    fn advance(&self, by: Duration) {
        self.clock.advance(by);
    }

    /// Moves the clock in `step`s until `done` holds: the host may apply a reply after any one move.
    fn advance_until(&self, step: Duration, mut done: impl FnMut() -> bool) {
        for _ in 0..2000 {
            if done() {
                return;
            }
            self.clock.advance(step);
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the clock moved and nothing happened");
    }

    fn crashes(&self) -> u64 {
        self.host.counts().crashes.load(Ordering::Relaxed)
    }
}

fn rows_reply(id: u64, ids: &[&str]) -> String {
    let rows: Vec<Value> = ids
        .iter()
        .map(|r| json!({"id": r, "title": format!("title {r}")}))
        .collect();
    json!({"jsonrpc": "2.0", "id": id, "result": {"rows": rows}}).to_string()
}

fn query_of(line: &Value) -> (u64, String) {
    assert_eq!(line["method"], "query", "{line}");
    (
        line["id"].as_u64().unwrap(),
        line["params"]["text"].as_str().unwrap().to_owned(),
    )
}

#[test]
fn a_query_gets_its_rows_in_the_plugins_order() {
    let h = harness("rows");
    h.install(&["t/a"]);
    h.host.want("t/a", 7, "rust");
    let p = h.started();
    let (id, text) = query_of(&p.read_json().unwrap());
    assert_eq!((id, text.as_str()), (7, "rust"));
    p.write_line(&rows_reply(7, &["z", "a", "m"]));
    let event = h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    let Event::Rows(plugin, rows) = event else {
        unreachable!()
    };
    assert_eq!(plugin, "t/a");
    assert_eq!(rows.query_no, 7);
    let ids: Vec<&str> = rows.rows.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["z", "a", "m"]);
    let spec = &h.spawn.specs()[0];
    assert!(spec.cwd.ends_with("plugins/data/t_a") || spec.cwd.ends_with("plugins\\data\\t_a"));
    assert!(spec.cwd.starts_with(h.scratch.path()));
}

#[test]
fn a_query_keeps_sixteen_kib_only_when_the_core_says_its_scope_is_multiline() {
    let h = harness("multiline-cut");
    h.install(&["t/a"]);
    let text = "Satır ğü € 🙂\n".repeat(2000);
    let multiline = RichQuery {
        multiline: true,
        ..RichQuery::default()
    };
    h.host.want_rich("t/a", 1, &text, multiline);
    let p = h.started();
    let (id, sent) = query_of(&p.read_json().unwrap());
    assert_eq!(id, 1);
    assert_eq!(
        sent,
        text[..text.floor_char_boundary(QUERY_TEXT_MULTILINE_BYTES)]
    );
    p.write_line(&rows_reply(1, &["a"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    h.host.want("t/a", 2, &text);
    let (id, sent) = query_of(&p.read_json().unwrap());
    assert_eq!(id, 2);
    assert_eq!(sent, text[..text.floor_char_boundary(QUERY_TEXT_BYTES)]);
}

#[test]
fn the_start_request_carries_the_data_folder_and_the_loading_delay() {
    let h = harness("start-params");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.spawn.next().unwrap();
    let start = p.read_json().unwrap();
    assert_eq!(start["params"]["api"], API_VERSION);
    assert_eq!(start["params"]["loadingMs"], 50);
    assert!(
        start["params"]["dataDir"]
            .as_str()
            .unwrap()
            .ends_with("t_a")
    );
    assert_eq!(
        start["params"]["os"],
        if cfg!(windows) { "windows" } else { "macos" }
    );
}

#[test]
fn newest_text_wins_with_one_cancel() {
    let h = harness("newest");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "a");
    let p = h.started();
    assert_eq!(query_of(&p.read_json().unwrap()).1, "a");
    h.host.want("t/a", 2, "ab");
    h.host.want("t/a", 3, "abc");
    h.host.want("t/a", 4, "abcd");
    let cancel = p.read_json().unwrap();
    assert_eq!(
        cancel,
        json!({"jsonrpc": "2.0", "method": "cancel", "params": {"id": 1}})
    );
    assert_eq!(
        p.read_line_within(Duration::from_millis(50)),
        None,
        "one in flight"
    );
    p.write_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32800,"message":"cancelled"}}"#);
    let (id, text) = query_of(&p.read_json().unwrap());
    assert_eq!((id, text.as_str()), (4, "abcd"));
    // A late reply to an old id is dropped.
    p.write_line(&rows_reply(1, &["old"]));
    p.write_line(&rows_reply(4, &["new"]));
    let rows = h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    let Event::Rows(_, rows) = rows else {
        unreachable!()
    };
    assert_eq!(rows.rows.rows[0].id, "new");
    assert_eq!(h.events.rows().len(), 1);
}

#[test]
fn the_same_text_inside_thirty_seconds_sends_nothing() {
    let h = harness("same-text");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    h.host.want("t/a", 2, "x");
    assert_eq!(p.read_line_within(Duration::from_millis(50)), None);
    h.advance(h.limits.same_text);
    h.host.want("t/a", 3, "x");
    assert_eq!(query_of(&p.read_json().unwrap()), (3, "x".to_owned()));
}

#[test]
fn refresh_sends_the_wanted_text_past_the_same_text_rule() {
    let h = harness("refresh");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    h.host.refresh("t/a", 9);
    assert_eq!(query_of(&p.read_json().unwrap()), (9, "x".to_owned()));
}

#[test]
fn a_silent_query_without_loading_is_killed_immediately_at_the_soft_deadline() {
    let h = harness("soft-silent");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    h.advance(h.limits.soft);
    eventually("the kill", || p.kills.load(Ordering::Acquire) > 0);
    eventually("the crash", || h.crashes() == 1);
    eventually("the reap", || p.was_reaped());
    assert_eq!(
        p.read_line_within(Duration::from_millis(20)),
        None,
        "no cancel is sent before killing at the soft deadline"
    );
}

#[test]
fn a_loading_query_past_its_cap_is_cancelled_then_killed_after_grace() {
    let h = harness("loading-cap-silent");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(r#"{"jsonrpc":"2.0","method":"loading","params":{"id":1}}"#);
    std::thread::sleep(Duration::from_millis(20));
    h.advance(h.limits.loading_cap);
    let cancel = p.read_json().unwrap();
    assert_eq!(cancel["method"], "cancel");
    h.advance(h.limits.grace);
    eventually("the kill", || p.kills.load(Ordering::Acquire) > 0);
    eventually("the crash", || h.crashes() == 1);
    eventually("the reap", || p.was_reaped());
}

#[test]
fn an_answer_in_the_grace_after_loading_cap_is_dropped_and_retried_once_quietly() {
    let h = harness("loading-cap-grace");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(r#"{"jsonrpc":"2.0","method":"loading","params":{"id":1}}"#);
    std::thread::sleep(Duration::from_millis(20));
    h.advance(h.limits.loading_cap);
    assert_eq!(p.read_json().unwrap()["method"], "cancel");
    p.write_line(&rows_reply(1, &["late"]));
    // The retry waits for its delay, then asks again under the same id.
    assert_eq!(p.read_line_within(Duration::from_millis(50)), None);
    h.advance(h.limits.retry);
    assert_eq!(query_of(&p.read_json().unwrap()), (1, "x".to_owned()));
    assert!(h.events.rows().is_empty(), "grace rows are never shown");
    assert_eq!(h.crashes(), 0);
}

#[test]
fn loading_extends_the_wait_to_the_cap() {
    let h = harness("loading");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(r#"{"jsonrpc":"2.0","method":"loading","params":{"id":1}}"#);
    // The loading line is read before the clock moves past the soft deadline.
    p.write_line(r#"{"jsonrpc":"2.0","method":"loading","params":{"id":99}}"#);
    std::thread::sleep(Duration::from_millis(20));
    h.advance(h.limits.soft * 5);
    assert_eq!(
        p.read_line_within(Duration::from_millis(50)),
        None,
        "no cancel inside the cap"
    );
    p.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
}

#[test]
fn a_start_that_never_answers_is_a_crash() {
    let h = harness("start-silent");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.spawn.next().unwrap();
    // The start line goes out once the process is registered with its deadline.
    assert_eq!(p.read_json().unwrap()["method"], "start");
    h.advance(h.limits.start);
    eventually("the crash", || h.crashes() == 1);
    eventually("the reap", || p.was_reaped());
}

#[test]
fn a_start_error_is_a_crash() {
    let h = harness("start-error");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.spawn.next().unwrap();
    p.read_json().unwrap();
    p.write_line(r#"{"jsonrpc":"2.0","id":"start","error":{"code":-32603,"message":"no"}}"#);
    eventually("the crash", || h.crashes() == 1);
}

#[test]
fn three_crashes_in_five_minutes_disable_and_spaced_ones_never_do() {
    let h = harness("crash-policy");
    h.install(&["t/a"]);
    for round in 0..3 {
        h.host.prewarm("t/a");
        let p = h.started();
        p.exit();
        eventually("the crash", || h.crashes() == round + 1);
        eventually("not running", || !h.state("t/a").1);
        if round < 2 {
            assert_eq!(h.state("t/a").0, HostState::Ready);
            // The backoff: no respawn before it ends.
            h.host.prewarm("t/a");
            assert!(h.spawn.next_within(Duration::from_millis(30)).is_none());
            h.advance(h.limits.backoff_second);
        }
    }
    assert_eq!(h.state("t/a").0, HostState::Crashed);
    h.host.prewarm("t/a");
    assert!(h.spawn.next_within(Duration::from_millis(30)).is_none());
    h.host.set_enabled("t/a", true);
    assert_eq!(h.state("t/a").0, HostState::Ready);

    let spaced = harness("crash-spaced");
    spaced.install(&["t/a"]);
    for round in 0..4 {
        spaced.host.prewarm("t/a");
        let p = spaced.started();
        p.exit();
        eventually("the crash", || spaced.crashes() == round + 1);
        spaced.advance(Duration::from_secs(180));
    }
    assert_eq!(spaced.state("t/a").0, HostState::Ready);
}

#[test]
fn a_crash_in_the_start_window_resends_the_wanted_text_once_under_its_id() {
    let h = harness("crash-in-start");
    h.install(&["t/a"]);
    h.host.want("t/a", 5, "q");
    let p = h.spawn.next().unwrap();
    p.read_json().unwrap();
    p.exit();
    eventually("the crash", || h.crashes() == 1);
    h.advance(h.limits.backoff_first);
    let p2 = h.started();
    assert_eq!(query_of(&p2.read_json().unwrap()), (5, "q".to_owned()));
    p2.write_line(&rows_reply(5, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
}

#[test]
fn a_second_failure_gives_one_empty_snapshot_and_a_no_op_rerun() {
    let h = harness("two-failures");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    assert_eq!(query_of(&p.read_json().unwrap()), (1, "x".to_owned()));
    p.write_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"boom"}}"#);
    let mut retried = None;
    h.advance_until(h.limits.retry, || {
        retried = p.read_line_within(Duration::from_millis(2));
        retried.is_some()
    });
    assert_eq!(
        query_of(&serde_json::from_str(&retried.unwrap()).unwrap()),
        (1, "x".to_owned())
    );
    p.write_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"boom"}}"#);
    let event = h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    let Event::Rows(_, rows) = event else {
        unreachable!()
    };
    assert_eq!(rows.rows.rows.len(), 0);
    h.host.want("t/a", 2, "x");
    assert_eq!(p.read_line_within(Duration::from_millis(50)), None);
    assert_eq!(h.events.rows().len(), 1);
    assert_eq!(h.crashes(), 0);
}

#[test]
fn a_newer_want_replaces_a_pending_retry() {
    let h = harness("retry-replaced");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"boom"}}"#);
    std::thread::sleep(Duration::from_millis(10));
    h.host.want("t/a", 2, "y");
    assert_eq!(query_of(&p.read_json().unwrap()), (2, "y".to_owned()));
    h.advance(h.limits.retry);
    assert_eq!(p.read_line_within(Duration::from_millis(50)), None);
}

#[test]
fn an_action_answers_with_its_follow_up() {
    let h = harness("action");
    h.install(&["t/a"]);
    h.host.run("t/a", "r1", "star", Some(json!({"n": 1})));
    let p = h.started();
    let action = p.read_json().unwrap();
    assert_eq!(action["method"], "action");
    assert_eq!(action["id"], "a1");
    assert_eq!(
        action["params"],
        json!({"row": "r1", "action": "star", "data": {"n": 1}})
    );
    p.write_line(r#"{"jsonrpc":"2.0","id":"a1","result":{"then":{"kind":"copyText","text":"t"},"refresh":true}}"#);
    let event = h
        .events
        .wait_for(|e| matches!(e, Event::FollowUp(..)))
        .unwrap();
    assert!(matches!(event, Event::FollowUp(_, Some(_), true)));
}

#[test]
fn an_action_past_its_deadline_is_cancelled_and_its_late_then_never_performed() {
    let h = harness("action-late");
    h.install(&["t/a"]);
    h.host.run("t/a", "r1", "slow", None);
    let p = h.started();
    p.read_json().unwrap();
    h.advance(h.limits.action);
    let cancel = p.read_json().unwrap();
    assert_eq!(cancel["params"]["id"], "a1");
    p.write_line(
        r#"{"jsonrpc":"2.0","id":"a1","result":{"then":{"kind":"pasteText","text":"t"}}}"#,
    );
    std::thread::sleep(Duration::from_millis(20));
    assert!(
        !h.events
            .events()
            .iter()
            .any(|e| matches!(e, Event::FollowUp(..)))
    );
    assert_eq!(h.crashes(), 0);
}

#[test]
fn an_idle_plugin_gets_shutdown_then_the_kill_and_no_crash() {
    let h = harness("idle");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    h.advance(h.limits.idle);
    let shutdown = p.read_json().unwrap();
    assert_eq!(
        shutdown,
        json!({"jsonrpc": "2.0", "method": "shutdown", "params": {}})
    );
    assert_eq!(p.read_line(), None, "stdin closes after shutdown");
    // The plugin ignores it; the kill comes after the shutdown wait.
    h.advance(h.limits.shutdown);
    eventually("the kill", || p.kills.load(Ordering::Acquire) > 0);
    eventually("the reap", || p.was_reaped());
    assert_eq!(h.crashes(), 0);
}

#[test]
fn an_exit_gives_one_kill_then_the_reap_and_no_kill_after_it() {
    let h = harness("exit-kill-reap");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    p.exit();
    eventually("the reap", || p.was_reaped());
    h.advance(h.limits.idle * 2);
    std::thread::sleep(Duration::from_millis(20));
    assert!(!p.killed_after_reap.load(Ordering::Acquire));
    assert!(p.kills.load(Ordering::Acquire) >= 1);
}

#[test]
fn a_killed_process_never_reaped_frees_the_plugin_and_lets_the_supervisor_exit() {
    let h = harness("never-reaped");
    h.spawn.ignore_kills.store(true, Ordering::Release);
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    h.advance(h.limits.soft);
    eventually("the kill", || p.kills.load(Ordering::Acquire) > 0);
    eventually("not running", || !h.state("t/a").1);
    assert!(!p.was_reaped());
    h.spawn.ignore_kills.store(false, Ordering::Release);
    h.advance(h.limits.backoff_first);
    let p2 = h.started();
    query_of(&p2.read_json().unwrap());
    p2.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    p2.exit();
    eventually("the supervisor exits", || !h.host.hooks().threads().0);
    p.exit();
}

#[test]
fn a_writer_that_never_returns_is_killed_at_the_soft_deadline() {
    let h = harness("stalled-writer");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    p.stall_stdin();
    h.host.want("t/a", 1, "x");
    // The clock started at the take, before the blocked write.
    std::thread::sleep(Duration::from_millis(20));
    h.advance(h.limits.soft);
    eventually("the crash", || h.crashes() == 1);
}

#[test]
fn want_and_prewarm_return_while_twenty_writers_are_blocked() {
    let h = harness("twenty-blocked");
    let ids: Vec<String> = (0..20).map(|i| format!("t/p{i}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    h.install(&refs);
    let mut processes = Vec::new();
    for id in &refs {
        h.host.prewarm(id);
        let p = h.started();
        p.stall_stdin();
        processes.push(p);
    }
    for (n, id) in refs.iter().enumerate() {
        h.host.want(id, 1, "x");
        h.host.want(id, 2, &format!("y{n}"));
        h.host.prewarm(id);
    }
    // Structural: every call above returned although each writer is blocked in a write.
    for round in 0..50u64 {
        for id in &refs {
            h.host.want(id, 10 + round, &format!("t{round}"));
            h.host.prewarm(id);
        }
    }
    for p in processes {
        p.exit();
    }
}

#[test]
fn a_callback_into_the_host_from_an_event_never_deadlocks() {
    let h = Arc::new(harness("callback"));
    h.install(&["t/a"]);
    let weak = Arc::downgrade(&h);
    *h.events.on_rows.lock().unwrap() = Some(Box::new(move |plugin| {
        if let Some(h) = weak.upgrade() {
            h.host.refresh(plugin, 100);
            let _ = h.host.states();
        }
    }));
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(&rows_reply(1, &["r"]));
    assert_eq!(query_of(&p.read_json().unwrap()), (100, "x".to_owned()));
    *h.events.on_rows.lock().unwrap() = None;
}

fn crash_on(name: &str, line: &str) {
    let h = harness(name);
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(line);
    eventually(line, || h.crashes() == 1);
}

#[test]
fn protocol_violations_are_crashes() {
    crash_on("broken-array", "[]");
    crash_on("broken-version", r#"{"jsonrpc":"1.0","id":1,"result":{}}"#);
    crash_on(
        "plugin-request",
        r#"{"jsonrpc":"2.0","id":5,"method":"query","params":{}}"#,
    );
    crash_on(
        "unknown-method",
        r#"{"jsonrpc":"2.0","method":"hello","params":{}}"#,
    );
    crash_on(
        "wrong-shape",
        r#"{"jsonrpc":"2.0","id":1,"result":{"rows":{}}}"#,
    );
    crash_on(
        "big-id",
        r#"{"jsonrpc":"2.0","id":9007199254740992,"result":{}}"#,
    );
}

#[test]
fn a_line_that_is_not_json_is_skipped() {
    let h = harness("not-json");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line("hello there");
    p.write_raw(b"\xff\xfe\n");
    p.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    assert_eq!(h.host.counts().not_json.load(Ordering::Relaxed), 2);
    assert_eq!(h.crashes(), 0);
}

#[test]
fn a_flood_or_a_line_over_one_mib_is_a_crash() {
    let h = harness("flood");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    let mut many = String::new();
    for _ in 0..=h.limits.lines_per_window {
        many.push_str("x\n");
    }
    p.write_raw(many.as_bytes());
    eventually("the flood crash", || h.crashes() == 1);

    let h = harness("too-long");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    p.write_raw(&vec![b'x'; h.limits.message_bytes + 2]);
    eventually("the size crash", || h.crashes() == 1);
}

#[test]
fn no_thread_runs_before_a_plugin_is_needed_and_the_supervisor_exits_idle() {
    let h = harness("threads");
    h.install(&["t/a", "t/b"]);
    assert_eq!(h.host.hooks().threads(), (false, 0));
    h.host.prewarm("t/a");
    let p = h.started();
    eventually("three plugin threads", || h.host.hooks().threads().1 == 3);
    p.exit();
    eventually("idle again", || h.host.hooks().threads() == (false, 0));
}

#[test]
fn removing_a_plugin_that_never_ran_fires_reaped_once_from_a_prep_thread() {
    let h = harness("remove-never-ran");
    h.install(&["t/a", "t/b"]);
    h.install(&["t/a"]);
    h.events
        .wait_for(|e| *e == Event::Reaped("t/b".to_owned()))
        .unwrap();
    eventually("idle again", || h.host.hooks().threads() == (false, 0));
    let reaped = h
        .events
        .events()
        .into_iter()
        .filter(|e| *e == Event::Reaped("t/b".to_owned()))
        .count();
    assert_eq!(reaped, 1);
    assert_eq!(h.host.states().len(), 1);
}

#[test]
fn the_supervisor_never_runs_a_folder_check_or_a_discovery() {
    let h = harness_with(
        "blocking-threads",
        ScriptedNode::new(vec![NodeFound::NoNode]),
    );
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    p.exit();
    eventually("idle", || h.host.hooks().threads() == (false, 0));
    for call in h.host.hooks().blocking_calls() {
        assert!(call.ends_with("@flash-plugin-prep"), "{call}");
    }
    for thread in h.folders.threads.lock().unwrap().iter() {
        assert_eq!(thread, "flash-plugin-prep");
    }
}

#[test]
fn a_prep_blocked_forever_holds_up_only_its_plugin_and_is_detached_at_stop() {
    let h = harness("blocked-prep");
    h.install(&["t/a"]);
    h.folders.hold();
    h.host.prewarm("t/a");
    eventually("the prep is blocked", || {
        !h.folders.threads.lock().unwrap().is_empty()
    });
    let started = Instant::now();
    h.host.begin_stop();
    let stopper = {
        let clock = Arc::clone(&h.clock);
        std::thread::spawn(move || {
            for _ in 0..200 {
                clock.advance(Duration::from_millis(20));
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    h.host.finish_stop(Duration::from_secs(2));
    stopper.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    h.folders.release();
    assert!(
        h.spawn.next_within(Duration::from_millis(50)).is_none(),
        "nothing spawns after the stop"
    );
}

#[test]
fn after_begin_stop_nothing_spawns_and_no_event_follows() {
    let h = harness("stop");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    h.host.begin_stop();
    let shutdown = p.read_json().unwrap();
    assert_eq!(shutdown["method"], "shutdown");
    let before = h.events.events().len();
    h.host.want("t/a", 1, "x");
    h.host.prewarm("t/a");
    p.exit();
    h.host.finish_stop(Duration::from_secs(2));
    assert!(h.spawn.next_within(Duration::from_millis(30)).is_none());
    assert_eq!(h.events.events().len(), before);
    assert!(p.was_reaped());
}

#[test]
fn finish_stop_kills_a_plugin_that_ignores_shutdown_and_returns_by_its_deadline() {
    let h = harness("stop-ignored");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    h.host.begin_stop();
    let clock = Arc::clone(&h.clock);
    let mover = std::thread::spawn(move || {
        for _ in 0..400 {
            clock.advance(Duration::from_millis(10));
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    h.host.finish_stop(Duration::from_secs(2));
    mover.join().unwrap();
    assert!(p.kills.load(Ordering::Acquire) > 0);
    assert_eq!(h.crashes(), 0);
}

#[test]
fn a_missing_node_reprobes_at_most_once_per_interval_and_turns_ready() {
    let h = harness_with(
        "reprobe",
        ScriptedNode::new(vec![
            NodeFound::NoNode,
            NodeFound::Found(std::env::temp_dir()),
        ]),
    );
    let node_manifest: Manifest = serde_json::from_value(json!({
        "id": "t/n", "name": "N", "version": "1", "api": "1.0", "runtime": "node", "main": "main.ts"
    }))
    .unwrap();
    let mut entry = installed("t/n");
    entry.manifest = Arc::new(node_manifest.clone());
    *h.manifests.0.lock().unwrap() = Ok(node_manifest.clone());
    h.host.set_installed(vec![entry]);
    h.host.prewarm("t/n");
    eventually("no node", || h.state("t/n").0 == HostState::NoNode);
    let threads_before = h.host.hooks().threads();
    h.host.want("t/n", 1, "x");
    assert!(threads_before.1 <= 1);
    h.advance(h.limits.reprobe);
    h.host.want("t/n", 2, "y");
    eventually("ready after the reprobe", || {
        h.state("t/n").0 == HostState::Ready
    });
    let _ = node_manifest;
}

#[test]
fn stderr_lines_over_the_caps_are_dropped_and_counted() {
    let h = harness("stderr-caps");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    let long = vec![b'e'; h.limits.stderr_line_bytes + 10];
    p.write_stderr(&long);
    p.write_stderr(b"\nshort\n");
    eventually("one drop", || {
        h.host.counts().dropped_output.load(Ordering::Relaxed) == 1
    });
    let line = vec![b'f'; 1000];
    for _ in 0..80 {
        p.write_stderr(&line);
        p.write_stderr(b"\n");
    }
    eventually("the rate drops", || {
        h.host.counts().dropped_output.load(Ordering::Relaxed) > 1
    });
}

fn log_files(h: &Harness) -> Vec<String> {
    let dir = h.scratch.path().join("logs").join("plugins");
    let mut names: Vec<String> = std::fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        },
    );
    names.sort();
    names
}

#[test]
fn the_plugin_log_is_written_only_in_developer_mode_and_pruned_by_date() {
    let h = harness("plugin-log");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    p.write_stderr(b"off line\n");
    p.write_line(
        r#"{"jsonrpc":"2.0","method":"log","params":{"level":"warn","message":"off log"}}"#,
    );
    std::thread::sleep(Duration::from_millis(30));
    assert!(
        log_files(&h).is_empty(),
        "nothing under logs/plugins while the switch is off"
    );

    let dir = h.scratch.path().join("logs").join("plugins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t_old.2026-11-22.log"), "x").unwrap();
    std::fs::write(dir.join("t_old.2026-11-23.log"), "x").unwrap();
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    h.clock.set_date(UtcNow {
        year: 2026,
        month: 11,
        day: 29,
        millis: 3_723_004,
    });
    h.host.set_plugin_output(true);
    p.write_stderr(b"on line\r\n");
    p.write_line(
        r#"{"jsonrpc":"2.0","method":"log","params":{"level":"info","message":"on log"}}"#,
    );
    let file = dir.join("t_a.2026-11-29.log");
    eventually("both lines", || {
        std::fs::read_to_string(&file).is_ok_and(|t| t.lines().count() == 2)
    });
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("01:02:03.004 stderr on line\n"), "{text}");
    assert!(text.contains("01:02:03.004 info on log\n"), "{text}");
    assert_eq!(
        log_files(&h),
        ["notes.txt", "t_a.2026-11-29.log", "t_old.2026-11-23.log"]
    );

    h.host.set_plugin_output(false);
    p.write_stderr(b"off again\n");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn the_daily_cap_counts_a_file_already_near_it() {
    let h = harness("plugin-log-cap");
    h.install(&["t/a"]);
    let dir = h.scratch.path().join("logs").join("plugins");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t_a.2026-11-29.log");
    let near = usize::try_from(h.limits.log_bytes_per_day).unwrap() - 30;
    std::fs::write(&file, vec![b'x'; near]).unwrap();
    h.host.set_plugin_output(true);
    h.host.prewarm("t/a");
    let p = h.started();
    p.write_stderr(b"fits\n");
    p.write_stderr(b"this line would pass the daily cap\n");
    eventually("the first line", || {
        std::fs::metadata(&file).unwrap().len() > near as u64
    });
    std::thread::sleep(Duration::from_millis(30));
    let text = std::fs::read(&file).unwrap();
    assert!(text.ends_with(b"stderr fits\n"));
}

#[test]
fn a_reply_whose_query_was_replaced_during_its_decode_shows_nothing() {
    let h = harness("stale-decode");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "a");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    let gates = h.host.hooks();
    gates.gates().respond.close();
    p.write_line(&rows_reply(1, &["old"]));
    assert!(gates.gates().respond.arrived());
    h.host.want("t/a", 2, "rus");
    gates.gates().respond.open();
    assert_eq!(p.read_json().unwrap()["method"], "cancel");
    assert_eq!(query_of(&p.read_json().unwrap()), (2, "rus".to_owned()));
    p.write_line(&rows_reply(2, &["new"]));
    let event = h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    let Event::Rows(_, rows) = event else {
        unreachable!()
    };
    assert_eq!((rows.query_no, rows.rows.rows[0].id.as_str()), (2, "new"));
    assert_eq!(h.events.rows().len(), 1);
}

#[test]
fn a_want_while_the_process_stops_starts_a_new_one_for_it() {
    let h = harness("want-while-stopping");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    let p = h.started();
    query_of(&p.read_json().unwrap());
    p.write_line(&rows_reply(1, &["r"]));
    h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    h.advance(h.limits.idle);
    assert_eq!(p.read_json().unwrap()["method"], "shutdown");
    h.host.want("t/a", 2, "y");
    h.host.run("t/a", "r", "go", None);
    p.exit();
    let p2 = h.started();
    let mut lines = [p2.read_json().unwrap(), p2.read_json().unwrap()];
    lines.sort_by_key(|l| l["method"].as_str().map(str::to_owned));
    assert_eq!(lines[0]["method"], "action");
    assert_eq!(query_of(&lines[1]), (2, "y".to_owned()));
}

#[test]
fn the_same_text_after_an_empty_snapshot_is_asked_again_after_the_interval() {
    let h = harness("unsent-forever");
    h.install(&["t/a"]);
    h.host.want("t/a", 1, "x");
    for _ in 0..2 {
        let p = h.spawn.next().unwrap();
        p.read_json().unwrap();
        p.exit();
        let crashes = h.crashes();
        eventually("the crash", || {
            h.crashes() == crashes + 1 || h.crashes() >= 2
        });
        h.advance(h.limits.backoff_second);
    }
    let event = h.events.wait_for(|e| matches!(e, Event::Rows(..))).unwrap();
    let Event::Rows(_, rows) = event else {
        unreachable!()
    };
    assert_eq!(rows.rows.rows.len(), 0);
    h.advance(h.limits.same_text);
    h.host.want("t/a", 3, "x");
    let p = h.started();
    assert_eq!(query_of(&p.read_json().unwrap()), (3, "x".to_owned()));
}

#[test]
fn a_waiting_run_is_dropped_when_the_plugin_stops_being_runnable() {
    let h = harness("run-dropped");
    *h.folders.verdict.lock().unwrap() = FolderVerdict::Changed;
    h.install(&["t/a"]);
    h.host.run("t/a", "r", "old", None);
    eventually("changed", || h.state("t/a").0 == HostState::Changed);
    *h.folders.verdict.lock().unwrap() = FolderVerdict::Matches;
    let mut repinned = installed("t/a");
    repinned.pin = "blake3:y".to_owned();
    h.host.set_installed(vec![repinned]);
    h.host.prewarm("t/a");
    let p = h.started();
    assert_eq!(
        p.read_line_within(Duration::from_millis(50)),
        None,
        "the old run never reaches it"
    );

    let h = harness("run-dropped-crashed");
    h.install(&["t/a"]);
    h.host.run("t/a", "r", "old", None);
    for round in 1..=3 {
        let p = h.spawn.next().unwrap();
        p.read_json().unwrap();
        p.exit();
        eventually("the crash", || h.crashes() == round);
        h.advance(h.limits.backoff_second);
        h.host.prewarm("t/a");
    }
    eventually("crashed", || h.state("t/a").0 == HostState::Crashed);
    h.host.set_enabled("t/a", true);
    h.host.prewarm("t/a");
    let p = h.started();
    assert_eq!(p.read_line_within(Duration::from_millis(50)), None);
}

#[test]
fn log_lines_past_the_byte_rate_are_dropped_and_counted() {
    let h = harness("log-rate");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    let message = "l".repeat(4000);
    for _ in 0..20 {
        p.write_line(&json!({"jsonrpc": "2.0", "method": "log", "params": {"level": "info", "message": message}}).to_string());
    }
    eventually("the rate drops", || {
        h.host.counts().dropped_output.load(Ordering::Relaxed) >= 3
    });
}

#[test]
fn a_failed_supervisor_spawn_leaves_the_slot_and_the_next_want_starts_it() {
    let h = harness("supervisor-spawn-fails");
    h.install(&["t/a"]);
    h.host
        .hooks()
        .gates()
        .fail_threads
        .store(1, Ordering::Release);
    h.host.want("t/a", 1, "x");
    assert_eq!(h.host.hooks().threads(), (false, 0));
    assert!(h.spawn.next_within(Duration::from_millis(30)).is_none());
    h.host.want("t/a", 2, "y");
    let p = h.started();
    assert_eq!(query_of(&p.read_json().unwrap()), (2, "y".to_owned()));
}

#[test]
fn a_want_racing_an_exiting_supervisor_ends_with_exactly_one() {
    let h = harness("supervisor-exit-race");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    let gates = h.host.hooks();
    gates.gates().supervisor_exit.close();
    p.exit();
    assert!(gates.gates().supervisor_exit.arrived());
    h.host.want("t/a", 1, "x");
    // The exit was a crash: the respawn waits for its backoff.
    h.advance(h.limits.backoff_first);
    let p2 = h.started();
    gates.gates().supervisor_exit.open();
    assert_eq!(query_of(&p2.read_json().unwrap()), (1, "x".to_owned()));
    assert_eq!(gates.gates().active_supervisors.load(Ordering::Acquire), 1);
    assert!(h.host.hooks().threads().0);
}

#[test]
fn a_prep_inside_spawn_while_the_stop_begins_kills_and_reaps_its_child() {
    let h = harness("spawn-during-stop");
    h.install(&["t/a"]);
    h.spawn.hold.close();
    h.host.prewarm("t/a");
    assert!(h.spawn.hold.arrived());
    h.host.begin_stop();
    let before = h.events.events().len();
    h.spawn.hold.open();
    let p = h.spawn.next().unwrap();
    eventually("the kill", || p.kills.load(Ordering::Acquire) > 0);
    eventually("the reap", || p.was_reaped());
    assert_eq!(
        p.read_line_within(Duration::from_millis(30)),
        None,
        "no start goes out"
    );
    assert_eq!(h.events.events().len(), before);
}

#[test]
fn a_stop_during_the_start_reply_is_kept() {
    let h = harness("stop-during-start-reply");
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.spawn.next().unwrap();
    p.read_json().unwrap();
    let gates = h.host.hooks();
    gates.gates().respond.close();
    p.write_line(r#"{"jsonrpc":"2.0","id":"start","result":{}}"#);
    assert!(gates.gates().respond.arrived());
    h.host.set_enabled("t/a", false);
    gates.gates().respond.open();
    assert_eq!(p.read_json().unwrap()["method"], "shutdown");
    h.advance_until(h.limits.shutdown, || p.kills.load(Ordering::Acquire) > 0);
}

#[test]
fn a_prep_result_never_overwrites_a_disable_made_while_it_ran() {
    let h = harness("prep-snapshot");
    *h.folders.verdict.lock().unwrap() = FolderVerdict::Changed;
    h.install(&["t/a"]);
    h.folders.hold();
    h.host.prewarm("t/a");
    eventually("the prep is in the check", || {
        !h.folders.threads.lock().unwrap().is_empty()
    });
    h.host.set_enabled("t/a", false);
    h.folders.release();
    eventually("the prep ended", || h.host.hooks().threads().1 == 0);
    assert_eq!(h.state("t/a").0, HostState::Off);
}

#[test]
fn duplicate_in_flight_cap_id_crashes_and_stops_capabilities() {
    use std::sync::atomic::AtomicUsize;

    use flash_plugin_host::capability::CapabilityServer;
    use flash_plugin_protocol::capability::{CapId, CapMethod, CapResponse, ChannelKind};

    struct HoldCaps {
        stopped: AtomicUsize,
    }

    impl CapabilityServer for HoldCaps {
        fn handle(
            &self,
            _plugin_id: &str,
            _channel: ChannelKind,
            _id: CapId,
            _method: CapMethod,
            _params_json: Option<String>,
            _reply: Box<dyn FnOnce(CapResponse) + Send>,
        ) {
            // Deliberately hold reply so the CapId remains in flight.
        }

        fn stop_plugin(&self, _plugin_id: &str) {
            self.stopped.fetch_add(1, Ordering::AcqRel);
        }
    }

    let h = harness("dup-cap-id");
    let caps = Arc::new(HoldCaps {
        stopped: AtomicUsize::new(0),
    });
    h.host.set_capabilities(Arc::clone(&caps) as _);
    h.install(&["t/a"]);
    h.host.prewarm("t/a");
    let p = h.started();
    p.write_line(r#"{"jsonrpc":"2.0","id":"c1","method":"storage.get","params":{"key":"a"}}"#);
    p.write_line(r#"{"jsonrpc":"2.0","id":"c1","method":"storage.get","params":{"key":"b"}}"#);
    eventually(
        "duplicate CapId crashed the process and stopped caps",
        || {
            h.host.counts().crashes.load(Ordering::Relaxed) >= 1
                && caps.stopped.load(Ordering::Acquire) >= 1
        },
    );
}
