//! Comprehensive unit and real loopback end-to-end tests for Flash Sparks remote environments.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_plugin_host::secret::SecretBytes;
use serde_json::{Value, json};

use crate::AgentError;
use crate::remote::{
    FlashLinkBundle, HostPairingCoordinator, MachineIdentity, OutboxRecord, PairDecisionState,
    PeerHttpClient, PeerKeyMaterial, RemoteClientConfig, RemoteHostConfig, RemoteRpcHandler,
    RemoteSparksServer, RemoteSseEvent, RemoteSseSubscriber, SlidingReplayWindow,
    client_begin_sas_pair, client_finish_sas_pair, client_reveal_sas_pair, is_cgnat_ipv4,
    normalize_git_remote_url, parse_quicktunnel_url, parse_tailscale_serve_status_json,
    parse_tailscale_status_json, validate_endpoint_url,
};

type RecordedSecret = (String, String, String, Vec<u8>);

struct TestHandler {
    outbox: Mutex<Vec<OutboxRecord>>,
    received_secrets: Mutex<Vec<RecordedSecret>>,
    paired_peers: Mutex<Vec<String>>,
    revoked_peers: Mutex<Vec<String>>,
}

impl TestHandler {
    fn new() -> Self {
        Self {
            outbox: Mutex::new(Vec::new()),
            received_secrets: Mutex::new(Vec::new()),
            paired_peers: Mutex::new(Vec::new()),
            revoked_peers: Mutex::new(Vec::new()),
        }
    }

    fn push_outbox(&self, rec: OutboxRecord) {
        self.outbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(rec);
    }
}

impl RemoteRpcHandler for TestHandler {
    fn handle_rpc(&self, peer_env_id: &str, command: Value) -> Result<Value, AgentError> {
        let op = command.get("op").and_then(Value::as_str).unwrap_or("");
        match op {
            "echo" => Ok(json!({
                "peer": peer_env_id,
                "echo": command.get("msg").cloned().unwrap_or(Value::Null),
            })),
            _ => Err(AgentError::InvalidInput("unknown_op".into())),
        }
    }

    fn handle_secret(
        &self,
        peer_env_id: &str,
        run_id: &str,
        request_id: &str,
        secret: SecretBytes,
    ) -> Result<bool, AgentError> {
        self.received_secrets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((
                peer_env_id.to_owned(),
                run_id.to_owned(),
                request_id.to_owned(),
                secret.as_bytes().to_vec(),
            ));
        Ok(true)
    }

    fn replay_outbox(&self, _peer_env_id: &str, since_seq: i64) -> Vec<OutboxRecord> {
        self.outbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|r| r.outbox_seq > since_seq)
            .cloned()
            .collect()
    }

    fn on_peer_paired(&self, peer: &PeerKeyMaterial, _client_name: &str, _client_os: &str) {
        self.paired_peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(peer.peer_env_id.clone());
    }

    fn on_peer_revoked(&self, peer_env_id: &str) {
        self.revoked_peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(peer_env_id.to_owned());
    }
}

#[test]
fn normalize_git_remote_strips_credentials_and_schemes() {
    assert_eq!(
        normalize_git_remote_url("git@github.com:EmreSimseeek/flash-launcher.git").as_deref(),
        Some("github.com/emresimseeek/flash-launcher")
    );
    assert_eq!(
        normalize_git_remote_url("https://user:ghp_secret@github.com/EmreSimseeek/flash-launcher/")
            .as_deref(),
        Some("github.com/emresimseeek/flash-launcher")
    );
    assert_eq!(
        normalize_git_remote_url("ssh://git@gitlab.company.com:2222/Team/Sub/Repo.git").as_deref(),
        Some("gitlab.company.com/team/sub/repo")
    );
    assert_eq!(normalize_git_remote_url("not-a-url"), None);
    assert_eq!(normalize_git_remote_url("https://github.com/a/../b"), None);
}

#[test]
fn endpoint_url_validator_allows_tailscale_https_and_blocks_imds_and_public_http() {
    assert!(validate_endpoint_url("https://emre-pc.tail1234.ts.net:18443").is_ok());
    assert!(validate_endpoint_url("http://100.101.102.103:8139").is_ok());
    assert!(validate_endpoint_url("http://127.0.0.1:8139").is_ok());
    assert!(validate_endpoint_url("http://192.168.1.44:8139").is_ok());
    assert!(validate_endpoint_url("https://foo-bar.trycloudflare.com").is_ok());

    assert!(validate_endpoint_url("http://169.254.169.254/latest/meta-data").is_err());
    assert!(validate_endpoint_url("https://169.254.169.254").is_err());
    assert!(validate_endpoint_url("http://example.com:8139").is_err());
    assert!(validate_endpoint_url("https://user:pass@emre-pc.ts.net").is_err());
    assert!(validate_endpoint_url("ftp://127.0.0.1:21").is_err());
}

#[test]
fn sliding_replay_window_blocks_duplicates_and_stale_sequences() {
    let mut w = SlidingReplayWindow::default();
    assert!(w.check_and_mark(0));
    assert!(!w.check_and_mark(0));
    assert!(w.check_and_mark(2));
    assert!(w.check_and_mark(1));
    assert!(!w.check_and_mark(1));
    assert!(w.check_and_mark(70));
    assert!(!w.check_and_mark(5)); // 70 - 5 >= 64 -> stale
    assert!(w.check_and_mark(7)); // 70 - 7 == 63 -> in window
    assert!(!w.check_and_mark(7));
}

#[test]
fn vaudenay_committed_sas_pairing_matches_and_rejects_commit_tampering() {
    let host_id = MachineIdentity::generate().unwrap();
    let client_id = MachineIdentity::generate().unwrap();
    let now = 1_700_000_000_000i64;

    let mut coord = HostPairingCoordinator::new("Windows PC", "windows");
    coord.open_window(now);

    let (commit_req, mut pending) =
        client_begin_sas_pair(&client_id, "MacBook Pro", "macos").unwrap();
    let challenge = coord.handle_commit(&host_id, &commit_req, now).unwrap();
    let reveal = client_reveal_sas_pair(&client_id, &mut pending, &challenge, None, None).unwrap();

    // Tampered reveal N_C must fail Vaudenay commitment check!
    let mut bad_reveal = reveal.clone();
    bad_reveal.n_c = crate::remote::encoding::b64url_encode(&[9u8; 32]);
    let mut coord_bad = HostPairingCoordinator::new("Windows PC", "windows");
    coord_bad.open_window(now);
    let _ = coord_bad.handle_commit(&host_id, &commit_req, now).unwrap();
    assert!(coord_bad.handle_reveal(&host_id, &bad_reveal, now).is_err());

    // Valid reveal produces identical visual SAS on both machines!
    let (status_pending, auto) = coord.handle_reveal(&host_id, &reveal, now).unwrap();
    assert_eq!(status_pending.state, PairDecisionState::Pending);
    assert!(auto.is_none());

    let views = coord.pending_approvals(now);
    assert_eq!(views.len(), 1);
    assert_eq!(Some(views[0].sas_code.as_str()), pending.sas_code());
    assert_eq!(Some(views[0].sas_code_8.as_str()), pending.sas_code_8());

    let (host_peer_material, cname, cos) = coord
        .approve_pending(&host_id, &commit_req.pair_id, now + 500)
        .unwrap();
    assert_eq!(cname, "MacBook Pro");
    assert_eq!(cos, "macos");

    let status_ok = coord.handle_status(&commit_req.pair_id, now + 600);
    let client_peer_material = client_finish_sas_pair(pending, &status_ok).unwrap();

    assert_eq!(
        host_peer_material.pairing_secret.as_bytes(),
        client_peer_material.pairing_secret.as_bytes()
    );
    assert_eq!(host_peer_material.peer_env_id, client_id.env_id());
    assert_eq!(client_peer_material.peer_env_id, host_id.env_id());

    // Roundtrip serialization stays well below Windows 2048 B Credential Manager limit.
    let serialized = client_peer_material.to_secret_json().unwrap();
    assert!(serialized.len() < 512);
    let restored = PeerKeyMaterial::from_secret_json(&serialized).unwrap();
    assert_eq!(restored.peer_env_id, client_peer_material.peer_env_id);
    assert_eq!(
        restored.pairing_secret.as_bytes(),
        client_peer_material.pairing_secret.as_bytes()
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "single sequential end-to-end loopback scenario covering pairing, RPC, secret ratchet, SSE replay, and revocation"
)]
fn loopback_end_to_end_flash_link_rpc_secret_ratchet_sse_and_revocation() {
    let host_id = Arc::new(MachineIdentity::generate().unwrap());
    let client_id = Arc::new(MachineIdentity::generate().unwrap());
    let handler = Arc::new(TestHandler::new());

    let mut server = RemoteSparksServer::start(RemoteHostConfig {
        port: 0,
        host_name: "Windows PC".into(),
        host_os: "windows".into(),
        identity: Arc::clone(&host_id),
        initial_peers: Vec::new(),
        handler: Arc::clone(&handler) as Arc<dyn RemoteRpcHandler>,
    })
    .unwrap();
    let base_url = server.loopback_url();
    assert!(PeerHttpClient::ping_health(&base_url).unwrap());

    // 1. One-paste `flash-link://` pairing + atomic single-use PSK burn.
    let (bundle, _exp) = server.generate_flash_link(&base_url).unwrap();
    let uri = bundle.to_uri();
    assert!(uri.starts_with("flash-link://pair/v1?ep="));
    let parsed_bundle = FlashLinkBundle::parse(&uri).unwrap();
    let (peer_for_client, ep, host_name, host_os) =
        PeerHttpClient::pair_with_flash_link(&parsed_bundle, &client_id, "MacBook", "macos")
            .unwrap();
    assert_eq!(ep, base_url);
    assert_eq!(host_name, "Windows PC");
    assert_eq!(host_os, "windows");

    // Reusing the same burned flash-link:// URI must fail immediately!
    assert!(
        PeerHttpClient::pair_with_flash_link(&parsed_bundle, &client_id, "MacBook", "macos")
            .is_err()
    );

    // 2. E2EE RPC roundtrip.
    let client_cfg = RemoteClientConfig {
        endpoint_url: base_url.clone(),
        local_identity: Arc::clone(&client_id),
        peer: peer_for_client.clone(),
    };
    let client = PeerHttpClient::new(client_cfg.clone()).unwrap();
    let rpc_res = client
        .call_rpc(&json!({ "op": "echo", "msg": "hello_from_mac" }))
        .unwrap();
    assert!(rpc_res.ok);
    assert_eq!(rpc_res.result["echo"], "hello_from_mac");
    assert_eq!(rpc_res.result["peer"], client_id.env_id());

    // 3. Dedicated padded secret delivery + post-secret ratchet across multiple secrets.
    assert!(
        client
            .submit_secret(
                "run_1",
                "req_1",
                &SecretBytes::from_slice(b"super-secret-1"),
            )
            .unwrap()
    );
    assert!(
        client
            .submit_secret(
                "run_1",
                "req_2",
                &SecretBytes::from_slice(b"super-secret-2"),
            )
            .unwrap()
    );
    {
        let secrets = handler
            .received_secrets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(secrets.len(), 2);
        assert_eq!(secrets[0].3, b"super-secret-1");
        assert_eq!(secrets[1].3, b"super-secret-2");
    }

    // Subsequent normal RPC continues cleanly after secret ratcheting!
    let rpc_after = client
        .call_rpc(&json!({ "op": "echo", "msg": "after_secret" }))
        .unwrap();
    assert!(rpc_after.ok);
    assert_eq!(rpc_after.result["echo"], "after_secret");

    // 4. Durable SSE outbox replay (`since_seq = 1` skips seq 1, replays seq 2, then tails seq 3).
    handler.push_outbox(OutboxRecord {
        outbox_seq: 1,
        kind: "run_event".into(),
        payload: json!({ "n": 1 }),
    });
    handler.push_outbox(OutboxRecord {
        outbox_seq: 2,
        kind: "run_terminal".into(),
        payload: json!({ "n": 2 }),
    });

    let seen: Arc<Mutex<Vec<i64>>> = Arc::new(Mutex::new(Vec::new()));
    let disconnected = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen_cb = Arc::clone(&seen);
    let disc_cb = Arc::clone(&disconnected);
    let mut sub = RemoteSseSubscriber::start(client_cfg, 1, move |ev| match ev {
        RemoteSseEvent::Record(rec) => {
            seen_cb
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(rec.outbox_seq);
        }
        RemoteSseEvent::Disconnected { .. } => {
            disc_cb.store(true, std::sync::atomic::Ordering::Release);
        }
        RemoteSseEvent::Connected => {}
    })
    .unwrap();

    // Wait for seq 2 replay.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let len = seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        if len >= 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(
        *seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        vec![2]
    );

    // Publish live event seq 3.
    server.publish_event(
        Some(client_id.env_id()),
        &OutboxRecord {
            outbox_seq: 3,
            kind: "child_completed".into(),
            payload: json!({ "n": 3 }),
        },
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if sub.last_seq() >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(sub.last_seq(), 3);

    // 5. Instant peer revocation kicks active SSE stream & rejects cached RPC session!
    server.revoke_peer(client_id.env_id());
    assert!(
        client
            .call_rpc(&json!({ "op": "echo", "msg": "must_fail" }))
            .is_err()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && !disconnected.load(std::sync::atomic::Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(disconnected.load(std::sync::atomic::Ordering::Acquire));

    sub.stop_and_join();
    server.stop();
}

#[test]
fn tailscale_and_cloudflared_parsers_handle_real_shapes_defensively() {
    let ts_json = r#"{
        "BackendState": "Running",
        "CertDomains": ["emre-pc.tail99a.ts.net."],
        "Self": {
            "HostName": "emre-pc",
            "DNSName": "emre-pc.tail99a.ts.net.",
            "TailscaleIPs": ["100.88.12.34", "fd7a:115c:a1e0::1"]
        },
        "Peer": {
            "nodekey:abc": {
                "HostName": "macbook",
                "DNSName": "macbook.tail99a.ts.net.",
                "OS": "macOS",
                "TailscaleIPs": ["100.88.12.99"],
                "Online": true
            },
            "nodekey:def": {
                "HostName": "offline-box",
                "DNSName": null,
                "OS": "linux",
                "TailscaleIPs": null,
                "Online": false
            }
        }
    }"#;
    let parsed = parse_tailscale_status_json(ts_json).unwrap();
    assert!(parsed.running);
    assert_eq!(parsed.self_ipv4.as_deref(), Some("100.88.12.34"));
    assert_eq!(
        parsed.self_dns_name.as_deref(),
        Some("emre-pc.tail99a.ts.net")
    );
    assert_eq!(parsed.peers.len(), 2);
    assert!(parsed.peers[0].online);
    assert_eq!(parsed.peers[0].hostname, "macbook");

    assert!(is_cgnat_ipv4(std::net::Ipv4Addr::new(100, 64, 0, 1)));
    assert!(is_cgnat_ipv4(std::net::Ipv4Addr::new(100, 127, 255, 254)));
    assert!(!is_cgnat_ipv4(std::net::Ipv4Addr::new(100, 128, 0, 1)));

    let serve_private = r#"{"AllowFunnel":{"emre-pc.tail99a.ts.net:18443":false}}"#;
    let serve_funnel = r#"{"AllowFunnel":{"emre-pc.tail99a.ts.net:18443":true}}"#;
    assert!(!parse_tailscale_serve_status_json(serve_private, 18443).unwrap());
    assert!(parse_tailscale_serve_status_json(serve_funnel, 18443).unwrap());

    assert_eq!(
        parse_quicktunnel_url(r#"{"hostname":"blue-fox-42.trycloudflare.com"}"#).as_deref(),
        Some("https://blue-fox-42.trycloudflare.com")
    );
    assert_eq!(
        parse_quicktunnel_url("INF |  https://warm-sky-99.trycloudflare.com  |").as_deref(),
        Some("https://warm-sky-99.trycloudflare.com")
    );
    assert_eq!(parse_quicktunnel_url("https://evil.com/x"), None);
}

#[test]
fn endpoint_url_validator_blocks_ipv4_mapped_imds_ipv6_imds_obfuscated_and_smuggled_hosts() {
    for bad in [
        "https://[::ffff:169.254.169.254]",
        "https://[::ffff:0.0.0.0]",
        "https://[::ffff:224.0.0.1]",
        "http://[fd00:ec2::254]",
        "https://[fd00:ec2::254]",
        "https://2852039166",
        "https://0xa9fea9fe",
        "https://169.254.169.254.",
        "https://[fe80::1%25en0]",
        "http://[::1]evil.com:80",
        "http://[::1]\\evil.com",
        "http://127.0.0.1:notaport",
        "http://127.0.0.1:0",
    ] {
        assert!(
            validate_endpoint_url(bad).is_err(),
            "expected SSRF/authority rejection for {bad}"
        );
    }
}

#[test]
fn http_parser_hardening_rejects_origin_header_overflow_smuggling_and_bad_routes() {
    use std::fmt::Write as _;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let host_id = Arc::new(MachineIdentity::generate().unwrap());
    let handler = Arc::new(TestHandler::new());
    let mut server = RemoteSparksServer::start(RemoteHostConfig {
        port: 0,
        host_name: "Hardened".into(),
        host_os: "macos".into(),
        identity: host_id,
        initial_peers: Vec::new(),
        handler: handler as Arc<dyn RemoteRpcHandler>,
    })
    .unwrap();
    let addr = server.local_addr();

    let send_raw = |raw: &str| -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp
    };

    // Empty `Origin:` must still return 403.
    let r1 = send_raw("GET /sparks/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin:\r\n\r\n");
    assert!(r1.starts_with("HTTP/1.1 403"), "got: {r1}");

    // >64 headers with `Origin:` at line 66 must return 431 (never silently truncate).
    let mut many = String::from("GET /sparks/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\n");
    for i in 0..65 {
        let _ = write!(many, "X-Pad-{i}: v\r\n");
    }
    many.push_str("Origin: https://evil.example\r\n\r\n");
    let r2 = send_raw(&many);
    assert!(r2.starts_with("HTTP/1.1 431"), "got: {r2}");

    // Transfer-Encoding must be rejected with 501.
    let r3 = send_raw(
        "POST /sparks/v1/rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n\r\n",
    );
    assert!(r3.starts_with("HTTP/1.1 501"), "got: {r3}");

    // Duplicate Content-Length must be rejected with 400.
    let r4 = send_raw(
        "POST /sparks/v1/rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
    );
    assert!(r4.starts_with("HTTP/1.1 400"), "got: {r4}");

    // `/sparks/v1/runs/secret` must NOT strip into `run_id = "secret"` (404).
    let r5 = send_raw(
        "POST /sparks/v1/runs/secret HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}",
    );
    assert!(r5.starts_with("HTTP/1.1 404"), "got: {r5}");

    server.stop();
}

#[test]
fn sse_subscriber_stop_and_join_returns_promptly_while_idle() {
    let host_id = Arc::new(MachineIdentity::generate().unwrap());
    let client_id = Arc::new(MachineIdentity::generate().unwrap());
    let handler = Arc::new(TestHandler::new());
    let mut server = RemoteSparksServer::start(RemoteHostConfig {
        port: 0,
        host_name: "IdleHost".into(),
        host_os: "windows".into(),
        identity: Arc::clone(&host_id),
        initial_peers: Vec::new(),
        handler: handler as Arc<dyn RemoteRpcHandler>,
    })
    .unwrap();
    let base_url = server.loopback_url();
    let (bundle, _) = server.generate_flash_link(&base_url).unwrap();
    let (peer, _, _, _) =
        PeerHttpClient::pair_with_flash_link(&bundle, &client_id, "Mac", "macos").unwrap();

    let connected = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let disconnected = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let received_after_idle = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let conn_cb = Arc::clone(&connected);
    let disc_cb = Arc::clone(&disconnected);
    let recv_cb = Arc::clone(&received_after_idle);
    let client_env = client_id.env_id().to_owned();
    let mut sub = RemoteSseSubscriber::start(
        RemoteClientConfig {
            endpoint_url: base_url,
            local_identity: client_id,
            peer,
        },
        0,
        move |ev| match ev {
            RemoteSseEvent::Connected => {
                conn_cb.store(true, std::sync::atomic::Ordering::Release);
            }
            RemoteSseEvent::Disconnected { .. } => {
                disc_cb.store(true, std::sync::atomic::Ordering::Release);
            }
            RemoteSseEvent::Record(rec) if rec.outbox_seq == 42 => {
                recv_cb.store(true, std::sync::atomic::Ordering::Release);
            }
            RemoteSseEvent::Record(_) => {}
        },
    )
    .unwrap();

    let wait_conn = Instant::now() + Duration::from_secs(3);
    while Instant::now() < wait_conn && !connected.load(std::sync::atomic::Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(connected.load(std::sync::atomic::Ordering::Acquire));

    // Remain idle past two 500ms body poll intervals: must NOT spuriously disconnect!
    std::thread::sleep(Duration::from_millis(1_200));
    assert!(
        !disconnected.load(std::sync::atomic::Ordering::Acquire),
        "idle SSE stream spuriously disconnected during 500ms poll window"
    );

    // Confirm the same stream still delivers live events after idling!
    server.publish_event(
        Some(&client_env),
        &OutboxRecord {
            outbox_seq: 42,
            kind: "after_idle".into(),
            payload: json!({ "ok": true }),
        },
    );
    let wait_ev = Instant::now() + Duration::from_secs(3);
    while Instant::now() < wait_ev
        && !received_after_idle.load(std::sync::atomic::Ordering::Acquire)
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(received_after_idle.load(std::sync::atomic::Ordering::Acquire));

    let stop_started = Instant::now();
    sub.stop_and_join();
    assert!(
        stop_started.elapsed() < Duration::from_secs(3),
        "stop_and_join blocked too long: {:?}",
        stop_started.elapsed()
    );
    server.stop();
}
