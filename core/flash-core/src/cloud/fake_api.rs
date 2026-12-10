//! In-memory fake Flash Cloud API speaking `flash-types` JSON over `LoopbackTlsServer` for
//! `net_cloud_*` integration tests.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use flash_http::test_support::{
    CannedResponse, LoopbackTlsServer, ReceivedRequest, SelfSignedCert,
};
use flash_types::account::{Account, AccountParts, SignInMethods};
use flash_types::oauth::{DeviceAuthorizationResponse, OAuthError, OAuthErrorCode, TokenResponse};

/// Shared scripted state for the fake cloud API.
pub(crate) struct FakeCloudApi {
    pub origin: String,
    pub approved: AtomicBool,
    pub email: Mutex<String>,
    pub valid_access: Mutex<String>,
    pub valid_refresh: Mutex<String>,
    pub requests: Mutex<Vec<ReceivedRequest>>,
    pub refresh_count: AtomicUsize,
}

impl FakeCloudApi {
    pub(crate) fn new(origin: &str, email: &str) -> Arc<Self> {
        Arc::new(Self {
            origin: origin.to_owned(),
            approved: AtomicBool::new(false),
            email: Mutex::new(email.to_owned()),
            valid_access: Mutex::new("acc_initial".to_owned()),
            valid_refresh: Mutex::new("ref_initial".to_owned()),
            requests: Mutex::new(Vec::new()),
            refresh_count: AtomicUsize::new(0),
        })
    }

    pub(crate) fn start(self: &Arc<Self>, cert: &SelfSignedCert) -> LoopbackTlsServer {
        let api = Arc::clone(self);
        LoopbackTlsServer::start(cert, move |req| api.handle(&req)).unwrap()
    }

    fn handle(&self, req: &ReceivedRequest) -> CannedResponse {
        self.requests.lock().unwrap().push(req.clone());
        match (req.method.as_str(), req.target.as_str()) {
            ("POST", "/oauth/device_authorization") => {
                let body = DeviceAuthorizationResponse::new(
                    "dc_test_1".into(),
                    "WDJB-MJHT".into(),
                    format!("{}/device", self.origin),
                    Some(format!("{}/device?user_code=WDJB-MJHT", self.origin)),
                    600,
                    Some(5),
                );
                json_reply(200, &body)
            }
            ("POST", "/oauth/token") => self.handle_token(&req.body),
            ("POST", "/oauth/revoke") => CannedResponse {
                status: 200,
                headers: vec![],
                body: vec![],
                delay: std::time::Duration::ZERO,
            },
            ("GET", "/v1/account") => self.handle_account(&req.headers),
            _ => CannedResponse {
                status: 404,
                headers: vec![],
                body: vec![],
                delay: std::time::Duration::ZERO,
            },
        }
    }

    fn handle_token(&self, body: &[u8]) -> CannedResponse {
        let form = parse_form(body);
        match form.get("grant_type").map(String::as_str) {
            Some("urn:ietf:params:oauth:grant-type:device_code") => {
                if !self.approved.load(Ordering::Acquire) {
                    return json_reply(
                        400,
                        &OAuthError::new(OAuthErrorCode::AuthorizationPending, None),
                    );
                }
                let acc = self.valid_access.lock().unwrap().clone();
                let rt = self.valid_refresh.lock().unwrap().clone();
                json_reply(200, &TokenResponse::bearer(acc, 3600, rt))
            }
            Some("refresh_token") => {
                let current_rt = self.valid_refresh.lock().unwrap().clone();
                if form.get("refresh_token").map(String::as_str) != Some(current_rt.as_str()) {
                    return json_reply(400, &OAuthError::new(OAuthErrorCode::InvalidGrant, None));
                }
                let n = self.refresh_count.fetch_add(1, Ordering::AcqRel) + 1;
                let next_acc = format!("acc_rotated_{n}");
                let next_rt = format!("ref_rotated_{n}");
                *self.valid_access.lock().unwrap() = next_acc.clone();
                *self.valid_refresh.lock().unwrap() = next_rt.clone();
                json_reply(200, &TokenResponse::bearer(next_acc, 3600, next_rt))
            }
            _ => json_reply(
                400,
                &OAuthError::new(OAuthErrorCode::UnsupportedGrantType, None),
            ),
        }
    }

    fn handle_account(&self, headers: &[(String, String)]) -> CannedResponse {
        let expected = format!("Bearer {}", self.valid_access.lock().unwrap());
        let auth = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
            .map(|(_, v)| v.as_str());
        if auth != Some(expected.as_str()) {
            return CannedResponse {
                status: 401,
                headers: vec![],
                body: vec![],
                delay: std::time::Duration::ZERO,
            };
        }
        let account = Account::new(AccountParts {
            email: self.email.lock().unwrap().clone(),
            created_at: 1_700_000_000,
            two_factor: false,
            backup_codes_left: 0,
            deletion: None,
            two_factor_recovery: None,
            email_change: None,
            notification_address: None,
            sign_in: SignInMethods::new(true, 0, 0),
            second_factor_on: false,
        });
        json_reply(200, &account)
    }
}

fn json_reply<T: serde::Serialize>(status: u16, value: &T) -> CannedResponse {
    CannedResponse {
        status,
        headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
        body: serde_json::to_vec(value).unwrap(),
        delay: std::time::Duration::ZERO,
    }
}

fn parse_form(body: &[u8]) -> HashMap<String, String> {
    let text = String::from_utf8_lossy(body);
    text.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| {
            (
                percent_encoding::percent_decode_str(&k.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned(),
                percent_encoding::percent_decode_str(&v.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned(),
            )
        })
        .collect()
}
