//! The address change, revert, second notification address and two-factor recovery bodies: exact
//! JSON, and the two directions of compatibility with 0.2.0 (an older body decodes here, and a
//! body with the new members decodes into 0.2.0's own shapes).

use flash_types::account::TwoFactorRecovery;
use flash_types::auth::{
    EmailChangeRequest, EmailChanged, EmailRevert, LinkToken, NotificationAddressRequest,
    SignInOutcome,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

fn round_trip<T>(value: &T, literal: &str)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let written = serde_json::to_string(value).unwrap_or_else(|e| panic!("{literal}: {e}"));
    assert_eq!(written, literal);
    let read: T = serde_json::from_str(literal).unwrap_or_else(|e| panic!("{literal}: {e}"));
    assert_eq!(&read, value);
}

#[test]
fn the_change_and_revert_bodies_are_exact() {
    round_trip(
        &EmailChangeRequest {
            email: "new@example.test".to_owned(),
        },
        r#"{"email":"new@example.test"}"#,
    );
    round_trip(
        &LinkToken {
            token: "fle_1".to_owned(),
        },
        r#"{"token":"fle_1"}"#,
    );
    round_trip(
        &EmailChanged::new("new@example.test".to_owned()),
        r#"{"email":"new@example.test"}"#,
    );
    round_trip(
        &EmailRevert {
            token: "fle_2".to_owned(),
            password: "pw".to_owned(),
            code: Some("123456".to_owned()),
            backup_code: None,
            passkey: None,
        },
        r#"{"token":"fle_2","password":"pw","code":"123456"}"#,
    );
    round_trip(
        &EmailRevert {
            token: "fle_2".to_owned(),
            password: "pw".to_owned(),
            code: None,
            backup_code: None,
            passkey: None,
        },
        r#"{"token":"fle_2","password":"pw"}"#,
    );
    round_trip(
        &NotificationAddressRequest {
            email: "backup@example.test".to_owned(),
        },
        r#"{"email":"backup@example.test"}"#,
    );
}

#[test]
fn a_second_factor_step_from_a_server_before_recovery_decodes() {
    let older: SignInOutcome =
        serde_json::from_str(r#"{"status":"second_factor_required","challenge":"flc_ab"}"#)
            .unwrap();
    assert_eq!(
        older,
        SignInOutcome::SecondFactorRequired {
            challenge: "flc_ab".to_owned(),
            two_factor_recovery: None,
            methods: Vec::new(),
        }
    );
}

#[test]
fn the_second_factor_step_shows_its_recovery_in_debug_but_not_its_challenge() {
    let printed = format!(
        "{:?}",
        SignInOutcome::SecondFactorRequired {
            challenge: "flc_canary-7d41".to_owned(),
            two_factor_recovery: Some(TwoFactorRecovery::new(11, 22, false)),
            methods: Vec::new(),
        }
    );
    assert!(!printed.contains("canary"), "{printed}");
    assert!(
        printed.contains("requested_at: 11") && printed.contains("completes_at: 22"),
        "{printed}"
    );
}

/// The shapes of 0.2.0 (tag `types-v0.2.0`), copied as they were, so a client that has not moved
/// to 0.3.0 is checked against what this release sends.
mod v0_2_0 {
    use serde::Deserialize;

    #[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
    pub struct Account {
        pub email: String,
        pub created_at: i64,
        pub two_factor: bool,
        pub backup_codes_left: u32,
        pub deletion: Option<Deletion>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
    pub struct Deletion {
        pub purge_at: i64,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
    #[serde(tag = "status", rename_all = "snake_case")]
    pub enum SignInOutcome {
        SignedIn,
        SecondFactorRequired {
            challenge: String,
        },
        DeletionPending {
            challenge: String,
            purge_at: i64,
        },
        #[serde(other)]
        Unknown,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
    #[serde(tag = "status", rename_all = "snake_case")]
    pub enum StatusReply {
        CheckEmail,
        PasswordReset,
        #[serde(other)]
        Unknown,
    }
}

#[test]
fn a_client_on_the_previous_release_reads_the_new_members_as_before() {
    let account: v0_2_0::Account = serde_json::from_str(
        r#"{"email":"ada@example.test","created_at":1,"two_factor":true,"backup_codes_left":3,"deletion":null,"two_factor_recovery":{"requested_at":1,"completes_at":2,"ready":false},"email_change":{"changed_at":1,"revert_until":2},"notification_address":{"email":"b@example.test","verified_at":1}}"#,
    )
    .unwrap();
    assert_eq!(
        account,
        v0_2_0::Account {
            email: "ada@example.test".to_owned(),
            created_at: 1,
            two_factor: true,
            backup_codes_left: 3,
            deletion: None,
        }
    );
    let step: v0_2_0::SignInOutcome = serde_json::from_str(
        r#"{"status":"second_factor_required","challenge":"flc_ab","two_factor_recovery":{"requested_at":1,"completes_at":2,"ready":true}}"#,
    )
    .unwrap();
    assert_eq!(
        step,
        v0_2_0::SignInOutcome::SecondFactorRequired {
            challenge: "flc_ab".to_owned()
        }
    );
    let restored: v0_2_0::StatusReply =
        serde_json::from_str(r#"{"status":"email_restored"}"#).unwrap();
    assert_eq!(restored, v0_2_0::StatusReply::Unknown);
}
