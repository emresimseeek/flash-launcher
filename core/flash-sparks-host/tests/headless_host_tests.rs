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
    assert_eq!(parse_args(["start", "--help"]), Ok(HostCommand::Help));
    assert_eq!(parse_args(["status", "--help"]), Ok(HostCommand::Help));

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
    assert!(parse_args(["start", "--endpoint-url", "ftp://bad.host"]).is_err());
    assert!(parse_args(["start", "--endpoint-url", "http://public.example.com"]).is_err());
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

    // Max-length 256-byte valid key succeeds (BLAKE3 hashed filename stays 68 bytes).
    let long_key = "k".repeat(256);
    store
        .secret_write(&long_key, b"max-key-secret")
        .expect("write 256-byte key");
    assert_eq!(
        store.secret_read(&long_key),
        SecretReadResult::Found(b"max-key-secret".to_vec())
    );
    store.secret_delete(&long_key).expect("delete long key");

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

    // Non-directory file at `<data_dir>/secrets` must be rejected by `open()`.
    let bad_dir = scratch.path().join("bad-secrets-parent");
    std::fs::create_dir_all(&bad_dir).expect("create bad parent");
    std::fs::write(bad_dir.join("secrets"), b"not-a-dir").expect("create regular file");
    assert!(FileSecretStore::open(&bad_dir).is_err());
}

#[test]
fn offline_status_is_readonly_and_console_handles_quoted_paths() {
    let scratch = Scratch::new("sparks-host", "console-readonly");
    let missing_dir = scratch.path().join("does-not-exist");
    let missing_msg = offline_status_summary(&missing_dir).expect("missing offline status");
    assert!(missing_msg.contains("uninitialized"));
    assert!(!missing_dir.exists());

    let host_data = scratch.path().join("host-data");
    let repo_dir = scratch.path().join("base-repo");
    std::fs::create_dir_all(&repo_dir).expect("create repo dir");
    let args = StartArgs {
        data_dir: host_data.clone(),
        port: 0,
        projects: vec![repo_dir],
        share_sessions: true,
        ..StartArgs::default()
    };
    let mut host = HeadlessHost::start(&args).expect("boot headless host");

    // Offline status runs strictly read-only even while HeadlessHost is live.
    let live_readonly = offline_status_summary(&host_data).expect("live read-only status");
    assert!(live_readonly.contains("1 local project(s)"));

    // Quoted paths with spaces work in `add "..."`.
    let spaced_repo = scratch.path().join("spaced repo name");
    std::fs::create_dir_all(&spaced_repo).expect("create spaced repo");
    let add_out = host
        .execute_console_line(&format!("add \"{}\"", spaced_repo.display()))
        .expect("add quoted spaced path");
    assert!(matches!(add_out, ConsoleOutcome::Output(s) if s.contains("spaced repo name")));

    host.shutdown();
    drop(host);
    let after = offline_status_summary(&host_data).expect("offline status after shutdown");
    assert!(after.contains("2 local project(s)"));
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

    // Client pairs via flash-link:// and AUTOMATICALLY inherits share_local_sessions=true from
    // `--share-sessions` without needing any manual console `share` command.
    let synced = cmd(
        &client,
        &json!({
            "op": "env_sync_sessions",
            "environment_id": client_env_id,
        }),
    );
    assert_eq!(synced["share_local_sessions"], json!(true));
    assert_eq!(synced["synced_threads"], json!(1));

    // Console parser handles consecutive whitespace cleanly (`share  <id>  off` / `on`).
    let host_state_after = host.state().expect("host state after pair");
    let inbound_peer_id = host_state_after["environments"][0]["id"]
        .as_str()
        .expect("inbound peer id")
        .to_owned();
    let share_off = host
        .execute_console_line(&format!("share   {inbound_peer_id}   off"))
        .expect("share off with consecutive spaces");
    assert!(
        matches!(share_off, ConsoleOutcome::Output(s) if s.contains("share_local_sessions=off"))
    );
    let share_on = host
        .execute_console_line(&format!("share\t {inbound_peer_id}\t on"))
        .expect("share on with tabs/spaces");
    assert!(matches!(share_on, ConsoleOutcome::Output(s) if s.contains("share_local_sessions=on")));

    let client_state: JsonValue =
        serde_json::from_str(&client.agents_state_json().expect("client state")).expect("json");
    let mirrored = client_state["inbox"]
        .as_array()
        .expect("inbox")
        .iter()
        .find(|t| t["remote_thread_id"].as_str() == Some(host_tid.as_str()))
        .expect("VPS thread mirrored on client");
    assert_eq!(mirrored["title"], json!("VPS Build Pipeline"));

    assert_eq!(
        host.execute_console_line("quit").expect("quit"),
        ConsoleOutcome::Quit
    );
    host.shutdown();
    drop(host);

    let offline = offline_status_summary(&host_data).expect("offline status");
    assert!(offline.contains("1 local project(s)"));
    assert!(offline.contains("1 paired peer(s)"));
}
