//! Adversarial network tests for `flash-http` over a loopback TLS server and `TestConnector`.
#![cfg(feature = "test-hooks")]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flash_http::test_support::{
    CannedResponse, FakeResolver, LoopbackTlsServer, TEST_GLOBAL_V4, TEST_GLOBAL_V6,
    generate_self_signed_cert, test_client,
};
use flash_http::{HttpError, HttpRequest, HttpTimeouts};
use flash_plugin_protocol::limits::{CAP_REPLY_BODY_BYTES, CAP_REQUEST_BODY_BYTES};

fn valid_cert() -> flash_http::test_support::SelfSignedCert {
    generate_self_signed_cert(
        &["allowed.example", "other.example", "sub.allowed.example"],
        "250101000000Z",
        "350101000000Z",
    )
}

fn get(url: &str) -> HttpRequest {
    HttpRequest {
        method: "GET".to_owned(),
        url: url.to_owned(),
        headers: Vec::new(),
        body: None,
    }
}

#[test]
fn net_resolver_is_the_only_dialer() {
    let cert = valid_cert();
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok".to_vec())).unwrap();
    let resolver = FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]);
    let (client, dialed) = test_client(
        server.clone(),
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
    );
    let declared = vec!["allowed.example".to_owned()];

    let resp = client
        .send(&get("https://allowed.example/1"), &declared)
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"ok");
    let log = dialed.lock().unwrap();
    assert_eq!(*log, vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]);
}

#[test]
fn net_ipv6_global_address_succeeds() {
    let cert = valid_cert();
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"v6".to_vec())).unwrap();
    let resolver = FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V6, 443)]);
    let (client, dialed) = test_client(
        server.clone(),
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
    );
    let declared = vec!["allowed.example".to_owned()];

    let resp = client
        .send(&get("https://allowed.example/v6"), &declared)
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"v6");
    assert_eq!(
        *dialed.lock().unwrap(),
        vec![SocketAddr::new(TEST_GLOBAL_V6, 443)]
    );
}

#[test]
fn net_private_and_mixed_answers_are_denied_without_dialing() {
    let cert = valid_cert();
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"no".to_vec())).unwrap();
    let declared = vec!["allowed.example".to_owned()];

    for addrs in [
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443)],
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 443)],
        vec![
            SocketAddr::new(TEST_GLOBAL_V4, 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)), 443),
        ],
    ] {
        let resolver = FakeResolver::fixed(addrs);
        let (client, dialed) = test_client(
            server.clone(),
            &cert.cert_der,
            resolver,
            HttpTimeouts::default(),
        );
        let err = client
            .send(&get("https://allowed.example/"), &declared)
            .unwrap_err();
        assert!(
            matches!(err, HttpError::Denied(_)),
            "expected Denied, got {err:?}"
        );
        assert!(
            dialed.lock().unwrap().is_empty(),
            "must never dial a denied answer"
        );
    }
}

#[test]
fn net_rebinding_on_redirect_is_denied_without_second_dial() {
    let cert = valid_cert();
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse {
        status: 302,
        headers: vec![(
            "Location".to_owned(),
            "https://allowed.example/next".to_owned(),
        )],
        body: Vec::new(),
        delay: Duration::ZERO,
    })
    .unwrap();
    let resolver = FakeResolver::sequence(
        vec![
            vec![SocketAddr::new(TEST_GLOBAL_V4, 443)],
            vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443)],
        ],
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443)],
    );
    let (client, dialed) = test_client(
        server.clone(),
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
    );
    let declared = vec!["allowed.example".to_owned()];

    let err = client
        .send(&get("https://allowed.example/start"), &declared)
        .unwrap_err();
    assert!(matches!(err, HttpError::Denied(_)));
    assert_eq!(dialed.lock().unwrap().len(), 1);
}

#[test]
fn net_redirects_strip_auth_cross_host_and_follow_method_rules() {
    let cert = valid_cert();
    let seen_auth = Arc::new(AtomicUsize::new(0));
    let seen_auth_bg = Arc::clone(&seen_auth);
    let server = LoopbackTlsServer::start(&cert, move |req| {
        let has_auth = req.headers.iter().any(|(k, _)| k == "authorization");
        let has_cookie = req.headers.iter().any(|(k, _)| k == "cookie");
        match req.target.as_str() {
            "/to-other" => CannedResponse {
                status: 303,
                headers: vec![(
                    "Location".to_owned(),
                    "https://other.example/final".to_owned(),
                )],
                body: Vec::new(),
                delay: Duration::ZERO,
            },
            "/final" => {
                if has_auth || has_cookie {
                    seen_auth_bg.fetch_add(1, Ordering::Relaxed);
                }
                CannedResponse::ok(format!("{}:{}", req.method, req.body.len()).into_bytes())
            }
            "/same-host-307" => CannedResponse {
                status: 307,
                headers: vec![("Location".to_owned(), "/kept".to_owned())],
                body: Vec::new(),
                delay: Duration::ZERO,
            },
            "/kept" => {
                let auth_flag = u8::from(has_auth);
                CannedResponse::ok(
                    format!("{}:{}:{}", req.method, req.body.len(), auth_flag).into_bytes(),
                )
            }
            "/loop" => CannedResponse {
                status: 302,
                headers: vec![("Location".to_owned(), "/loop".to_owned())],
                body: Vec::new(),
                delay: Duration::ZERO,
            },
            "/to-http" => CannedResponse {
                status: 302,
                headers: vec![(
                    "Location".to_owned(),
                    "http://allowed.example/plain".to_owned(),
                )],
                body: Vec::new(),
                delay: Duration::ZERO,
            },
            "/to-undeclared" => CannedResponse {
                status: 302,
                headers: vec![("Location".to_owned(), "https://evil.example/x".to_owned())],
                body: Vec::new(),
                delay: Duration::ZERO,
            },
            _ => CannedResponse::ok(b"default".to_vec()),
        }
    })
    .unwrap();

    let resolver = FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]);
    let (client, _) = test_client(
        server.clone(),
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
    );
    let declared = vec!["allowed.example".to_owned(), "other.example".to_owned()];

    // Cross-host 303: strips Authorization & Cookie, converts POST to GET without body.
    let req = HttpRequest {
        method: "POST".to_owned(),
        url: "https://allowed.example/to-other".to_owned(),
        headers: vec![
            ["Authorization".to_owned(), "Bearer tok".to_owned()],
            ["Cookie".to_owned(), "s=1".to_owned()],
        ],
        body: Some(b"payload".to_vec()),
    };
    let resp = client.send(&req, &declared).unwrap();
    assert_eq!(resp.url, "https://other.example/final");
    assert_eq!(resp.body, b"GET:0");
    assert_eq!(seen_auth.load(Ordering::Relaxed), 0);

    // Same-host 307: keeps Authorization, method, and body.
    let req307 = HttpRequest {
        method: "POST".to_owned(),
        url: "https://allowed.example/same-host-307".to_owned(),
        headers: vec![["Authorization".to_owned(), "Bearer tok".to_owned()]],
        body: Some(b"hello".to_vec()),
    };
    let resp307 = client.send(&req307, &declared).unwrap();
    assert_eq!(resp307.body, b"POST:5:1");

    // Redirect to http, undeclared host, or 6th hop -> Denied.
    assert!(matches!(
        client.send(&get("https://allowed.example/to-http"), &declared),
        Err(HttpError::Denied(_))
    ));
    assert!(matches!(
        client.send(&get("https://allowed.example/to-undeclared"), &declared),
        Err(HttpError::Denied(_))
    ));
    assert!(matches!(
        client.send(&get("https://allowed.example/loop"), &declared),
        Err(HttpError::Denied(_))
    ));
}

#[test]
fn net_body_caps_and_no_decompression() {
    let cert = valid_cert();
    let gzip_bytes = vec![0x1f, 0x8b, 0x08, 0x00, 0xAA, 0xBB];
    let gzip_clone = gzip_bytes.clone();
    let server = LoopbackTlsServer::start(&cert, move |req| match req.target.as_str() {
        "/over" => CannedResponse::ok(vec![b'x'; CAP_REPLY_BODY_BYTES + 1]),
        "/gzip" => CannedResponse {
            status: 200,
            headers: vec![("Content-Encoding".to_owned(), "gzip".to_owned())],
            body: gzip_clone.clone(),
            delay: Duration::ZERO,
        },
        _ => CannedResponse {
            status: 404,
            headers: Vec::new(),
            body: b"not found".to_vec(),
            delay: Duration::ZERO,
        },
    })
    .unwrap();
    let resolver = FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]);
    let (client, _) = test_client(
        server.clone(),
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
    );
    let declared = vec!["allowed.example".to_owned()];

    // Response body > 4 MiB -> Quota.
    assert!(matches!(
        client.send(&get("https://allowed.example/over"), &declared),
        Err(HttpError::Quota(_))
    ));

    // Request body > 512 KiB -> Quota.
    let big_req = HttpRequest {
        method: "POST".to_owned(),
        url: "https://allowed.example/ok".to_owned(),
        headers: Vec::new(),
        body: Some(vec![0u8; CAP_REQUEST_BODY_BYTES + 1]),
    };
    assert!(matches!(
        client.send(&big_req, &declared),
        Err(HttpError::Quota(_))
    ));

    // Gzip response comes back byte-for-byte undecoded.
    let gz = client
        .send(&get("https://allowed.example/gzip"), &declared)
        .unwrap();
    assert_eq!(gz.body, gzip_bytes);

    // 404 is returned as a response, not an error.
    let nf = client
        .send(&get("https://allowed.example/missing"), &declared)
        .unwrap();
    assert_eq!(nf.status, 404);
}

#[test]
fn net_tls_errors_and_timeouts_return_network() {
    let declared = vec!["allowed.example".to_owned()];

    // Wrong certificate name.
    let wrong_name =
        generate_self_signed_cert(&["different.example"], "250101000000Z", "350101000000Z");
    let srv =
        LoopbackTlsServer::start(&wrong_name, |_| CannedResponse::ok(b"hi".to_vec())).unwrap();
    let (client, _) = test_client(
        srv,
        &wrong_name.cert_der,
        FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
        HttpTimeouts::default(),
    );
    assert!(matches!(
        client.send(&get("https://allowed.example/"), &declared),
        Err(HttpError::Network(_))
    ));

    // Expired certificate.
    let expired = generate_self_signed_cert(&["allowed.example"], "200101000000Z", "210101000000Z");
    let srv_exp =
        LoopbackTlsServer::start(&expired, |_| CannedResponse::ok(b"hi".to_vec())).unwrap();
    let (client_exp, _) = test_client(
        srv_exp,
        &expired.cert_der,
        FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
        HttpTimeouts::default(),
    );
    assert!(matches!(
        client_exp.send(&get("https://allowed.example/"), &declared),
        Err(HttpError::Network(_))
    ));

    // Untrusted root.
    let other_root = valid_cert();
    let cert = valid_cert();
    let srv_ok = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"hi".to_vec())).unwrap();
    let (client_untrusted, _) = test_client(
        srv_ok,
        &other_root.cert_der,
        FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
        HttpTimeouts::default(),
    );
    assert!(matches!(
        client_untrusted.send(&get("https://allowed.example/"), &declared),
        Err(HttpError::Network(_))
    ));

    // Slow server -> Network timeout.
    let srv_slow = LoopbackTlsServer::start(&cert, |_| CannedResponse {
        status: 200,
        headers: Vec::new(),
        body: b"late".to_vec(),
        delay: Duration::from_millis(400),
    })
    .unwrap();
    let (client_fast_timeout, _) = test_client(
        srv_slow,
        &cert.cert_der,
        FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]),
        HttpTimeouts {
            connect: Duration::from_millis(500),
            total: Duration::from_millis(100),
        },
    );
    assert!(matches!(
        client_fast_timeout.send(&get("https://allowed.example/"), &declared),
        Err(HttpError::Network(_))
    ));
}
