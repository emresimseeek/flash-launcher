//! Integration tests for `flash-sparks-host`: `0600` file-backed keystore, CLI parsing,
//! headless daemon startup, two-node E2EE `flash-link://` pairing, T3 Connect full session sync,
//! interactive console commands, and clean shutdown.
#![expect(clippy::expect_used, reason = "integration test assertions")]

use std::path::PathBuf;
use std::sync::Arc;

use flash_core::{Core, CoreConfig, HostServices, SECRET_VALUE_BYTES, SecretReadResult};
use flash_sparks_host::{
    ConsoleOutcome, FileSecretStore, HeadlessHost, HostCommand, StartArgs, offline_status_summary,
    parse_args,
};
use flash_testkit::Scratch;
use serde_json::{Value as JsonValue, json};

fn cmd(core: &Core, payload: &JsonValue) -> JsonValue {
    let raw = core
        .agents_command_json(&payload.to_string())
        .expect("agents command must succeed");
    serde_json::from_str(&raw).expect("valid JSON reply")
}

#[test]
fn cli_parser_handles_start_status_and_errors() {
    assert_eq!(parse_args(Vec::<String>::new()), Ok(HostCommand::Help));
    assert_eq!(parse_args(["--version"]), Ok(HostCommand::Version));

    let parsed = parse_args([
        "start",
        "--data-dir",
        "/tmp/sparks-host",
        "--port",
        "9001",
        "--tailscale-serve",
        "--tailscale-port",
        "19443",
        "--endpoint-url",
        "https://vps.example.ts.net:19443",
        "--project",
        "/srv/repo-a",
        "--project",
        "/srv/repo-b",
        "--share-sessions",
        "--print-flash-link",
        "--non-interactive",
    ])
    .expect("valid start args");
    assert_eq!(
        parsed,
        HostCommand::Start(StartArgs {
            data_dir: PathBuf::from("/tmp/sparks-host"),
            port: 9001,
            tailscale_serve: true,
            tailscale_port: 19443,
            endpoint_url: Some("https://vps.example.ts.net:19443".to_owned()),
            projects: vec![PathBuf::from("/srv/repo-a"), PathBuf::from("/srv/repo-b")],
            share_sessions: true,
            print_flash_link: true,
            non_interactive: true,
        })
    );

    assert!(parse_args(["start", "--port", "not-a-number"]).is_err());
    assert!(parse_args(["unknown"]).is_err());
}

#[test]
fn file_secret_store_roundtrip_limits_and_unix_permissions() {
    let scratch = Scratch::new("sparks-host", "keystore");
    let store = FileSecretStore::open(scratch.path()).expect("open keystore");

    assert_eq!(store.secret_read("missing.key"), SecretReadResult::NotFound);

    store
        .secret_write("sparks.remote.identity", b"super-secret-bytes")
        .expect("write secret");
    assert_eq!(
        store.secret_read("sparks.remote.identity"),
        SecretReadResult::Found(b"super-secret-bytes".to_vec())
    );

    // Overwrite replaces atomically.
    store
        .secret_write("sparks.remote.identity", b"rotated-secret")
        .expect("overwrite secret");
    assert_eq!(
        store.secret_read("sparks.remote.identity"),
        SecretReadResult::Found(b"rotated-secret".to_vec())
    );

    // Enforce SECRET_VALUE_BYTES ceiling and invalid key rejection.
    let too_big = vec![0xAB_u8; SECRET_VALUE_BYTES + 1];
    assert!(store.secret_write("sparks.big", &too_big).is_err());
    assert!(store.secret_write("", b"x").is_err());
    assert!(store.secret_write("bad key with spaces", b"x").is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let dir_mode = std::fs::metadata(store.dir())
            .expect("dir meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        for entry in std::fs::read_dir(store.dir()).expect("read secrets dir") {
            let path = entry.expect("entry").path();
            let mode = std::fs::metadata(&path)
                .expect("file meta")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    store
        .secret_delete("sparks.remote.identity")
        .expect("delete secret");
    assert_eq!(
        store.secret_read("sparks.remote.identity"),
        SecretReadResult::NotFound
    );
    // Deleting missing key is idempotent.
    store
        .secret_delete("sparks.remote.identity")
        .expect("idempotent delete");
}

#[test]
fn headless_host_pairs_with_client_syncs_t3_connect_sessions_and_shuts_down() {
    let scratch = Scratch::new("sparks-host", "e2e");
    let host_data = scratch.path().join("host-data");
    let client_data = scratch.path().join("client-data");
    let repo_dir = scratch.path().join("vps-repo");
    std::fs::create_dir_all(&repo_dir).expect("create repo dir");

    let args = StartArgs {
        data_dir: host_data.clone(),
        port: 0,
        projects: vec![repo_dir],
        share_sessions: true,
        ..StartArgs::default()
    };
    let mut host = HeadlessHost::start(&args).expect("boot headless host");

    // Verify status banner and console projects/peers commands.
    let banner = host.format_status_banner().expect("status banner");
    assert!(banner.contains("running"));
    assert!(banner.contains("1 local project(s)"));

    let host_state = host.state().expect("host state");
    let host_proj_id = host_state["projects"][0]["id"]
        .as_str()
        .expect("registered project id")
        .to_owned();
    let host_thread = host
        .command(&json!({
            "op": "thread_create",
            "project_id": host_proj_id,
            "title": "VPS Build Pipeline",
            "worktree_mode": "in_place",
            "interaction_mode": "plan",
        }))
        .expect("create host thread");
    let host_tid = host_thread["thread"]["id"]
        .as_str()
        .expect("host thread id")
        .to_owned();

    // Generate single-use 5-min flash-link:// and pair a separate client Core over E2EE.
    let link = host.generate_flash_link(None).expect("generate flash-link");
    let flash_link = link["flash_link"].as_str().expect("flash_link string");
    assert!(flash_link.starts_with("flash-link://pair/v1?"));

    let client_ks = FileSecretStore::open(&client_data).expect("client keystore");
    let client = Core::new(CoreConfig {
        data_dir: client_data,
        agents: true,
        host_services: Some(Arc::new(client_ks)),
        ..Default::default()
    })
    .expect("boot client core");

    let paired = cmd(
        &client,
        &json!({
            "op": "env_pair_link",
            "flash_link": flash_link,
            "label": "Linux VPS",
        }),
    );
    let client_env_id = paired["environment"]["id"]
        .as_str()
        .expect("paired env id")
        .to_owned();

    // Console `peers` lists the newly paired client; `share <id> on` enables T3 Connect sharing.
    let host_state_after = host.state().expect("host state after pair");
    let inbound_peer_id = host_state_after["environments"][0]["id"]
        .as_str()
        .expect("inbound peer id")
        .to_owned();
    let share_out = host
        .execute_console_line(&format!("share {inbound_peer_id} on"))
        .expect("share command");
    assert!(
        matches!(share_out, ConsoleOutcome::Output(s) if s.contains("share_local_sessions=on"))
    );

    // Client syncs sessions from headless host and sees the VPS thread mirrored.
    let synced = cmd(
        &client,
        &json!({
            "op": "env_sync_sessions",
            "environment_id": client_env_id,
        }),
    );
    assert_eq!(synced["share_local_sessions"], json!(true));
    assert_eq!(synced["synced_threads"], json!(1));

    let client_state: JsonValue =
        serde_json::from_str(&client.agents_state_json().expect("client state")).expect("json");
    let mirrored = client_state["inbox"]
        .as_array()
        .expect("inbox")
        .iter()
        .find(|t| t["remote_thread_id"].as_str() == Some(host_tid.as_str()))
        .expect("VPS thread mirrored on client");
    assert_eq!(mirrored["title"], json!("VPS Build Pipeline"));

    // Console quit + graceful shutdown.
    assert_eq!(
        host.execute_console_line("quit").expect("quit"),
        ConsoleOutcome::Quit
    );
    host.shutdown();
    drop(host);

    // Offline status inspects persisted store cleanly.
    let offline = offline_status_summary(&host_data).expect("offline status");
    assert!(offline.contains("1 local project(s)"));
    assert!(offline.contains("1 paired peer(s)"));
}
