//! Integration tests for PR #107: lazy `PrWatcher`, extended `pr_ops`, `BrowserPreviewHub`,
//! `ArtifactStore`, and `/s/flash` `mcp_sparks` tools.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use flash_agents::{MAX_ARTIFACT_HTML_BYTES, MAX_ARTIFACTS_PER_THREAD, PrStatusSnapshot};
use flash_plugin_host::program::RunStop;
use serde_json::{Value, json};

use crate::core::{Core, CoreConfig};
use crate::test_support::events::channel_sink;
use crate::test_support::start::temp_dir;

fn make_core_with_project(label: &str) -> (Core, String, String, std::path::PathBuf) {
    let tmp = temp_dir(label);
    let data = tmp.join("data");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");
    let (sink, _rx) = channel_sink();
    let cfg = CoreConfig {
        data_dir: data,
        events: Some(sink),
        agents: true,
        ..CoreConfig::default()
    };
    let core = Core::new(cfg).expect("Core::new");
    let added = cmd(
        &core,
        &json!({
            "op": "project_add",
            "root_path": repo.to_string_lossy(),
            "name": "Parity Test Repo"
        }),
    );
    let project_id = added["project"]["id"].as_str().unwrap().to_owned();
    let thr = cmd(
        &core,
        &json!({ "op": "thread_create", "project_id": project_id }),
    );
    let thread_id = thr["thread"]["id"].as_str().unwrap().to_owned();
    (core, project_id, thread_id, tmp)
}

fn cmd(core: &Core, payload: &Value) -> Value {
    let raw = core
        .agents_command_json(&payload.to_string())
        .expect("agents_command_json");
    serde_json::from_str(&raw).expect("parse json")
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(15));
    }
    pred()
}

#[test]
fn pr_watcher_starts_lazily_dedups_and_stops_on_merged() {
    let (core, _pid, thread_id, _tmp) = make_core_with_project("pr-watcher-lifecycle");
    let svc = Arc::clone(&core.agents);
    assert!(!svc.pr_watcher.is_running());

    let polls = Arc::new(AtomicUsize::new(0));
    let polls_bg = Arc::clone(&polls);
    svc.pr_watcher.set_test_hooks(
        Duration::from_millis(25),
        Arc::new(move |url: &str, _cwd: &str, _stop: &RunStop| {
            let n = polls_bg.fetch_add(1, Ordering::AcqRel) + 1;
            let state = if n >= 3 { "MERGED" } else { "OPEN" };
            Ok(PrStatusSnapshot {
                url: url.to_owned(),
                state: state.to_owned(),
                head_sha: "abc1234".to_owned(),
                checks_state: if n == 1 { "pending" } else { "success" }.to_owned(),
                review_decision: "APPROVED".to_owned(),
                checks_passed: u32::from(n >= 2),
                checks_pending: u32::from(n == 1),
                checks_failed: 0,
                mergeable: "MERGEABLE".to_owned(),
                failed_checks: Vec::new(),
                review_comment_count: 1,
                updated_at_ms: i64::try_from(n).unwrap_or(1),
            })
        }),
    );

    let _ = cmd(
        &core,
        &json!({
            "op": "thread_link_pr",
            "thread_id": thread_id,
            "url": "https://github.com/org/repo/pull/42"
        }),
    );
    assert!(!svc.pr_watcher.is_running());

    let _ = cmd(
        &core,
        &json!({ "op": "thread_watch_pr", "thread_id": thread_id, "enabled": true }),
    );
    assert!(svc.pr_watcher.is_running());

    assert!(wait_until(Duration::from_secs(3), || {
        !svc.pr_watcher.is_running()
    }));
    assert!(polls.load(Ordering::Acquire) >= 3);

    let state: Value = serde_json::from_str(&core.agents_state_json().unwrap()).unwrap();
    let thread_entry = state["inbox"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == thread_id)
        .unwrap();
    assert_eq!(thread_entry["pr_watch_enabled"], json!(false));
    let snap: PrStatusSnapshot =
        serde_json::from_str(thread_entry["pr_last_state_json"].as_str().unwrap()).unwrap();
    assert_eq!(snap.state, "MERGED");
    assert_eq!(snap.mergeable, "MERGEABLE");
    assert_eq!(snap.review_comment_count, 1);
}

#[test]
fn pr_ops_parse_extended_snapshot_and_enforce_plan_and_sha_guards() {
    let raw = json!({
        "state": "OPEN",
        "headRefOid": "deadbeef1234",
        "mergeable": "conflicting",
        "reviewDecision": "CHANGES_REQUESTED",
        "reviews": [{}, {}],
        "comments": [{}],
        "statusCheckRollup": [
            { "name": "rust", "conclusion": "FAILURE", "status": "COMPLETED" },
            { "context": "mac", "conclusion": "SUCCESS", "status": "COMPLETED" },
            { "name": "win", "conclusion": "", "status": "IN_PROGRESS" }
        ]
    });
    let snap = super::pr_ops::parse_gh_pr_snapshot("https://github.com/org/repo/pull/7", &raw, 99);
    assert_eq!(snap.mergeable, "CONFLICTING");
    assert_eq!(snap.failed_checks, vec!["rust".to_owned()]);
    assert_eq!(snap.review_comment_count, 3);
    assert_eq!(snap.checks_state, "failure");
    assert_eq!(snap.checks_passed, 1);
    assert_eq!(snap.checks_pending, 1);
    assert_eq!(snap.checks_failed, 1);

    let (core, _pid, thread_id, _tmp) = make_core_with_project("pr-guards");
    let _ = cmd(
        &core,
        &json!({
            "op": "thread_link_pr",
            "thread_id": thread_id,
            "url": "https://github.com/org/repo/pull/7"
        }),
    );
    // Bad SHA rejected
    let bad_sha = core.agents_command_json(
        &json!({
            "op": "pr_merge",
            "thread_id": thread_id,
            "expected_head_sha": "NOT-HEX!"
        })
        .to_string(),
    );
    assert!(bad_sha.is_err());

    // Bad run_id rejected
    let bad_run = core.agents_command_json(
        &json!({
            "op": "pr_ci_logs",
            "thread_id": thread_id,
            "run_id": "--help"
        })
        .to_string(),
    );
    assert!(bad_run.is_err());

    // Plan mode blocks pr_merge and pr_ci_rerun
    let _ = cmd(
        &core,
        &json!({
            "op": "thread_update",
            "thread_id": thread_id,
            "interaction_mode": "plan"
        }),
    );
    assert!(
        core.agents_command_json(&json!({ "op": "pr_merge", "thread_id": thread_id }).to_string())
            .is_err()
    );
    assert!(
        core.agents_command_json(
            &json!({ "op": "pr_ci_rerun", "thread_id": thread_id }).to_string()
        )
        .is_err()
    );
}

#[test]
fn preview_hub_enforces_url_scheme_plan_mode_and_roundtrips_replies() {
    let (core, _pid, thread_id, _tmp) = make_core_with_project("preview-hub");

    // Detached returns immediately
    let detached = cmd(
        &core,
        &json!({
            "op": "preview_command",
            "thread_id": thread_id,
            "action": "status"
        }),
    );
    assert_eq!(detached["attached"], json!(false));
    assert_eq!(detached["open"], json!(false));

    // Unsafe URL schemes rejected
    for bad in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,hi",
    ] {
        assert!(
            core.agents_command_json(
                &json!({
                    "op": "preview_command",
                    "thread_id": thread_id,
                    "action": "navigate",
                    "url": bad
                })
                .to_string()
            )
            .is_err(),
            "should reject {bad}"
        );
    }

    // Attach host & round-trip snapshot request/reply
    let _ = cmd(
        &core,
        &json!({ "op": "preview_attach", "thread_id": thread_id, "attached": true }),
    );
    let svc = Arc::clone(&core.agents);
    let svc_bg = Arc::clone(&svc);
    let tid_bg = thread_id.clone();
    let responder = thread::spawn(move || {
        let ok = wait_until(Duration::from_secs(2), || {
            !svc_bg
                .preview_hub
                .pending_requests_json(Some(&tid_bg))
                .is_empty()
        });
        assert!(ok, "expected queued preview request");
        let reqs = svc_bg.preview_hub.pending_requests_json(Some(&tid_bg));
        let req_id = reqs[0]["request_id"].as_str().unwrap().to_owned();
        let replied = svc_bg.preview_hub.reply(
            &req_id,
            true,
            json!({ "open": true, "title": "Local App", "elements": [] }),
            None,
        );
        assert!(replied);
    });
    let res = cmd(
        &core,
        &json!({
            "op": "preview_command",
            "thread_id": thread_id,
            "action": "snapshot"
        }),
    );
    responder.join().unwrap();
    assert_eq!(res["open"], json!(true));
    assert_eq!(res["title"], json!("Local App"));

    // Plan mode rejects interactive click / type
    let _ = cmd(
        &core,
        &json!({
            "op": "thread_update",
            "thread_id": thread_id,
            "interaction_mode": "plan"
        }),
    );
    assert!(
        core.agents_command_json(
            &json!({
                "op": "preview_command",
                "thread_id": thread_id,
                "action": "click",
                "ref_id": "e1"
            })
            .to_string()
        )
        .is_err()
    );
    assert!(
        core.agents_command_json(
            &json!({
                "op": "preview_command",
                "thread_id": thread_id,
                "action": "type",
                "ref_id": "e2",
                "text": "hello"
            })
            .to_string()
        )
        .is_err()
    );
}

#[test]
fn artifact_store_bounds_size_and_ring_and_cleans_on_delete() {
    let (core, _pid, thread_id, _tmp) = make_core_with_project("artifacts");
    let oversized = "x".repeat(MAX_ARTIFACT_HTML_BYTES + 1);
    assert!(
        core.agents_command_json(
            &json!({
                "op": "html_render",
                "thread_id": thread_id,
                "title": "Too Big",
                "html": oversized
            })
            .to_string()
        )
        .is_err()
    );

    let mut first_id = String::new();
    let mut last_id = String::new();
    for i in 0..=MAX_ARTIFACTS_PER_THREAD {
        let created = cmd(
            &core,
            &json!({
                "op": "html_render",
                "thread_id": thread_id,
                "title": format!("Card {i}"),
                "html": format!("<p>{i}</p>"),
                "kind": "html"
            }),
        );
        let id = created["artifact"]["id"].as_str().unwrap().to_owned();
        if i == 0 {
            first_id.clone_from(&id);
        }
        last_id = id;
    }

    let list = cmd(
        &core,
        &json!({ "op": "artifact_list", "thread_id": thread_id }),
    );
    let arr = list["artifacts"].as_array().unwrap();
    assert_eq!(arr.len(), MAX_ARTIFACTS_PER_THREAD);
    assert!(arr.iter().all(|a| a.get("html").is_none()));
    assert!(
        core.agents_command_json(
            &json!({ "op": "artifact_get", "thread_id": thread_id, "artifact_id": first_id })
                .to_string()
        )
        .is_err()
    );
    let fetched = cmd(
        &core,
        &json!({ "op": "artifact_get", "thread_id": thread_id, "artifact_id": last_id }),
    );
    assert_eq!(
        fetched["artifact"]["html"],
        json!(format!("<p>{MAX_ARTIFACTS_PER_THREAD}</p>"))
    );

    let _ = cmd(
        &core,
        &json!({ "op": "thread_delete", "thread_id": thread_id }),
    );
    assert!(
        core.agents_command_json(
            &json!({ "op": "artifact_get", "artifact_id": last_id }).to_string()
        )
        .is_err()
    );
    let _ = Path::new("");
}

#[test]
fn pr_watcher_rapid_unwatch_rewatch_keeps_running() {
    let (core, _pid, thread_id, _tmp) = make_core_with_project("pr-watcher-rewatch");
    let svc = Arc::clone(&core.agents);
    let polls = Arc::new(AtomicUsize::new(0));
    let polls_bg = Arc::clone(&polls);
    svc.pr_watcher.set_test_hooks(
        Duration::from_millis(20),
        Arc::new(move |url: &str, _cwd: &str, _stop: &RunStop| {
            let n = polls_bg.fetch_add(1, Ordering::AcqRel) + 1;
            Ok(PrStatusSnapshot {
                url: url.to_owned(),
                state: "OPEN".to_owned(),
                head_sha: "abc1234".to_owned(),
                checks_state: "pending".to_owned(),
                review_decision: String::new(),
                checks_passed: 0,
                checks_pending: 1,
                checks_failed: 0,
                mergeable: "MERGEABLE".to_owned(),
                failed_checks: Vec::new(),
                review_comment_count: 0,
                updated_at_ms: i64::try_from(n).unwrap_or(1),
            })
        }),
    );

    let _ = cmd(
        &core,
        &json!({
            "op": "thread_link_pr",
            "thread_id": thread_id,
            "url": "https://github.com/org/repo/pull/99"
        }),
    );
    let _ = cmd(
        &core,
        &json!({ "op": "thread_watch_pr", "thread_id": thread_id, "enabled": true }),
    );
    assert!(svc.pr_watcher.is_running());
    // Rapid disable + re-enable before thread exits must keep polling cleanly.
    let _ = cmd(
        &core,
        &json!({ "op": "thread_watch_pr", "thread_id": thread_id, "enabled": false }),
    );
    let _ = cmd(
        &core,
        &json!({ "op": "thread_watch_pr", "thread_id": thread_id, "enabled": true }),
    );
    assert!(svc.pr_watcher.is_running());
    assert!(wait_until(Duration::from_secs(2), || {
        polls.load(Ordering::Acquire) >= 2 && svc.pr_watcher.is_running()
    }));
    let _ = cmd(
        &core,
        &json!({ "op": "thread_watch_pr", "thread_id": thread_id, "enabled": false }),
    );
    assert!(wait_until(Duration::from_secs(2), || {
        !svc.pr_watcher.is_running()
    }));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end assertion across cross-thread guard, remote bridge gating, and MCP tool catalog"
)]
fn mcp_sparks_catalog_and_artifact_cross_thread_run_id_guard() {
    use crate::core::mcp_local::{FlashLocalMcpServer, LocalMcpDeps};
    use flash_mcp::upstream::LocalMcpHandler;

    let (core, project_id, thread_id, _tmp) = make_core_with_project("mcp-sparks-and-art");
    let other_thr = cmd(
        &core,
        &json!({ "op": "thread_create", "project_id": project_id }),
    );
    let other_thread_id = other_thr["thread"]["id"].as_str().unwrap().to_owned();

    // Seed a run belonging to `other_thread_id` so cross-thread `run_id` rejection is exercised.
    {
        let mut g = crate::sync::lock(&core.agents.inner);
        g.runs.push(flash_agents::AgentRun {
            id: "run_other_thr".to_owned(),
            thread_id: other_thread_id,
            driver: flash_agents::DriverKind::Native,
            model: "local".to_owned(),
            interaction_mode: flash_agents::InteractionMode::Default,
            reasoning_effort: flash_agents::ReasoningEffort::Medium,
            status: flash_agents::RunStatus::Completed,
            prompt: "hi".to_owned(),
            error_message: None,
            input_tokens: 0,
            output_tokens: 0,
            started_at_ms: 1,
            finished_at_ms: Some(2),
        });
    }
    assert!(
        core.agents_command_json(
            &json!({
                "op": "html_render",
                "thread_id": thread_id,
                "run_id": "run_other_thr",
                "title": "Spoof",
                "html": "<p>x</p>"
            })
            .to_string()
        )
        .is_err()
    );

    // Remote-originated host bridge hides `preview_*` tools and rejects them.
    let remote_bridge = super::preview_ops::SparksHostToolBridge::new(
        Arc::downgrade(&core.agents),
        thread_id.clone(),
        String::new(),
        false,
        false,
    );
    let remote_names: Vec<String> = flash_agents::McpToolBridge::list_tools(&remote_bridge)
        .into_iter()
        .map(|t| t.tool_name)
        .collect();
    assert_eq!(remote_names, vec!["html_render".to_owned()]);
    assert!(
        flash_agents::McpToolBridge::call_tool(
            &remote_bridge,
            "flash_sparks",
            "preview_status",
            &json!({}),
            &RunStop::new(),
        )
        .is_err()
    );

    // Local MCP catalog gates write tools properly and dispatches read tools.
    let make_local = |allow_write: bool| {
        FlashLocalMcpServer::new(
            true,
            allow_write,
            LocalMcpDeps {
                clock: Arc::clone(&core.clock),
                notes: None,
                calendar: Arc::clone(&core.calendar),
                clipboard: None,
                snippets: None,
                files: None,
                windows: None,
                agents: Some(Arc::clone(&core.agents)),
            },
        )
    };
    let ro = make_local(false);
    let read_names: Vec<String> = ro.list_tools().into_iter().map(|t| t.name).collect();
    assert!(read_names.contains(&"flash_agents_html_render".to_owned()));
    assert!(read_names.contains(&"flash_agents_preview_status".to_owned()));
    assert!(!read_names.contains(&"flash_agents_pr_merge".to_owned()));
    assert!(!read_names.contains(&"flash_agents_preview_click".to_owned()));

    let rw = make_local(true);
    let write_names: Vec<String> = rw.list_tools().into_iter().map(|t| t.name).collect();
    assert!(write_names.contains(&"flash_agents_pr_merge".to_owned()));
    assert!(write_names.contains(&"flash_agents_pr_ci_rerun".to_owned()));
    assert!(write_names.contains(&"flash_agents_preview_click".to_owned()));

    let rendered = ro
        .call_tool(
            "flash_agents_html_render",
            &json!({ "thread_id": thread_id, "title": "MCP Card", "html": "<b>ok</b>" }),
        )
        .expect("flash_agents_html_render");
    assert_eq!(rendered["isError"], json!(false));

    let preview = ro
        .call_tool(
            "flash_agents_preview_status",
            &json!({ "thread_id": thread_id }),
        )
        .expect("flash_agents_preview_status");
    assert_eq!(preview["isError"], json!(false));
    assert!(
        preview["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("false")
    );
}

#[test]
fn pr_ops_parses_legacy_status_context_checks() {
    let raw = json!({
        "state": "OPEN",
        "headRefOid": "abcdef1234567",
        "statusCheckRollup": [
            { "context": "ci/build", "state": "FAILURE" },
            { "context": "ci/lint", "state": "SUCCESS" },
            { "context": "ci/e2e", "state": "PENDING" }
        ]
    });
    let snap = super::pr_ops::parse_gh_pr_snapshot("https://github.com/org/repo/pull/8", &raw, 5);
    assert_eq!(snap.checks_passed, 1);
    assert_eq!(snap.checks_pending, 1);
    assert_eq!(snap.checks_failed, 1);
    assert_eq!(snap.failed_checks, vec!["ci/build".to_owned()]);
    assert_eq!(snap.checks_state, "failure");
}
