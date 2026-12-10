//! End-to-end `net_cloud_*` integration tests running the real `CloudService` worker and real
//! `FirstPartyClient` against `FakeCloudApi` over `LoopbackTlsServer` and `TestConnectProxy`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use flash_http::first_party::first_party_agent_stats;
use flash_http::test_support::{
    FakeResolver, LoopbackTlsServer, TEST_GLOBAL_V4, TestConnectProxy, TestConnector,
    generate_self_signed_cert, test_first_party_client,
};
use flash_http::{FirstPartyConfig, FirstPartyError, HttpTimeouts, ProxyChoice, ProxySetting};
use flash_testkit::Scratch;

use super::api::{CloudTransport, CloudTransportFactory, RealCloudTransport};
use super::fake_api::FakeCloudApi;
use super::origin::Origin;
use super::schedule::ACCOUNT_START_DELAY_S;
use super::session::{SessionMarker, StoredSession, marker_path, secret_key, write_marker_atomic};
use super::{
    AccountChange, AccountReason, AccountState, CloudService, CloudServiceConfig, HostServices,
    HostStatus, SecretReadResult,
};
use crate::clock::CoreClock;
use crate::core::Event;

const VALID_FROM: &str = "200101000000Z";
const VALID_TO: &str = "351231235959Z";

#[derive(Default)]
struct MemHost {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
    proxy_text: Mutex<String>,
}

impl HostServices for MemHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.secrets.lock().unwrap().get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Ok(self.proxy_text.lock().unwrap().clone())
    }
}

struct LoopbackFactory {
    server: LoopbackTlsServer,
    cert_der: Vec<u8>,
    proxy: Option<(SocketAddr, TestConnectProxy)>,
    resolver: FakeResolver,
}

impl CloudTransportFactory for LoopbackFactory {
    fn build(
        &self,
        api_origin: &Origin,
        proxy: ProxyChoice,
    ) -> Result<Box<dyn CloudTransport>, FirstPartyError> {
        let (tcp, _) = match &self.proxy {
            Some((addr, p)) => TestConnector::with_proxy(self.server.clone(), *addr, p.clone()),
            None => TestConnector::new(self.server.clone()),
        };
        let client = test_first_party_client(
            FirstPartyConfig {
                hosts: vec![api_origin.host.clone()],
                allowed_port: Some(api_origin.port),
                allow_loopback_http: false,
                proxy,
                user_agent: "Flash/0.1.0-test".to_owned(),
                timeouts: HttpTimeouts::default(),
            },
            &self.cert_der,
            tcp,
            self.resolver.clone(),
        )?;
        Ok(Box::new(TestRealTransport(client)))
    }
}

struct TestRealTransport(flash_http::FirstPartyClient);

impl CloudTransport for TestRealTransport {
    fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<flash_http::FirstPartyResponse, FirstPartyError> {
        self.0.get(url, bearer, max_body_bytes)
    }

    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<flash_http::FirstPartyResponse, FirstPartyError> {
        self.0.post_form(url, fields, bearer, max_body_bytes)
    }
}

fn _assert_real_transport_exists(_: &RealCloudTransport) {}

fn wait_ev(rx: &mpsc::Receiver<AccountChange>) -> AccountChange {
    rx.recv_timeout(Duration::from_secs(5))
        .expect("timed out waiting for AccountChanged")
}

fn advance_s(clock: &CoreClock, secs: i64) {
    clock.set_fake(clock.now_ms() + secs * 1000);
}

#[test]
fn net_cloud_full_sign_in_and_form_bodies() {
    let scratch = Scratch::new("cloud", "net-signin");
    let origin = "https://api.test.example";
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let api = FakeCloudApi::new(origin, "ada@example.com");
    let server = api.start(&cert);

    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let host = Arc::new(MemHost::default());
    let factory = Arc::new(LoopbackFactory {
        server,
        cert_der: cert.cert_der,
        proxy: None,
        resolver: FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
    });
    let (tx, rx) = mpsc::channel();
    let svc = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::clone(&clock),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx.send(c);
            }
        })),
        host: Arc::clone(&host) as Arc<dyn HostServices>,
        transport: factory,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });

    svc.sign_in().unwrap();
    wait_ev(&rx); // STARTING
    wait_ev(&rx); // AWAITING_APPROVAL
    assert_eq!(svc.snapshot().state, AccountState::AwaitingApproval);
    assert_eq!(svc.snapshot().user_code, "WDJB-MJHT");

    // Two pending polls, then approve.
    advance_s(&clock, 5);
    svc.wake();
    wait_polls(&svc, 1);

    advance_s(&clock, 5);
    svc.wake();
    wait_polls(&svc, 2);

    api.approved.store(true, Ordering::Release);
    advance_s(&clock, 5);
    svc.wake();
    wait_ev(&rx); // SIGNED_IN (stale)
    wait_ev(&rx); // SIGNED_IN (account fetched)

    let snap = svc.snapshot();
    assert_eq!(snap.state, AccountState::SignedIn);
    assert_eq!(snap.email, "ada@example.com");
    assert!(marker_path(scratch.path()).exists());
    assert!(
        host.secrets
            .lock()
            .unwrap()
            .contains_key(&secret_key(origin))
    );

    // Verify form Content-Type on device_authorization and token requests.
    let reqs = api.requests.lock().unwrap();
    assert!(
        reqs[0]
            .headers
            .iter()
            .any(|(k, v)| k == "content-type" && v == "application/x-www-form-urlencoded")
    );
    assert!(String::from_utf8_lossy(&reqs[0].body).contains("client_id="));
    assert!(String::from_utf8_lossy(&reqs[1].body).contains("grant_type="));

    // Idle signed-in holds zero live FirstPartyClient agents.
    assert_eq!(first_party_agent_stats().live, 0);
    svc.shutdown();
}

#[test]
fn net_cloud_refresh_then_account_and_sign_out_revokes() {
    let scratch = Scratch::new("cloud", "net-refresh-signout");
    let origin = "https://api.test.example";
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let api = FakeCloudApi::new(origin, "grace@example.com");
    let server = api.start(&cert);

    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let host = Arc::new(MemHost::default());
    let key = secret_key(origin);
    // Seed an expired access token so the first account read refreshes first.
    let expired = StoredSession::new(
        "ref_initial".into(),
        "acc_expired".into(),
        1_699_999_000,
        "old@example.com".into(),
    );
    host.secrets
        .lock()
        .unwrap()
        .insert(key.clone(), expired.encode().unwrap().as_bytes().to_vec());
    write_marker_atomic(scratch.path(), &SessionMarker::new(origin.into())).unwrap();

    let factory = Arc::new(LoopbackFactory {
        server,
        cert_der: cert.cert_der,
        proxy: None,
        resolver: FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
    });
    let (tx, rx) = mpsc::channel();
    let svc = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::clone(&clock),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx.send(c);
            }
        })),
        host: Arc::clone(&host) as Arc<dyn HostServices>,
        transport: factory,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });

    wait_ev(&rx); // startup secret read
    advance_s(&clock, ACCOUNT_START_DELAY_S);
    svc.wake();
    wait_ev(&rx); // refreshed + GET /v1/account

    let snap = svc.snapshot();
    assert_eq!(snap.state, AccountState::SignedIn);
    assert_eq!(snap.email, "grace@example.com");
    let rotated = StoredSession::decode(&host.secrets.lock().unwrap()[&key]).unwrap();
    assert_eq!(rotated.access_token, "acc_rotated_1");
    assert_eq!(rotated.refresh_token, "ref_rotated_1");

    // Sign out -> revokes rotated refresh token and removes secret + marker.
    svc.sign_out().unwrap();
    wait_ev(&rx); // SIGNING_OUT
    wait_ev(&rx); // SIGNED_OUT
    assert_eq!(svc.snapshot().state, AccountState::SignedOut);
    assert_eq!(svc.snapshot().reason, AccountReason::None);
    assert!(!marker_path(scratch.path()).exists());
    assert!(!host.secrets.lock().unwrap().contains_key(&key));

    let reqs = api.requests.lock().unwrap();
    let revoke = reqs.iter().find(|r| r.target == "/oauth/revoke").unwrap();
    let revoke_body = String::from_utf8_lossy(&revoke.body);
    assert!(revoke_body.contains("token=ref_rotated_1"));
    assert!(revoke_body.contains("token_type_hint=refresh_token"));
    svc.shutdown();
}

#[test]
fn net_cloud_through_proxy() {
    let scratch = Scratch::new("cloud", "net-proxy");
    let origin = "https://api.test.example";
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let api = FakeCloudApi::new(origin, "proxy@example.com");
    api.approved.store(true, Ordering::Release);
    let server = api.start(&cert);

    let proxy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8891);
    let (proxy, connect_lines) = TestConnectProxy::new(server.clone(), 200);
    let host = Arc::new(MemHost::default());
    *host.proxy_text.lock().unwrap() = "https=proxy.local:8891\n".to_owned();

    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let factory = Arc::new(LoopbackFactory {
        server,
        cert_der: cert.cert_der,
        proxy: Some((proxy_addr, proxy)),
        resolver: FakeResolver::by_host(vec![("proxy.local", vec![proxy_addr])], vec![]),
    });
    let (tx, rx) = mpsc::channel();
    let svc = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::clone(&clock),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx.send(c);
            }
        })),
        host: Arc::clone(&host) as Arc<dyn HostServices>,
        transport: factory,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::System,
    });

    svc.sign_in().unwrap();
    wait_ev(&rx); // STARTING
    wait_ev(&rx); // AWAITING_APPROVAL
    advance_s(&clock, 5);
    svc.wake();
    wait_ev(&rx); // SIGNED_IN (stale)
    wait_ev(&rx); // SIGNED_IN (account fetched)

    assert_eq!(svc.snapshot().email, "proxy@example.com");
    let lines = connect_lines.lock().unwrap();
    assert!(!lines.is_empty());
    assert!(
        lines
            .iter()
            .all(|l| l == "CONNECT api.test.example:443 HTTP/1.1")
    );
    svc.shutdown();
}

fn wait_polls(svc: &CloudService, target: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if svc.completed_polls() >= target {
            return;
        }
        std::thread::yield_now();
    }
    panic!(
        "timed out waiting for {target} completed polls (got {})",
        svc.completed_polls()
    );
}
