//! Provider sign-in and passkey bodies: exact JSON, the W3C names of the WebAuthn shapes, the
//! browser's `toJSON()` output decoding, and tolerance for older and newer servers.

use flash_types::account::{Identity, SignInMethods};
use flash_types::auth::{
    ConfirmEmailRequest, LinkOutcome, OAuthCompleteRequest, OAuthStart, OAuthStartRequest,
    PasswordResetComplete, Provider, ProviderSignUpComplete, ReauthOutcome, RegenerateRequest,
    SecondFactorMethod, SecondFactorProof, SignInMethodsAvailable, SignInOutcome,
};
use flash_types::passkey::{
    AuthenticationResponseJson, AuthenticatorSelection, CreationOptionsJson, CreationOptionsParts,
    CredentialDescriptor, CredentialParameters, Passkey, PasskeyCreated, PasskeyRegistration,
    PasskeyRename, RegistrationResponseJson, RelyingParty, RequestOptionsJson, UserEntity,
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

/// The registration of WebAuthn Level 3's test vector "ES256 Credential with No Attestation", as
/// `PublicKeyCredential.toJSON()` writes it (every binary value base64url without padding).
const W3C_REGISTRATION_JSON: &str = r#"{"id":"-R85HbTJsv3g6nAYnLo_tj9Xm6YSKzOtlP8-wzAIS-Q","rawId":"-R85HbTJsv3g6nAYnLo_tj9Xm6YSKzOtlP8-wzAIS-Q","response":{"clientDataJSON":"eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIiwiY2hhbGxlbmdlIjoiQU1NUHQ0VXh4R1RTdG5jZHE0MTdZRHdCRmk4dnBJYS1wdzhvT3VWVzRUQSIsIm9yaWdpbiI6Imh0dHBzOi8vZXhhbXBsZS5vcmciLCJjcm9zc09yaWdpbiI6ZmFsc2UsImV4dHJhRGF0YSI6ImNsaWVudERhdGFKU09OIG1heSBiZSBleHRlbmRlZCB3aXRoIGFkZGl0aW9uYWwgZmllbGRzIGluIHRoZSBmdXR1cmUsIHN1Y2ggYXMgdGhpczogQmtRZURqZGNUQnJYQmlBd0pUTEU1USJ9","authenticatorData":"v6vDdDKViwYzYNOtZGHJxHNa5_jt1GWSpeDwFFKy5LVZAAAAAIRGzLmrHbN0dQsjZ_9vOh8AIPkfOR20ybL94OpwGJy6P7Y_V5umEiszrZT_PsMwCEvkpQECAyYgASFYIK_voW-XypstI-uGzLZAmNINuQhWBi6yScM6m2cvJt9hIlggkwpWuHovymYzSwNFir-HlxfBLMaO1zKQry4mZHlrkiA","transports":["internal","hybrid"],"publicKeyAlgorithm":-7,"attestationObject":"o2NmbXRkbm9uZWdhdHRTdG10oGhhdXRoRGF0YVikv6vDdDKViwYzYNOtZGHJxHNa5_jt1GWSpeDwFFKy5LVZAAAAAIRGzLmrHbN0dQsjZ_9vOh8AIPkfOR20ybL94OpwGJy6P7Y_V5umEiszrZT_PsMwCEvkpQECAyYgASFYIK_voW-XypstI-uGzLZAmNINuQhWBi6yScM6m2cvJt9hIlggkwpWuHovymYzSwNFir-HlxfBLMaO1zKQry4mZHlrkiA"},"authenticatorAttachment":"platform","clientExtensionResults":{"credProps":{"rk":true}},"type":"public-key"}"#;

/// The authentication half of the same vector, with a user handle as a discoverable sign-in
/// sends it.
const W3C_AUTHENTICATION_JSON: &str = r#"{"id":"-R85HbTJsv3g6nAYnLo_tj9Xm6YSKzOtlP8-wzAIS-Q","rawId":"-R85HbTJsv3g6nAYnLo_tj9Xm6YSKzOtlP8-wzAIS-Q","response":{"clientDataJSON":"eyJ0eXBlIjoid2ViYXV0aG4uZ2V0IiwiY2hhbGxlbmdlIjoiT2NEblVoUVh1bFRVUG8zSlVYVDBJOTdwdnp6WUJQOXRaY2hYeWF2MDFBZyIsIm9yaWdpbiI6Imh0dHBzOi8vZXhhbXBsZS5vcmciLCJjcm9zc09yaWdpbiI6ZmFsc2V9","authenticatorData":"v6vDdDKViwYzYNOtZGHJxHNa5_jt1GWSpeDwFFKy5LUZAAAAAA","signature":"MEYCIQD1Ck4uRAkknEqFO6NhKC8JhB303UVHoTqHeAIY3v_NOAIhAISArA8Lk1OBdPV1vxGh3V14xuSGAT-TcpXqE2U-Mx6H","userHandle":"dXNlcg"},"clientExtensionResults":{},"type":"public-key"}"#;

fn w3c_assertion() -> AuthenticationResponseJson {
    serde_json::from_str(W3C_AUTHENTICATION_JSON).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_browsers_registration_json_decodes_with_its_w3c_names() {
    let registration: RegistrationResponseJson =
        serde_json::from_str(W3C_REGISTRATION_JSON).unwrap();
    assert_eq!(
        registration.raw_id,
        "-R85HbTJsv3g6nAYnLo_tj9Xm6YSKzOtlP8-wzAIS-Q"
    );
    assert_eq!(registration.id, registration.raw_id);
    assert_eq!(registration.credential_type, "public-key");
    assert_eq!(
        registration.authenticator_attachment.as_deref(),
        Some("platform")
    );
    assert_eq!(registration.response.transports, ["internal", "hybrid"]);
    assert!(
        registration
            .response
            .client_data_json
            .starts_with("eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIi")
    );
    assert!(
        registration
            .response
            .attestation_object
            .starts_with("o2NmbXRk")
    );
}

#[test]
fn the_browsers_authentication_json_decodes_with_its_w3c_names() {
    let assertion = w3c_assertion();
    assert_eq!(assertion.response.user_handle.as_deref(), Some("dXNlcg"));
    assert_eq!(
        assertion.response.authenticator_data,
        "v6vDdDKViwYzYNOtZGHJxHNa5_jt1GWSpeDwFFKy5LUZAAAAAA"
    );
    assert!(assertion.response.signature.starts_with("MEYCIQD1"));
    assert_eq!(assertion.authenticator_attachment, None);
    let written = serde_json::to_string(&assertion).unwrap();
    assert_eq!(written, W3C_AUTHENTICATION_JSON);
}

#[test]
fn the_creation_options_use_the_w3c_names() {
    let options = CreationOptionsJson::new(CreationOptionsParts {
        rp: RelyingParty::new("example.org".to_owned(), "flash".to_owned()),
        user: UserEntity::new(
            "dXNlcg".to_owned(),
            "ada@example.test".to_owned(),
            "ada@example.test".to_owned(),
        ),
        challenge: "Y2g".to_owned(),
        pub_key_cred_params: vec![
            CredentialParameters::new("public-key".to_owned(), -8),
            CredentialParameters::new("public-key".to_owned(), -7),
        ],
        timeout: 300_000,
        exclude_credentials: vec![CredentialDescriptor::new(
            "public-key".to_owned(),
            "aWQ".to_owned(),
            vec!["internal".to_owned()],
        )],
        authenticator_selection: AuthenticatorSelection::new(
            "required".to_owned(),
            true,
            "required".to_owned(),
        ),
        attestation: "none".to_owned(),
    });
    round_trip(
        &options,
        r#"{"rp":{"id":"example.org","name":"flash"},"user":{"id":"dXNlcg","name":"ada@example.test","displayName":"ada@example.test"},"challenge":"Y2g","pubKeyCredParams":[{"type":"public-key","alg":-8},{"type":"public-key","alg":-7}],"timeout":300000,"excludeCredentials":[{"type":"public-key","id":"aWQ","transports":["internal"]}],"authenticatorSelection":{"residentKey":"required","requireResidentKey":true,"userVerification":"required"},"attestation":"none"}"#,
    );
}

#[test]
fn the_request_options_use_the_w3c_names() {
    round_trip(
        &RequestOptionsJson::new(
            "Y2g".to_owned(),
            300_000,
            "example.org".to_owned(),
            vec![CredentialDescriptor::new(
                "public-key".to_owned(),
                "aWQ".to_owned(),
                Vec::new(),
            )],
            "required".to_owned(),
        ),
        r#"{"challenge":"Y2g","timeout":300000,"rpId":"example.org","allowCredentials":[{"type":"public-key","id":"aWQ"}],"userVerification":"required"}"#,
    );
}

#[test]
fn the_passkey_bodies_are_exact() {
    round_trip(
        &Passkey::new(4, "MacBook".to_owned(), 10, Some(20), true),
        r#"{"id":4,"name":"MacBook","created_at":10,"last_used_at":20,"backed_up":true}"#,
    );
    round_trip(
        &Passkey::new(5, "Key".to_owned(), 10, None, false),
        r#"{"id":5,"name":"Key","created_at":10,"last_used_at":null,"backed_up":false}"#,
    );
    round_trip(
        &PasskeyCreated::new(4, Some(vec!["BCDF-GHJK".to_owned()])),
        r#"{"id":4,"backup_codes":["BCDF-GHJK"]}"#,
    );
    round_trip(&PasskeyCreated::new(4, None), r#"{"id":4}"#);
    round_trip(
        &PasskeyRename {
            name: "Phone".to_owned(),
        },
        r#"{"name":"Phone"}"#,
    );
    let registration: PasskeyRegistration =
        serde_json::from_str(&format!(r#"{{"credential":{W3C_REGISTRATION_JSON}}}"#)).unwrap();
    assert_eq!(registration.name, None);
}

#[test]
fn the_provider_bodies_are_exact() {
    round_trip(
        &SignInMethodsAvailable::new(vec![Provider::Google, Provider::Github], true),
        r#"{"providers":["google","github"],"passkeys":true}"#,
    );
    round_trip(
        &OAuthStartRequest {
            next: Some("/device".to_owned()),
        },
        r#"{"next":"/device"}"#,
    );
    round_trip(&OAuthStartRequest::default(), "{}");
    round_trip(
        &OAuthStart::new("https://accounts.google.com/o/oauth2/v2/auth?x=1".to_owned()),
        r#"{"authorization_url":"https://accounts.google.com/o/oauth2/v2/auth?x=1"}"#,
    );
    round_trip(
        &OAuthCompleteRequest {
            state: "s".to_owned(),
            code: Some("c".to_owned()),
            iss: Some("https://accounts.google.com".to_owned()),
            error: None,
        },
        r#"{"state":"s","code":"c","iss":"https://accounts.google.com"}"#,
    );
    round_trip(
        &ConfirmEmailRequest {
            email: "ada@example.test".to_owned(),
        },
        r#"{"email":"ada@example.test"}"#,
    );
    round_trip(
        &ProviderSignUpComplete {
            token: "fle_1".to_owned(),
        },
        r#"{"token":"fle_1"}"#,
    );
    round_trip(
        &Identity::new(3, Provider::Microsoft, Some("a@b.test".to_owned()), 1, 2),
        r#"{"id":3,"provider":"microsoft","provider_email":"a@b.test","created_at":1,"last_used_at":2}"#,
    );
    round_trip(
        &SignInMethods::new(false, 1, 0),
        r#"{"password":false,"identities":1,"passkeys":0}"#,
    );
}

#[test]
fn the_new_sign_in_outcomes_are_tagged_by_status() {
    round_trip(
        &SignInOutcome::EmailConfirmationRequired {
            suggested_email: Some("a@b.test".to_owned()),
        },
        r#"{"status":"email_confirmation_required","suggested_email":"a@b.test"}"#,
    );
    round_trip(
        &SignInOutcome::EmailConfirmationRequired {
            suggested_email: None,
        },
        r#"{"status":"email_confirmation_required"}"#,
    );
    round_trip(
        &SignInOutcome::AccountExists {
            provider: Provider::Google,
        },
        r#"{"status":"account_exists","provider":"google"}"#,
    );
    round_trip(
        &SignInOutcome::SecondFactorRequired {
            challenge: "flc_ab".to_owned(),
            two_factor_recovery: None,
            methods: vec![SecondFactorMethod::BackupCode, SecondFactorMethod::Passkey],
        },
        r#"{"status":"second_factor_required","challenge":"flc_ab","methods":["backup_code","passkey"]}"#,
    );
}

#[test]
fn the_link_and_reauth_outcomes_are_tagged_by_status() {
    round_trip(&LinkOutcome::Linked, r#"{"status":"linked"}"#);
    round_trip(
        &LinkOutcome::AlreadyLinked,
        r#"{"status":"already_linked"}"#,
    );
    round_trip(
        &ReauthOutcome::Reauthenticated,
        r#"{"status":"reauthenticated"}"#,
    );
    round_trip(
        &ReauthOutcome::SecondFactorRequired {
            challenge: "flc_x".to_owned(),
            methods: vec![SecondFactorMethod::Totp],
        },
        r#"{"status":"second_factor_required","challenge":"flc_x","methods":["totp"]}"#,
    );
    let older: ReauthOutcome =
        serde_json::from_str(r#"{"status":"second_factor_required","challenge":"flc_x"}"#).unwrap();
    assert_eq!(
        older,
        ReauthOutcome::SecondFactorRequired {
            challenge: "flc_x".to_owned(),
            methods: Vec::new()
        }
    );
}

#[test]
fn names_newer_than_the_crate_decode_to_unknown() {
    let provider: Provider = serde_json::from_str(r#""apple""#).unwrap();
    assert_eq!(provider, Provider::Unknown);
    let method: SecondFactorMethod = serde_json::from_str(r#""sms""#).unwrap();
    assert_eq!(method, SecondFactorMethod::Unknown);
    let link: LinkOutcome = serde_json::from_str(r#"{"status":"pending"}"#).unwrap();
    assert_eq!(link, LinkOutcome::Unknown);
    let reauth: ReauthOutcome = serde_json::from_str(r#"{"status":"pending"}"#).unwrap();
    assert_eq!(reauth, ReauthOutcome::Unknown);
    let exists: SignInOutcome =
        serde_json::from_str(r#"{"status":"account_exists","provider":"apple"}"#).unwrap();
    assert_eq!(
        exists,
        SignInOutcome::AccountExists {
            provider: Provider::Unknown
        }
    );
}

#[test]
fn a_second_factor_step_of_the_previous_release_decodes_without_methods() {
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
fn older_request_bodies_still_decode() {
    let regenerate: RegenerateRequest = serde_json::from_str(r#"{"code":"123456"}"#).unwrap();
    assert_eq!(regenerate.code.as_deref(), Some("123456"));
    assert_eq!(regenerate.passkey, None);
    let reset: PasswordResetComplete =
        serde_json::from_str(r#"{"token":"flr_1","password":"pw"}"#).unwrap();
    assert_eq!(reset.remove_identities, Vec::<i64>::new());
    let proof: SecondFactorProof = serde_json::from_str(r#"{"code":"123456"}"#).unwrap();
    assert_eq!(proof.passkey, None);
}

#[test]
fn a_passkey_proof_travels_in_the_second_factor_bodies() {
    let proof: SecondFactorProof =
        serde_json::from_str(&format!(r#"{{"passkey":{W3C_AUTHENTICATION_JSON}}}"#)).unwrap();
    assert_eq!(proof.passkey, Some(w3c_assertion()));
    assert_eq!((proof.code, proof.backup_code), (None, None));
    let regenerate = RegenerateRequest {
        code: None,
        passkey: Some(w3c_assertion()),
    };
    assert_eq!(
        serde_json::to_string(&regenerate).unwrap(),
        format!(r#"{{"passkey":{W3C_AUTHENTICATION_JSON}}}"#)
    );
}
