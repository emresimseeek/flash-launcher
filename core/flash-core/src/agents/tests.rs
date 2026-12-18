//! Integration tests for Core's `AgentsService`, SQLite persistence, isolated git worktrees,
//! lazy zero-idle automation scheduler, `/s/flash` MCP tools, and loopback native runs.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::core::{Core, CoreConfig};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::temp_dir;

fn init_temp_git_repo(dir: &Path) {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "Flash Test")
            .env("GIT_AUTHOR_EMAIL", "test@flash.local")
            .env("GIT_COMMITTER_NAME", "Flash Test")
            .env("GIT_COMMITTER_EMAIL", "test@flash.local")
            .status()
            .expect("spawn git");
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-b", "main"]);
    std::fs::write(dir.join("README.md"), "# Test Repo\n").expect("write readme");
    run(&["add", "-A"]);
    run(&["commit", "-m", "initial commit"]);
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

#[test]
fn project_crud_memory_and_persistence_across_restart() {
    let tmp = temp_dir("agents-proj");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let project_id = {
        let (core, _rx) = core_with_agents(&data);
        let state: Value = serde_json::from_str(&core.agents_state_json().unwrap()).unwrap();
        assert_eq!(state["scheduler_running"], json!(false));
        assert_eq!(state["counts"]["projects"], json!(0));

        let added = cmd(
            &core,
            &json!({
                "op": "project_add",
                "root_path": repo.to_string_lossy(),
                "name": "Demo Repo"
            }),
        );
        let pid = added["project"]["id"].as_str().unwrap().to_owned();
        assert_eq!(added["project"]["default_branch"], json!("main"));

        let saved_mem = cmd(
            &core,
            &json!({
                "op": "project_memory_save",
                "project_id": pid,
                "content": "Prefer cargo nextest for fast tests."
            }),
        );
        assert!(
            saved_mem["content"]
                .as_str()
                .unwrap()
                .contains("cargo nextest")
        );

        let updated = cmd(
            &core,
            &json!({
                "op": "project_update",
                "id": pid,
                "name": "Demo Repo Renamed",
                "mcp_write_enabled": true
            }),
        );
        assert_eq!(updated["project"]["name"], json!("Demo Repo Renamed"));
        assert_eq!(updated["project"]["mcp_write_enabled"], json!(true));

        core.flush(Duration::from_secs(5)).unwrap();
        core.shutdown();
        pid
    };

    // Reopen core and verify SQLite persistence + zero-idle scheduler.
    let (core2, _rx2) = core_with_agents(&data);
    let listed = cmd(&core2, &json!({ "op": "project_list" }));
    let projects = listed["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0]["id"], json!(project_id));
    assert_eq!(projects[0]["name"], json!("Demo Repo Renamed"));

    let mem = cmd(
        &core2,
        &json!({ "op": "project_memory_get", "project_id": project_id }),
    );
    assert!(mem["content"].as_str().unwrap().contains("cargo nextest"));

    let _ = cmd(&core2, &json!({ "op": "project_remove", "id": project_id }));
    let listed_after = cmd(&core2, &json!({ "op": "project_list" }));
    assert_eq!(listed_after["projects"].as_array().unwrap().len(), 0);
    core2.shutdown();
}

#[test]
fn isolated_worktree_diff_commit_discard_and_driver_switch() {
    let tmp = temp_dir("agents-wt");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let (core, _rx) = core_with_agents(&data);
    let added = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    );
    let project_id = added["project"]["id"].as_str().unwrap().to_owned();

    let created = cmd(
        &core,
        &json!({
            "op": "thread_create",
            "project_id": project_id,
            "title": "Fix parser",
            "worktree_mode": "isolated"
        }),
    );
    let thread_id = created["thread"]["id"].as_str().unwrap().to_owned();
    let wt_path = created["thread"]["worktree_path"]
        .as_str()
        .expect("isolated worktree path")
        .to_owned();
    assert!(Path::new(&wt_path).is_dir());

    // Edit file inside isolated worktree and verify bounded diff_summary + diff_file.
    std::fs::write(
        Path::new(&wt_path).join("README.md"),
        "# Test Repo\nupdated line\n",
    )
    .unwrap();
    let diff = cmd(
        &core,
        &json!({ "op": "diff_summary", "thread_id": thread_id }),
    );
    assert_eq!(diff["files"].as_array().unwrap().len(), 1);
    assert!(diff["total_insertions"].as_u64().unwrap() >= 1);

    let patch = cmd(
        &core,
        &json!({ "op": "diff_file", "thread_id": thread_id, "path": "README.md" }),
    );
    assert!(patch["patch"].as_str().unwrap().contains("+updated line"));

    // Commit changes cleanly inside the worktree.
    let committed = cmd(
        &core,
        &json!({
            "op": "worktree_commit",
            "thread_id": thread_id,
            "message": "chore: update readme"
        }),
    );
    assert_eq!(committed["ok"], json!(true));
    assert_ne!(committed["commit"].as_str().unwrap(), "");

    // Make another dirty edit, then discard.
    std::fs::write(Path::new(&wt_path).join("temp.txt"), "discard me").unwrap();
    let discarded = cmd(
        &core,
        &json!({ "op": "worktree_discard", "thread_id": thread_id }),
    );
    assert_eq!(discarded["ok"], json!(true));
    assert!(!Path::new(&wt_path).join("temp.txt").exists());

    // Switch driver mid-thread.
    let switched = cmd(
        &core,
        &json!({
            "op": "thread_switch_driver",
            "thread_id": thread_id,
            "driver": "codex_cli",
            "model": "gpt-5.4"
        }),
    );
    assert_eq!(switched["previous_driver"], json!("native"));
    assert_eq!(switched["driver"], json!("codex_cli"));

    // Delete thread cleans up the isolated worktree cleanly.
    let deleted = cmd(
        &core,
        &json!({ "op": "thread_delete", "thread_id": thread_id, "force": true }),
    );
    assert_eq!(deleted["ok"], json!(true));
    assert!(!Path::new(&wt_path).exists());
    core.shutdown();
}

#[test]
fn automation_zero_idle_scheduler_and_full_access_ceiling() {
    let tmp = temp_dir("agents-auto");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let (core, _rx) = core_with_agents(&data);
    let project_id = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    )["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // FullAccess is strictly forbidden for automations.
    let denied = core.agents_command_json(
        &json!({
            "op": "automation_save",
            "project_id": project_id,
            "name": "Unsafe",
            "prompt": "do things",
            "approval_policy": "full_access",
            "schedule": { "kind": "interval", "every_secs": 3600 }
        })
        .to_string(),
    );
    assert!(denied.is_err());

    // Zero threads before enabling any automation.
    let s0: Value = serde_json::from_str(&core.agents_state_json().unwrap()).unwrap();
    assert_eq!(s0["scheduler_running"], json!(false));

    // Saving an enabled automation spawns the single lazy scheduler thread.
    let saved = cmd(
        &core,
        &json!({
            "op": "automation_save",
            "project_id": project_id,
            "name": "Nightly Audit",
            "prompt": "Summarize git status",
            "approval_policy": "read_only",
            "schedule": { "kind": "interval", "every_secs": 3600 },
            "enabled": true
        }),
    );
    let auto_id = saved["automation"]["id"].as_str().unwrap().to_owned();
    let s1: Value = serde_json::from_str(&core.agents_state_json().unwrap()).unwrap();
    assert_eq!(s1["scheduler_running"], json!(true));

    // Disabling the last automation returns to 0 scheduler threads.
    let _ = cmd(
        &core,
        &json!({ "op": "automation_toggle", "id": auto_id, "enabled": false }),
    );
    let s2: Value = serde_json::from_str(&core.agents_state_json().unwrap()).unwrap();
    assert_eq!(s2["scheduler_running"], json!(false));

    let _ = cmd(&core, &json!({ "op": "automation_delete", "id": auto_id }));
    core.shutdown();
}

#[test]
fn local_mcp_exposes_agents_read_and_write_gated_tools() {
    let tmp = temp_dir("agents-mcp");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let (core, _rx) = core_with_agents(&data);
    let project_id = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    )["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Read tool works by default when local_server_enabled = true.
    let res = core
        .mcp
        .call_ai_tool("flash", "flash_agents_projects_list", &json!({}))
        .expect("flash_agents_projects_list");
    assert!(res.contains(&project_id));

    let inbox = core
        .mcp
        .call_ai_tool("flash", "flash_agents_inbox_status", &json!({}))
        .expect("flash_agents_inbox_status");
    assert!(inbox.contains("\"presence\""));

    // Write tool is strictly rejected while mcp.local_server_write_enabled = false.
    let write_denied = core.mcp.call_ai_tool(
        "flash",
        "flash_agents_thread_start",
        &json!({ "project_id": project_id, "prompt": "hello" }),
    );
    assert!(write_denied.is_err());

    core.shutdown();
}

fn drain_http_request(stream: &mut TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
        if header_end.is_none()
            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let headers = String::from_utf8_lossy(&raw[..pos]);
            for line in headers.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
        }
        if let Some(end) = header_end
            && raw.len().saturating_sub(end) >= content_len
        {
            break;
        }
    }
}

#[test]
fn native_run_executes_against_loopback_sse_and_persists_events() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock sse");
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        drain_http_request(&mut stream);
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Sparks \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"ready!\"}}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":5}}\n\n",
            "data: [DONE]\n\n"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);
    });

    let tmp = temp_dir("agents-run");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let (core, rx) = core_with_agents(&data);
    let ai_cfg = crate::ai::AiSettings {
        default_provider: flash_ai::AiProviderKind::LmStudio,
        default_model: "mock-agent".to_owned(),
        lmstudio_url: format!("http://{addr}"),
        ..Default::default()
    };
    core.ai.set_test_settings(ai_cfg);

    let project_id = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    )["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let thread_id = cmd(
        &core,
        &json!({
            "op": "thread_create",
            "project_id": project_id,
            "worktree_mode": "in_place",
            "model": "mock-agent"
        }),
    )["thread"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let started = cmd(
        &core,
        &json!({
            "op": "run_start",
            "thread_id": thread_id,
            "prompt": "Say hello",
            "provider": "lmstudio"
        }),
    );
    let run_id = started["run"]["id"].as_str().unwrap().to_owned();

    // Wait up to 5s for completion.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut completed = false;
    while Instant::now() < deadline {
        let got = cmd(
            &core,
            &json!({ "op": "thread_get", "thread_id": thread_id }),
        );
        if got["thread"]["status"] == json!("completed") {
            assert_eq!(got["thread"]["unread"], json!(true));
            assert_eq!(got["live_text"][&run_id], json!("Sparks ready!"));
            completed = true;
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(completed, "native run did not complete in time");

    // Verify at least one AgentsChanged event reached the app callback.
    let mut saw_event = false;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, Got::AgentsChanged) {
            saw_event = true;
            break;
        }
    }
    assert!(saw_event, "expected Event::AgentsChanged");

    let _ = server.join();
    let _ = Arc::strong_count(&core.agents);
    core.shutdown();
}

#[test]
fn sparks_project_mcp_overrides_and_repo_trust_gate_roundtrip() {
    let tmp = temp_dir("sparks-mcp");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);
    std::fs::write(
        repo.join(".mcp.json"),
        r#"{ "mcpServers": { "stitch": { "url": "https://stitch.example.com/mcp" } } }"#,
    )
    .unwrap();

    let (core, _rx) = core_with_agents(&data);
    let project_id = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    )["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Initially .mcp.json is untrusted.
    let status0 = cmd(
        &core,
        &json!({ "op": "project_mcp_status", "project_id": project_id }),
    );
    assert_eq!(status0["repo_manifest_trusted"], json!(false));
    let sha = status0["untrusted_manifest"]["sha256_hex"]
        .as_str()
        .unwrap()
        .to_owned();

    // Wrong SHA-256 is rejected.
    let bad_approve = core.agents_command_json(
        &json!({
            "op": "project_mcp_trust_approve",
            "project_id": project_id,
            "sha256_hex": "0000000000000000000000000000000000000000000000000000000000000000"
        })
        .to_string(),
    );
    assert!(bad_approve.is_err());

    // Exact SHA-256 approves .mcp.json.
    let ok_approve = cmd(
        &core,
        &json!({
            "op": "project_mcp_trust_approve",
            "project_id": project_id,
            "sha256_hex": sha
        }),
    );
    assert_eq!(ok_approve["ok"], json!(true));
    let status1 = cmd(
        &core,
        &json!({ "op": "project_mcp_status", "project_id": project_id }),
    );
    assert_eq!(status1["repo_manifest_trusted"], json!(true));
    assert!(
        status1["active_servers"]
            .as_array()
            .unwrap()
            .contains(&json!("stitch"))
    );

    // Per-project override disables `stitch` even while manifest stays trusted.
    let _ = cmd(
        &core,
        &json!({
            "op": "project_mcp_override",
            "project_id": project_id,
            "server_name": "stitch",
            "enabled": false
        }),
    );
    let status2 = cmd(
        &core,
        &json!({ "op": "project_mcp_status", "project_id": project_id }),
    );
    assert!(
        !status2["active_servers"]
            .as_array()
            .unwrap()
            .contains(&json!("stitch"))
    );

    // Revoking trust marks manifest untrusted again.
    let _ = cmd(
        &core,
        &json!({ "op": "project_mcp_trust_revoke", "project_id": project_id }),
    );
    let status3 = cmd(
        &core,
        &json!({ "op": "project_mcp_status", "project_id": project_id }),
    );
    assert_eq!(status3["repo_manifest_trusted"], json!(false));
    core.shutdown();
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end Sparks lifecycle test covering mode/effort, PR linking, delegation depth, and reactive parent wakeup"
)]
fn sparks_thread_pr_link_mode_effort_and_subagent_delegation_lifecycle() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock sse");
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        // Serve two quick child runs.
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            drain_http_request(&mut stream);
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Child review clean.\"}}]}\n\ndata: [DONE]\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Write);
        }
    });

    let tmp = temp_dir("sparks-delegate");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let (core, _rx) = core_with_agents(&data);
    core.ai.set_test_settings(crate::ai::AiSettings {
        default_provider: flash_ai::AiProviderKind::LmStudio,
        default_model: "mock-agent".to_owned(),
        lmstudio_url: format!("http://{addr}"),
        ..Default::default()
    });

    let project_id = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    )["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let parent_id = cmd(
        &core,
        &json!({
            "op": "thread_create",
            "project_id": project_id,
            "worktree_mode": "in_place",
            "model": "mock-agent",
            "interaction_mode": "plan",
            "reasoning_effort": "high"
        }),
    )["thread"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Verify mode & effort persisted and can be updated.
    let updated = cmd(
        &core,
        &json!({
            "op": "thread_update",
            "thread_id": parent_id,
            "interaction_mode": "default",
            "reasoning_effort": "xhigh"
        }),
    );
    assert_eq!(updated["thread"]["interaction_mode"], json!("default"));
    assert_eq!(updated["thread"]["reasoning_effort"], json!("xhigh"));

    // PR link validation and watch toggle.
    assert!(
        core.agents_command_json(
            &json!({ "op": "thread_link_pr", "thread_id": parent_id, "url": "http://insecure.example/pr/1" })
                .to_string()
        )
        .is_err()
    );
    assert!(
        core.agents_command_json(
            &json!({ "op": "thread_watch_pr", "thread_id": parent_id, "enabled": true })
                .to_string()
        )
        .is_err()
    );
    let linked = cmd(
        &core,
        &json!({
            "op": "thread_link_pr",
            "thread_id": parent_id,
            "url": "https://github.com/emresimseeek/flash-launcher/pull/99"
        }),
    );
    assert_eq!(linked["ok"], json!(true));
    let watched = cmd(
        &core,
        &json!({ "op": "thread_watch_pr", "thread_id": parent_id, "enabled": true }),
    );
    assert_eq!(watched["pr_watch_enabled"], json!(true));

    // Delegate child -> grandchild works; depth 3 is rejected by MAX_SUBAGENT_DEPTH = 2.
    let child1 = cmd(
        &core,
        &json!({
            "op": "thread_delegate",
            "parent_thread_id": parent_id,
            "prompt": "Review core",
            "role": "Reviewer",
            "provider": "lmstudio"
        }),
    );
    let child1_id = child1["child_thread_id"].as_str().unwrap().to_owned();
    let child2 = cmd(
        &core,
        &json!({
            "op": "thread_delegate",
            "parent_thread_id": child1_id,
            "prompt": "Check details",
            "role": "Sub-Reviewer",
            "provider": "lmstudio"
        }),
    );
    let child2_id = child2["child_thread_id"].as_str().unwrap().to_owned();
    let too_deep = core.agents_command_json(
        &json!({
            "op": "thread_delegate",
            "parent_thread_id": child2_id,
            "prompt": "Too deep"
        })
        .to_string(),
    );
    assert!(too_deep.is_err(), "depth > MAX_SUBAGENT_DEPTH must fail");

    // Wait for child1 to finish and verify parent was reactively marked unread.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut child_done = false;
    while Instant::now() < deadline {
        let children = cmd(
            &core,
            &json!({ "op": "thread_children", "parent_thread_id": parent_id }),
        );
        if children["children"][0]["status"] == json!("completed") {
            child_done = true;
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(child_done, "delegated child run did not complete");
    let parent_after = cmd(
        &core,
        &json!({ "op": "thread_get", "thread_id": parent_id }),
    );
    assert_eq!(parent_after["thread"]["unread"], json!(true));

    let _ = server.join();
    core.shutdown();
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end safety regression test for shared child worktree, policy clamping, parent delete FK, and PR URL validation"
)]
fn sparks_shared_child_delete_preserves_parent_worktree_and_parent_delete_clears_fk() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock sse");
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            drain_http_request(&mut stream);
            let body =
                "data: {\"choices\":[{\"delta\":{\"content\":\"Done.\"}}]}\n\ndata: [DONE]\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Write);
        }
    });

    let tmp = temp_dir("sparks-safety");
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_temp_git_repo(&repo);

    let (core, _rx) = core_with_agents(&data);
    core.ai.set_test_settings(crate::ai::AiSettings {
        default_provider: flash_ai::AiProviderKind::LmStudio,
        default_model: "mock-agent".to_owned(),
        lmstudio_url: format!("http://{addr}"),
        ..Default::default()
    });

    let project_id = cmd(
        &core,
        &json!({ "op": "project_add", "root_path": repo.to_string_lossy() }),
    )["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Parent is Isolated + Plan + AskOnWrite.
    let parent = cmd(
        &core,
        &json!({
            "op": "thread_create",
            "project_id": project_id,
            "worktree_mode": "isolated",
            "interaction_mode": "plan",
            "approval_policy": "ask_on_write",
            "model": "mock-agent"
        }),
    )["thread"]
        .clone();
    let parent_id = parent["id"].as_str().unwrap().to_owned();
    let parent_wt = parent["worktree_path"].as_str().unwrap().to_owned();
    assert!(Path::new(&parent_wt).exists());

    // Delegate Shared child requesting escalation (default + full_access): MUST be clamped to Plan + ReadOnly!
    let child1 = cmd(
        &core,
        &json!({
            "op": "thread_delegate",
            "parent_thread_id": parent_id,
            "prompt": "Check",
            "isolation": "shared",
            "interaction_mode": "default",
            "approval_policy": "full_access",
            "provider": "lmstudio"
        }),
    );
    assert_eq!(child1["thread"]["interaction_mode"], json!("plan"));
    assert_eq!(child1["thread"]["approval_policy"], json!("read_only"));
    let child1_id = child1["child_thread_id"].as_str().unwrap().to_owned();

    // Wait briefly for child1, then delete child1 -> parent worktree MUST STILL EXIST!
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if cmd(
            &core,
            &json!({ "op": "thread_get", "thread_id": child1_id }),
        )["thread"]["status"]
            == json!("completed")
        {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = cmd(
        &core,
        &json!({ "op": "thread_delete", "thread_id": child1_id, "force": true }),
    );
    assert!(
        Path::new(&parent_wt).exists(),
        "deleting a shared child must never destroy the parent's isolated worktree"
    );

    // Delegate second child, then delete parent -> child2 must have parent_thread_id cleared so updates succeed cleanly!
    let child2 = cmd(
        &core,
        &json!({
            "op": "thread_delegate",
            "parent_thread_id": parent_id,
            "prompt": "Check 2",
            "isolation": "shared",
            "provider": "lmstudio"
        }),
    );
    let child2_id = child2["child_thread_id"].as_str().unwrap().to_owned();
    let deadline2 = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline2 {
        if cmd(
            &core,
            &json!({ "op": "thread_get", "thread_id": child2_id }),
        )["thread"]["status"]
            == json!("completed")
        {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = cmd(
        &core,
        &json!({ "op": "thread_delete", "thread_id": parent_id, "force": true }),
    );
    let upd = cmd(
        &core,
        &json!({ "op": "thread_update", "thread_id": child2_id, "pinned": true }),
    );
    assert_eq!(upd["thread"]["pinned"], json!(true));
    assert!(upd["thread"]["parent_thread_id"].is_null());

    // Bare "https://" and control chars rejected in thread_link_pr.
    assert!(
        core.agents_command_json(
            &json!({ "op": "thread_link_pr", "thread_id": child2_id, "url": "https://" })
                .to_string()
        )
        .is_err()
    );
    assert!(
        core.agents_command_json(
            &json!({ "op": "thread_link_pr", "thread_id": child2_id, "url": "https://github.com/a/b/pull/1\u{0000}" })
                .to_string()
        )
        .is_err()
    );

    let _ = server.join();
    core.shutdown();
}
