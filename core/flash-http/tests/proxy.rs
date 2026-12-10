//! Proxy parsing, bypass matching, CONNECT proxy tunneling, and first-party HTTP client tests.
#![cfg(feature = "test-hooks")]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};

use flash_http::test_support::{
    CannedResponse, FakeResolver, LoopbackTlsServer, ReceivedRequest, TEST_GLOBAL_V4,
    TestConnectProxy, TestConnector, generate_self_signed_cert, test_client_with_proxy,
    test_first_party_client,
};
use flash_http::{
    FirstPartyConfig, FirstPartyError, HttpError, HttpRequest, HttpTimeouts, PROXY_TEXT_BYTES,
    ProxyChoice, ProxyEndpoint, ProxySetting, ProxySettings, parse_network_proxy_setting,
    resolve_proxy_choice,
};

const VALID_FROM: &str = "200101000000Z";
const VALID_TO: &str = "351231235959Z";

fn ep(host: &str, port: u16) -> ProxyEndpoint {
    ProxyEndpoint {
        host: host.to_owned(),
        port,
    }
}

#[test]
fn proxy_settings_parse_table() {
    let cases: &[(&str, Option<ProxyEndpoint>, bool, bool, bool)] = &[
        (
            "https=proxy.corp:8080\n",
            Some(ep("proxy.corp", 8080)),
            false,
            false,
            false,
        ),
        (
            "https=[::1]:3128\n",
            Some(ep("::1", 3128)),
            false,
            false,
            false,
        ),
        (
            "proxy=10.0.0.2:8080\n",
            Some(ep("10.0.0.2", 8080)),
            false,
            false,
            false,
        ),
        (
            "proxy=http=a.test:1;https=b.test:2\n",
            Some(ep("b.test", 2)),
            false,
            false,
            false,
        ),
        ("proxy=http=a.test:1\n", None, false, false, false),
        (
            "proxy=https=b.test:2;ftp=c.test:3\n",
            Some(ep("b.test", 2)),
            false,
            false,
            false,
        ),
        ("https=proxy.corp:0\n", None, false, false, true),
        ("https=proxy.corp:99999\n", None, false, false, true),
        ("https=:8080\n", None, false, false, true),
        ("https=proxy.corp\n", None, false, false, true),
        (
            "unknown_key=123\nhttps=p.test:8080\nbypass_simple=1\nauto=1\n",
            Some(ep("p.test", 8080)),
            true,
            true,
            false,
        ),
    ];

    for &(input, ref want_https, want_simple, want_auto, want_invalid) in cases {
        let (parsed, invalid) = ProxySettings::parse(input);
        assert_eq!(parsed.https, *want_https, "input={input:?}");
        assert_eq!(parsed.bypass_simple, want_simple, "input={input:?}");
        assert_eq!(parsed.auto, want_auto, "input={input:?}");
        assert_eq!(invalid, want_invalid, "input={input:?}");
    }

    let oversized = "a".repeat(PROXY_TEXT_BYTES + 1);
    let (parsed, invalid) = ProxySettings::parse(&oversized);
    assert_eq!(parsed.https, None);
    assert!(invalid);
}

#[test]
fn proxy_settings_choice_table() {
    let proxy = ep("proxy.corp", 8080);
    let cases: &[(&str, &str, ProxyChoice)] = &[
        (
            "https=proxy.corp:8080\nbypass=*\n",
            "api.example.com",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=*.corp.example\n",
            "a.corp.example",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=*.corp.example\n",
            "evilcorp.example",
            ProxyChoice::Proxy(proxy.clone()),
        ),
        (
            "https=proxy.corp:8080\nbypass=.corp.example\n",
            "sub.corp.example",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=API.EXAMPLE.COM\n",
            "api.example.com",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=10.*\n",
            "10.1.2.3",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=10.*\n",
            "11.1.2.3",
            ProxyChoice::Proxy(proxy.clone()),
        ),
        (
            "https=proxy.corp:8080\nbypass=169.254/16\n",
            "169.254.1.9",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=10.0.0.0/8\n",
            "10.255.0.1",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=<local>\n",
            "intranet",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\nbypass=<local>\n",
            "api.example.com",
            ProxyChoice::Proxy(proxy.clone()),
        ),
        (
            "https=proxy.corp:8080\nbypass_simple=1\n",
            "intranet",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\n",
            "localhost",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\n",
            "127.0.0.1",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "https=proxy.corp:8080\n",
            "::1",
            ProxyChoice::Direct { auto_only: false },
        ),
        (
            "auto=1\n",
            "api.example.com",
            ProxyChoice::Direct { auto_only: true },
        ),
    ];

    for (text, target, want) in cases {
        let (settings, invalid) = ProxySettings::parse(text);
        assert!(!invalid, "text={text:?}");
        assert_eq!(
            settings.choice(target),
            *want,
            "text={text:?} target={target}"
        );
    }

    assert_eq!(
        resolve_proxy_choice(&ProxySetting::Manual(proxy.clone()), None, "localhost"),
        ProxyChoice::Direct { auto_only: false }
    );
    assert_eq!(
        resolve_proxy_choice(&ProxySetting::Off, None, "api.example.com"),
        ProxyChoice::Direct { auto_only: false }
    );
}

#[test]
fn network_proxy_setting_validation() {
    assert_eq!(
        parse_network_proxy_setting("system"),
        Ok(ProxySetting::System)
    );
    assert_eq!(parse_network_proxy_setting("off"), Ok(ProxySetting::Off));
    assert_eq!(
        parse_network_proxy_setting("http://proxy.corp:8080"),
        Ok(ProxySetting::Manual(ep("proxy.corp", 8080)))
    );
    assert_eq!(
        parse_network_proxy_setting("http://[::1]:3128"),
        Ok(ProxySetting::Manual(ep("::1", 3128)))
    );

    for bad in [
        "",
        "https://proxy.corp:8080",
        "socks5://proxy.corp:1080",
        "http://user:pass@proxy.corp:8080",
        "http://proxy.corp:8080/path",
        "http://proxy.corp:8080?q=1",
        "http://proxy.corp:8080#frag",
        "http://proxy.corp",
        "http://proxy.corp:0",
        "http://proxy.corp:70000",
        "http://:8080",
        "proxy.corp:8080",
    ] {
        assert!(
            parse_network_proxy_setting(bad).is_err(),
            "expected err for {bad:?}"
        );
    }
}

#[test]
fn net_first_party_connect_names_the_host() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"{\"ok\":true}")).unwrap();
    let proxy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8888);
    let (proxy, connect_lines) = TestConnectProxy::new(server.clone(), 200);
    let (tcp, _dialed) = TestConnector::with_proxy(server, proxy_addr, proxy);
    let resolver = FakeResolver::by_host(vec![("proxy.local", vec![proxy_addr])], vec![]);

    let client = test_first_party_client(
        FirstPartyConfig {
            hosts: vec!["api.test.example".to_owned()],
            allowed_port: None,
            allow_loopback_http: false,
            proxy: ProxyChoice::Proxy(ep("proxy.local", 8888)),
            user_agent: "Flash/0.1.0-test".to_owned(),
            timeouts: HttpTimeouts::default(),
        },
        &cert.cert_der,
        tcp,
        resolver,
    )
    .unwrap();

    let resp = client
        .get("https://api.test.example/v1/account", None, 4096)
        .unwrap();
    assert_eq!(resp.status, 200);
    let lines = connect_lines.lock().unwrap();
    assert_eq!(lines.as_slice(), &["CONNECT api.test.example:443 HTTP/1.1"]);
}

#[test]
fn net_box_connect_carries_the_checked_ip() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let proxy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8888);
    let (proxy, connect_lines) = TestConnectProxy::new(server.clone(), 200);
    let (tcp, _dialed) = TestConnector::with_proxy(server, proxy_addr, proxy);
    let resolver = FakeResolver::by_host(
        vec![
            ("proxy.local", vec![proxy_addr]),
            (
                "api.test.example",
                vec![SocketAddr::new(TEST_GLOBAL_V4, 443)],
            ),
        ],
        vec![],
    );

    let client = test_client_with_proxy(
        tcp,
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
        ProxyChoice::Proxy(ep("proxy.local", 8888)),
    );
    let req = HttpRequest {
        method: "GET".to_owned(),
        url: "https://api.test.example/data".to_owned(),
        headers: vec![],
        body: None,
    };
    let resp = client.send(&req, &["api.test.example".to_owned()]).unwrap();
    assert_eq!(resp.status, 200);
    let lines = connect_lines.lock().unwrap();
    assert_eq!(
        lines.as_slice(),
        &[format!("CONNECT {TEST_GLOBAL_V4}:443 HTTP/1.1")]
    );
}

#[test]
fn net_box_private_target_denied_through_proxy() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let proxy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8888);
    let (proxy, connect_lines) = TestConnectProxy::new(server.clone(), 200);
    let (tcp, _dialed) = TestConnector::with_proxy(server, proxy_addr, proxy);
    let resolver = FakeResolver::by_host(
        vec![
            ("proxy.local", vec![proxy_addr]),
            (
                "api.test.example",
                vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 443)],
            ),
        ],
        vec![],
    );

    let client = test_client_with_proxy(
        tcp,
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
        ProxyChoice::Proxy(ep("proxy.local", 8888)),
    );
    let req = HttpRequest {
        method: "GET".to_owned(),
        url: "https://api.test.example/data".to_owned(),
        headers: vec![],
        body: None,
    };
    let err = client
        .send(&req, &["api.test.example".to_owned()])
        .unwrap_err();
    assert!(matches!(err, HttpError::Denied(_)), "got {err:?}");
    assert!(connect_lines.lock().unwrap().is_empty());
}

#[test]
fn net_proxy_on_a_private_address_is_exempt() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let proxy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8889);
    let (proxy, connect_lines) = TestConnectProxy::new(server.clone(), 200);
    let (tcp, dialed) = TestConnector::with_proxy(server, proxy_addr, proxy);
    let resolver = FakeResolver::by_host(
        vec![
            ("127.0.0.1", vec![proxy_addr]),
            (
                "api.test.example",
                vec![SocketAddr::new(TEST_GLOBAL_V4, 443)],
            ),
        ],
        vec![],
    );

    let client = test_client_with_proxy(
        tcp,
        &cert.cert_der,
        resolver,
        HttpTimeouts::default(),
        ProxyChoice::Proxy(ep("127.0.0.1", 8889)),
    );
    let req = HttpRequest {
        method: "GET".to_owned(),
        url: "https://api.test.example/data".to_owned(),
        headers: vec![],
        body: None,
    };
    let resp = client.send(&req, &["api.test.example".to_owned()]).unwrap();
    assert_eq!(resp.status, 200);
    assert!(dialed.lock().unwrap().contains(&proxy_addr));
    assert_eq!(connect_lines.lock().unwrap().len(), 1);
}

#[test]
fn net_proxy_407_is_proxy() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let proxy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8890);
    let (proxy, _connect_lines) = TestConnectProxy::new(server.clone(), 407);
    let (tcp, _dialed) = TestConnector::with_proxy(server, proxy_addr, proxy);
    let resolver = FakeResolver::by_host(vec![("proxy.local", vec![proxy_addr])], vec![]);

    let client = test_first_party_client(
        FirstPartyConfig {
            hosts: vec!["api.test.example".to_owned()],
            allowed_port: None,
            allow_loopback_http: false,
            proxy: ProxyChoice::Proxy(ep("proxy.local", 8890)),
            user_agent: "Flash/0.1.0-test".to_owned(),
            timeouts: HttpTimeouts::default(),
        },
        &cert.cert_der,
        tcp,
        resolver,
    )
    .unwrap();

    let err = client
        .get("https://api.test.example/v1/account", None, 4096)
        .unwrap_err();
    assert_eq!(err, FirstPartyError::Proxy);
}

#[test]
fn net_proxy_unreachable_is_offline() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let (tcp, _dialed) = TestConnector::new(server);
    let resolver = FakeResolver::by_host(
        vec![(
            "proxy.local",
            vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9999)],
        )],
        vec![],
    );

    let client = test_first_party_client(
        FirstPartyConfig {
            hosts: vec!["api.test.example".to_owned()],
            allowed_port: None,
            allow_loopback_http: false,
            proxy: ProxyChoice::Proxy(ep("proxy.local", 9999)),
            user_agent: "Flash/0.1.0-test".to_owned(),
            timeouts: HttpTimeouts::default(),
        },
        &cert.cert_der,
        tcp,
        resolver,
    )
    .unwrap();

    let err = client
        .get("https://api.test.example/v1/account", None, 4096)
        .unwrap_err();
    assert_eq!(err, FirstPartyError::Offline);
}

#[test]
fn net_auto_only_failure_is_proxy_auto() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let (tcp, _dialed) = TestConnector::new(server);
    let resolver = FakeResolver::fixed(vec![]);

    let client = test_first_party_client(
        FirstPartyConfig {
            hosts: vec!["api.test.example".to_owned()],
            allowed_port: None,
            allow_loopback_http: false,
            proxy: ProxyChoice::Direct { auto_only: true },
            user_agent: "Flash/0.1.0-test".to_owned(),
            timeouts: HttpTimeouts::default(),
        },
        &cert.cert_der,
        tcp,
        resolver,
    )
    .unwrap();

    let err = client
        .get("https://api.test.example/v1/account", None, 4096)
        .unwrap_err();
    assert_eq!(err, FirstPartyError::ProxyAutoUnsupported);
}

#[test]
fn net_first_party_rules_enforced() {
    let cert = generate_self_signed_cert(&["api.test.example"], VALID_FROM, VALID_TO);
    let seen: Arc<Mutex<Vec<ReceivedRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen);
    let server = LoopbackTlsServer::start(&cert, move |req| {
        seen_clone.lock().unwrap().push(req.clone());
        match req.target.as_str() {
            "/redirect" => CannedResponse {
                status: 302,
                headers: vec![(
                    "Location".to_owned(),
                    "https://api.test.example/other".to_owned(),
                )],
                body: vec![],
                delay: std::time::Duration::ZERO,
            },
            "/big" => CannedResponse::ok(vec![b'x'; 200]),
            _ => CannedResponse::ok(b"{\"ok\":true}"),
        }
    })
    .unwrap();

    let (tcp, dialed) = TestConnector::new(server);
    let resolver = FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 443)]);
    let client = test_first_party_client(
        FirstPartyConfig {
            hosts: vec!["api.test.example".to_owned()],
            allowed_port: None,
            allow_loopback_http: false,
            proxy: ProxyChoice::default(),
            user_agent: "Flash/0.1.0-test".to_owned(),
            timeouts: HttpTimeouts::default(),
        },
        &cert.cert_der,
        tcp,
        resolver,
    )
    .unwrap();

    // Disallowed host refused before any dial.
    let err = client
        .get("https://evil.example/v1/account", None, 4096)
        .unwrap_err();
    assert!(matches!(err, FirstPartyError::Server(_)));
    assert!(dialed.lock().unwrap().is_empty());

    // Plain http refused when loopback http is disabled.
    let err = client
        .get("http://api.test.example/v1/account", None, 4096)
        .unwrap_err();
    assert!(matches!(err, FirstPartyError::Server(_)));
    assert!(dialed.lock().unwrap().is_empty());

    // 302 is Server and not followed.
    let err = client
        .get("https://api.test.example/redirect", None, 4096)
        .unwrap_err();
    assert!(matches!(err, FirstPartyError::Server(_)));

    // Body over cap is Server.
    let err = client
        .get("https://api.test.example/big", None, 100)
        .unwrap_err();
    assert!(matches!(err, FirstPartyError::Server(_)));

    // Normal request carries User-Agent and Accept.
    let resp = client
        .get("https://api.test.example/ok", None, 4096)
        .unwrap();
    assert_eq!(resp.status, 200);
    let recorded = seen.lock().unwrap();
    let last = recorded.last().unwrap();
    assert!(
        last.headers
            .iter()
            .any(|(k, v)| k == "user-agent" && v == "Flash/0.1.0-test")
    );
    assert!(
        last.headers
            .iter()
            .any(|(k, v)| k == "accept" && v == "application/json")
    );
}

#[test]
fn net_first_party_loopback_http_refuses_non_loopback_resolution() {
    let cert = generate_self_signed_cert(&["localhost"], VALID_FROM, VALID_TO);
    let server = LoopbackTlsServer::start(&cert, |_| CannedResponse::ok(b"ok")).unwrap();
    let (tcp, dialed) = TestConnector::new(server);
    // Simulate a hosts-file entry pointing localhost to a non-loopback address.
    let resolver = FakeResolver::fixed(vec![SocketAddr::new(TEST_GLOBAL_V4, 8080)]);
    let client = test_first_party_client(
        FirstPartyConfig {
            hosts: vec!["localhost".to_owned()],
            allowed_port: Some(8080),
            allow_loopback_http: true,
            proxy: ProxyChoice::default(),
            user_agent: "Flash/0.1.0-test".to_owned(),
            timeouts: HttpTimeouts::default(),
        },
        &cert.cert_der,
        tcp,
        resolver,
    )
    .unwrap();

    let err = client
        .get("http://localhost:8080/v1/account", None, 4096)
        .unwrap_err();
    assert_eq!(err, FirstPartyError::Offline);
    assert!(dialed.lock().unwrap().is_empty());
}

#[test]
fn net_ipv6_proxy_endpoint_builds_first_party_and_box_clients() {
    let parsed = flash_http::parse_network_proxy_setting("http://[::1]:8080").unwrap();
    let flash_http::ProxySetting::Manual(endpoint) = parsed else {
        panic!("expected manual IPv6 proxy endpoint");
    };
    assert_eq!(endpoint.host, "::1");
    assert_eq!(endpoint.port, 8080);

    let choice = ProxyChoice::Proxy(endpoint.clone());
    let fp = flash_http::FirstPartyClient::new(FirstPartyConfig {
        hosts: vec!["api.test.example".to_owned()],
        allowed_port: None,
        allow_loopback_http: false,
        proxy: choice.clone(),
        user_agent: "Flash/0.1.0-test".to_owned(),
        timeouts: HttpTimeouts::default(),
    });
    assert!(fp.is_ok(), "first-party IPv6 proxy failed: {fp:?}");

    let box_client = flash_http::HttpClient::new_with_proxy(
        "Flash/0.1.0-test",
        HttpTimeouts::default(),
        choice.clone(),
    );
    assert_eq!(box_client.proxy_choice(), &choice);
}
