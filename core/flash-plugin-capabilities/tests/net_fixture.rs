use std::sync::Arc;
use std::time::Instant;

use flash_plugin_capabilities::net_fixture::FixtureFetch;
use flash_plugin_capabilities::service::{Fetch, FetchRequest};
use flash_plugin_protocol::capability::{NetTransferDirection, NetTransferParams};
use flash_plugin_protocol::message::error_code;

fn get_req(url: &str) -> FetchRequest {
    FetchRequest {
        method: "GET".to_owned(),
        url: url.to_owned(),
        headers: vec![["Accept".to_owned(), "application/json".to_owned()]],
        body: None,
    }
}

#[test]
fn net_fixture_answers_and_records() {
    let fixture = FixtureFetch::from_json_str(
        r#"[
  {
    "method": "GET",
    "url": "https://api.example.com/v1/items?q=a",
    "status": 200,
    "headers": { "content-type": "application/json" },
    "body": "{\"step\":1}"
  },
  {
    "method": "GET",
    "url": "https://api.example.com/v1/items?q=a",
    "status": 200,
    "headers": [["content-type", "application/json"]],
    "bodyBase64": "eyJzdGVwIjoyfQ=="
  }
]"#,
    )
    .expect("valid fixture");

    let declared = vec!["api.example.com".to_owned()];

    // First call consumes entry 0; second consumes entry 1; third repeats entry 1 (last match).
    let r1 = fixture
        .fetch(
            "test/p",
            get_req("https://api.example.com/v1/items?q=a"),
            &declared,
        )
        .expect("first match");
    assert_eq!(r1.status, 200);
    assert_eq!(r1.body, br#"{"step":1}"#);

    let r2 = fixture
        .fetch(
            "test/p",
            get_req("https://api.example.com/v1/items?q=a"),
            &declared,
        )
        .expect("second match");
    assert_eq!(r2.status, 200);
    assert_eq!(r2.body, br#"{"step":2}"#);

    let r3 = fixture
        .fetch(
            "test/p",
            get_req("https://api.example.com/v1/items?q=a"),
            &declared,
        )
        .expect("repeat last match");
    assert_eq!(r3.body, br#"{"step":2}"#);

    let recorded = fixture.recorded();
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[0].method, "GET");
    assert_eq!(
        recorded[0].url_without_query,
        "https://api.example.com/v1/items"
    );
    assert_eq!(recorded[0].header_names, vec!["accept"]);
    assert_eq!(recorded[0].body_bytes, 0);
    assert_eq!(recorded[0].status, Some(200));
    assert!(!recorded[0].denied);
}

#[test]
fn net_fixture_unmatched_is_503() {
    let fixture = FixtureFetch::from_json_str(
        r#"[{"method":"GET","url":"https://api.example.com/only-this","status":200,"body":"ok"}]"#,
    )
    .expect("valid fixture");
    let declared = vec!["api.example.com".to_owned()];

    let resp = fixture
        .fetch(
            "test/p",
            FetchRequest {
                method: "POST".to_owned(),
                url: "https://api.example.com/other?secret=1".to_owned(),
                headers: vec![["X-goog-api-key".to_owned(), "test-key-not-real".to_owned()]],
                body: Some(b"hello".to_vec()),
            },
            &declared,
        )
        .expect("unmatched returns synthetic 503");

    assert_eq!(resp.status, 503);
    assert_eq!(resp.body, b"");

    let recorded = fixture.recorded();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].status, Some(503));
    assert!(!recorded[0].denied);
    assert_eq!(
        recorded[0].url_without_query,
        "https://api.example.com/other"
    );
    assert_eq!(recorded[0].header_names, vec!["x-goog-api-key"]);
    assert_eq!(recorded[0].body_bytes, 5);
}

#[test]
fn net_fixture_never_dials() {
    let fixture: Arc<dyn Fetch> = Arc::new(
        FixtureFetch::from_json_str(
            r#"[{"method":"GET","url":"https://does-not-exist.invalid/ping","status":200,"body":"pong","firstByteMs":12,"totalMs":34}]"#,
        )
        .expect("valid fixture"),
    );
    let declared = vec!["does-not-exist.invalid".to_owned()];
    let start = Instant::now();
    let resp = fixture
        .fetch(
            "test/p",
            get_req("https://does-not-exist.invalid/ping"),
            &declared,
        )
        .expect("fixture answers invalid domain locally without DNS or sockets");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"pong");
    assert!(start.elapsed().as_millis() < 200);
}

#[test]
fn net_fixture_undeclared_host_is_denied() {
    let fixture = FixtureFetch::from_json_str(
        r#"[
  {"method":"GET","url":"https://evil.example.com/steal","status":200,"body":"nope"},
  {"method":"GET","url":"https://allowed.example.com/redir","status":200,"responseUrl":"https://evil.example.com/sorry","body":"nope"}
]"#,
    )
    .expect("valid fixture");
    let declared = vec!["allowed.example.com".to_owned()];

    let err = fixture
        .fetch(
            "test/p",
            get_req("https://evil.example.com/steal"),
            &declared,
        )
        .expect_err("undeclared host must be denied");
    assert_eq!(err.code, error_code::DENIED);

    let err_http = fixture
        .fetch(
            "test/p",
            get_req("http://allowed.example.com/plain"),
            &declared,
        )
        .expect_err("non-https scheme must be denied");
    assert_eq!(err_http.code, error_code::DENIED);

    let err_redir = fixture
        .fetch(
            "test/p",
            get_req("https://allowed.example.com/redir"),
            &declared,
        )
        .expect_err("redirect to undeclared host must be denied");
    assert_eq!(err_redir.code, error_code::DENIED);

    let recorded = fixture.recorded();
    assert_eq!(recorded.len(), 3);
    assert!(recorded.iter().all(|r| r.denied && r.status.is_none()));
}

#[test]
fn net_fixture_transfer_serves_timings_and_checks_host_first() {
    let fixture = FixtureFetch::from_json_str(
        r#"[
  {
    "method": "GET",
    "url": "https://speed.example/__down?bytes=1000000",
    "status": 200,
    "headers": [["Server-Timing", "cfRequestDuration;dur=2.5"]],
    "firstByteMs": 14,
    "totalMs": 94
  },
  {
    "method": "POST",
    "url": "https://speed.example/__up",
    "status": 200,
    "headers": [["server-timing", "cfSpeed;dur=3.0"], ["server-timing", "cfL4;desc=ok"]],
    "firstByteMs": 85,
    "totalMs": 86
  }
]"#,
    )
    .expect("valid transfer fixture");
    let declared = vec!["speed.example".to_owned()];

    // Undeclared host is denied and recorded before fixture matching.
    let denied = fixture
        .transfer(
            "test/speed",
            NetTransferParams {
                url: "https://evil.example/__down?bytes=1000000".to_owned(),
                direction: NetTransferDirection::Download,
                bytes: 1_000_000,
                max_ms: 3000,
            },
            &declared,
        )
        .expect_err("undeclared host must be denied");
    assert_eq!(denied.code, error_code::DENIED);

    let down = fixture
        .transfer(
            "test/speed",
            NetTransferParams {
                url: "https://speed.example/__down?bytes=1000000".to_owned(),
                direction: NetTransferDirection::Download,
                bytes: 1_000_000,
                max_ms: 3000,
            },
            &declared,
        )
        .expect("matching download");
    assert_eq!(down.status, 200);
    assert_eq!(down.bytes, 1_000_000);
    assert_eq!(down.first_byte_ms, 14.0);
    assert_eq!(down.total_ms, 94.0);
    assert!(!down.stopped_at_max_ms);
    assert_eq!(
        down.server_timing.as_deref(),
        Some("cfRequestDuration;dur=2.5")
    );

    let up = fixture
        .transfer(
            "test/speed",
            NetTransferParams {
                url: "https://speed.example/__up".to_owned(),
                direction: NetTransferDirection::Upload,
                bytes: 500_000,
                max_ms: 3000,
            },
            &declared,
        )
        .expect("matching upload");
    assert_eq!(up.status, 200);
    assert_eq!(up.bytes, 500_000);
    assert_eq!(up.first_byte_ms, 85.0);
    assert_eq!(up.total_ms, 86.0);
    assert_eq!(
        up.server_timing.as_deref(),
        Some("cfSpeed;dur=3.0, cfL4;desc=ok")
    );

    let recorded = fixture.recorded();
    assert_eq!(recorded.len(), 3);
    assert!(recorded[0].denied);
    assert_eq!(recorded[1].method, "GET");
    assert_eq!(recorded[2].method, "POST");
    assert_eq!(recorded[2].body_bytes, 500_000);
}

#[test]
fn net_fixture_transfer_rejects_zero_max_ms_and_blank_server_timing() {
    let fixture = FixtureFetch::from_json_str(
        r#"[
  {
    "method": "GET",
    "url": "https://speed.example/__down?bytes=0",
    "status": 200,
    "serverTiming": "   ",
    "firstByteMs": 10,
    "totalMs": 10
  }
]"#,
    )
    .expect("valid fixture");
    let declared = vec!["speed.example".to_owned()];

    let err = fixture
        .transfer(
            "test/speed",
            NetTransferParams {
                url: "https://speed.example/__down?bytes=0".to_owned(),
                direction: NetTransferDirection::Download,
                bytes: 0,
                max_ms: 0,
            },
            &declared,
        )
        .expect_err("maxMs == 0 must return invalid_params");
    assert_eq!(err.code, error_code::INVALID_PARAMS);

    let ok = fixture
        .transfer(
            "test/speed",
            NetTransferParams {
                url: "https://speed.example/__down?bytes=0".to_owned(),
                direction: NetTransferDirection::Download,
                bytes: 0,
                max_ms: 500,
            },
            &declared,
        )
        .expect("matching transfer");
    assert_eq!(ok.server_timing, None);
}
