//! The wire contract as a client of the crate sees it: names, numbers and the exact JSON bytes.

use flash_types::{API_VERSION, ApiVersion, CONTENT_TYPE, ErrorBody, ErrorCode};

/// One literal document per code, in `ErrorCode::ALL` order. A code that means exactly its HTTP
/// status has the type `about:blank` and the status's reason phrase as its title; a code with a
/// meaning of its own has its own type URI and title.
const DOCUMENTS: &[(ErrorCode, &str)] = &[
    (
        ErrorCode::Internal,
        r#"{"type":"about:blank","title":"Internal Server Error","status":500,"code":"internal"}"#,
    ),
    (
        ErrorCode::Unavailable,
        r#"{"type":"about:blank","title":"Service Unavailable","status":503,"code":"unavailable"}"#,
    ),
    (
        ErrorCode::NotFound,
        r#"{"type":"about:blank","title":"Not Found","status":404,"code":"not_found"}"#,
    ),
    (
        ErrorCode::MethodNotAllowed,
        r#"{"type":"about:blank","title":"Method Not Allowed","status":405,"code":"method_not_allowed"}"#,
    ),
    (
        ErrorCode::BadRequest,
        r#"{"type":"about:blank","title":"Bad Request","status":400,"code":"bad_request"}"#,
    ),
    (
        ErrorCode::Unauthorized,
        r#"{"type":"about:blank","title":"Unauthorized","status":401,"code":"unauthorized"}"#,
    ),
    (
        ErrorCode::Forbidden,
        r#"{"type":"about:blank","title":"Forbidden","status":403,"code":"forbidden"}"#,
    ),
    (
        ErrorCode::PayloadTooLarge,
        r#"{"type":"about:blank","title":"Content Too Large","status":413,"code":"payload_too_large"}"#,
    ),
    (
        ErrorCode::UnsupportedMediaType,
        r#"{"type":"about:blank","title":"Unsupported Media Type","status":415,"code":"unsupported_media_type"}"#,
    ),
    (
        ErrorCode::InvalidInput,
        r#"{"type":"about:blank","title":"Unprocessable Content","status":422,"code":"invalid_input"}"#,
    ),
    (
        ErrorCode::RateLimited,
        r#"{"type":"about:blank","title":"Too Many Requests","status":429,"code":"rate_limited"}"#,
    ),
    (
        ErrorCode::Conflict,
        r#"{"type":"about:blank","title":"Conflict","status":409,"code":"conflict"}"#,
    ),
    (
        ErrorCode::InvalidCredentials,
        r#"{"type":"https://flashlauncher.app/problems/invalid-credentials","title":"Invalid email or password","status":401,"code":"invalid_credentials"}"#,
    ),
    (
        ErrorCode::SecondFactorInvalid,
        r#"{"type":"https://flashlauncher.app/problems/second-factor-invalid","title":"Invalid two-factor code","status":401,"code":"second_factor_invalid"}"#,
    ),
    (
        ErrorCode::RecentAuthRequired,
        r#"{"type":"https://flashlauncher.app/problems/recent-auth-required","title":"Sign in again to continue","status":403,"code":"recent_auth_required"}"#,
    ),
    (
        ErrorCode::TokenInvalid,
        r#"{"type":"https://flashlauncher.app/problems/token-invalid","title":"Link or code is invalid or expired","status":400,"code":"token_invalid"}"#,
    ),
    (
        ErrorCode::WeakPassword,
        r#"{"type":"https://flashlauncher.app/problems/weak-password","title":"Password not accepted","status":422,"code":"weak_password"}"#,
    ),
    (
        ErrorCode::UserCodeInvalid,
        r#"{"type":"https://flashlauncher.app/problems/user-code-invalid","title":"Device code not recognised","status":400,"code":"user_code_invalid"}"#,
    ),
    (
        ErrorCode::DeviceLimitReached,
        r#"{"type":"https://flashlauncher.app/problems/device-limit-reached","title":"Too many signed-in devices","status":409,"code":"device_limit_reached"}"#,
    ),
    (
        ErrorCode::OAuthFlowInvalid,
        r#"{"type":"https://flashlauncher.app/problems/oauth-flow-invalid","title":"Sign-in attempt expired or invalid","status":400,"code":"oauth_flow_invalid"}"#,
    ),
    (
        ErrorCode::ProviderDenied,
        r#"{"type":"https://flashlauncher.app/problems/provider-denied","title":"Sign-in was cancelled at the provider","status":400,"code":"provider_denied"}"#,
    ),
    (
        ErrorCode::ProviderFailed,
        r#"{"type":"https://flashlauncher.app/problems/provider-failed","title":"The sign-in provider did not answer correctly","status":502,"code":"provider_failed"}"#,
    ),
    (
        ErrorCode::IdentityInUse,
        r#"{"type":"https://flashlauncher.app/problems/identity-in-use","title":"This provider account is connected to another flash account","status":409,"code":"identity_in_use"}"#,
    ),
    (
        ErrorCode::IdentityMismatch,
        r#"{"type":"https://flashlauncher.app/problems/identity-mismatch","title":"This provider account is not connected to your flash account","status":400,"code":"identity_mismatch"}"#,
    ),
    (
        ErrorCode::LastSignInMethod,
        r#"{"type":"https://flashlauncher.app/problems/last-sign-in-method","title":"You need another way to sign in first","status":409,"code":"last_sign_in_method"}"#,
    ),
    (
        ErrorCode::PasskeyInvalid,
        r#"{"type":"https://flashlauncher.app/problems/passkey-invalid","title":"Passkey not accepted","status":401,"code":"passkey_invalid"}"#,
    ),
    (
        ErrorCode::PasskeyRejected,
        r#"{"type":"https://flashlauncher.app/problems/passkey-rejected","title":"Passkey could not be added","status":400,"code":"passkey_rejected"}"#,
    ),
    (
        ErrorCode::TwoFactorRequired,
        r#"{"type":"https://flashlauncher.app/problems/two-factor-required","title":"Turn on two-factor sign-in first","status":403,"code":"two_factor_required"}"#,
    ),
    (
        ErrorCode::ScopeRequired,
        r#"{"type":"https://flashlauncher.app/problems/scope-required","title":"A publish grant is required","status":403,"code":"scope_required"}"#,
    ),
    (
        ErrorCode::PublishingPaused,
        r#"{"type":"https://flashlauncher.app/problems/publishing-paused","title":"Publishing is temporarily paused","status":403,"code":"publishing_paused"}"#,
    ),
    (
        ErrorCode::BundleInvalid,
        r#"{"type":"https://flashlauncher.app/problems/bundle-invalid","title":"Plugin bundle is not valid","status":422,"code":"bundle_invalid"}"#,
    ),
    (
        ErrorCode::ManifestInvalid,
        r#"{"type":"https://flashlauncher.app/problems/manifest-invalid","title":"Plugin manifest is not valid","status":422,"code":"manifest_invalid"}"#,
    ),
    (
        ErrorCode::HandleMismatch,
        r#"{"type":"https://flashlauncher.app/problems/handle-mismatch","title":"Plugin handle does not match your account","status":403,"code":"handle_mismatch"}"#,
    ),
    (
        ErrorCode::HandleUnavailable,
        r#"{"type":"https://flashlauncher.app/problems/handle-unavailable","title":"Author handle is unavailable","status":409,"code":"handle_unavailable"}"#,
    ),
    (
        ErrorCode::SubmissionInProgress,
        r#"{"type":"https://flashlauncher.app/problems/submission-in-progress","title":"A submission for this plugin is already in progress","status":409,"code":"submission_in_progress"}"#,
    ),
    (
        ErrorCode::VersionExists,
        r#"{"type":"https://flashlauncher.app/problems/version-exists","title":"This version has already been listed","status":409,"code":"version_exists"}"#,
    ),
    (
        ErrorCode::VersionNotGreater,
        r#"{"type":"https://flashlauncher.app/problems/version-not-greater","title":"Version must be greater than the newest listed version","status":422,"code":"version_not_greater"}"#,
    ),
    (
        ErrorCode::SyncStorageFull,
        r#"{"type":"https://flashlauncher.app/problems/sync-storage-full","title":"Sync storage is full","status":413,"code":"sync_storage_full"}"#,
    ),
    (
        ErrorCode::SyncItemTooLarge,
        r#"{"type":"https://flashlauncher.app/problems/sync-item-too-large","title":"Sync item is too large","status":413,"code":"sync_item_too_large"}"#,
    ),
    (
        ErrorCode::SyncRateLimited,
        r#"{"type":"https://flashlauncher.app/problems/sync-rate-limited","title":"Too many sync writes","status":429,"code":"sync_rate_limited"}"#,
    ),
    (
        ErrorCode::SyncGenerationChanged,
        r#"{"type":"https://flashlauncher.app/problems/sync-generation-changed","title":"Sync data was reset","status":409,"code":"sync_generation_changed"}"#,
    ),
    (
        ErrorCode::SyncCursorExpired,
        r#"{"type":"https://flashlauncher.app/problems/sync-cursor-expired","title":"Sync cursor has expired","status":409,"code":"sync_cursor_expired"}"#,
    ),
    (
        ErrorCode::TicketRequired,
        r#"{"type":"https://flashlauncher.app/problems/ticket-required","title":"Install the plugin from the store first","status":422,"code":"ticket_required"}"#,
    ),
    (
        ErrorCode::TicketInvalid,
        r#"{"type":"https://flashlauncher.app/problems/ticket-invalid","title":"Install ticket is not valid","status":422,"code":"ticket_invalid"}"#,
    ),
    (
        ErrorCode::TicketInUse,
        r#"{"type":"https://flashlauncher.app/problems/ticket-in-use","title":"Install ticket is already used by another account","status":409,"code":"ticket_in_use"}"#,
    ),
    (
        ErrorCode::AccountTooNew,
        r#"{"type":"https://flashlauncher.app/problems/account-too-new","title":"Account is too new to rate plugins","status":403,"code":"account_too_new"}"#,
    ),
    (
        ErrorCode::OwnPlugin,
        r#"{"type":"https://flashlauncher.app/problems/own-plugin","title":"You cannot rate or report your own plugin","status":403,"code":"own_plugin"}"#,
    ),
    (
        ErrorCode::RelayUpstreamFailed,
        r#"{"type":"https://flashlauncher.app/problems/relay-upstream-failed","title":"The sign-in provider did not answer correctly","status":502,"code":"relay_upstream_failed"}"#,
    ),
];

#[test]
fn api_version_is_1_6() {
    assert_eq!(API_VERSION, ApiVersion { major: 1, minor: 6 });
    assert_eq!(API_VERSION.to_string(), "1.6");
}

#[test]
fn api_version_display_and_parse_round_trip() {
    for (text, major, minor) in [
        ("1.0", 1, 0),
        ("0.0", 0, 0),
        ("1.12", 1, 12),
        ("2.10", 2, 10),
        ("65535.65535", u16::MAX, u16::MAX),
    ] {
        let version = ApiVersion { major, minor };
        assert_eq!(version.to_string(), text);
        assert_eq!(text.parse::<ApiVersion>(), Ok(version), "{text}");
    }
}

#[test]
fn api_version_parse_rejects_every_other_spelling() {
    for text in [
        "1", "1.x", "01.0", "1.00", "1.01", "", ".", "1.", ".0", "1.0.0", "+1.0", "1.+0", "-1.0",
        " 1.0", "1.0 ", "1 .0", "1,0", "v1.0", "65536.0", "1.65536", "١.٠",
    ] {
        assert!(
            text.parse::<ApiVersion>().is_err(),
            "{text:?} parsed as an API version"
        );
    }
}

#[test]
fn api_versions_order_by_major_then_minor() {
    let v = |major, minor| ApiVersion { major, minor };
    assert!(v(1, 0) < v(1, 1));
    assert!(v(1, 12) < v(2, 0));
    assert!(v(2, 0) > v(1, 65535));
}

#[test]
fn error_codes_are_append_only() {
    // A wire name is never renamed, removed or reused: a new code goes at the end of this list.
    let names: Vec<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(
        names,
        [
            "internal",
            "unavailable",
            "not_found",
            "method_not_allowed",
            "bad_request",
            "unauthorized",
            "forbidden",
            "payload_too_large",
            "unsupported_media_type",
            "invalid_input",
            "rate_limited",
            "conflict",
            "invalid_credentials",
            "second_factor_invalid",
            "recent_auth_required",
            "token_invalid",
            "weak_password",
            "user_code_invalid",
            "device_limit_reached",
            "oauth_flow_invalid",
            "provider_denied",
            "provider_failed",
            "identity_in_use",
            "identity_mismatch",
            "last_sign_in_method",
            "passkey_invalid",
            "passkey_rejected",
            "two_factor_required",
            "scope_required",
            "publishing_paused",
            "bundle_invalid",
            "manifest_invalid",
            "handle_mismatch",
            "handle_unavailable",
            "submission_in_progress",
            "version_exists",
            "version_not_greater",
            "sync_storage_full",
            "sync_item_too_large",
            "sync_rate_limited",
            "sync_generation_changed",
            "sync_cursor_expired",
            "ticket_required",
            "ticket_invalid",
            "ticket_in_use",
            "account_too_new",
            "own_plugin",
            "relay_upstream_failed",
        ]
    );
}

#[test]
fn oauth_relay_provider_wire_and_unknown() {
    use flash_types::oauth_relay::{
        RELAY_REQUEST_BYTES, RELAY_REVOKE_PATH, RELAY_TOKEN_PATH, RelayProvider,
    };

    assert_eq!(RELAY_TOKEN_PATH, "/v1/oauth-relay/{provider}/token");
    assert_eq!(RELAY_REVOKE_PATH, "/v1/oauth-relay/{provider}/revoke");
    assert_eq!(RELAY_REQUEST_BYTES, 8192);

    assert_eq!(
        serde_json::to_string(&RelayProvider::Notion).unwrap(),
        "\"notion\""
    );
    assert_eq!(
        serde_json::from_str::<RelayProvider>("\"notion\"").unwrap(),
        RelayProvider::Notion
    );
    assert_eq!(
        serde_json::from_str::<RelayProvider>("\"future_provider\"").unwrap(),
        RelayProvider::Unknown
    );
    assert!(serde_json::to_string(&RelayProvider::Unknown).is_err());
    assert_eq!(RelayProvider::parse("notion"), Some(RelayProvider::Notion));
    assert_eq!(RelayProvider::parse("unknown"), None);
    assert_eq!(
        RelayProvider::Notion.token_path(),
        Some("/v1/oauth-relay/notion/token")
    );
    assert_eq!(
        RelayProvider::Notion.revoke_path(),
        Some("/v1/oauth-relay/notion/revoke")
    );
    assert_eq!(RelayProvider::Unknown.token_path(), None);
    assert_eq!(RelayProvider::Unknown.revoke_path(), None);
}

#[test]
fn every_wire_name_parses_back_to_its_code() {
    for &code in ErrorCode::ALL {
        assert_eq!(ErrorCode::parse(code.as_str()), Some(code));
    }
}

#[test]
fn a_name_this_version_does_not_know_parses_to_none() {
    for name in [
        "too_many_cats",
        "",
        "Internal",
        "NOT_FOUND",
        "not-found",
        " internal",
    ] {
        assert_eq!(ErrorCode::parse(name), None, "{name:?}");
    }
}

#[test]
fn content_type_is_problem_json() {
    assert_eq!(CONTENT_TYPE, "application/problem+json");
}

#[test]
fn every_error_body_matches_its_literal_document() {
    let covered: Vec<ErrorCode> = DOCUMENTS.iter().map(|(code, _)| *code).collect();
    assert_eq!(covered, ErrorCode::ALL, "one literal per code, in order");
    for &(code, literal) in DOCUMENTS {
        let body = ErrorBody::new(code);
        assert_eq!(body.detail, None);
        assert_eq!(body.field, None);
        assert_eq!(serde_json::to_string(&body).unwrap(), literal, "{code:?}");
        let decoded: ErrorBody = serde_json::from_str(literal).unwrap();
        assert_eq!(decoded, body, "{code:?}");
        assert_eq!(decoded.error_code(), Some(code));
    }
}

#[test]
fn a_detail_is_written_last_and_reads_back() {
    let mut body = ErrorBody::new(ErrorCode::BadRequest);
    body.detail = Some("the limit must be a number".to_owned());
    let literal = r#"{"type":"about:blank","title":"Bad Request","status":400,"code":"bad_request","detail":"the limit must be a number"}"#;
    assert_eq!(serde_json::to_string(&body).unwrap(), literal);
    assert_eq!(serde_json::from_str::<ErrorBody>(literal).unwrap(), body);
}

#[test]
fn an_unknown_code_decodes() {
    let literal = r#"{"type":"about:blank","title":"I'm a teapot","status":418,"code":"teapot"}"#;
    let body: ErrorBody = serde_json::from_str(literal).unwrap();
    assert_eq!(body.code, "teapot");
    assert_eq!(body.status, 418);
    assert_eq!(body.error_code(), None);
    // Kept as sent, so passing the body on does not turn the newer code into an older one.
    assert_eq!(serde_json::to_string(&body).unwrap(), literal);
}

#[test]
fn a_document_with_unknown_members_decodes() {
    let literal = r##"{
        "type": "about:blank",
        "title": "Not Found",
        "status": 404,
        "instance": "/v1/things/12",
        "retry_after": 30,
        "errors": [{"pointer": "#/name"}],
        "code": "not_found",
        "extra": {"nested": true}
    }"##;
    let body: ErrorBody = serde_json::from_str(literal).unwrap();
    assert_eq!(body, ErrorBody::new(ErrorCode::NotFound));
}

#[test]
fn a_missing_type_reads_as_about_blank() {
    let body: ErrorBody =
        serde_json::from_str(r#"{"title":"Not Found","status":404,"code":"not_found"}"#).unwrap();
    assert_eq!(body, ErrorBody::new(ErrorCode::NotFound));
}

#[test]
fn a_field_is_written_before_the_detail_and_both_read_back() {
    let body = ErrorBody::new(ErrorCode::WeakPassword)
        .with_field("password")
        .with_detail("Use at least 15 characters.");
    let literal = r#"{"type":"https://flashlauncher.app/problems/weak-password","title":"Password not accepted","status":422,"code":"weak_password","field":"password","detail":"Use at least 15 characters."}"#;
    assert_eq!(serde_json::to_string(&body).unwrap(), literal);
    assert_eq!(serde_json::from_str::<ErrorBody>(literal).unwrap(), body);
    let only_field = ErrorBody::new(ErrorCode::InvalidInput).with_field("email");
    assert_eq!(
        serde_json::to_string(&only_field).unwrap(),
        r#"{"type":"about:blank","title":"Unprocessable Content","status":422,"code":"invalid_input","field":"email"}"#
    );
}

#[test]
fn a_body_of_the_first_release_still_decodes() {
    // Written by a server that knew neither `field` nor the codes added after the first five.
    let body: ErrorBody = serde_json::from_str(
        r#"{"type":"about:blank","title":"Bad Request","status":400,"code":"bad_request"}"#,
    )
    .unwrap();
    assert_eq!(body, ErrorBody::new(ErrorCode::BadRequest));
}
