//! Pure unit tests for cloud origins, scheduling, OAuth device flow, refresh rotation,
//! notices, sign-out, idle cost, and secret redaction.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use flash_http::{FirstPartyError, FirstPartyResponse, ProxyChoice, ProxySetting};
use flash_testkit::Scratch;
use flash_types::account::{Account, AccountParts, Deletion, EmailChange, TwoFactorRecovery};
use flash_types::oauth::{DeviceAuthorizationResponse, OAuthError, OAuthErrorCode, TokenResponse};
use flash_types::{ErrorBody, ErrorCode};

use super::api::{
    AuthorizedContext, AuthorizedError, CloudTransport, CloudTransportFactory, PollOutcome,
    RefreshOutcome, device_authorization, fetch_account, poll_device_token, refresh_tokens,
};
use super::origin::{CloudOrigins, Origin, parse_development_origin};
use super::schedule::{
    ACCOUNT_READ_PERIOD_S, ACCOUNT_REFRESH_MIN_GAP_S, ACCOUNT_START_DELAY_S, ScheduleState,
    ScheduledAction, backoff_poll_interval, clamp_poll_interval, next_action, parse_retry_after,
    refresh_allowed,
};
use super::session::{
    MarkerRead, SessionMarker, StoredSession, marker_path, read_marker, secret_key,
    write_marker_atomic,
};
use super::{
    ACCOUNT_FLAG_DELETION_PENDING, ACCOUNT_FLAG_DEVELOPMENT_SERVER, ACCOUNT_FLAG_EMAIL_CHANGE_OPEN,
    ACCOUNT_FLAG_RECOVERY_DUE, ACCOUNT_FLAG_RECOVERY_WAITING, ACCOUNT_FLAG_SERVER,
    ACCOUNT_FLAG_STALE, ACCOUNT_FLAG_TWO_FACTOR, ACCOUNT_NOTICE_RECOVERY_DUE,
    ACCOUNT_NOTICE_RECOVERY_WAITING, AccountChange, AccountReason, AccountSnapshot, AccountState,
    CloudService, CloudServiceConfig, DeviceFlow, HostServices, HostStatus, SecretReadResult,
};
use crate::clock::CoreClock;
use crate::core::Event;
use crate::test_log;

#[derive(Default)]
struct FakeHost {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
    proxy_text: Mutex<String>,
    fail_write: Mutex<Option<(HostStatus, i32)>>,
    fail_read: Mutex<Option<SecretReadResult>>,
    log: Mutex<Vec<String>>,
    secret_reads: AtomicUsize,
    secret_writes: AtomicUsize,
    proxy_reads: AtomicUsize,
}

impl FakeHost {
    fn put(&self, key: &str, val: &[u8]) {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), val.to_vec());
    }

    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.secrets.lock().unwrap().get(key).cloned()
    }
}

impl HostServices for FakeHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        self.secret_reads.fetch_add(1, Ordering::AcqRel);
        self.log.lock().unwrap().push("secret_read".to_owned());
        if let Some(forced) = self.fail_read.lock().unwrap().take() {
            return forced;
        }
        match self.secrets.lock().unwrap().get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.secret_writes.fetch_add(1, Ordering::AcqRel);
        self.log.lock().unwrap().push("secret_write".to_owned());
        if let Some(err) = *self.fail_write.lock().unwrap() {
            return Err(err);
        }
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.log.lock().unwrap().push("secret_delete".to_owned());
        self.secrets.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        self.proxy_reads.fetch_add(1, Ordering::AcqRel);
        self.log.lock().unwrap().push("proxy_read".to_owned());
        Ok(self.proxy_text.lock().unwrap().clone())
    }
}

type SeenLog = Arc<Mutex<Vec<(String, Option<String>)>>>;

struct ScriptedTransport {
    replies: Arc<Mutex<VecDeque<Result<FirstPartyResponse, FirstPartyError>>>>,
    seen: SeenLog,
}

impl CloudTransport for ScriptedTransport {
    fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.seen
            .lock()
            .unwrap()
            .push((format!("GET {url}"), bearer.map(str::to_owned)));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(FirstPartyError::Offline))
    }

    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        let joined: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
        self.seen.lock().unwrap().push((
            format!("POST {url} {}", joined.join("&")),
            bearer.map(str::to_owned),
        ));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(FirstPartyError::Offline))
    }
}

struct ScriptedFactory {
    replies: Arc<Mutex<VecDeque<Result<FirstPartyResponse, FirstPartyError>>>>,
    seen: SeenLog,
    builds: AtomicUsize,
}

impl ScriptedFactory {
    fn new(replies: Vec<Result<FirstPartyResponse, FirstPartyError>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Arc::new(Mutex::new(replies.into())),
            seen: Arc::new(Mutex::new(Vec::new())),
            builds: AtomicUsize::new(0),
        })
    }
}

impl CloudTransportFactory for ScriptedFactory {
    fn build(
        &self,
        _api_origin: &Origin,
        _proxy: ProxyChoice,
    ) -> Result<Box<dyn CloudTransport>, FirstPartyError> {
        self.builds.fetch_add(1, Ordering::AcqRel);
        Ok(Box::new(ScriptedTransport {
            replies: Arc::clone(&self.replies),
            seen: Arc::clone(&self.seen),
        }))
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "test helper builds Result values for scripted reply queues"
)]
fn json_ok<T: serde::Serialize>(val: &T) -> Result<FirstPartyResponse, FirstPartyError> {
    Ok(FirstPartyResponse {
        status: 200,
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body: serde_json::to_vec(val).unwrap(),
    })
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "test helper builds Result values for scripted reply queues"
)]
fn json_status<T: serde::Serialize>(
    status: u16,
    val: &T,
    headers: Vec<(String, String)>,
) -> Result<FirstPartyResponse, FirstPartyError> {
    Ok(FirstPartyResponse {
        status,
        headers,
        body: serde_json::to_vec(val).unwrap(),
    })
}

fn test_origins() -> CloudOrigins {
    let o = parse_development_origin("https://dev.example.test").unwrap();
    CloudOrigins {
        api: o.clone(),
        site: o.clone(),
        store: o,
        is_development: true,
    }
}

fn sample_account(email: &str) -> Account {
    Account::new(AccountParts {
        email: email.to_owned(),
        created_at: 1_700_000_000,
        two_factor: true,
        backup_codes_left: 6,
        deletion: Some(Deletion::new(1_800_000_000)),
        two_factor_recovery: Some(TwoFactorRecovery::new(1_700_000_100, 1_700_259_300, false)),
        email_change: Some(EmailChange::new(1_700_000_200, 1_700_605_000)),
        notification_address: None,
        sign_in: flash_types::account::SignInMethods::new(true, 0, 0),
        second_factor_on: true,
    })
}

fn wait_account_event(rx: &mpsc::Receiver<AccountChange>) -> AccountChange {
    rx.recv_timeout(Duration::from_secs(3))
        .expect("timed out waiting for AccountChanged event")
}

#[test]
fn schedule_pure_decisions_and_retry_after() {
    assert_eq!(
        next_action(ScheduleState::SignedOut, 100),
        (ScheduledAction::Idle, None)
    );
    assert_eq!(
        next_action(
            ScheduleState::AwaitingApproval {
                next_poll_at: 105,
                expires_at: 200
            },
            100
        ),
        (ScheduledAction::PollDevice, Some(105))
    );
    assert_eq!(
        next_action(
            ScheduleState::AwaitingApproval {
                next_poll_at: 200,
                expires_at: 200
            },
            195
        ),
        (ScheduledAction::ExpireCode, Some(200))
    );
    assert_eq!(
        next_action(
            ScheduleState::SignedIn {
                next_read_at: 500,
                sync_push_at: None,
            },
            100,
        ),
        (ScheduledAction::ReadAccount, Some(500))
    );

    assert_eq!(clamp_poll_interval(None), 5);
    assert_eq!(clamp_poll_interval(Some(0)), 1);
    assert_eq!(clamp_poll_interval(Some(999)), 60);
    assert_eq!(backoff_poll_interval(5), 10);
    assert_eq!(backoff_poll_interval(10), 20);
    assert_eq!(backoff_poll_interval(20), 40);
    assert_eq!(backoff_poll_interval(40), 60);

    assert_eq!(parse_retry_after("7"), Some(7));
    assert_eq!(parse_retry_after("99999"), Some(3600));
    assert_eq!(parse_retry_after("Wed, 21 Oct 2026 07:28:00 GMT"), None);
    assert_eq!(parse_retry_after("-5"), None);

    assert!(refresh_allowed(None, 1000));
    assert!(!refresh_allowed(
        Some(1000),
        1000 + ACCOUNT_REFRESH_MIN_GAP_S - 1
    ));
    assert!(refresh_allowed(
        Some(1000),
        1000 + ACCOUNT_REFRESH_MIN_GAP_S
    ));
}

#[test]
fn device_auth_validates_uri_origin_and_user_code() {
    let origins = test_origins();
    let bad_uri = DeviceAuthorizationResponse::new(
        "dc_1".into(),
        "WDJB-MJHT".into(),
        "https://evil.example/device".into(),
        None,
        600,
        Some(5),
    );
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(vec![json_ok(&bad_uri)].into())),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    assert_eq!(
        device_authorization(&tr, &origins, "flash-mac"),
        Err(AccountReason::Server)
    );

    let bad_code = DeviceAuthorizationResponse::new(
        "dc_1".into(),
        "a".repeat(33),
        "https://dev.example.test/device".into(),
        None,
        600,
        Some(5),
    );
    let tr2 = ScriptedTransport {
        replies: Arc::new(Mutex::new(vec![json_ok(&bad_code)].into())),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    assert_eq!(
        device_authorization(&tr2, &origins, "flash-mac"),
        Err(AccountReason::Server)
    );
}

#[test]
fn device_poll_outcomes_cover_every_reply() {
    let origins = test_origins();
    let cases = vec![
        (
            json_status(
                400,
                &OAuthError::new(OAuthErrorCode::AuthorizationPending, None),
                vec![],
            ),
            PollOutcome::Pending,
        ),
        (
            json_status(
                400,
                &OAuthError::new(OAuthErrorCode::SlowDown, None),
                vec![],
            ),
            PollOutcome::SlowDown,
        ),
        (
            json_status(
                400,
                &OAuthError::new(OAuthErrorCode::AccessDenied, None),
                vec![],
            ),
            PollOutcome::Terminal(AccountReason::Declined),
        ),
        (
            json_status(
                400,
                &OAuthError::new(OAuthErrorCode::ExpiredToken, None),
                vec![],
            ),
            PollOutcome::Terminal(AccountReason::CodeExpired),
        ),
        (
            json_status(
                400,
                &OAuthError::new(OAuthErrorCode::InvalidGrant, None),
                vec![],
            ),
            PollOutcome::Terminal(AccountReason::Server),
        ),
        (
            Ok(FirstPartyResponse {
                status: 400,
                headers: vec![],
                body: br#"{"error":"future_oauth_code"}"#.to_vec(),
            }),
            PollOutcome::Terminal(AccountReason::Server),
        ),
        (
            Ok(FirstPartyResponse {
                status: 503,
                headers: vec![("retry-after".to_owned(), "7".to_owned())],
                body: vec![],
            }),
            PollOutcome::RetryAfter(7),
        ),
        (
            Err(FirstPartyError::Offline),
            PollOutcome::Transient(AccountReason::Offline),
        ),
    ];

    for (reply, expected) in cases {
        let tr = ScriptedTransport {
            replies: Arc::new(Mutex::new(vec![reply].into())),
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        assert_eq!(
            poll_device_token(&tr, &origins, "dc_1", "flash-mac"),
            expected
        );
    }
}

#[test]
fn device_poll_validates_token_response() {
    let origins = test_origins();
    // Case-insensitive "bearer" accepted; missing refresh_token refused; space in token refused.
    let mut lower = TokenResponse::bearer("acc_1".into(), 3600, "ref_1".into());
    lower.token_type = "bearer".into();
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(vec![json_ok(&lower)].into())),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    assert!(matches!(
        poll_device_token(&tr, &origins, "dc_1", "flash-mac"),
        PollOutcome::Approved(_)
    ));

    let no_rt = TokenResponse::scoped_bearer("acc_1".into(), 3600, "s".into());
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(vec![json_ok(&no_rt)].into())),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    assert_eq!(
        poll_device_token(&tr, &origins, "dc_1", "flash-mac"),
        PollOutcome::Terminal(AccountReason::Server)
    );

    let space_tok = TokenResponse::bearer("acc 1".into(), 3600, "ref_1".into());
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(vec![json_ok(&space_tok)].into())),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    assert_eq!(
        poll_device_token(&tr, &origins, "dc_1", "flash-mac"),
        PollOutcome::Terminal(AccountReason::Server)
    );
}

#[test]
fn refresh_retries_once_on_lost_reply_and_stores_before_use() {
    let origins = test_origins();

    // Lost reply -> immediate single retry with the same refresh token.
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(
            vec![
                Err(FirstPartyError::Offline),
                json_ok(&TokenResponse::bearer("acc_2".into(), 3600, "ref_2".into())),
            ]
            .into(),
        )),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let out = refresh_tokens(&tr, &origins, "ref_1", "flash-mac");
    assert!(matches!(out, RefreshOutcome::Ok(t) if t.access_token == "acc_2"));
    assert_eq!(tr.seen.lock().unwrap().len(), 2);

    // Proactive refresh inside 60 s leeway stores secret BEFORE calling GET /v1/account.
    let mut session = StoredSession::new("ref_1".into(), "acc_old".into(), 1_050, "a@b.c".into());
    let tr2 = ScriptedTransport {
        replies: Arc::new(Mutex::new(
            vec![
                json_ok(&TokenResponse::bearer(
                    "acc_new".into(),
                    3600,
                    "ref_new".into(),
                )),
                json_ok(&sample_account("a@b.c")),
            ]
            .into(),
        )),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let order = Mutex::new(Vec::new());
    let ctx = AuthorizedContext {
        transport: &tr2,
        origins: &origins,
        client_id: "flash-mac",
        now_s: 1_000,
    };
    let acc = fetch_account(&ctx, &mut session, |s| {
        order
            .lock()
            .unwrap()
            .push(format!("write:{}", s.refresh_token.as_str()));
        assert_eq!(
            tr2.seen.lock().unwrap().len(),
            1,
            "must write before GET /v1/account"
        );
        Ok(())
    })
    .unwrap();
    assert_eq!(acc.email, "a@b.c");
    assert_eq!(order.lock().unwrap().as_slice(), &["write:ref_new"]);
    let seen = tr2.seen.lock().unwrap();
    assert_eq!(seen[1].1.as_deref(), Some("acc_new"));
}

#[test]
fn authorized_401_refreshes_once_and_second_401_ends_session() {
    let origins = test_origins();
    let mut session = StoredSession::new("ref_1".into(), "acc_1".into(), 5_000, "a@b.c".into());
    let unauth = Ok(FirstPartyResponse {
        status: 401,
        headers: vec![],
        body: vec![],
    });
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(
            vec![
                unauth.clone(),
                json_ok(&TokenResponse::bearer("acc_2".into(), 3600, "ref_2".into())),
                unauth,
            ]
            .into(),
        )),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let ctx = AuthorizedContext {
        transport: &tr,
        origins: &origins,
        client_id: "flash-mac",
        now_s: 1_000,
    };
    let err = fetch_account(&ctx, &mut session, |_| Ok(())).unwrap_err();
    assert!(matches!(err, AuthorizedError::SessionEnded));

    // Secret write failure after refresh revokes the new token and returns SecretStore.
    let mut session2 = StoredSession::new("ref_1".into(), "acc_1".into(), 1_010, "a@b.c".into());
    let tr2 = ScriptedTransport {
        replies: Arc::new(Mutex::new(
            vec![
                json_ok(&TokenResponse::bearer("acc_2".into(), 3600, "ref_2".into())),
                Ok(FirstPartyResponse {
                    status: 200,
                    headers: vec![],
                    body: vec![],
                }),
            ]
            .into(),
        )),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let ctx2 = AuthorizedContext {
        transport: &tr2,
        origins: &origins,
        client_id: "flash-mac",
        now_s: 1_000,
    };
    let err2 =
        fetch_account(&ctx2, &mut session2, |_| Err((HostStatus::Denied, -25308))).unwrap_err();
    assert!(matches!(err2, AuthorizedError::SecretStore(-25308)));
    assert!(tr2.seen.lock().unwrap()[1].0.contains("/oauth/revoke"));
}

#[test]
fn authorized_maps_403_problem_and_429_retry_after() {
    let origins = test_origins();
    let mut session = StoredSession::new("ref_1".into(), "acc_1".into(), 5_000, "a@b.c".into());
    let tr = ScriptedTransport {
        replies: Arc::new(Mutex::new(
            vec![
                Ok(FirstPartyResponse {
                    status: 429,
                    headers: vec![("retry-after".to_owned(), "120".to_owned())],
                    body: vec![],
                }),
                json_status(403, &ErrorBody::new(ErrorCode::Forbidden), vec![]),
                Ok(FirstPartyResponse {
                    status: 200,
                    headers: vec![],
                    body: b"not-json".to_vec(),
                }),
            ]
            .into(),
        )),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let ctx = AuthorizedContext {
        transport: &tr,
        origins: &origins,
        client_id: "flash-mac",
        now_s: 1_000,
    };
    assert!(matches!(
        fetch_account(&ctx, &mut session, |_| Ok(())),
        Err(AuthorizedError::RateLimited(Some(120)))
    ));
    assert!(matches!(
        fetch_account(&ctx, &mut session, |_| Ok(())),
        Err(AuthorizedError::Reason(AccountReason::Server))
    ));
    assert!(matches!(
        fetch_account(&ctx, &mut session, |_| Ok(())),
        Err(AuthorizedError::Reason(AccountReason::Server))
    ));
}

fn advance_s(clock: &CoreClock, secs: i64) {
    clock.set_fake(clock.now_ms() + secs * 1000);
}

#[test]
fn cloud_signed_out_costs_nothing() {
    let scratch = Scratch::new("cloud", "signed-out");
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let host = Arc::new(FakeHost::default());
    let factory = ScriptedFactory::new(vec![]);

    let svc = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::clone(&clock),
        events: None,
        host: Arc::clone(&host) as Arc<dyn HostServices>,
        transport: Arc::clone(&factory) as Arc<dyn CloudTransportFactory>,
        developer_mode: false,
        dev_origin: String::new(),
        proxy_setting: ProxySetting::System,
    });

    assert_eq!(svc.marker_stats(), 1);
    assert_eq!(svc.threads_started(), 0);
    assert!(!svc.has_live_worker());
    assert_eq!(host.secret_reads.load(Ordering::Acquire), 0);
    assert_eq!(host.secret_writes.load(Ordering::Acquire), 0);
    assert_eq!(host.proxy_reads.load(Ordering::Acquire), 0);
    assert_eq!(factory.builds.load(Ordering::Acquire), 0);

    advance_s(&clock, ACCOUNT_READ_PERIOD_S);
    svc.wake();
    assert_eq!(svc.threads_started(), 0);
    assert_eq!(factory.builds.load(Ordering::Acquire), 0);
    svc.shutdown();
}

#[test]
fn startup_marker_cases_and_recovery_notices() {
    let scratch = Scratch::new("cloud", "startup");
    let origin = "https://dev.example.test";

    // 1. Marker present, secret missing -> marker deleted, signed out NONE.
    write_marker_atomic(scratch.path(), &SessionMarker::new(origin.into())).unwrap();
    let host = Arc::new(FakeHost::default());
    let (tx, rx) = mpsc::channel();
    let svc = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::new(CoreClock::fixed(1_700_000_000_000)),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx.send(c);
            }
        })),
        host: Arc::clone(&host) as Arc<dyn HostServices>,
        transport: ScriptedFactory::new(vec![]),
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });
    wait_account_event(&rx);
    let snap = svc.snapshot();
    assert_eq!(snap.state, AccountState::SignedOut);
    assert_eq!(snap.reason, AccountReason::None);
    assert!(!marker_path(scratch.path()).exists());
    svc.shutdown();

    // 2. Marker present, keychain DENIED -> marker kept, signed out SECRET_STORE with os status.
    write_marker_atomic(scratch.path(), &SessionMarker::new(origin.into())).unwrap();
    let host2 = Arc::new(FakeHost::default());
    *host2.fail_read.lock().unwrap() = Some(SecretReadResult::Denied(-25308));
    let (tx2, rx2) = mpsc::channel();
    let svc2 = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::new(CoreClock::fixed(1_700_000_000_000)),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx2.send(c);
            }
        })),
        host: Arc::clone(&host2) as Arc<dyn HostServices>,
        transport: ScriptedFactory::new(vec![]),
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });
    wait_account_event(&rx2);
    let snap2 = svc2.snapshot();
    assert_eq!(snap2.state, AccountState::SignedOut);
    assert_eq!(snap2.reason, AccountReason::SecretStore);
    assert_eq!(snap2.host_status, -25308);
    assert!(
        marker_path(scratch.path()).exists(),
        "marker must stay on DENIED"
    );
    svc2.shutdown();
}

#[test]
fn startup_recovery_notices_deduplicate() {
    let scratch = Scratch::new("cloud", "startup-notices");
    let origin = "https://dev.example.test";
    let key = secret_key(origin);
    write_marker_atomic(scratch.path(), &SessionMarker::new(origin.into())).unwrap();

    // Good secret + scheduled account read after 10 s + recovery notice deduplication.
    let clock3 = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let host3 = Arc::new(FakeHost::default());
    let stored = StoredSession::new(
        "ref_ok".into(),
        "acc_ok".into(),
        1_700_005_000,
        "old@example.com".into(),
    );
    host3.put(&key, &stored.encode().unwrap());
    let mut due_account = sample_account("new@example.com");
    due_account.two_factor_recovery =
        Some(TwoFactorRecovery::new(1_700_000_100, 1_700_259_300, true));
    let factory3 = ScriptedFactory::new(vec![
        json_ok(&sample_account("new@example.com")),
        json_ok(&due_account),
    ]);
    let (tx3, rx3) = mpsc::channel();
    let svc3 = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::clone(&clock3),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx3.send(c);
            }
        })),
        host: Arc::clone(&host3) as Arc<dyn HostServices>,
        transport: Arc::clone(&factory3) as Arc<dyn CloudTransportFactory>,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });
    let ev_start = wait_account_event(&rx3);
    assert_eq!(ev_start.notices, 0);
    let snap3 = svc3.snapshot();
    assert_eq!(snap3.state, AccountState::SignedIn);
    assert_eq!(snap3.email, "old@example.com");
    assert_ne!(snap3.flags & ACCOUNT_FLAG_STALE, 0);
    assert_ne!(snap3.flags & ACCOUNT_FLAG_SERVER, 0);
    assert_ne!(snap3.flags & ACCOUNT_FLAG_DEVELOPMENT_SERVER, 0);
    assert_eq!(factory3.builds.load(Ordering::Acquire), 0);

    // Advance 10 s -> first account read runs, publishes RECOVERY_WAITING once, updates email.
    advance_s(&clock3, ACCOUNT_START_DELAY_S);
    svc3.wake();
    let ev_first = wait_account_event(&rx3);
    assert_eq!(ev_first.notices, ACCOUNT_NOTICE_RECOVERY_WAITING);
    let snap4 = svc3.snapshot();
    assert_eq!(snap4.email, "new@example.com");
    assert_eq!(snap4.flags & ACCOUNT_FLAG_STALE, 0);
    assert_ne!(snap4.flags & ACCOUNT_FLAG_TWO_FACTOR, 0);
    assert_ne!(snap4.flags & ACCOUNT_FLAG_DELETION_PENDING, 0);
    assert_ne!(snap4.flags & ACCOUNT_FLAG_RECOVERY_WAITING, 0);
    assert_ne!(snap4.flags & ACCOUNT_FLAG_EMAIL_CHANGE_OPEN, 0);
    // Marker updated before event fired.
    assert!(matches!(
        read_marker(scratch.path()),
        MarkerRead::Present(m) if m.notified_recovery_at == 1_700_000_100
    ));
    // Changed email persisted to secret.
    let updated_secret = StoredSession::decode(&host3.get(&key).unwrap()).unwrap();
    assert_eq!(updated_secret.email, "new@example.com");

    // Refresh inside 60 s gap makes no new request.
    svc3.refresh().unwrap();
    let ev_gap = wait_account_event(&rx3);
    assert_eq!(ev_gap.notices, 0);
    assert_eq!(factory3.builds.load(Ordering::Acquire), 1);

    // Advance 61 s and refresh -> recovery is now due -> RECOVERY_DUE notice only (WAITING not repeated).
    advance_s(&clock3, 61);
    svc3.refresh().unwrap();
    let ev_due = wait_account_event(&rx3);
    assert_eq!(ev_due.notices, ACCOUNT_NOTICE_RECOVERY_DUE);
    assert_ne!(svc3.snapshot().flags & ACCOUNT_FLAG_RECOVERY_DUE, 0);
    svc3.shutdown();
}

#[test]
fn sign_out_deletes_marker_revokes_and_deletes_secret() {
    let scratch = Scratch::new("cloud", "signout");
    let origin = "https://dev.example.test";
    let key = secret_key(origin);
    write_marker_atomic(scratch.path(), &SessionMarker::new(origin.into())).unwrap();

    let host = Arc::new(FakeHost::default());
    let stored = StoredSession::new(
        "ref_so".into(),
        "acc_so".into(),
        1_700_005_000,
        "a@b.c".into(),
    );
    host.put(&key, &stored.encode().unwrap());

    let factory = ScriptedFactory::new(vec![Err(FirstPartyError::Offline)]);
    let (tx, rx) = mpsc::channel();
    let svc = CloudService::new(CloudServiceConfig {
        data_dir: scratch.path().to_path_buf(),
        clock: Arc::new(CoreClock::fixed(1_700_000_000_000)),
        events: Some(Arc::new(move |ev| {
            if let Event::AccountChanged(c) = ev {
                let _ = tx.send(c);
            }
        })),
        host: Arc::clone(&host) as Arc<dyn HostServices>,
        transport: Arc::clone(&factory) as Arc<dyn CloudTransportFactory>,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });
    wait_account_event(&rx); // startup secret read
    svc.sign_out().unwrap();
    wait_account_event(&rx); // SIGNING_OUT
    wait_account_event(&rx); // SIGNED_OUT

    let snap = svc.snapshot();
    assert_eq!(snap.state, AccountState::SignedOut);
    assert_eq!(snap.reason, AccountReason::SignOutUnreached);
    assert!(!marker_path(scratch.path()).exists());
    assert!(host.get(&key).is_none());
    svc.shutdown();
}

#[test]
fn no_secret_reaches_debug() {
    let session = StoredSession::new(
        "CANARY_REFRESH_TOKEN".into(),
        "CANARY_ACCESS_TOKEN".into(),
        1_700_000_000,
        "canary@example.com".into(),
    );
    let flow = DeviceFlow {
        device_code: "CANARY_DEVICE_CODE".into(),
        user_code: "CANARY-CODE".into(),
        verification_uri: "https://canary.origin/device".into(),
        verification_uri_complete: "https://canary.origin/device?user_code=CANARY-CODE".into(),
        expires_at: 100,
        interval_s: 5,
        next_poll_at: 5,
        api_origin: "https://canary.origin".into(),
    };
    let snap = AccountSnapshot {
        email: "canary@example.com".into(),
        user_code: "CANARY-CODE".into(),
        verification_uri: "https://canary.origin/device".into(),
        verification_uri_complete: "https://canary.origin/device?user_code=CANARY-CODE".into(),
        manage_url: "https://canary.origin/account".into(),
        server_origin: "https://canary.origin".into(),
        ..AccountSnapshot::default()
    };

    let combined = format!("{session:?} {flow:?} {snap:?}");
    for canary in [
        "CANARY_REFRESH_TOKEN",
        "CANARY_ACCESS_TOKEN",
        "CANARY_DEVICE_CODE",
        "CANARY-CODE",
        "canary@example.com",
        "canary.origin",
    ] {
        assert!(
            !combined.contains(canary),
            "secret leaked into Debug: {canary}"
        );
    }
}

#[test]
fn cloud_no_secret_reaches_logs() {
    let scratch = Scratch::new("cloud", "log-canary");
    let origin = "https://canary.origin.test";
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let host = Arc::new(FakeHost::default());
    let factory = ScriptedFactory::new(vec![
        json_ok(&DeviceAuthorizationResponse::new(
            "CANARY_DEVICE_CODE".into(),
            "CNRY-1234".into(),
            format!("{origin}/device"),
            Some(format!("{origin}/device?user_code=CNRY-1234")),
            600,
            Some(5),
        )),
        json_ok(&TokenResponse::bearer(
            "CANARY_ACCESS_TOKEN".into(),
            3600,
            "CANARY_REFRESH_TOKEN".into(),
        )),
        json_ok(&sample_account("canary.user@example.com")),
        Ok(FirstPartyResponse {
            status: 200,
            headers: vec![],
            body: vec![],
        }),
    ]);

    let cap = test_log::capture();
    let before = cap.all_lines().len();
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
        transport: Arc::clone(&factory) as Arc<dyn CloudTransportFactory>,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });
    svc.sign_in().unwrap();
    wait_account_event(&rx); // STARTING
    wait_account_event(&rx); // AWAITING_APPROVAL
    advance_s(&clock, 5);
    svc.wake();
    wait_account_event(&rx); // SIGNED_IN (stale)
    wait_account_event(&rx); // SIGNED_IN (account loaded)
    svc.sign_out().unwrap();
    wait_account_event(&rx); // SIGNING_OUT
    wait_account_event(&rx); // SIGNED_OUT
    svc.shutdown();

    let lines = cap.all_lines();
    let all_logs = lines[before..].join("\n");
    for canary in [
        "CANARY_DEVICE_CODE",
        "CNRY-1234",
        "CANARY_ACCESS_TOKEN",
        "CANARY_REFRESH_TOKEN",
        "canary.user@example.com",
        "canary.origin.test",
    ] {
        assert!(
            !all_logs.contains(canary),
            "secret leaked into logs: {canary}\n{all_logs}"
        );
    }
}

#[test]
fn refresh_respects_retry_after_window() {
    let scratch = Scratch::new("cloud", "retry-after");
    let origin = "https://dev.example.test";
    let key = secret_key(origin);
    write_marker_atomic(scratch.path(), &SessionMarker::new(origin.into())).unwrap();

    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let host = Arc::new(FakeHost::default());
    let stored = StoredSession::new(
        "ref_ok".into(),
        "acc_ok".into(),
        1_700_005_000,
        "ada@example.com".into(),
    );
    host.put(&key, &stored.encode().unwrap());

    let rate_limited = Ok(FirstPartyResponse {
        status: 429,
        headers: vec![("retry-after".to_owned(), "300".to_owned())],
        body: vec![],
    });
    let factory = ScriptedFactory::new(vec![
        rate_limited,
        json_ok(&sample_account("ada@example.com")),
    ]);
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
        transport: Arc::clone(&factory) as Arc<dyn CloudTransportFactory>,
        developer_mode: true,
        dev_origin: origin.into(),
        proxy_setting: ProxySetting::Off,
    });
    wait_account_event(&rx); // startup SignedIn (stale)

    // First scheduled read at t + 10s gets 429 Retry-After: 300.
    advance_s(&clock, ACCOUNT_START_DELAY_S);
    svc.wake();
    wait_account_event(&rx);
    assert_eq!(svc.snapshot().reason, AccountReason::RateLimited);
    assert_eq!(factory.builds.load(Ordering::Acquire), 1);

    // Refresh at t + 61s is past the 60 s cap but inside Retry-After: 300 -> zero requests.
    advance_s(&clock, 61);
    svc.refresh().unwrap();
    wait_account_event(&rx);
    assert_eq!(factory.builds.load(Ordering::Acquire), 1);
    assert_eq!(svc.snapshot().reason, AccountReason::RateLimited);

    // Refresh at t + 301s is past Retry-After: 300 -> request runs and clears rate limit.
    advance_s(&clock, 240);
    svc.refresh().unwrap();
    wait_account_event(&rx);
    assert_eq!(factory.builds.load(Ordering::Acquire), 2);
    assert_eq!(svc.snapshot().reason, AccountReason::None);
    svc.shutdown();
}
