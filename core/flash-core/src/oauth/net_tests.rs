//! Integration, idle-cost, and secret-redaction tests for `flash-core::oauth`.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_testkit::Scratch;

use crate::clock::CoreClock;

fn advance_clock_s(clock: &CoreClock, secs: i64) {
    clock.set_fake(clock.now_ms() + secs * 1000);
}
use crate::cloud::{HostServices, HostStatus, Origin, SECRET_VALUE_BYTES, SecretReadResult};

use super::callback::active_listener_count;
use super::grants::{GrantIndexEntry, client_fingerprint, load_index, save_index};
use super::outcome::{GrantError, OAUTH_FLAG_REVOKE_UNREACHED, OAuthReason, OAuthState};
use super::service::{AuthorizationProgress, GrantSpec, OAuthService};
use super::store::TokenValue;
use super::testing::{FakeAuthBehavior, FakeAuthServer, FakeBrowser, FakeGrant, SeedGrant};

#[derive(Default)]
struct CountingHost {
    items: Mutex<HashMap<String, Vec<u8>>>,
    reads: AtomicUsize,
    writes: AtomicUsize,
    deletes: AtomicUsize,
    proxy_reads: AtomicUsize,
}

impl HostServices for CountingHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        self.reads.fetch_add(1, Ordering::AcqRel);
        match self.items.lock().expect("lock").get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
            None => SecretReadResult::NotFound,
        }
    }
    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        if value.len() > SECRET_VALUE_BYTES {
            return Err((HostStatus::TooLarge, -1));
        }
        self.writes.fetch_add(1, Ordering::AcqRel);
        self.items
            .lock()
            .expect("lock")
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }
    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.deletes.fetch_add(1, Ordering::AcqRel);
        self.items.lock().expect("lock").remove(key);
        Ok(())
    }
    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        self.proxy_reads.fetch_add(1, Ordering::AcqRel);
        Ok(String::new())
    }
}

fn wait_for_state(
    svc: &OAuthService,
    owner: &str,
    want: OAuthState,
    timeout: Duration,
) -> AuthorizationProgress {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(snap) = svc.snapshot(owner)
            && snap.state == want
        {
            return (*snap).clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {want:?}, current={:?}",
            svc.snapshot(owner)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn spotify_spec(owner: &str, client_id: Option<&str>) -> GrantSpec {
    GrantSpec {
        owner: owner.to_owned(),
        registration_id: "spotify".to_owned(),
        scopes: vec!["user-read-playback-state".to_owned()],
        user_client_id: client_id.map(str::to_owned),
        custom: None,
        developer_mode: false,
        api_origin: None,
    }
}

#[test]
fn net_oauth_code_flow_full_and_refresh_rotates() {
    let scratch = Scratch::new("oauth", "code_flow");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior::default());

    let svc = OAuthService::new(
        scratch.path().to_path_buf(),
        clock.clone(),
        Some(host.clone()),
    );
    svc.set_source_override(Some(server.base_url()));

    let spec = spotify_spec("plugin:acme/sp", Some("user_spotify_cid"));
    svc.begin(spec.clone()).expect("begin");

    let in_browser = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    assert_ne!(in_browser.open_url, "");

    let cb_status = FakeBrowser::follow(&in_browser.open_url);
    assert_eq!(cb_status, 200);

    let signed_in = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedIn,
        Duration::from_secs(3),
    );
    assert_eq!(signed_in.reason, OAuthReason::None);
    assert_eq!(signed_in.signed_in_at, 1_764_374_400);

    let tok = svc.access_token(&spec, false).expect("cached access token");
    assert_eq!(tok.access_token, "canary_access_tok_1");
    assert_eq!(host.reads.load(Ordering::Acquire), 0);

    // Advance clock past expiry so access_token triggers a rotating refresh.
    advance_clock_s(&clock, 3600);
    let refreshed = svc.access_token(&spec, false).expect("refreshed token");
    assert_eq!(refreshed.access_token, "canary_access_tok_2");
    assert!(host.writes.load(Ordering::Acquire) >= 2);
}

#[test]
fn net_oauth_declined_and_cancel_closes_listener() {
    let scratch = Scratch::new("oauth", "declined");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior {
        authorize_error: Some("access_denied".to_owned()),
        ..FakeAuthBehavior::default()
    });

    let svc = OAuthService::new(scratch.path().to_path_buf(), clock.clone(), Some(host));
    svc.set_source_override(Some(server.base_url()));

    let spec = spotify_spec("plugin:acme/sp", Some("cid_1"));
    svc.begin(spec.clone()).expect("begin");
    let in_browser = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    let _ = FakeBrowser::follow(&in_browser.open_url);
    let declined = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedOut,
        Duration::from_secs(3),
    );
    assert_eq!(declined.reason, OAuthReason::Declined);

    // Now test cancel closes listener.
    let spec2 = spotify_spec("plugin:acme/sp2", Some("cid_2"));
    svc.begin(spec2.clone()).expect("begin2");
    let in_b2 = wait_for_state(
        &svc,
        &spec2.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    let port_str = in_b2
        .open_url
        .split("127.0.0.1%3A")
        .nth(1)
        .and_then(|s| s.split('%').next())
        .expect("redirect port");
    let port: u16 = port_str.parse().expect("u16");
    svc.cancel(&spec2.owner);
    let _ = wait_for_state(
        &svc,
        &spec2.owner,
        OAuthState::SignedOut,
        Duration::from_secs(3),
    );
    assert!(
        TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            Duration::from_millis(200),
        )
        .is_err()
    );
}

#[test]
fn net_oauth_times_out_on_core_clock() {
    let scratch = Scratch::new("oauth", "timeout");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior::default());

    let svc = OAuthService::new(scratch.path().to_path_buf(), clock.clone(), Some(host));
    svc.set_source_override(Some(server.base_url()));

    let spec = spotify_spec("plugin:acme/sp", Some("cid_timeout"));
    svc.begin(spec.clone()).expect("begin");
    let _ = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    advance_clock_s(&clock, 601);
    let ended = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedOut,
        Duration::from_secs(3),
    );
    assert_eq!(ended.reason, OAuthReason::TimedOut);
}

#[test]
fn net_oauth_device_flow_pending_slow_down_and_grant() {
    let scratch = Scratch::new("oauth", "device");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior {
        device_pending_count: 2,
        device_slow_down_count: 1,
        refresh_token: None,
        expires_in: None,
        ..FakeAuthBehavior::default()
    });

    let svc = OAuthService::new(scratch.path().to_path_buf(), clock.clone(), Some(host));
    svc.set_source_override(Some(server.base_url()));

    let spec = GrantSpec {
        owner: "plugin:flash/github".to_owned(),
        registration_id: "github".to_owned(),
        scopes: vec!["repo".to_owned()],
        user_client_id: None,
        custom: None,
        developer_mode: true,
        api_origin: None,
    };
    svc.begin(spec.clone()).expect("begin device");
    let shown = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::CodeShown,
        Duration::from_secs(3),
    );
    assert_eq!(shown.user_code, "WDJB-MJHT");

    // Advance core clock through 2 pending (1s each), 1 slow_down (+5s = 6s), then grant.
    let mut expected_token_polls = 0usize;
    for step in [2i64, 2, 7, 7] {
        expected_token_polls += 1;
        advance_clock_s(&clock, step);
        let deadline = Instant::now() + Duration::from_secs(2);
        while server
            .requests()
            .iter()
            .filter(|r| r.path.ends_with("/token"))
            .count()
            < expected_token_polls
        {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for poll {expected_token_polls}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let signed_in = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedIn,
        Duration::from_secs(3),
    );
    assert_eq!(signed_in.reason, OAuthReason::None);
    let tok = svc.access_token(&spec, false).expect("long-lived tok");
    assert_eq!(tok.access_token, "canary_access_tok_1");
    assert_eq!(tok.expires_at, None);
}

#[test]
fn net_oauth_relay_row_sends_form_without_authorization_header() {
    let scratch = Scratch::new("oauth", "relay");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior::default());

    let svc = OAuthService::new(scratch.path().to_path_buf(), clock.clone(), Some(host));
    svc.set_source_override(Some(server.base_url()));

    let api_port: u16 = server
        .base_url()
        .rsplit_once(':')
        .expect("port")
        .1
        .parse()
        .expect("u16");
    let spec = GrantSpec {
        owner: "plugin:flash/notion".to_owned(),
        registration_id: "notion".to_owned(),
        scopes: vec![],
        user_client_id: None,
        custom: None,
        developer_mode: true,
        api_origin: Some(Origin {
            scheme: "http".to_owned(),
            host: "127.0.0.1".to_owned(),
            port: api_port,
        }),
    };
    svc.begin(spec.clone()).expect("begin notion");
    let in_b = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    let _ = FakeBrowser::follow(&in_b.open_url);
    let _ = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedIn,
        Duration::from_secs(3),
    );

    let token_reqs: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.path.ends_with("/token"))
        .collect();
    assert_eq!(token_reqs.len(), 1);
    assert!(!token_reqs[0].headers.contains_key("authorization"));
    assert_eq!(
        token_reqs[0].params.get("grant_type").map(String::as_str),
        Some("authorization_code")
    );
}

#[test]
fn oauth_unused_and_signed_in_idle_cost_nothing() {
    let scratch = Scratch::new("oauth", "idle");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let svc = OAuthService::new(scratch.path().to_path_buf(), clock, Some(host.clone()));
    assert!(!svc.index_was_loaded());
    assert_eq!(host.reads.load(Ordering::Acquire), 0);
    assert_eq!(host.proxy_reads.load(Ordering::Acquire), 0);

    // Seed a grant and evaluate: reads index only, never reads keychain or proxy.
    FakeGrant::seed(
        scratch.path(),
        host.as_ref(),
        &SeedGrant {
            grant_id: "0123456789abcdef0123456789abcdef",
            owner: "plugin:acme/sp",
            registration: "spotify",
            client_id: "cid_idle",
            scopes: "user-read-playback-state",
            token: TokenValue::Refresh("rt_idle".into()),
        },
    );
    let spec = spotify_spec("plugin:acme/sp", Some("cid_idle"));
    let progress = svc.evaluate(&spec);
    assert_eq!(progress.state, OAuthState::SignedIn);
    assert_eq!(host.reads.load(Ordering::Acquire), 0);
    assert_eq!(host.proxy_reads.load(Ordering::Acquire), 0);
    assert_eq!(active_listener_count(), 0);

    // Remove grant without revoke endpoint -> sets REVOKE_UNREACHED and deletes keychain items.
    svc.remove_blocking(&spec);
    let after = svc.snapshot(&spec.owner).expect("snap");
    assert_eq!(after.state, OAuthState::SignedOut);
    assert_ne!(after.flags & OAUTH_FLAG_REVOKE_UNREACHED, 0);
    assert!(host.deletes.load(Ordering::Acquire) >= 4);
}

#[test]
fn removing_entry_in_index_is_finished_on_first_evaluate() {
    let scratch = Scratch::new("oauth", "finish_removing");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());

    let mut idx = load_index(scratch.path()).index;
    assert!(idx.upsert(GrantIndexEntry {
        id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
        owner: "plugin:acme/sp".to_owned(),
        registration: "spotify".to_owned(),
        client: client_fingerprint("cid_1"),
        scopes: "user-read-playback-state".to_owned(),
        requested_scopes: "user-read-playback-state".to_owned(),
        signed_in_at: 1_764_374_400,
        removing: true,
        scopes_partial: false,
        development: false,
    }));
    save_index(scratch.path(), &idx).expect("save");

    let svc = OAuthService::new(scratch.path().to_path_buf(), clock, Some(host.clone()));
    let spec = spotify_spec("plugin:acme/sp", Some("cid_1"));
    let snap = svc.evaluate(&spec);
    assert_eq!(snap.state, OAuthState::SignedOut);
    assert_eq!(load_index(scratch.path()).index.grants.len(), 0);
    assert!(host.deletes.load(Ordering::Acquire) >= 4);
}

#[test]
fn oauth_debug_redacts_all_secret_holding_types() {
    let progress = AuthorizationProgress {
        state: OAuthState::CodeShown,
        open_url: "https://example.com/auth?state=canary_state".to_owned(),
        user_code: "CANARY-CODE".to_owned(),
        ..AuthorizationProgress::default()
    };
    let dbg = format!("{progress:?}");
    assert!(!dbg.contains("canary_state"));
    assert!(!dbg.contains("CANARY-CODE"));
    assert!(dbg.contains("***"));

    let tok = super::AccessToken {
        access_token: "canary_access_secret".to_owned(),
        expires_at: Some(1234),
        scopes: vec!["canary_scope".to_owned()],
    };
    let tdbg = format!("{tok:?}");
    assert!(!tdbg.contains("canary_access_secret"));
    assert!(!tdbg.contains("canary_scope"));

    let err = GrantError::ClientIdMissing;
    assert_eq!(err.to_reason(), (OAuthReason::ClientIdMissing, 0));

    let parsed = super::callback::ParsedCallback::Code("canary_auth_code".to_owned());
    let pdbg = format!("{parsed:?}");
    assert!(!pdbg.contains("canary_auth_code"));
    assert!(pdbg.contains("***"));
}

#[test]
fn net_oauth_partial_scopes_stay_signed_in_until_manifest_requests_new_scopes() {
    let scratch = Scratch::new("oauth", "partial_scopes");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior {
        granted_scope: Some("user-read-playback-state".to_owned()),
        ..FakeAuthBehavior::default()
    });

    let svc = OAuthService::new(
        scratch.path().to_path_buf(),
        clock.clone(),
        Some(host.clone()),
    );
    svc.set_source_override(Some(server.base_url()));

    let mut spec = spotify_spec("plugin:acme/sp", Some("user_spotify_cid"));
    spec.scopes = vec![
        "user-read-playback-state".to_owned(),
        "user-modify-playback-state".to_owned(),
    ];

    svc.begin(spec.clone()).expect("begin");
    let in_browser = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    assert_eq!(FakeBrowser::follow(&in_browser.open_url), 200);
    let signed_in = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedIn,
        Duration::from_secs(3),
    );
    assert_ne!(
        signed_in.flags & super::outcome::OAUTH_FLAG_SCOPES_PARTIAL,
        0
    );

    let eval = svc.evaluate(&spec);
    assert_eq!(eval.state, OAuthState::SignedIn);
    assert_ne!(eval.flags & super::outcome::OAUTH_FLAG_SCOPES_PARTIAL, 0);

    let tok = svc.access_token(&spec, false).expect("token");
    assert_eq!(tok.access_token, "canary_access_tok_1");
    assert_eq!(tok.scopes, vec!["user-read-playback-state"]);

    // When the manifest requests a brand-new scope, the grant becomes ScopesChanged.
    let mut expanded = spec.clone();
    expanded.scopes.push("playlist-read-private".to_owned());
    let eval2 = svc.evaluate(&expanded);
    assert_eq!(eval2.state, OAuthState::SignedOut);
    assert_eq!(eval2.reason, OAuthReason::ScopesChanged);
    assert_eq!(
        svc.access_token(&expanded, false).unwrap_err(),
        GrantError::ScopesChanged
    );
    svc.close();
}

#[test]
fn net_oauth_cancel_then_immediate_begin_keeps_second_attempt_alive() {
    let scratch = Scratch::new("oauth", "cancel_rebegin");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior::default());

    let svc = OAuthService::new(
        scratch.path().to_path_buf(),
        clock.clone(),
        Some(host.clone()),
    );
    svc.set_source_override(Some(server.base_url()));

    let spec = spotify_spec("plugin:acme/sp", Some("user_spotify_cid"));
    svc.begin(spec.clone()).expect("begin 1");
    let first = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::InBrowser,
        Duration::from_secs(3),
    );
    svc.cancel(&spec.owner);
    svc.begin(spec.clone()).expect("begin 2");

    // Wait for the second attempt's URL (distinct from the first attempt's state/port).
    let deadline = Instant::now() + Duration::from_secs(3);
    let second_url = loop {
        if let Some(snap) = svc.snapshot(&spec.owner)
            && snap.state == OAuthState::InBrowser
            && snap.open_url != first.open_url
        {
            break snap.open_url.clone();
        }
        assert!(Instant::now() < deadline, "timed out waiting for attempt 2");
        std::thread::sleep(Duration::from_millis(10));
    };

    // Give attempt 1 time to finish unwinding and confirm attempt 2 is untouched.
    std::thread::sleep(Duration::from_millis(200));
    let snap = svc.snapshot(&spec.owner).expect("snap");
    assert_eq!(snap.state, OAuthState::InBrowser);
    assert_eq!(snap.open_url, second_url);

    assert_eq!(FakeBrowser::follow(&second_url), 200);
    wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedIn,
        Duration::from_secs(3),
    );
    svc.close();
}

#[test]
fn oauth_begin_after_close_returns_unavailable() {
    let scratch = Scratch::new("oauth", "begin_after_close");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let svc = OAuthService::new(scratch.path().to_path_buf(), clock, Some(host));
    svc.close();
    let spec = spotify_spec("plugin:acme/sp", Some("user_spotify_cid"));
    assert_eq!(svc.begin(spec).unwrap_err(), GrantError::Unavailable);
}

#[test]
fn net_oauth_github_device_keeps_a_refresh_token() {
    let scratch = Scratch::new("oauth", "github_device_rt");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior {
        access_token: "test-token-not-real-gh-1".to_owned(),
        refresh_token: Some("test-token-not-real-gh-rt-1".to_owned()),
        refreshed_access_token: "test-token-not-real-gh-2".to_owned(),
        rotated_refresh_token: Some("test-token-not-real-gh-rt-2".to_owned()),
        expires_in: Some(28_800),
        granted_scope: Some("repo notifications offline_access".to_owned()),
        ..FakeAuthBehavior::default()
    });

    let svc = OAuthService::new(
        scratch.path().to_path_buf(),
        clock.clone(),
        Some(host.clone()),
    );
    svc.set_source_override(Some(server.base_url()));

    let spec = GrantSpec {
        owner: "plugin:flash/github".to_owned(),
        registration_id: "github".to_owned(),
        scopes: vec![
            "repo".to_owned(),
            "notifications".to_owned(),
            "offline_access".to_owned(),
        ],
        user_client_id: None,
        custom: None,
        developer_mode: true,
        api_origin: None,
    };
    svc.begin(spec.clone()).expect("begin github");
    let _ = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::CodeShown,
        Duration::from_secs(3),
    );
    advance_clock_s(&clock, 2);
    let signed_in = wait_for_state(
        &svc,
        &spec.owner,
        OAuthState::SignedIn,
        Duration::from_secs(3),
    );
    assert_eq!(signed_in.reason, OAuthReason::None);

    let tok = svc.access_token(&spec, false).expect("initial token");
    assert_eq!(tok.access_token, "test-token-not-real-gh-1");
    assert_eq!(tok.expires_at, Some(1_764_374_402 + 28_800));
    assert_eq!(tok.scopes, vec!["repo", "notifications", "offline_access"]);

    let idx = load_index(scratch.path()).index;
    let grant = idx.find_by_owner(&spec.owner).expect("grant entry");
    let stored = super::store::read_token(host.as_ref(), &grant.id).expect("stored token");
    assert_eq!(
        stored,
        TokenValue::Refresh("test-token-not-real-gh-rt-1".into())
    );

    // Expiring access token triggers refresh_token exchange and rotates stored refresh token.
    advance_clock_s(&clock, 28_800);
    let refreshed = svc.access_token(&spec, false).expect("refreshed token");
    assert_eq!(refreshed.access_token, "test-token-not-real-gh-2");
    assert_eq!(
        super::store::read_token(host.as_ref(), &grant.id).expect("rotated token"),
        TokenValue::Refresh("test-token-not-real-gh-rt-2".into())
    );
    svc.close();
}

#[test]
fn github_refresh_sends_no_secret_and_requests_json_accept() {
    let scratch = Scratch::new("oauth", "github_refresh_headers");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    let server = FakeAuthServer::start(FakeAuthBehavior {
        refreshed_access_token: "test-token-not-real-gh-fresh".to_owned(),
        rotated_refresh_token: Some("test-token-not-real-gh-rt-fresh".to_owned()),
        expires_in: Some(28_800),
        ..FakeAuthBehavior::default()
    });

    FakeGrant::seed(
        scratch.path(),
        host.as_ref(),
        &SeedGrant {
            grant_id: "0123456789abcdef0123456789abcdef",
            owner: "plugin:flash/github",
            registration: "github",
            client_id: "flash-test-client",
            scopes: "repo notifications offline_access",
            token: TokenValue::Refresh("test-token-not-real-gh-rt-seed".into()),
        },
    );

    let svc = OAuthService::new(scratch.path().to_path_buf(), clock, Some(host));
    svc.set_source_override(Some(server.base_url()));
    let spec = GrantSpec {
        owner: "plugin:flash/github".to_owned(),
        registration_id: "github".to_owned(),
        scopes: vec![
            "repo".to_owned(),
            "notifications".to_owned(),
            "offline_access".to_owned(),
        ],
        user_client_id: None,
        custom: None,
        developer_mode: true,
        api_origin: None,
    };

    let tok = svc.access_token(&spec, false).expect("refresh succeeds");
    assert_eq!(tok.access_token, "test-token-not-real-gh-fresh");

    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    let refresh_req = &reqs[0];
    assert_eq!(refresh_req.method, "POST");
    assert_eq!(refresh_req.path, "/github/token");
    assert_eq!(
        refresh_req.headers.get("accept").map(String::as_str),
        Some("application/json")
    );
    assert!(!refresh_req.headers.contains_key("authorization"));
    assert_eq!(
        refresh_req.params.get("grant_type").map(String::as_str),
        Some("refresh_token")
    );
    assert_eq!(
        refresh_req.params.get("refresh_token").map(String::as_str),
        Some("test-token-not-real-gh-rt-seed")
    );
    assert_eq!(
        refresh_req.params.get("client_id").map(String::as_str),
        Some("flash-test-client")
    );
    assert!(!refresh_req.params.contains_key("client_secret"));
    svc.close();
}

#[path = "close_tests.rs"]
mod close_tests;
