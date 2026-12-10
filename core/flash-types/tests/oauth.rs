//! The OAuth bodies against the RFCs' own example documents.

use flash_types::oauth::{
    CLIENT_ID_MAC, CLIENT_ID_WINDOWS, DEFAULT_INTERVAL_S, DEVICE_CODE_GRANT,
    DeviceAuthorizationResponse, OAuthError, OAuthErrorCode, REFRESH_TOKEN_GRANT,
    SCOPE_STORE_PUBLISH, SLOW_DOWN_STEP_S, TOKEN_TYPE_BEARER, TokenResponse,
};

#[test]
fn the_device_authorization_example_of_rfc_8628_decodes() {
    // RFC 8628 section 3.2, as printed.
    let literal = r#"{
        "device_code": "GmRhmhcxhwAzkoEqiMEg_DnyEysNkuNhszIySk9eS",
        "user_code": "WDJB-MJHT",
        "verification_uri": "https://example.com/device",
        "verification_uri_complete":
            "https://example.com/device?user_code=WDJB-MJHT",
        "expires_in": 1800,
        "interval": 5
    }"#;
    let response: DeviceAuthorizationResponse = serde_json::from_str(literal).unwrap();
    assert_eq!(
        response,
        DeviceAuthorizationResponse::new(
            "GmRhmhcxhwAzkoEqiMEg_DnyEysNkuNhszIySk9eS".to_owned(),
            "WDJB-MJHT".to_owned(),
            "https://example.com/device".to_owned(),
            Some("https://example.com/device?user_code=WDJB-MJHT".to_owned()),
            1800,
            Some(5),
        )
    );
}

#[test]
fn a_device_authorization_without_the_optional_members_decodes() {
    let response: DeviceAuthorizationResponse = serde_json::from_str(
        r#"{"device_code":"d","user_code":"u","verification_uri":"https://x.test/device","expires_in":600}"#,
    )
    .unwrap();
    assert_eq!(response.interval, None);
    assert_eq!(response.verification_uri_complete, None);
    assert_eq!(response.interval.unwrap_or(DEFAULT_INTERVAL_S), 5);
}

#[test]
fn the_token_example_of_rfc_6749_decodes() {
    // RFC 6749 section 5.1, as printed; its extra parameter is ignored, as the RFC asks.
    let literal = r#"{
       "access_token":"2YotnFZFEjr1zCsicMWpAA",
       "token_type":"example",
       "expires_in":3600,
       "refresh_token":"tGzv3JOkF0XG5Qx2TlKWIA",
       "example_parameter":"example_value"
     }"#;
    let response: TokenResponse = serde_json::from_str(literal).unwrap();
    assert_eq!(response.access_token, "2YotnFZFEjr1zCsicMWpAA");
    assert_eq!(response.token_type, "example");
    assert_eq!(response.expires_in, Some(3600));
    assert_eq!(
        response.refresh_token.as_deref(),
        Some("tGzv3JOkF0XG5Qx2TlKWIA")
    );
    assert_eq!(response.scope, None);
}

#[test]
fn the_server_token_answer_is_exact() {
    let response = TokenResponse::bearer("fla_1".to_owned(), 3600, "flr_2".to_owned());
    assert_eq!(
        serde_json::to_string(&response).unwrap(),
        r#"{"access_token":"fla_1","token_type":"Bearer","expires_in":3600,"refresh_token":"flr_2"}"#
    );
    let scoped =
        TokenResponse::scoped_bearer("fla_pub".to_owned(), 3600, SCOPE_STORE_PUBLISH.to_owned());
    assert_eq!(
        serde_json::to_string(&scoped).unwrap(),
        r#"{"access_token":"fla_pub","token_type":"Bearer","expires_in":3600,"scope":"store:publish"}"#
    );
    assert_eq!(scoped.refresh_token, None);
    assert_eq!(scoped.scope.as_deref(), Some("store:publish"));
}

#[test]
fn the_error_example_of_rfc_6749_decodes() {
    // RFC 6749 section 5.2, as printed.
    let literal = r#"{
       "error":"invalid_request"
     }"#;
    let error: OAuthError = serde_json::from_str(literal).unwrap();
    assert_eq!(error, OAuthError::new(OAuthErrorCode::InvalidRequest, None));
}

#[test]
fn every_error_code_has_its_rfc_wire_name() {
    let names: Vec<&str> = OAuthErrorCode::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(
        names,
        [
            "invalid_request",
            "invalid_client",
            "invalid_grant",
            "unauthorized_client",
            "unsupported_grant_type",
            "invalid_scope",
            "authorization_pending",
            "slow_down",
            "access_denied",
            "expired_token",
            "unsupported_token_type",
        ]
    );
    for &code in OAuthErrorCode::ALL {
        let json =
            serde_json::to_string(&OAuthError::new(code, Some("fixed text".to_owned()))).unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"error":"{}","error_description":"fixed text"}}"#,
                code.as_str()
            )
        );
        let back: OAuthError = serde_json::from_str(&json).unwrap();
        assert_eq!(back.error, code);
    }
}

#[test]
fn an_unknown_error_code_decodes() {
    let error: OAuthError =
        serde_json::from_str(r#"{"error":"authorization_declined","error_uri":"https://x.test"}"#)
            .unwrap();
    assert_eq!(error.error, OAuthErrorCode::Unknown);
    assert_eq!(error.error_uri.as_deref(), Some("https://x.test"));
}

#[test]
fn the_constants_hold_their_rfc_values() {
    assert_eq!(
        DEVICE_CODE_GRANT,
        "urn:ietf:params:oauth:grant-type:device_code"
    );
    assert_eq!(REFRESH_TOKEN_GRANT, "refresh_token");
    assert_eq!(DEFAULT_INTERVAL_S, 5);
    assert_eq!(SLOW_DOWN_STEP_S, 5);
    assert_eq!(TOKEN_TYPE_BEARER, "Bearer");
    assert_eq!(
        (CLIENT_ID_MAC, CLIENT_ID_WINDOWS),
        ("flash-mac", "flash-windows")
    );
}
