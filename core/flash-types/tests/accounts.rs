//! The account and sign-in bodies as the site and the apps see them: exact JSON, tolerance for
//! what a newer side sends, and no secret in `Debug`.

use flash_types::account::{
    Account, AccountParts, Deletion, EmailChange, NotificationAddress, Session, SessionKind,
    SignInMethods, TwoFactorRecovery,
};
use flash_types::auth::{
    BackupCodes, ChallengeRequest, DeletionScheduled, DeviceCodeRequest, DeviceRequestView,
    EmailRevert, LinkToken, PasswordChange, PasswordResetComplete, PasswordResetRequest,
    ReauthRequest, SecondFactorProof, SecondFactorRequest, SignInOutcome, SignInRequest,
    SignUpComplete, SignUpRequest, StatusReply, TotpConfirm, TotpSetup,
};
use flash_types::auth::{
    OAuthCompleteRequest, OAuthStart, ProviderSignUpComplete, ReauthOutcome, RegenerateRequest,
};
use flash_types::oauth::{DeviceAuthorizationResponse, TokenResponse};
use flash_types::passkey::{
    AssertionResponseJson, AttestationResponseJson, AuthenticationResponseJson,
    ClientExtensionOutputs, PasskeyCreated, PasskeyRegistration, RegistrationResponseJson,
};
use flash_types::store::{RatingRequest, ReportReason, ReportRequest, TicketResponse};
use flash_types::sync::{
    Change, ChangeResult, ChangesPage, Conflict, ConflictParts, ItemState, PushReply, PushRequest,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

const CANARY: &str = "canary-7d41-secret";

fn round_trip<T>(value: &T, literal: &str)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let written = serde_json::to_string(value).unwrap_or_else(|e| panic!("{literal}: {e}"));
    assert_eq!(written, literal);
    let read: T = serde_json::from_str(literal).unwrap_or_else(|e| panic!("{literal}: {e}"));
    assert_eq!(&read, value);
}

/// An account with nothing optional set.
fn plain_account() -> AccountParts {
    AccountParts {
        email: "ada@example.test".to_owned(),
        created_at: 1,
        two_factor: false,
        backup_codes_left: 0,
        deletion: None,
        two_factor_recovery: None,
        email_change: None,
        notification_address: None,
        sign_in: SignInMethods::default(),
        second_factor_on: false,
    }
}

#[test]
fn the_account_answer_is_exact() {
    round_trip(
        &Account::new(AccountParts {
            created_at: 1_764_400_000,
            two_factor: true,
            backup_codes_left: 10,
            deletion: Some(Deletion::new(1_767_000_000)),
            two_factor_recovery: Some(TwoFactorRecovery::new(1_764_500_000, 1_764_759_200, false)),
            email_change: Some(EmailChange::new(1_764_400_100, 1_764_659_300)),
            notification_address: Some(NotificationAddress::new(
                "ada.backup@example.test".to_owned(),
                1_764_400_200,
            )),
            sign_in: SignInMethods::new(true, 2, 1),
            second_factor_on: true,
            ..plain_account()
        }),
        r#"{"email":"ada@example.test","created_at":1764400000,"two_factor":true,"backup_codes_left":10,"deletion":{"purge_at":1767000000},"two_factor_recovery":{"requested_at":1764500000,"completes_at":1764759200,"ready":false},"email_change":{"changed_at":1764400100,"revert_until":1764659300},"notification_address":{"email":"ada.backup@example.test","verified_at":1764400200},"sign_in":{"password":true,"identities":2,"passkeys":1},"second_factor_on":true}"#,
    );
    round_trip(
        &Account::new(plain_account()),
        r#"{"email":"ada@example.test","created_at":1,"two_factor":false,"backup_codes_left":0,"deletion":null,"two_factor_recovery":null,"email_change":null,"notification_address":null,"sign_in":{"password":false,"identities":0,"passkeys":0},"second_factor_on":false}"#,
    );
}

#[test]
fn an_account_from_a_server_before_recovery_decodes() {
    let older: Account = serde_json::from_str(
        r#"{"email":"ada@example.test","created_at":1,"two_factor":false,"backup_codes_left":0,"deletion":null}"#,
    )
    .unwrap();
    assert_eq!(older, Account::new(plain_account()));
}

#[test]
fn a_session_answer_is_exact_and_a_newer_kind_decodes() {
    round_trip(
        &Session::new(
            7,
            SessionKind::App,
            Some("flash for Mac".to_owned()),
            10,
            20,
            false,
        ),
        r#"{"id":7,"kind":"app","client":"flash for Mac","created_at":10,"last_seen_at":20,"current":false}"#,
    );
    round_trip(
        &Session::new(8, SessionKind::Web, None, 10, 20, true),
        r#"{"id":8,"kind":"web","client":null,"created_at":10,"last_seen_at":20,"current":true}"#,
    );
    let newer: Session = serde_json::from_str(
        r#"{"id":9,"kind":"passkey_device","client":null,"created_at":1,"last_seen_at":2,"current":false,"extra":1}"#,
    )
    .unwrap();
    assert_eq!(newer.kind, SessionKind::Unknown);
}

#[test]
fn sign_in_outcomes_are_tagged_by_status() {
    round_trip(&SignInOutcome::SignedIn, r#"{"status":"signed_in"}"#);
    round_trip(
        &SignInOutcome::SecondFactorRequired {
            challenge: "flc_ab".to_owned(),
            two_factor_recovery: None,
            methods: Vec::new(),
        },
        r#"{"status":"second_factor_required","challenge":"flc_ab"}"#,
    );
    round_trip(
        &SignInOutcome::SecondFactorRequired {
            challenge: "flc_ab".to_owned(),
            two_factor_recovery: Some(TwoFactorRecovery::new(10, 20, true)),
            methods: Vec::new(),
        },
        r#"{"status":"second_factor_required","challenge":"flc_ab","two_factor_recovery":{"requested_at":10,"completes_at":20,"ready":true}}"#,
    );
    round_trip(
        &SignInOutcome::DeletionPending {
            challenge: "flc_cd".to_owned(),
            purge_at: 1_767_000_000,
        },
        r#"{"status":"deletion_pending","challenge":"flc_cd","purge_at":1767000000}"#,
    );
    let newer: SignInOutcome =
        serde_json::from_str(r#"{"status":"passkey_required","options":{}}"#).unwrap();
    assert_eq!(newer, SignInOutcome::Unknown);
    assert!(serde_json::to_string(&SignInOutcome::Unknown).is_err());
}

#[test]
fn status_replies_are_tagged_by_status() {
    round_trip(&StatusReply::CheckEmail, r#"{"status":"check_email"}"#);
    round_trip(
        &StatusReply::PasswordReset,
        r#"{"status":"password_reset"}"#,
    );
    round_trip(
        &StatusReply::EmailRestored,
        r#"{"status":"email_restored"}"#,
    );
    let newer: StatusReply = serde_json::from_str(r#"{"status":"queued"}"#).unwrap();
    assert_eq!(newer, StatusReply::Unknown);
}

#[test]
fn requests_ignore_members_they_do_not_know() {
    let sign_in: SignInRequest =
        serde_json::from_str(r#"{"email":"a@b.test","password":"p","remember":true}"#).unwrap();
    assert_eq!(sign_in.email, "a@b.test");
    let second: SecondFactorRequest =
        serde_json::from_str(r#"{"challenge":"flc_x","code":"123456","device":"x"}"#).unwrap();
    assert_eq!(second.code.as_deref(), Some("123456"));
    assert_eq!(second.backup_code, None);
    let proof: SecondFactorProof =
        serde_json::from_str(r#"{"backup_code":"BCDF-GHJK-LMNP-QRST"}"#).unwrap();
    assert_eq!(proof.code, None);
    let reauth: ReauthRequest = serde_json::from_str(r#"{"password":"p"}"#).unwrap();
    assert_eq!((reauth.code, reauth.backup_code), (None, None));
}

#[test]
fn absent_optional_codes_are_left_out() {
    let request = SecondFactorRequest {
        challenge: "flc_x".to_owned(),
        code: Some("123456".to_owned()),
        backup_code: None,
        passkey: None,
    };
    assert_eq!(
        serde_json::to_string(&request).unwrap(),
        r#"{"challenge":"flc_x","code":"123456"}"#
    );
}

#[test]
fn the_other_bodies_are_exact() {
    round_trip(
        &SignUpRequest {
            email: "a@b.test".to_owned(),
        },
        r#"{"email":"a@b.test"}"#,
    );
    round_trip(
        &SignUpComplete {
            token: "fle_1".to_owned(),
            password: "pw".to_owned(),
        },
        r#"{"token":"fle_1","password":"pw"}"#,
    );
    round_trip(
        &PasswordResetRequest {
            email: "a@b.test".to_owned(),
        },
        r#"{"email":"a@b.test"}"#,
    );
    round_trip(
        &PasswordChange {
            new_password: "pw".to_owned(),
        },
        r#"{"new_password":"pw"}"#,
    );
    round_trip(
        &TotpSetup::new(
            "JBSW".to_owned(),
            "otpauth://x".to_owned(),
            "<svg/>".to_owned(),
            5,
        ),
        r#"{"secret_base32":"JBSW","otpauth_uri":"otpauth://x","qr_svg":"<svg/>","expires_at":5}"#,
    );
    round_trip(
        &BackupCodes::new(vec!["BCDF-GHJK-LMNP-QRST".to_owned()]),
        r#"{"backup_codes":["BCDF-GHJK-LMNP-QRST"]}"#,
    );
    round_trip(
        &DeviceRequestView::new("flash for Mac".to_owned(), "WDJB-MJHT".to_owned(), 1, 2),
        r#"{"client_name":"flash for Mac","user_code":"WDJB-MJHT","requested_at":1,"expires_at":2}"#,
    );
    round_trip(
        &DeletionScheduled::new(1_767_000_000),
        r#"{"purge_at":1767000000}"#,
    );
}

/// The request types that carry a secret, each with the canary in every secret member.
fn secret_requests() -> Vec<(&'static str, String)> {
    let c = || CANARY.to_owned();
    vec![
        (
            "SignUpComplete",
            format!(
                "{:?}",
                SignUpComplete {
                    token: c(),
                    password: c()
                }
            ),
        ),
        (
            "SignInRequest",
            format!(
                "{:?}",
                SignInRequest {
                    email: "a@b.test".to_owned(),
                    password: c()
                }
            ),
        ),
        (
            "SignInOutcome",
            format!(
                "{:?} {:?}",
                SignInOutcome::SecondFactorRequired {
                    challenge: c(),
                    two_factor_recovery: None,
                    methods: Vec::new()
                },
                SignInOutcome::DeletionPending {
                    challenge: c(),
                    purge_at: 1
                }
            ),
        ),
        (
            "SecondFactorRequest",
            format!(
                "{:?}",
                SecondFactorRequest {
                    challenge: c(),
                    code: Some(c()),
                    backup_code: Some(c()),
                    passkey: None
                }
            ),
        ),
        (
            "ChallengeRequest",
            format!("{:?}", ChallengeRequest { challenge: c() }),
        ),
        (
            "ReauthRequest",
            format!(
                "{:?}",
                ReauthRequest {
                    password: c(),
                    code: Some(c()),
                    backup_code: Some(c()),
                    passkey: None
                }
            ),
        ),
        (
            "PasswordResetComplete",
            format!(
                "{:?}",
                PasswordResetComplete {
                    token: c(),
                    password: c(),
                    remove_identities: vec![7]
                }
            ),
        ),
        ("LinkToken", format!("{:?}", LinkToken { token: c() })),
        (
            "EmailRevert",
            format!(
                "{:?}",
                EmailRevert {
                    token: c(),
                    password: c(),
                    code: Some(c()),
                    backup_code: Some(c()),
                    passkey: None
                }
            ),
        ),
    ]
}

/// The answer types that carry a secret, and the remaining requests.
fn secret_answers() -> Vec<(&'static str, String)> {
    let c = || CANARY.to_owned();
    vec![
        (
            "PasswordChange",
            format!("{:?}", PasswordChange { new_password: c() }),
        ),
        (
            "TotpSetup",
            format!("{:?}", TotpSetup::new(c(), c(), c(), 1)),
        ),
        ("TotpConfirm", format!("{:?}", TotpConfirm { code: c() })),
        (
            "SecondFactorProof",
            format!(
                "{:?}",
                SecondFactorProof {
                    code: Some(c()),
                    backup_code: Some(c()),
                    passkey: None
                }
            ),
        ),
        (
            "BackupCodes",
            format!("{:?}", BackupCodes::new(vec![c(), c()])),
        ),
        (
            "DeviceCodeRequest",
            format!("{:?}", DeviceCodeRequest { user_code: c() }),
        ),
        (
            "DeviceRequestView",
            format!(
                "{:?}",
                DeviceRequestView::new("flash for Mac".to_owned(), c(), 1, 2)
            ),
        ),
        (
            "DeviceAuthorizationResponse",
            format!(
                "{:?}",
                DeviceAuthorizationResponse::new(
                    c(),
                    c(),
                    "https://x.test/device".to_owned(),
                    None,
                    600,
                    Some(5)
                )
            ),
        ),
        (
            "TokenResponse",
            format!("{:?}", TokenResponse::bearer(c(), 3600, c())),
        ),
    ]
    .into_iter()
    .chain(sign_in_secrets())
    .chain(sync_secrets())
    .collect()
}

/// A passkey assertion with the canary in every binary member.
fn canary_assertion() -> AuthenticationResponseJson {
    let c = || CANARY.to_owned();
    AuthenticationResponseJson {
        id: c(),
        raw_id: c(),
        response: AssertionResponseJson {
            client_data_json: c(),
            authenticator_data: c(),
            signature: c(),
            user_handle: Some(c()),
        },
        authenticator_attachment: None,
        client_extension_results: ClientExtensionOutputs::default(),
        credential_type: "public-key".to_owned(),
    }
}

/// A passkey registration with the canary in every binary member.
fn canary_registration() -> RegistrationResponseJson {
    let c = || CANARY.to_owned();
    RegistrationResponseJson {
        id: c(),
        raw_id: c(),
        response: AttestationResponseJson {
            client_data_json: c(),
            attestation_object: c(),
            transports: Vec::new(),
        },
        authenticator_attachment: None,
        client_extension_results: ClientExtensionOutputs::default(),
        credential_type: "public-key".to_owned(),
    }
}

/// The provider sign-in and passkey types that carry a secret.
fn sign_in_secrets() -> Vec<(&'static str, String)> {
    let c = || CANARY.to_owned();
    let assertion = canary_assertion;
    let registration = canary_registration;
    vec![
        ("OAuthStart", format!("{:?}", OAuthStart::new(c()))),
        (
            "OAuthCompleteRequest",
            format!(
                "{:?}",
                OAuthCompleteRequest {
                    state: c(),
                    code: Some(c()),
                    iss: None,
                    error: None
                }
            ),
        ),
        (
            "ProviderSignUpComplete",
            format!("{:?}", ProviderSignUpComplete { token: c() }),
        ),
        (
            "ReauthOutcome",
            format!(
                "{:?}",
                ReauthOutcome::SecondFactorRequired {
                    challenge: c(),
                    methods: Vec::new()
                }
            ),
        ),
        (
            "RegenerateRequest",
            format!(
                "{:?}",
                RegenerateRequest {
                    code: Some(c()),
                    passkey: Some(assertion())
                }
            ),
        ),
        ("AuthenticationResponseJson", format!("{:?}", assertion())),
        (
            "AssertionResponseJson",
            format!("{:?}", assertion().response),
        ),
        ("RegistrationResponseJson", format!("{:?}", registration())),
        (
            "AttestationResponseJson",
            format!("{:?}", registration().response),
        ),
        (
            "PasskeyRegistration",
            format!(
                "{:?}",
                PasskeyRegistration {
                    credential: registration(),
                    name: None
                }
            ),
        ),
        (
            "PasskeyCreated",
            format!("{:?}", PasskeyCreated::new(1, Some(vec![c()]))),
        ),
        (
            "SecondFactorRequest with a passkey",
            format!(
                "{:?}",
                SecondFactorRequest {
                    challenge: c(),
                    code: None,
                    backup_code: None,
                    passkey: Some(assertion())
                }
            ),
        ),
    ]
}

/// The sync wire types that carry an opaque item value.
fn sync_secrets() -> Vec<(&'static str, String)> {
    let c = || CANARY.to_owned();
    let key = || "snippet/0123456789abcdef0123456789abcdef".to_owned();
    let change = || Change {
        key: key(),
        base_revision: 1,
        changed_at: 10,
        deleted: false,
        value: Some(c()),
    };
    let kept = || ChangeResult::Kept {
        revision: 2,
        changed_at: 20,
        deleted: false,
        value: Some(c()),
    };
    let item_state = || ItemState::new(key(), 2, 20, false, Some(c()));
    let conflict_parts = || ConflictParts {
        id: 1,
        key: key(),
        changed_at: 10,
        lost_at: 20,
        kept_until: 30,
        value: c(),
    };
    vec![
        ("Change", format!("{:?}", change())),
        (
            "PushRequest",
            format!(
                "{:?}",
                PushRequest {
                    generation: 1,
                    sent_at: 20,
                    merge: false,
                    changes: vec![change()],
                }
            ),
        ),
        ("ChangeResult::Kept", format!("{:?}", kept())),
        (
            "PushReply",
            format!("{:?}", PushReply::new(1, 2, vec![kept()])),
        ),
        ("ItemState", format!("{:?}", item_state())),
        (
            "ChangesPage",
            format!("{:?}", ChangesPage::new(1, 2, 0, vec![item_state()], false)),
        ),
        ("ConflictParts", format!("{:?}", conflict_parts())),
        ("Conflict", format!("{:?}", Conflict::new(conflict_parts()))),
        ("TicketResponse", format!("{:?}", TicketResponse::new(c()))),
        (
            "RatingRequest",
            format!(
                "{:?}",
                RatingRequest {
                    stars: 4,
                    version: "1.2.0".to_owned(),
                    ticket: c(),
                }
            ),
        ),
        (
            "ReportRequest",
            format!(
                "{:?}",
                ReportRequest {
                    reason: ReportReason::Broken,
                    version: "1.2.0".to_owned(),
                    ticket: Some(c()),
                }
            ),
        ),
    ]
}

#[test]
fn no_secret_reaches_debug() {
    for (name, printed) in secret_requests().into_iter().chain(secret_answers()) {
        assert!(!printed.contains(CANARY), "{name}: {printed}");
        assert!(printed.contains("***"), "{name}: {printed}");
    }
}

#[test]
fn debug_still_shows_what_is_not_secret() {
    let view = format!(
        "{:?}",
        DeviceRequestView::new("flash for Mac".to_owned(), CANARY.to_owned(), 11, 22)
            .with_scope(Some("store:publish".to_owned()))
    );
    assert!(
        view.contains("flash for Mac")
            && view.contains("11")
            && view.contains("22")
            && view.contains("store:publish")
            && !view.contains(CANARY),
        "{view}"
    );
    let outcome = format!(
        "{:?}",
        SignInOutcome::DeletionPending {
            challenge: CANARY.to_owned(),
            purge_at: 1_767_000_000
        }
    );
    assert!(outcome.contains("1767000000"), "{outcome}");
}

#[cfg(feature = "openapi")]
#[test]
fn the_schemas_leave_out_the_unknown_variants() {
    use utoipa::PartialSchema;
    for (name, schema) in [
        (
            "SignInOutcome",
            serde_json::to_value(SignInOutcome::schema()).unwrap(),
        ),
        (
            "StatusReply",
            serde_json::to_value(StatusReply::schema()).unwrap(),
        ),
        (
            "SessionKind",
            serde_json::to_value(SessionKind::schema()).unwrap(),
        ),
        (
            "Provider",
            serde_json::to_value(flash_types::auth::Provider::schema()).unwrap(),
        ),
        (
            "SecondFactorMethod",
            serde_json::to_value(flash_types::auth::SecondFactorMethod::schema()).unwrap(),
        ),
        (
            "LinkOutcome",
            serde_json::to_value(flash_types::auth::LinkOutcome::schema()).unwrap(),
        ),
        (
            "ReauthOutcome",
            serde_json::to_value(ReauthOutcome::schema()).unwrap(),
        ),
        (
            "ChangeResult",
            serde_json::to_value(ChangeResult::schema()).unwrap(),
        ),
        (
            "ItemKind",
            serde_json::to_value(flash_types::sync::ItemKind::schema()).unwrap(),
        ),
        (
            "Scope",
            serde_json::to_value(flash_types::sync::Scope::schema()).unwrap(),
        ),
    ] {
        let text = schema.to_string();
        assert!(!text.contains("\"unknown\""), "{name}: {text}");
    }
}
