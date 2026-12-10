//! End-to-end Core tests for Pack-16 Batch 2b (`PACK16_C`):
//! Local Docker Control (`Scope::Docker`) and Paste Stack (`Scope::PasteStack`).

use std::fs;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use flash_plugin_host::RunOutcome;

use crate::abi::{Pick, PluginId, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugins::clipboard::{ClipItem, ClipKind};
use crate::plugins::docker::parse::{ContainerState, is_valid_container_id, parse_ps_json};
use crate::plugins::paste_stack::PasteStackOrder;
use crate::program_runs::CannedDockerRunner;
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

const SAMPLE_DOCKER_NDJSON: &str = concat!(
    r#"{"ID":"a1b2c3d4e5f60123456789abcdef0123","Names":"/postgres-dev","Image":"postgres:16-alpine","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:5432->5432/tcp"}"#,
    "\n",
    r#"{"ID":"f0e1d2c3b4a59876543210fedcba9876","Names":"redis-cache","Image":"redis:7","State":"exited","Status":"Exited (0) 10 minutes ago","Ports":""}"#,
    "\n",
    r#"{"ID":"11223344556677889900aabbccddeeff","Names":"api-gateway","Image":"nginx:latest","State":"running","Status":"Up 15 minutes","Ports":"0.0.0.0:8080->80/tcp"}"#,
    "\n",
);

fn pack16_c_core(name: &str, enabled: bool) -> (Core, Receiver<Event>) {
    let dir = temp_dir_in("flash-core-pack16c", name);
    fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack16_c: enabled,
        terminals: true,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Event::Results(raw) = ev {
            let block = read_block(&raw);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
    panic!("timed out waiting for search results in {scope:?} for {text:?}");
}

#[test]
fn pack16_c_disabled_refuses_scopes_commands_and_clip_action() {
    let (core, rx) = pack16_c_core("disabled", false);
    for scope in [Scope::Docker, Scope::PasteStack] {
        let err = core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    }

    let (_, _, docker_hits) = search_rows(&core, &rx, Scope::Root, "Docker Containers");
    assert!(
        !docker_hits
            .iter()
            .any(|r| r.icon_key == "dev.docker" || r.icon_key == "clipboard.paste_stack")
    );

    core.clipboard_changed(&ClipItem {
        kind: ClipKind::Text,
        text: "hello disabled",
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "",
    })
    .unwrap();
    let (q, b, rows) = search_rows(&core, &rx, Scope::Clipboard, "");
    assert_eq!(rows.len(), 1);
    let actions = core.row_actions(q, b, 0).unwrap();
    assert!(!actions.iter().any(|a| a.title == "Add to Paste Stack"));
    let err = core.activate(q, b, 0, Pick::Action4).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn docker_json_parser_handles_ndjson_array_and_validation() {
    let containers = parse_ps_json(SAMPLE_DOCKER_NDJSON.as_bytes()).unwrap();
    assert_eq!(containers.len(), 3);
    // Running containers come first alphabetically, then non-running.
    assert_eq!(containers[0].name, "api-gateway");
    assert_eq!(containers[0].state, ContainerState::Running);
    assert_eq!(containers[0].short_id, "112233445566");
    assert_eq!(containers[1].name, "postgres-dev");
    assert_eq!(containers[1].state, ContainerState::Running);
    assert_eq!(containers[2].name, "redis-cache");
    assert_eq!(containers[2].state, ContainerState::Stopped);

    // JSON array format fallback.
    let arr = br#"[{"ID":"abcdef012345","Names":"/worker","Image":"alpine","State":"paused","Status":"Up 5m (Paused)","Ports":""}]"#;
    let parsed_arr = parse_ps_json(arr).unwrap();
    assert_eq!(parsed_arr.len(), 1);
    assert_eq!(parsed_arr[0].name, "worker");
    assert_eq!(parsed_arr[0].state, ContainerState::Paused);

    assert!(is_valid_container_id("a1b2c3d4e5f6"));
    assert!(!is_valid_container_id(""));
    assert!(!is_valid_container_id("a1b2; rm -rf /"));
    assert!(!is_valid_container_id("--all"));
}

#[test]
fn docker_scope_lists_filters_and_executes_lifecycle_via_canned_runner() {
    let (core, rx) = pack16_c_core("docker-lifecycle", true);
    let fake = Arc::new(CannedDockerRunner::new(
        SAMPLE_DOCKER_NDJSON.as_bytes().to_vec(),
        b"2026-01-01 INFO ready\n2026-01-01 INFO listening\n".to_vec(),
        0,
    ));
    core.set_docker_fake(Arc::clone(&fake));

    // Root command resolves to ShowList("docker").
    let (rq, rb, root_rows) = search_rows(&core, &rx, Scope::Root, "Docker Containers");
    let idx = root_rows
        .iter()
        .position(|r| r.icon_key == "dev.docker")
        .expect("Docker Containers command should appear");
    let open = core
        .activate(rq, rb, u32::try_from(idx).unwrap(), Pick::Primary)
        .unwrap();
    assert_eq!(open, Action::ShowList("docker".to_owned()));

    // Scope lists all 3 containers, running first.
    let (q, b, rows) = search_rows(&core, &rx, Scope::Docker, "");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].plugin, PluginId::DOCKER);
    assert_eq!(rows[0].title, "api-gateway");
    assert_eq!(rows[0].accessory, "Running");
    assert_eq!(rows[1].title, "postgres-dev");
    assert_eq!(rows[2].title, "redis-cache");
    assert_eq!(rows[2].accessory, "Stopped");

    // Running container row actions.
    let run_actions = core.row_actions(q, b, 0).unwrap();
    let run_titles: Vec<&str> = run_actions.iter().map(|a| a.title.as_ref()).collect();
    assert_eq!(
        run_titles,
        vec![
            "Open Shell in Terminal",
            "Stop Container",
            "Restart Container",
            "Copy Logs (Last 200 Lines)",
            "Copy Container ID",
            "Refresh Containers",
        ]
    );

    // Primary on running container opens shell (OpenTerminal or CopyText fallback).
    let shell_act = core.activate(q, b, 0, Pick::Primary).unwrap();
    match shell_act {
        Action::OpenTerminal(payload) | Action::CopyText(payload) => {
            assert!(
                payload.contains("docker exec -it 112233445566 /bin/sh"),
                "unexpected shell payload: {payload}"
            );
        }
        other => panic!("expected OpenTerminal or CopyText, got {other:?}"),
    }

    // Action4 copies logs; Action5 copies short container ID.
    let logs_act = core.activate(q, b, 0, Pick::Action4).unwrap();
    assert_eq!(
        logs_act,
        Action::CopyText("2026-01-01 INFO ready\n2026-01-01 INFO listening\n".to_owned())
    );
    let id_act = core.activate(q, b, 0, Pick::Action5).unwrap();
    assert_eq!(id_act, Action::CopyText("112233445566".to_owned()));

    // Alternate on running container stops it.
    let stop_act = core.activate(q, b, 0, Pick::Alternate).unwrap();
    assert_eq!(
        stop_act,
        Action::ShowMessage("Stopped api-gateway".to_owned())
    );

    // Filter by image/name finds redis-cache (stopped) and starts it on Primary.
    let (fq, fb, frows) = search_rows(&core, &rx, Scope::Docker, "redis");
    assert_eq!(frows.len(), 1);
    assert_eq!(frows[0].title, "redis-cache");
    let start_act = core.activate(fq, fb, 0, Pick::Primary).unwrap();
    assert_eq!(
        start_act,
        Action::ShowMessage("Started redis-cache".to_owned())
    );

    // Restart on stopped container (Alternate) calls docker.restart.
    let (fq2, fb2, _) = search_rows(&core, &rx, Scope::Docker, "redis");
    let restart_act = core.activate(fq2, fb2, 0, Pick::Alternate).unwrap();
    assert_eq!(
        restart_act,
        Action::ShowMessage("Restarted redis-cache".to_owned())
    );

    // Leaving scope evicts cache so re-entering calls docker.ps again.
    let ps_before = fake
        .recorded_calls()
        .iter()
        .filter(|(p, _)| p == "docker.ps")
        .count();
    core.scope_left(Scope::Docker).unwrap();
    let _ = search_rows(&core, &rx, Scope::Docker, "");
    let ps_after = fake
        .recorded_calls()
        .iter()
        .filter(|(p, _)| p == "docker.ps")
        .count();
    assert_eq!(ps_after, ps_before + 1);
}

#[test]
fn docker_scope_handles_unavailable_daemon_gracefully() {
    let (core, rx) = pack16_c_core("docker-unavailable", true);
    let fake = Arc::new(CannedDockerRunner::unavailable(
        RunOutcome::NotStarted,
        Vec::new(),
    ));
    core.set_docker_fake(fake);

    let (q, b, rows) = search_rows(&core, &rx, Scope::Docker, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Docker unavailable");
    assert_eq!(rows[0].accessory, "Refresh");
    let refresh = core.activate(q, b, 0, Pick::Primary).unwrap();
    assert_eq!(
        refresh,
        Action::ShowMessage("Refreshed Docker containers".to_owned())
    );
}

#[test]
fn paste_stack_queues_from_clipboard_and_pops_fifo_and_lifo() {
    let (core, rx) = pack16_c_core("paste-stack", true);

    for text in ["alpha-first", "beta-second", "gamma-third"] {
        core.clipboard_changed(&ClipItem {
            kind: ClipKind::Text,
            text,
            html: &[],
            rtf: &[],
            png: &[],
            paths: &[],
            source_app: "",
        })
        .unwrap();
    }

    // Queue all three clips from oldest to newest via Clipboard Pick::Action4.
    let (cq, cb, crows) = search_rows(&core, &rx, Scope::Clipboard, "");
    assert_eq!(crows.len(), 3);
    // Clipboard orders newest first: [gamma-third, beta-second, alpha-first].
    for (expected_len, row_idx) in [(1usize, 2u32), (2, 1), (3, 0)] {
        let actions = core.row_actions(cq, cb, row_idx).unwrap();
        assert!(
            actions
                .iter()
                .any(|a| a.title == "Add to Paste Stack" && a.pick == Pick::Action4)
        );
        let msg = core.activate(cq, cb, row_idx, Pick::Action4).unwrap();
        assert_eq!(
            msg,
            Action::ShowMessage(format!("Added to paste stack ({expected_len} queued)"))
        );
    }

    // Verify FIFO order inside Scope::PasteStack.
    let (_, _, srows) = search_rows(&core, &rx, Scope::PasteStack, "");
    assert_eq!(srows.len(), 6); // 3 controls + 3 items
    assert_eq!(srows[0].title, "Paste Next from Stack");
    assert_eq!(srows[0].accessory, "3 queued");
    assert_eq!(srows[3].title, "alpha-first");
    assert_eq!(srows[3].accessory, "Next");
    assert_eq!(srows[4].title, "beta-second");
    assert_eq!(srows[5].title, "gamma-third");

    // Root command `Paste Next from Stack` pops oldest (alpha-first) in FIFO mode.
    let (rq, rb, root_rows) = search_rows(&core, &rx, Scope::Root, "Paste Next from Stack");
    let next_idx = root_rows
        .iter()
        .position(|r| r.icon_key == "clipboard.paste_stack_next")
        .expect("Paste Next from Stack command should exist");
    let popped1 = core
        .activate(rq, rb, u32::try_from(next_idx).unwrap(), Pick::Primary)
        .unwrap();
    assert_eq!(popped1, Action::PasteText("alpha-first".to_owned()));

    // Toggle to LIFO inside Scope::PasteStack.
    let (toggle_query, toggle_block, _) = search_rows(&core, &rx, Scope::PasteStack, "");
    let toggle = core
        .activate(toggle_query, toggle_block, 1, Pick::Primary)
        .unwrap();
    assert_eq!(
        toggle,
        Action::ShowMessage("Paste stack order: LIFO (Newest First)".to_owned())
    );
    assert_eq!(
        core.paste_stack_state().unwrap().snapshot().0,
        PasteStackOrder::Lifo
    );

    // LIFO lists gamma-third first; Alternate copies without popping; Primary pops gamma-third.
    let (sq2, sb2, srows2) = search_rows(&core, &rx, Scope::PasteStack, "");
    assert_eq!(srows2.len(), 5); // 3 controls + 2 items
    assert_eq!(srows2[3].title, "gamma-third");
    assert_eq!(srows2[3].accessory, "Next");

    let copied = core.activate(sq2, sb2, 3, Pick::Alternate).unwrap();
    assert_eq!(copied, Action::CopyText("gamma-third".to_owned()));
    assert_eq!(core.paste_stack_state().unwrap().len(), 2);

    let popped2 = core.activate(sq2, sb2, 0, Pick::Primary).unwrap();
    assert_eq!(popped2, Action::PasteText("gamma-third".to_owned()));
    assert_eq!(core.paste_stack_state().unwrap().len(), 1);

    // Clear removes the remaining item; next pop returns empty toast.
    let (sq3, sb3, _) = search_rows(&core, &rx, Scope::PasteStack, "");
    let cleared = core.activate(sq3, sb3, 2, Pick::Primary).unwrap();
    assert_eq!(
        cleared,
        Action::ShowMessage("Cleared 1 items from paste stack".to_owned())
    );
    assert!(core.paste_stack_state().unwrap().is_empty());

    let (rq2, rb2, root_rows2) = search_rows(&core, &rx, Scope::Root, "Paste Next from Stack");
    let next_idx2 = root_rows2
        .iter()
        .position(|r| r.icon_key == "clipboard.paste_stack_next")
        .unwrap();
    let empty_pop = core
        .activate(rq2, rb2, u32::try_from(next_idx2).unwrap(), Pick::Primary)
        .unwrap();
    assert_eq!(
        empty_pop,
        Action::ShowMessage("Paste stack is empty".to_owned())
    );
}
