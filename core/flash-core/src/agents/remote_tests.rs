//! End-to-end 2-node live loopback integration tests for Flash Sparks Phase 2 remote environments:
//! - `flash-link://` one-paste pairing & Vaudenay interactive visual SAS pairing
//! - Remote capabilities & `remote_exposed` project discovery (zero host filesystem path leaks)
//! - Cross-machine `thread_delegate` with automatic `git_remote_norm` project matching & Host policy ceiling
//! - Host RPC allowlist rejecting forbidden remote ops (`project_add`, `automation_save`)
//! - Remote approval forwarding, padded E2EE secret delivery to Host `SecretGate`, durable SSE outbox delivery
//! - Cross-machine `thread_handoff` & instant `env_unlink` revocation

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use flash_agents::SecretResolution;
use flash_plugin_host::program::RunStop;
use serde_json::{Value, json};

use crate::core::{Core, CoreConfig};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::temp_dir;

fn init_temp_git_repo(dir: &Path, remote_url: &str) {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "Flash Remote Test")
            .env("GIT_AUTHOR_EMAIL", "remote@flash.local")
            .env("GIT_COMMITTER_NAME", "Flash Remote Test")
            .env("GIT_COMMITTER_EMAIL", "remote@flash.local")
            .status()
            .expect("spawn git");
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-b", "main"]);
    std::fs::write(dir.join("README.md"), "# Flash Remote Test\n").expect("write readme");
    run(&["add", "-A"]);
    run(&["commit", "-m", "initial commit"]);
    run(&["remote", "add", "origin", remote_url]);
}

fn core_with_agents(data_dir: &Path) -> (Core, std::sync::mpsc::Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let cfg = CoreConfig {
        data_dir: data_dir.to_path_buf(),
        events: Some(sink),
        agents: true,
        ..CoreConfig::default()
    };
    let core = Core::new(cfg).expect("Core::new");
    (core, rx)
}

fn cmd(core: &Core, payload: &Value) -> Value {
    let raw = core
        .agents_command_json(&payload.to_string())
        .expect("agents_command_json");
    serde_json::from_str(&raw).expect("parse agents reply")
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(25));
    }
    pred()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end 2-node flash-link pairing, discovery, allowlist, handoff, and unlink test"
)]
fn two_node_flash_link_pairing_discovery_handoff_and_revocation() {
    let tmp = temp_dir("sparks-remote-link");
    let data_a = tmp.join("node_a");
    let data_b = tmp.join("node_b");
    let repo_a = tmp.join("repo_a");
    let repo_b_exposed = tmp.join("repo_b_exposed");
    let repo_b_hidden = tmp.join("repo_b_hidden");
    for d in [&repo_a, &repo_b_exposed, &repo_b_hidden] {
        std::fs::create_dir_all(d).unwrap();
    }
    init_temp_git_repo(&repo_a, "git@github.com:acme/flash-demo.git");
    init_temp_git_repo(&repo_b_exposed, "https://github.com/acme/flash-demo.git");
    init_temp_git_repo(&repo_b_hidden, "https://github.com/acme/private-secret.git");

    let (node_a, _rx_a) = core_with_agents(&data_a);
    let (node_b, _rx_b) = core_with_agents(&data_b);

    // Zero-idle guarantee before daemon start / pairing.
    let status_b_idle = cmd(&node_b, &json!({ "op": "env_host_status" }));
    assert_eq!(status_b_idle["running"], json!(false));

    // Register local projects on both nodes.
    let proj_a = cmd(
        &node_a,
        &json!({ "op": "project_add", "root_path": repo_a.to_string_lossy(), "name": "Demo Mac" }),
    );
    let proj_a_id = proj_a["project"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        proj_a["project"]["git_remote_norm"],
        json!("github.com/acme/flash-demo")
    );

    let proj_b_exp = cmd(
        &node_b,
        &json!({
            "op": "project_add",
            "root_path": repo_b_exposed.to_string_lossy(),
            "name": "Demo Win",
            "remote_exposed": true
        }),
    );
    let proj_b_exp_id = proj_b_exp["project"]["id"].as_str().unwrap().to_owned();
    let _proj_b_hid = cmd(
        &node_b,
        &json!({
            "op": "project_add",
            "root_path": repo_b_hidden.to_string_lossy(),
            "name": "Hidden Win",
            "remote_exposed": false
        }),
    );

    // Start Host daemon on Node B on an ephemeral loopback port.
    let started_b = cmd(&node_b, &json!({ "op": "env_host_start", "port": 0 }));
    assert_eq!(started_b["running"], json!(true));
    let url_b = started_b["loopback_url"].as_str().unwrap().to_owned();

    // Mint a one-paste flash-link:// on Node B and link from Node A.
    let link_resp = cmd(
        &node_b,
        &json!({ "op": "env_pair_flash_link", "endpoint_url": url_b }),
    );
    let flash_link = link_resp["flash_link"].as_str().unwrap().to_owned();
    assert!(flash_link.starts_with("flash-link://"));

    let paired = cmd(
        &node_a,
        &json!({
            "op": "env_pair_link",
            "flash_link": flash_link,
            "label": "Win Box"
        }),
    );
    let env_id = paired["environment"]["id"].as_str().unwrap().to_owned();
    assert_eq!(paired["environment"]["label"], json!("Win Box"));

    // Ping & capabilities discovery.
    let ping = cmd(
        &node_a,
        &json!({ "op": "env_ping", "environment_id": env_id }),
    );
    assert_eq!(ping["ok"], json!(true));

    let caps = cmd(
        &node_a,
        &json!({ "op": "env_capabilities", "environment_id": env_id }),
    );
    assert!(caps["drivers"].as_array().is_some_and(|d| !d.is_empty()));
    assert_eq!(caps["remote_policy_ceiling"], json!("workspace_auto"));

    // Remote project discovery must hide `remote_exposed: false` and never leak `root_path`.
    let rprojs = cmd(
        &node_a,
        &json!({ "op": "env_projects_list", "environment_id": env_id }),
    );
    let list = rprojs["projects"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], json!(proj_b_exp_id));
    assert!(list[0].get("root_path").is_none());

    // Host RPC allowlist must reject forbidden operations from paired peers.
    let forbidden = node_a.agents.remote_call_json(
        &env_id,
        &json!({ "op": "project_add", "root_path": "/tmp" }),
    );
    assert!(forbidden.is_err(), "remote peer must not call project_add");

    let forbidden_auto = node_a
        .agents
        .remote_call_json(&env_id, &json!({ "op": "automation_save" }));
    assert!(
        forbidden_auto.is_err(),
        "remote peer must not call automation_save"
    );

    // Cross-machine thread handoff (auto-matches project via `git_remote_norm`, archives source).
    let src_thr = cmd(
        &node_a,
        &json!({ "op": "thread_create", "project_id": proj_a_id, "title": "Build MSIX" }),
    );
    let src_tid = src_thr["thread"]["id"].as_str().unwrap().to_owned();

    let handoff = cmd(
        &node_a,
        &json!({
            "op": "thread_handoff",
            "thread_id": src_tid,
            "target_environment_id": env_id,
            "include_patch": false
        }),
    );
    let proxy_tid = handoff["target_thread"]["id"].as_str().unwrap().to_owned();
    let remote_tid = handoff["target_thread"]["remote_thread_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(handoff["target_thread"]["environment_id"], json!(env_id));
    assert_ne!(remote_tid, "");

    // Verify source thread is archived with `handoff:<proxy_tid>` link.
    let src_after = cmd(
        &node_a,
        &json!({ "op": "thread_get", "thread_id": src_tid }),
    );
    assert_eq!(src_after["thread"]["archived"], json!(true));
    assert_eq!(
        src_after["thread"]["remote_thread_id"],
        json!(format!("handoff:{proxy_tid}"))
    );

    // Verify Host ceiling clamps FullAccess downward, forces isolated worktree, and strips paths.
    let clamped = node_a
        .agents
        .remote_call_json(
            &env_id,
            &json!({
                "op": "thread_create",
                "project_id": proj_b_exp_id,
                "worktree_mode": "in_place",
                "approval_policy": "full_access"
            }),
        )
        .expect("remote thread_create");
    assert_eq!(
        clamped["thread"]["approval_policy"],
        json!("workspace_auto")
    );
    assert_eq!(clamped["thread"]["worktree_mode"], json!("isolated"));
    assert!(clamped["thread"].get("worktree_path").is_none());
    assert!(clamped["thread"].get("driver_sessions").is_none());

    // Verify remote `thread_get` never leaks Host `root_path`, `worktree_path`, or `driver_sessions`.
    let clamped_tid = clamped["thread"]["id"].as_str().unwrap().to_owned();
    let fetched = node_a
        .agents
        .remote_call_json(
            &env_id,
            &json!({ "op": "thread_get", "thread_id": clamped_tid }),
        )
        .expect("remote thread_get");
    assert!(fetched["thread"].get("worktree_path").is_none());
    assert!(fetched["thread"].get("driver_sessions").is_none());
    assert!(fetched["project"].get("root_path").is_none());

    // Revoking `remote_exposed = false` immediately blocks operations on existing remote threads.
    let _unexpose = cmd(
        &node_b,
        &json!({ "op": "project_update", "id": proj_b_exp_id, "remote_exposed": false }),
    );
    assert!(
        node_a
            .agents
            .remote_call_json(
                &env_id,
                &json!({ "op": "thread_get", "thread_id": clamped_tid }),
            )
            .is_err(),
        "unexposing project must immediately block remote access"
    );

    // Instant unlink revocation cuts peer keys & rejects subsequent RPCs.
    let unlinked = cmd(
        &node_a,
        &json!({ "op": "env_unlink", "environment_id": env_id }),
    );
    assert_eq!(unlinked["unlinked"], json!(true));
    assert!(
        node_a
            .agents
            .remote_call_json(&env_id, &json!({ "op": "env_capabilities" }))
            .is_err()
    );

    node_a.shutdown();
    node_b.shutdown();
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end 2-node visual SAS pairing, padded E2EE secret delivery, and SSE outbox test"
)]
fn two_node_sas_pairing_secret_gate_and_sse_outbox_delivery() {
    let tmp = temp_dir("sparks-remote-sas");
    let data_a = tmp.join("node_a");
    let data_b = tmp.join("node_b");
    let repo_a = tmp.join("repo_a");
    let repo_b = tmp.join("repo_b");
    std::fs::create_dir_all(&repo_a).unwrap();
    std::fs::create_dir_all(&repo_b).unwrap();
    init_temp_git_repo(&repo_a, "https://github.com/acme/shared-app.git");
    init_temp_git_repo(&repo_b, "https://github.com/acme/shared-app.git");

    let (node_a, _rx_a) = core_with_agents(&data_a);
    let (node_b, _rx_b) = core_with_agents(&data_b);

    let proj_a = cmd(
        &node_a,
        &json!({ "op": "project_add", "root_path": repo_a.to_string_lossy(), "name": "Shared A" }),
    );
    let proj_a_id = proj_a["project"]["id"].as_str().unwrap().to_owned();
    let proj_b = cmd(
        &node_b,
        &json!({ "op": "project_add", "root_path": repo_b.to_string_lossy(), "name": "Shared B" }),
    );
    let remote_proj_id = proj_b["project"]["id"].as_str().unwrap().to_owned();

    // Start Host daemon & open 120s pairing window on Node B.
    let started_b = cmd(&node_b, &json!({ "op": "env_host_start", "port": 0 }));
    let url_b = started_b["loopback_url"].as_str().unwrap().to_owned();
    let opened = cmd(&node_b, &json!({ "op": "env_pair_window_open" }));
    assert_eq!(opened["open"], json!(true));

    // Begin interactive Vaudenay SAS pairing from Node A.
    let begin = cmd(
        &node_a,
        &json!({
            "op": "env_pair_begin",
            "endpoint_url": url_b,
            "transport": "loopback_dev",
            "label": "SAS Peer"
        }),
    );
    let pair_id = begin["pair_id"].as_str().unwrap().to_owned();
    let client_sas = begin["sas_code"].as_str().unwrap().to_owned();
    assert_eq!(client_sas.len(), 7);

    // Host sees the matching visual SAS in `env_host_status` and approves it.
    let host_status = cmd(&node_b, &json!({ "op": "env_host_status" }));
    let pending = host_status["pending_pair_approvals"].as_array().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["pair_id"], json!(pair_id));
    assert_eq!(pending[0]["sas_code"], json!(client_sas));

    let approved = cmd(
        &node_b,
        &json!({ "op": "env_pair_approve", "pair_id": pair_id }),
    );
    assert_eq!(approved["approved"], json!(true));

    // Node A polls and completes pairing.
    let polled = cmd(
        &node_a,
        &json!({ "op": "env_pair_poll", "pair_id": pair_id }),
    );
    assert_eq!(polled["state"], json!("approved"));
    let env_id = polled["environment"]["id"].as_str().unwrap().to_owned();
    let client_env_id = cmd(&node_a, &json!({ "op": "env_host_status" }))["environment_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Explicitly link projects and spawn a parent + remote proxy thread via handoff.
    let _linked = cmd(
        &node_a,
        &json!({
            "op": "project_link_remote",
            "local_project_id": proj_a_id,
            "environment_id": env_id,
            "remote_project_id": remote_proj_id
        }),
    );

    let parent = cmd(
        &node_a,
        &json!({ "op": "thread_create", "project_id": proj_a_id, "title": "Parent Coordinator" }),
    );
    let parent_tid = parent["thread"]["id"].as_str().unwrap().to_owned();

    let handoff = cmd(
        &node_a,
        &json!({
            "op": "thread_handoff",
            "thread_id": parent_tid,
            "target_environment_id": env_id
        }),
    );
    let proxy_tid = handoff["target_thread"]["id"].as_str().unwrap().to_owned();
    let remote_tid = handoff["target_thread"]["remote_thread_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Register a simulated active run with a pending `SecretGate` on Node B owned by Node A,
    // and attach a matching proxy run on Node A to test padded E2EE secret delivery end-to-end.
    let secret_gate = Arc::new(flash_agents::SecretGate::new());
    secret_gate.register_pending("req_sudo_1");
    let stop = Arc::new(RunStop::new());
    let gate = Arc::new(flash_agents::ApprovalGate::new());
    {
        let mut gb = crate::sync::lock(&node_b.agents.inner);
        gb.active_runs.insert(
            "remote_run_sec".to_owned(),
            super::ActiveRunHandle {
                thread_id: remote_tid.clone(),
                is_automation: false,
                origin_peer_env_id: Some(client_env_id.clone()),
                stop: Arc::clone(&stop),
                gate: Arc::clone(&gate),
                secret_gate: Arc::clone(&secret_gate),
                worker: None,
            },
        );
    }
    let proxy_run_id = {
        let mut ga = crate::sync::lock(&node_a.agents.inner);
        let t = ga
            .threads
            .iter_mut()
            .find(|t| t.id == proxy_tid)
            .expect("proxy thread");
        t.remote_run_id = Some("remote_run_sec".to_owned());
        let pr = flash_agents::AgentRun {
            id: "proxy_run_sec".to_owned(),
            thread_id: proxy_tid.clone(),
            driver: flash_agents::DriverKind::Native,
            model: String::new(),
            interaction_mode: flash_agents::InteractionMode::Default,
            reasoning_effort: flash_agents::ReasoningEffort::Medium,
            status: flash_agents::RunStatus::Running,
            prompt: "need sudo".to_owned(),
            error_message: None,
            input_tokens: 0,
            output_tokens: 0,
            started_at_ms: 1,
            finished_at_ms: None,
        };
        ga.runs.push(pr);
        "proxy_run_sec".to_owned()
    };

    // Submit secret on Node A -> travels over padded E2EE `/sparks/v1/runs/{id}/secret` -> Node B SecretGate!
    let sec_res = cmd(
        &node_a,
        &json!({
            "op": "secret_submit",
            "run_id": proxy_run_id,
            "request_id": "req_sudo_1",
            "value": "hunter2-remote-secret"
        }),
    );
    assert_eq!(sec_res["ok"], json!(true));
    assert_eq!(sec_res["remote"], json!(true));

    match secret_gate.wait_for_secret("req_sudo_1", &stop) {
        SecretResolution::Fulfilled(bytes) => {
            assert_eq!(&*bytes, b"hunter2-remote-secret");
        }
        other => panic!("expected Fulfilled secret on Host, got {other:?}"),
    }

    // Emit durable outbox `run_terminal` on Node B and confirm SSE pushes it to Node A!
    node_a.agents.ensure_peer_subscriber(&env_id);
    node_b.agents.emit_remote_outbox_event(
        &client_env_id,
        "run_terminal",
        json!({
            "remote_thread_id": remote_tid,
            "remote_run_id": "remote_run_sec",
            "status": "completed",
            "summary": "MSIX built cleanly on Windows!"
        }),
    );

    let synced = wait_until(Duration::from_secs(5), || {
        let detail = cmd(
            &node_a,
            &json!({ "op": "thread_get", "thread_id": proxy_tid }),
        );
        detail["thread"]["status"] == json!("completed")
            && detail["live_text"]["proxy_run_sec"] == json!("MSIX built cleanly on Windows!")
    });
    assert!(
        synced,
        "Node A SSE subscriber must reconcile run_terminal from Node B outbox"
    );

    // Duplicate replay with `outbox_seq <= last_event_seq` must be ignored without clobbering status.
    node_a.agents.apply_remote_outbox_record(
        &env_id,
        &flash_agents::remote::OutboxRecord {
            outbox_seq: 1,
            kind: "run_terminal".to_owned(),
            payload: json!({
                "remote_thread_id": remote_tid,
                "remote_run_id": "remote_run_sec",
                "status": "failed",
                "summary": "STALE DUPLICATE"
            }),
        },
    );
    let after_dup = cmd(
        &node_a,
        &json!({ "op": "thread_get", "thread_id": proxy_tid }),
    );
    assert_eq!(after_dup["thread"]["status"], json!("completed"));
    assert_eq!(
        after_dup["live_text"]["proxy_run_sec"],
        json!("MSIX built cleanly on Windows!")
    );

    node_a.shutdown();
    node_b.shutdown();
}

#[test]
fn thread_create_routes_to_paired_remote_peer_and_clamps_policy() {
    let tmp = temp_dir("sparks-remote-create");
    let data_a = tmp.join("node_a");
    let data_b = tmp.join("node_b");
    let repo_a = tmp.join("repo_a");
    let repo_b = tmp.join("repo_b");
    std::fs::create_dir_all(&repo_a).unwrap();
    std::fs::create_dir_all(&repo_b).unwrap();
    init_temp_git_repo(&repo_a, "git@github.com:acme/flash-create.git");
    init_temp_git_repo(&repo_b, "https://github.com/acme/flash-create.git");

    let (node_a, _rx_a) = core_with_agents(&data_a);
    let (node_b, _rx_b) = core_with_agents(&data_b);

    let proj_a = cmd(
        &node_a,
        &json!({ "op": "project_add", "root_path": repo_a.to_string_lossy() }),
    );
    let proj_b = cmd(
        &node_b,
        &json!({ "op": "project_add", "root_path": repo_b.to_string_lossy() }),
    );
    let local_proj_id = proj_a["project"]["id"].as_str().unwrap().to_owned();
    let remote_proj_id = proj_b["project"]["id"].as_str().unwrap().to_owned();

    let _ = cmd(&node_b, &json!({ "op": "env_host_start", "port": 0 }));
    let link = cmd(&node_b, &json!({ "op": "env_pair_flash_link" }));
    let paired = cmd(
        &node_a,
        &json!({
            "op": "env_pair_link",
            "flash_link": link["flash_link"].as_str().unwrap(),
            "label": "WinRig"
        }),
    );
    let env_id = paired["environment"]["id"].as_str().unwrap().to_owned();
    let _ = cmd(
        &node_a,
        &json!({
            "op": "project_link_remote",
            "local_project_id": local_proj_id,
            "environment_id": env_id,
            "remote_project_id": remote_proj_id,
        }),
    );

    // Direct `thread_create` targeting `env_id` creates a remote host thread + local proxy and
    // clamps `full_access` down to the ceiling (`workspace_auto`).
    let created = cmd(
        &node_a,
        &json!({
            "op": "thread_create",
            "project_id": local_proj_id,
            "environment_id": env_id,
            "title": "Direct Remote Build",
            "approval_policy": "full_access",
        }),
    );
    assert_eq!(created["thread"]["environment_id"], json!(env_id));
    assert!(created["thread"]["remote_thread_id"].as_str().is_some());
    assert_eq!(
        created["thread"]["approval_policy"],
        json!("workspace_auto")
    );
    assert_eq!(created["thread"]["worktree_mode"], json!("isolated"));

    node_a.shutdown();
    node_b.shutdown();
}
