//! Settings delivery (`settings_changed` vs restart), the secrets-wait gate, and a real-Node
//! smoke test of the `settings-echo` fixture.
#![expect(
    clippy::unwrap_used,
    reason = "the test fails loudly when the host does not honour the settings or secrets contract"
)]

mod common;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flash_plugin_host::fake::{
    Event, ExtraEvent, FakeClock, FakeSpawn, FixedFolders, FixedManifests, Recorder, ScriptedNode,
};
use flash_plugin_host::{Deps, FolderVerdict, HostConfig, Installed, ProcessHost, ThreadHost};
use flash_plugin_protocol::Limits;
use flash_plugin_protocol::manifest::Manifest;
use flash_testkit::Scratch;
use serde_json::{Map, Value, json};

fn manifest_with_settings(id: &str, with_secret: bool) -> Manifest {
    let mut settings = vec![json!({
        "key": "prefix",
        "type": "text",
        "title": "Prefix",
        "default": "hi"
    })];
    if with_secret {
        settings.push(json!({
            "key": "api_key",
            "type": "secret",
            "title": "API Key"
        }));
    }
    serde_json::from_value(json!({
        "id": id,
        "name": "Settings Test",
        "version": "1",
        "api": "1.0",
        "exec": {"macos": "bin/p", "windows": "bin/p.exe"},
        "settings": settings,
    }))
    .unwrap()
}

fn installed_from(m: Manifest, values: Map<String, Value>) -> Installed {
    let id = m.id.clone();
    Installed {
        id: id.clone(),
        folder: std::env::temp_dir().join(id.replace('/', "_")),
        pin: "blake3:x".to_owned(),
        manifest: Arc::new(m),
        enabled: true,
        kind: flash_plugin_host::InstalledKind::Local,
        settings: Arc::new(values),
        is_dev: false,
        menu_bar_on: false,
    }
}

struct FakeHarness {
    host: ThreadHost,
    spawn: Arc<FakeSpawn>,
    events: Arc<Recorder>,
    _scratch: Scratch,
}

fn fake_harness(name: &str, secrets_enabled: bool) -> FakeHarness {
    let scratch = Scratch::new("plugin-host-settings", name);
    let clock = Arc::new(FakeClock::default());
    let spawn = Arc::new(FakeSpawn::default());
    let events = Arc::new(Recorder::default());
    let folders = Arc::new(FixedFolders::new(FolderVerdict::Matches));
    let mut limits = Limits::tenth();
    limits.secrets_wait = Duration::from_millis(200);
    let manifests = Arc::new(FixedManifests(std::sync::Mutex::new(Ok(
        manifest_with_settings("t/s", true),
    ))));
    let host = ThreadHost::new(
        HostConfig {
            data_root: scratch.path().to_owned(),
            flash_version: "test".to_owned(),
            limits,
            box_helper: None,
            secrets_enabled,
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
            node: Arc::new(ScriptedNode::at(std::env::temp_dir())),
        },
        Arc::clone(&events) as _,
    );
    FakeHarness {
        host,
        spawn,
        events,
        _scratch: scratch,
    }
}

#[test]
fn settings_changed_notifies_in_place_when_plugin_handles_it() {
    let h = fake_harness("live-notify", false);
    let m = manifest_with_settings("t/live", false);
    let mut initial = Map::new();
    initial.insert("prefix".to_owned(), json!("one"));
    h.host.set_installed(vec![installed_from(m, initial)]);

    h.host.prewarm("t/live");
    let proc = h.spawn.next().unwrap();
    let start = proc.read_json().unwrap();
    assert_eq!(start["method"], "start");
    assert_eq!(start["params"]["settings"]["prefix"], "one");
    proc.write_line(
        &json!({
            "jsonrpc": "2.0",
            "id": start["id"],
            "result": {"handlesSettingsChanged": true}
        })
        .to_string(),
    );
    // Issuing a query and observing it on stdin proves the host has transitioned to `Phase::Ready`.
    h.host.want("t/live", 1, "ping");
    let query = proc.read_json().unwrap();
    assert_eq!(query["method"], "query");

    let mut updated = Map::new();
    updated.insert("prefix".to_owned(), json!("two"));
    h.host.settings_changed("t/live", Arc::new(updated), vec![]);

    let note = proc.read_json().unwrap();
    assert_eq!(note["method"], "settingsChanged");
    assert_eq!(note["params"]["settings"]["prefix"], "two");
    assert_eq!(h.spawn.count.load(Ordering::Acquire), 1);
    drop(h);
}

#[test]
fn settings_changed_restarts_when_plugin_does_not_handle_it() {
    let h = fake_harness("restart-notify", false);
    let m = manifest_with_settings("t/restart", false);
    let mut initial = Map::new();
    initial.insert("prefix".to_owned(), json!("one"));
    h.host.set_installed(vec![installed_from(m, initial)]);

    h.host.prewarm("t/restart");
    let first = h.spawn.next().unwrap();
    let start = first.read_json().unwrap();
    first.write_line(
        &json!({
            "jsonrpc": "2.0",
            "id": start["id"],
            "result": {}
        })
        .to_string(),
    );

    let mut updated = Map::new();
    updated.insert("prefix".to_owned(), json!("two"));
    h.host
        .settings_changed("t/restart", Arc::new(updated), vec![]);

    let stop = first.read_json().unwrap();
    assert_eq!(stop["method"], "shutdown");
    first.exit();

    h.host.prewarm("t/restart");
    let second = h.spawn.next().unwrap();
    let start2 = second.read_json().unwrap();
    assert_eq!(start2["params"]["settings"]["prefix"], "two");
    drop(h);
}

#[test]
fn secrets_wanted_delivers_secrets_in_time_and_times_out_cleanly() {
    let h = fake_harness("secrets-gate", true);
    let m1 = manifest_with_settings("t/sec1", true);
    let m2 = manifest_with_settings("t/sec2", true);
    let mut base = Map::new();
    base.insert("prefix".to_owned(), json!("hi"));
    h.host.set_installed(vec![
        installed_from(m1, base.clone()),
        installed_from(m2, base),
    ]);

    // First plugin receives its secret before the deadline.
    h.host.prewarm("t/sec1");
    h.events
        .wait_for_extra(|e| matches!(e, ExtraEvent::SecretsWanted(id) if id == "t/sec1"))
        .unwrap();
    let mut merged = Map::new();
    merged.insert("prefix".to_owned(), json!("hi"));
    merged.insert("api_key".to_owned(), json!("tok-1234567890"));
    h.host.secrets_provided(
        "t/sec1",
        Arc::new(merged),
        vec!["tok-1234567890".to_owned()],
        false,
    );

    let p1 = h.spawn.next().unwrap();
    let start1 = p1.read_json().unwrap();
    assert_eq!(start1["params"]["settings"]["api_key"], "tok-1234567890");
    assert_eq!(start1["params"]["settings"]["prefix"], "hi");

    // Second plugin never gets an answer -> times out after secrets_wait without spawning.
    h.host.prewarm("t/sec2");
    h.events
        .wait_for_extra(|e| matches!(e, ExtraEvent::SecretsWanted(id) if id == "t/sec2"))
        .unwrap();
    assert!(h.spawn.next_within(Duration::from_millis(400)).is_none());
    drop(h);
}

#[test]
fn proc_settings_echo_receives_start_and_live_settings_changed() {
    let node = common::node();
    let r = common::real("settings-echo", Limits::tenth(), node);
    let ids = r.install(&[common::fixture("settings-echo")]);
    let id = &ids[0];

    let mut initial = Map::new();
    initial.insert("greeting".to_owned(), json!("alpha"));
    initial.insert("mode".to_owned(), json!("short"));
    r.host.settings_changed(id, Arc::new(initial), vec![]);

    r.host.want(id, 1, "hello");
    let first = r
        .events
        .wait_for(|e| matches!(e, Event::Rows(pid, rows) if pid == id && rows.query_no == 1))
        .unwrap();
    let Event::Rows(_, rows1) = first else {
        unreachable!()
    };
    assert_eq!(rows1.rows.rows[0].title, "greeting: alpha, mode: short");

    let mut updated = Map::new();
    updated.insert("greeting".to_owned(), json!("beta"));
    updated.insert("mode".to_owned(), json!("long"));
    r.host.settings_changed(id, Arc::new(updated), vec![]);

    r.host.want(id, 2, "world");
    let second = r
        .events
        .wait_for(|e| matches!(e, Event::Rows(pid, rows) if pid == id && rows.query_no == 2))
        .unwrap();
    let Event::Rows(_, rows2) = second else {
        unreachable!()
    };
    assert_eq!(rows2.rows.rows[0].title, "greeting: beta, mode: long");
    r.stop();
}
