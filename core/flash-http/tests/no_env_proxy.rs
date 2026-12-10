//! Verifies that `HTTPS_PROXY` and `ALL_PROXY` from the process environment are ignored.
//!
//! Lives in its own test binary because it mutates process environment variables.
#![cfg(feature = "test-hooks")]

use std::net::SocketAddr;

use flash_http::test_support::{
    CannedResponse, FakeResolver, LoopbackTlsServer, TEST_GLOBAL_V4, generate_self_signed_cert,
    test_client,
};
use flash_http::{HttpRequest, HttpTimeouts};

#[test]
fn net_ignores_environment_proxy_variables() {
    #[expect(
        unsafe_code,
        reason = "isolated single-test binary setting proxy env vars"
    )]
    // SAFETY: isolated single-test binary mutating env before any client or thread reads it.
    unsafe {
        std::env::set_var("HTTPS_PROXY", "http://127.0.0.1:1");
        std::env::set_var("ALL_PROXY", "http://127.0.0.1:1");
    }

    let cert = generate_self_signed_cert(&["allowed.example"], "250101000000Z", "350101000000Z");
    let server =
        LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"direct".to_vec())).unwrap();
    let (client, dialed) = test_client(
        server,
        &cert.cert_der,
        FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
        HttpTimeouts::default(),
    );
    let req = HttpRequest {
        method: "GET".to_owned(),
        url: "https://allowed.example/direct".to_owned(),
        headers: Vec::new(),
        body: None,
    };
    // If ureq honoured HTTPS_PROXY/ALL_PROXY it would try to dial 127.0.0.1:1 and fail.
    let resp = client.send(&req, &["allowed.example".to_owned()]).unwrap();
    assert_eq!(resp.body, b"direct");
    assert_eq!(
        *dialed.lock().unwrap(),
        vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]
    );
}
