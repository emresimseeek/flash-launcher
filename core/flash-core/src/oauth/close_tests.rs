//! Revocations, refreshes and host calls that are still running when the service closes.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use flash_http::{FirstPartyError, FirstPartyResponse};
use flash_testkit::Scratch;

use super::CountingHost;
use crate::clock::CoreClock;
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::oauth::exchange::OAuthTransport;
use crate::oauth::grants::{GrantIndexEntry, load_index};
use crate::oauth::outcome::{GrantError, OAuthState};
use crate::oauth::service::{GrantSpec, OAuthService, OAuthTransportBuilder};
use crate::oauth::store::{TokenValue, read_token};
use crate::oauth::testing::{FakeGrant, SeedGrant};

const LINEAR_OWNER: &str = "plugin:acme/ln";
const LINEAR_GRANT_ID: &str = "11111111111111111111111111111111";
// Never dialed: every revoke test swaps in a transport that stays in memory.
const UNUSED_SOURCE: &str = "http://127.0.0.1:9";
const PARK_TIMEOUT: Duration = Duration::from_secs(5);
// The client id the service resolves while a source override is set, so a refresh can run.
const OVERRIDE_CLIENT_ID: &str = "flash-test-client";
// Longer than one keychain item, so storing it takes several host calls.
const CHUNKED_TOKEN_BYTES: usize = 3000;

fn linear_spec() -> GrantSpec {
    GrantSpec {
        owner: LINEAR_OWNER.to_owned(),
        registration_id: "linear".to_owned(),
        scopes: vec!["read".to_owned()],
        user_client_id: None,
        custom: None,
        developer_mode: false,
        api_origin: None,
    }
}

fn seed_linear_grant(dir: &Path, host: &dyn HostServices) {
    FakeGrant::seed(
        dir,
        host,
        &SeedGrant {
            grant_id: LINEAR_GRANT_ID,
            owner: LINEAR_OWNER,
            registration: "linear",
            client_id: "cid_linear",
            scopes: "read",
            token: TokenValue::Refresh("rt_linear".into()),
        },
    );
}

fn seed_refreshable_linear_grant(dir: &Path, host: &dyn HostServices, refresh: &str) {
    FakeGrant::seed(
        dir,
        host,
        &SeedGrant {
            grant_id: LINEAR_GRANT_ID,
            owner: LINEAR_OWNER,
            registration: "linear",
            client_id: OVERRIDE_CLIENT_ID,
            scopes: "read",
            token: TokenValue::Refresh(refresh.into()),
        },
    );
}

fn rotated_reply(access: &str, refresh: &str) -> Vec<u8> {
    format!(
        r#"{{"access_token":"{access}","token_type":"Bearer","expires_in":3600,"refresh_token":"{refresh}"}}"#
    )
    .into_bytes()
}

fn unreachable_transport() -> OAuthTransportBuilder {
    Arc::new(|_, _, _, _| Err(FirstPartyError::Offline))
}

fn is_marked_removing(dir: &Path) -> bool {
    load_index(dir)
        .index
        .find_by_id(LINEAR_GRANT_ID)
        .is_some_and(|g| g.removing)
}

fn is_grant_kept(dir: &Path) -> bool {
    load_index(dir)
        .index
        .find_by_id(LINEAR_GRANT_ID)
        .is_some_and(|g| !g.removing)
}

/// One form the provider received.
struct PostedForm {
    url: String,
    fields: Vec<(String, String)>,
}

impl PostedForm {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

struct ProviderPark {
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
    reply_body: Vec<u8>,
    posted: Mutex<Vec<PostedForm>>,
}

impl ProviderPark {
    /// Returns the park, the receiver that hears each request start and the sender that
    /// releases one request.
    fn new(reply_body: Vec<u8>) -> (Arc<Self>, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let park = Arc::new(Self {
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
            reply_body,
            posted: Mutex::new(Vec::new()),
        });
        (park, entered_rx, release_tx)
    }

    fn builder(park: &Arc<Self>) -> OAuthTransportBuilder {
        let park = Arc::clone(park);
        Arc::new(move |_, _, _, _| {
            Ok(Box::new(ParkedTransport(Arc::clone(&park))) as Box<dyn OAuthTransport>)
        })
    }

    fn posted_urls(&self) -> Vec<String> {
        self.posted
            .lock()
            .expect("lock")
            .iter()
            .map(|p| p.url.clone())
            .collect()
    }
}

/// Transport whose request reports that it started, then waits until the test releases it.
struct ParkedTransport(Arc<ProviderPark>);

impl OAuthTransport for ParkedTransport {
    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.0.posted.lock().expect("lock").push(PostedForm {
            url: url.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        });
        let _ = self.0.entered.lock().expect("lock").send(());
        let _ = self
            .0
            .release
            .lock()
            .expect("lock")
            .recv_timeout(PARK_TIMEOUT);
        Ok(FirstPartyResponse {
            status: 200,
            headers: Vec::new(),
            body: self.0.reply_body.clone(),
        })
    }
}

/// The kind of host call a [`ParkedHost`] holds back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ParkedCall {
    Read,
    Write,
}

/// Host whose first call of one kind reports that it started, then waits until the test
/// releases it.
struct ParkedHost {
    inner: CountingHost,
    parked_call: ParkedCall,
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
    has_parked: AtomicBool,
    has_parked_call_returned: AtomicBool,
}

impl ParkedHost {
    /// Returns the host, the receiver that hears the parked call start and the sender that
    /// releases it.
    fn new(parked_call: ParkedCall) -> (Arc<Self>, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let host = Arc::new(Self {
            inner: CountingHost::default(),
            parked_call,
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
            has_parked: AtomicBool::new(false),
            has_parked_call_returned: AtomicBool::new(false),
        });
        (host, entered_rx, release_tx)
    }

    fn total_calls(&self) -> usize {
        self.inner.reads.load(Ordering::Acquire)
            + self.inner.writes.load(Ordering::Acquire)
            + self.inner.deletes.load(Ordering::Acquire)
            + self.inner.proxy_reads.load(Ordering::Acquire)
    }

    fn park_once<T>(&self, call: ParkedCall, run: impl FnOnce() -> T) -> T {
        if call != self.parked_call || self.has_parked.swap(true, Ordering::AcqRel) {
            return run();
        }
        let _ = self.entered.lock().expect("lock").send(());
        let _ = self
            .release
            .lock()
            .expect("lock")
            .recv_timeout(PARK_TIMEOUT);
        let result = run();
        self.has_parked_call_returned.store(true, Ordering::Release);
        result
    }
}

impl HostServices for ParkedHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        self.park_once(ParkedCall::Read, || self.inner.secret_read(key))
    }
    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.park_once(ParkedCall::Write, || self.inner.secret_write(key, value))
    }
    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.inner.secret_delete(key)
    }
    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        self.inner.proxy_read()
    }
}

/// Starts `svc.close()` on its own thread and returns once closing has begun.
fn close_in_background(svc: &Arc<OAuthService>) -> std::thread::JoinHandle<()> {
    let closer = {
        let svc = Arc::clone(svc);
        std::thread::spawn(move || svc.close())
    };
    let deadline = Instant::now() + PARK_TIMEOUT;
    while !svc.is_closing() {
        assert!(Instant::now() < deadline, "close never started");
        std::thread::sleep(Duration::from_millis(1));
    }
    closer
}

#[test]
fn revoke_waiting_on_network_at_close_never_calls_host_and_finishes_next_start() {
    let scratch = Scratch::new("oauth", "revoke_parked_network");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    seed_linear_grant(scratch.path(), host.as_ref());
    let writes_seeded = host.writes.load(Ordering::Acquire);
    let deletes_seeded = host.deletes.load(Ordering::Acquire);

    let (park, entered_rx, release_tx) = ProviderPark::new(Vec::new());
    let svc = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        Arc::clone(&clock),
        Some(host.clone()),
        ProviderPark::builder(&park),
    );
    svc.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    let spec = linear_spec();
    svc.remove(spec.clone());
    entered_rx
        .recv_timeout(PARK_TIMEOUT)
        .expect("revoke reached the provider");
    assert_eq!(host.reads.load(Ordering::Acquire), 1);
    assert_eq!(host.proxy_reads.load(Ordering::Acquire), 1);

    svc.close();
    let _ = release_tx.send(());
    svc.join_revokes_for_test();

    assert_eq!(host.reads.load(Ordering::Acquire), 1);
    assert_eq!(host.proxy_reads.load(Ordering::Acquire), 1);
    assert_eq!(host.deletes.load(Ordering::Acquire), deletes_seeded);
    assert_eq!(host.writes.load(Ordering::Acquire), writes_seeded);
    assert!(is_marked_removing(scratch.path()));

    let next = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        clock,
        Some(host.clone()),
        unreachable_transport(),
    );
    next.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    assert_eq!(next.evaluate(&spec).state, OAuthState::SignedOut);
    assert_eq!(
        load_index(scratch.path()).index.grants,
        Vec::<GrantIndexEntry>::new()
    );
    assert!(host.items.lock().expect("lock").is_empty());
    next.close();
}

#[test]
fn close_waits_for_running_host_call_and_refuses_later_ones() {
    let scratch = Scratch::new("oauth", "revoke_parked_host");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let (host, entered_rx, release_tx) = ParkedHost::new(ParkedCall::Read);
    seed_linear_grant(scratch.path(), &host.inner);
    let svc = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        clock,
        Some(host.clone()),
        unreachable_transport(),
    );
    svc.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    // A caller thread rather than a revoke thread, so only the host gate can hold `close` back.
    let remover = {
        let svc = Arc::clone(&svc);
        std::thread::spawn(move || svc.remove_blocking(&linear_spec()))
    };
    entered_rx
        .recv_timeout(PARK_TIMEOUT)
        .expect("removal reached the keychain");

    let closer = {
        let svc = Arc::clone(&svc);
        let host = Arc::clone(&host);
        std::thread::spawn(move || {
            svc.close();
            (
                host.has_parked_call_returned.load(Ordering::Acquire),
                host.total_calls(),
            )
        })
    };
    let deadline = Instant::now() + PARK_TIMEOUT;
    while !svc.is_closing() {
        assert!(Instant::now() < deadline, "close never started");
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = release_tx.send(());
    let (read_done_before_close_returned, calls_at_close) = closer.join().expect("closer");
    remover.join().expect("remover");

    assert!(read_done_before_close_returned);
    assert_eq!(host.total_calls(), calls_at_close);
}

#[test]
fn refresh_reply_after_close_sends_no_revoke_and_keeps_the_old_grant() {
    let scratch = Scratch::new("oauth", "refresh_reply_after_close");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let host = Arc::new(CountingHost::default());
    seed_refreshable_linear_grant(scratch.path(), host.as_ref(), "rt_linear_old");
    let (park, entered_rx, release_tx) =
        ProviderPark::new(rotated_reply("at_linear_new", "rt_linear_new"));
    let svc = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        Arc::clone(&clock),
        Some(host.clone()),
        ProviderPark::builder(&park),
    );
    svc.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    let caller = {
        let svc = Arc::clone(&svc);
        std::thread::spawn(move || svc.access_token(&linear_spec(), false))
    };
    entered_rx
        .recv_timeout(PARK_TIMEOUT)
        .expect("refresh reached the provider");

    svc.close();
    let _ = release_tx.send(());
    let outcome = caller.join().expect("caller");

    assert_eq!(outcome.unwrap_err(), GrantError::Unavailable);
    assert_eq!(
        park.posted_urls(),
        vec![format!("{UNUSED_SOURCE}/linear/token")]
    );
    assert_eq!(
        read_token(host.as_ref(), LINEAR_GRANT_ID).expect("old token kept"),
        TokenValue::Refresh("rt_linear_old".into())
    );
    assert!(is_grant_kept(scratch.path()));

    let (next_park, _next_entered, next_release) =
        ProviderPark::new(rotated_reply("at_linear_next", "rt_linear_next"));
    let _ = next_release.send(());
    let next = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        clock,
        Some(host.clone()),
        ProviderPark::builder(&next_park),
    );
    next.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    let token = next
        .access_token(&linear_spec(), false)
        .expect("next start refreshes");
    assert_eq!(token.access_token, "at_linear_next");
    let posted = next_park.posted.lock().expect("lock");
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].field("refresh_token"), Some("rt_linear_old"));
    drop(posted);
    next.close();
}

#[test]
fn refresh_whose_keychain_read_outlasts_close_never_reaches_the_provider() {
    let scratch = Scratch::new("oauth", "refresh_read_across_close");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let (host, entered_rx, release_tx) = ParkedHost::new(ParkedCall::Read);
    seed_refreshable_linear_grant(scratch.path(), &host.inner, "rt_linear_old");
    let transports_built = Arc::new(AtomicUsize::new(0));
    let builder: OAuthTransportBuilder = {
        let transports_built = Arc::clone(&transports_built);
        Arc::new(move |_, _, _, _| {
            transports_built.fetch_add(1, Ordering::AcqRel);
            Err(FirstPartyError::Offline)
        })
    };
    let svc = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        clock,
        Some(host.clone()),
        builder,
    );
    svc.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    let caller = {
        let svc = Arc::clone(&svc);
        std::thread::spawn(move || svc.access_token(&linear_spec(), false))
    };
    entered_rx
        .recv_timeout(PARK_TIMEOUT)
        .expect("refresh reached the keychain");

    let closer = close_in_background(&svc);
    let _ = release_tx.send(());
    closer.join().expect("closer");
    let outcome = caller.join().expect("caller");

    assert_eq!(outcome.unwrap_err(), GrantError::Unavailable);
    assert_eq!(transports_built.load(Ordering::Acquire), 0);
    assert!(is_grant_kept(scratch.path()));
}

#[test]
fn close_during_a_chunked_token_write_waits_and_leaves_the_new_token_whole() {
    let scratch = Scratch::new("oauth", "refresh_chunked_write_across_close");
    let clock = Arc::new(CoreClock::fixed(1_764_374_400_000));
    let (host, entered_rx, release_tx) = ParkedHost::new(ParkedCall::Write);
    let old_refresh = format!("rt_old_{}", "o".repeat(CHUNKED_TOKEN_BYTES));
    let new_refresh = format!("rt_new_{}", "n".repeat(CHUNKED_TOKEN_BYTES));
    seed_refreshable_linear_grant(scratch.path(), &host.inner, &old_refresh);
    let (park, _entered, release_reply) =
        ProviderPark::new(rotated_reply("at_linear_new", &new_refresh));
    let _ = release_reply.send(());
    let svc = OAuthService::with_transport_builder(
        scratch.path().to_path_buf(),
        clock,
        Some(host.clone()),
        ProviderPark::builder(&park),
    );
    svc.set_source_override(Some(UNUSED_SOURCE.to_owned()));
    let caller = {
        let svc = Arc::clone(&svc);
        std::thread::spawn(move || svc.access_token(&linear_spec(), false))
    };
    entered_rx
        .recv_timeout(PARK_TIMEOUT)
        .expect("rotated token reached the keychain");

    let closer = close_in_background(&svc);
    let _ = release_tx.send(());
    closer.join().expect("closer");
    let outcome = caller.join().expect("caller");

    assert_eq!(
        outcome.expect("refresh finished").access_token,
        "at_linear_new"
    );
    assert_eq!(
        read_token(&host.inner, LINEAR_GRANT_ID).expect("whole token"),
        TokenValue::Refresh(new_refresh.as_str().into())
    );
    assert_eq!(park.posted_urls().len(), 1);
}
