//! Streaming TLS transfer tests for `HttpClient::transfer` (`net.transfer`).
#![cfg(feature = "test-hooks")]
#![expect(
    clippy::unwrap_used,
    reason = "integration test fails loudly on fixture setup or transfer errors"
)]

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flash_http::test_support::{
    FakeResolver, TEST_GLOBAL_V4, TEST_GLOBAL_V6, generate_self_signed_cert,
};
use flash_http::{HttpClient, HttpError, HttpTimeouts, TransferDirection, TransferRequest};
use flash_plugin_protocol::limits::{
    NET_TOTAL_MS, TRANSFER_BYTES_MAX, TRANSFER_CHUNK_BYTES, TRANSFER_SERVER_TIMING_MAX_BYTES,
};
use rustls::ServerConnection;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use ureq::config::Config;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, RustlsConnector, Transport,
};

const NOT_BEFORE: &str = "250101000000Z";
const NOT_AFTER: &str = "350101000000Z";
const PIPE_CAPACITY: usize = 64 * 1024;

#[derive(Default)]
struct BoundedPipeState {
    buf: VecDeque<u8>,
    closed: bool,
}

#[derive(Clone)]
struct BoundedPipe {
    state: Arc<Mutex<BoundedPipeState>>,
    ready: Arc<Condvar>,
    capacity: usize,
}

impl BoundedPipe {
    fn new(capacity: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(BoundedPipeState::default())),
            ready: Arc::new(Condvar::new()),
            capacity,
        }
    }

    fn read_bytes(&self, out: &mut [u8], timeout: Option<Duration>) -> io::Result<usize> {
        let mut g = self.state.lock().unwrap();
        let deadline = timeout.map(|d| Instant::now() + d);
        while g.buf.is_empty() && !g.closed {
            if let Some(dl) = deadline {
                let now = Instant::now();
                if now >= dl {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe read timeout"));
                }
                let (ng, _) = self.ready.wait_timeout(g, dl - now).unwrap();
                g = ng;
            } else {
                g = self.ready.wait(g).unwrap();
            }
        }
        let n = out.len().min(g.buf.len());
        for slot in &mut out[..n] {
            *slot = g.buf.pop_front().unwrap();
        }
        self.ready.notify_all();
        Ok(n)
    }

    fn write_bytes(&self, data: &[u8], timeout: Option<Duration>) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let mut g = self.state.lock().unwrap();
        let deadline = timeout.map(|d| Instant::now() + d);
        while g.buf.len() >= self.capacity && !g.closed {
            if let Some(dl) = deadline {
                let now = Instant::now();
                if now >= dl {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "pipe write timeout",
                    ));
                }
                let (ng, _) = self.ready.wait_timeout(g, dl - now).unwrap();
                g = ng;
            } else {
                g = self.ready.wait(g).unwrap();
            }
        }
        if g.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"));
        }
        let room = self.capacity.saturating_sub(g.buf.len());
        let n = data.len().min(room);
        g.buf.extend(&data[..n]);
        self.ready.notify_all();
        Ok(n)
    }

    fn close(&self) {
        let mut g = self.state.lock().unwrap();
        g.closed = true;
        self.ready.notify_all();
    }
}

struct PipeStream {
    rx: BoundedPipe,
    tx: BoundedPipe,
    read_timeout: Option<Duration>,
    write_timeout: Option<Duration>,
}

impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.rx.read_bytes(buf, self.read_timeout)
    }
}

impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tx.write_bytes(buf, self.write_timeout)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeStream {
    fn drop(&mut self) {
        self.rx.close();
        self.tx.close();
    }
}

fn pipe_pair(capacity: usize) -> (PipeStream, PipeStream) {
    let a_to_b = BoundedPipe::new(capacity);
    let b_to_a = BoundedPipe::new(capacity);
    let a = PipeStream {
        rx: b_to_a.clone(),
        tx: a_to_b.clone(),
        read_timeout: Some(Duration::from_secs(10)),
        write_timeout: Some(Duration::from_secs(10)),
    };
    let b = PipeStream {
        rx: a_to_b,
        tx: b_to_a,
        read_timeout: Some(Duration::from_secs(10)),
        write_timeout: Some(Duration::from_secs(10)),
    };
    (a, b)
}

struct PipeTransport {
    stream: PipeStream,
    buffers: LazyBuffers,
}

impl std::fmt::Debug for PipeTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipeTransport").finish_non_exhaustive()
    }
}

impl Transport for PipeTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.stream.write_timeout = (!timeout.after.is_not_happening()).then_some(*timeout.after);
        let data = &self.buffers.output()[..amount];
        let mut written = 0;
        while written < data.len() {
            match self.stream.write(&data[written..]) {
                Ok(0) => return Err(ureq::Error::ConnectionFailed),
                Ok(n) => written += n,
                Err(err) if err.kind() == io::ErrorKind::TimedOut => {
                    return Err(ureq::Error::Timeout(timeout.reason));
                }
                Err(err) => return Err(ureq::Error::Io(err)),
            }
        }
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        self.stream.read_timeout = (!timeout.after.is_not_happening()).then_some(*timeout.after);
        let buf = self.buffers.input_append_buf();
        match self.stream.read(buf) {
            Ok(n) => {
                self.buffers.input_appended(n);
                Ok(n > 0)
            }
            Err(err) if err.kind() == io::ErrorKind::TimedOut => {
                Err(ureq::Error::Timeout(timeout.reason))
            }
            Err(err) => Err(ureq::Error::Io(err)),
        }
    }

    fn is_open(&mut self) -> bool {
        self.stream.rx.state.lock().is_ok_and(|g| !g.closed)
    }
}

type ServerHandler =
    Arc<dyn Fn(&mut rustls::StreamOwned<ServerConnection, PipeStream>) + Send + Sync>;

#[derive(Clone)]
struct StreamingTlsConnector {
    tls_cfg: Arc<rustls::ServerConfig>,
    handler: ServerHandler,
    dials: Arc<AtomicUsize>,
    threads: Arc<Mutex<Vec<thread::JoinHandle<()>>>>,
}

impl std::fmt::Debug for StreamingTlsConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamingTlsConnector")
            .finish_non_exhaustive()
    }
}

impl StreamingTlsConnector {
    fn new(dns_name: &str, handler: ServerHandler) -> (Self, Vec<u8>) {
        let cert = generate_self_signed_cert(&[dns_name], NOT_BEFORE, NOT_AFTER);
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pkcs8.clone()));
        #[expect(
            deprecated,
            reason = "loopback test server matches ureq's ring crypto provider"
        )]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls_cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(cert.cert_der.clone())], key)
            .unwrap();
        let conn = Self {
            tls_cfg: Arc::new(tls_cfg),
            handler,
            dials: Arc::new(AtomicUsize::new(0)),
            threads: Arc::new(Mutex::new(Vec::new())),
        };
        (conn, cert.cert_der)
    }

    fn dial_count(&self) -> usize {
        self.dials.load(Ordering::Acquire)
    }
}

impl Connector<()> for StreamingTlsConnector {
    type Out = Box<dyn Transport>;

    fn connect(
        &self,
        _details: &ConnectionDetails,
        _chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        self.dials.fetch_add(1, Ordering::AcqRel);
        let (client_end, server_end) = pipe_pair(PIPE_CAPACITY);
        let tls_cfg = Arc::clone(&self.tls_cfg);
        let handler = Arc::clone(&self.handler);
        let handle = thread::spawn(move || {
            let conn = ServerConnection::new(tls_cfg).unwrap();
            let mut tls = rustls::StreamOwned::new(conn, server_end);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                handler(&mut tls);
                tls.conn.send_close_notify();
                let _ = tls.flush();
            }));
        });
        self.threads.lock().unwrap().push(handle);
        Ok(Some(Box::new(PipeTransport {
            stream: client_end,
            buffers: LazyBuffers::new(128 * 1024, 128 * 1024),
        })))
    }
}

fn build_transfer_client(
    connector: StreamingTlsConnector,
    root_der: &[u8],
    resolver: FakeResolver,
) -> HttpClient {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&[Certificate::from_der(
            root_der,
        )
        .to_owned()]))
        .build();
    let timeouts = HttpTimeouts::default();
    let config = Config::builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(timeouts.connect))
        .timeout_global(Some(timeouts.total))
        .tls_config(tls)
        .build();
    let chain = ().chain(connector).chain(RustlsConnector::default());
    HttpClient::from_parts("0.1.0-test", config, chain, resolver)
}

fn read_http_head(stream: &mut impl Read) -> (String, usize) {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                raw.push(byte[0]);
                if raw.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    let head = String::from_utf8_lossy(&raw).into_owned();
    let content_len = head
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    (head, content_len)
}

fn resolver_ip(ip: std::net::IpAddr) -> FakeResolver {
    FakeResolver::fixed(vec![SocketAddr::new(ip, 443)])
}

#[test]
fn download_streams_full_cap_without_allocating_whole_body() {
    let total_bytes: usize = usize::try_from(TRANSFER_BYTES_MAX).unwrap();
    let handler: ServerHandler = Arc::new(move |tls| {
        let (head, _) = read_http_head(tls);
        assert!(
            head.starts_with("GET /__down?bytes=100000000 HTTP/1.1"),
            "{head}"
        );
        let resp_head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {total_bytes}\r\nServer-Timing: cfRequestDuration;dur=4.5\r\n\r\n"
        );
        tls.write_all(resp_head.as_bytes()).unwrap();
        let chunk = vec![b'a'; TRANSFER_CHUNK_BYTES];
        let mut remaining = total_bytes;
        while remaining > 0 {
            let n = remaining.min(chunk.len());
            if tls.write_all(&chunk[..n]).is_err() {
                break;
            }
            remaining -= n;
        }
        let _ = tls.flush();
    });
    let (connector, cert_der) = StreamingTlsConnector::new("speed.example", handler);
    let client = build_transfer_client(connector, &cert_der, resolver_ip(TEST_GLOBAL_V4));
    let out = client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=100000000".to_owned(),
                direction: TransferDirection::Download,
                bytes: TRANSFER_BYTES_MAX,
                max_ms: 5000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap();
    assert_eq!(out.status, 200);
    assert_eq!(out.bytes, TRANSFER_BYTES_MAX);
    assert!(!out.stopped_at_max_ms);
    assert!(out.first_byte_ms >= 0.0 && out.first_byte_ms <= out.total_ms);
    assert_eq!(
        out.server_timing.as_deref(),
        Some("cfRequestDuration;dur=4.5")
    );
}

#[test]
fn upload_streams_exact_zero_bytes_and_octet_stream_header() {
    let expected = 1_500_000_usize;
    let saw_all_zero = Arc::new(Mutex::new(Some(0_usize)));
    let saw_ref = Arc::clone(&saw_all_zero);
    let handler: ServerHandler = Arc::new(move |tls| {
        let (head, content_len) = read_http_head(tls);
        assert!(head.starts_with("POST /__up HTTP/1.1"), "{head}");
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: application/octet-stream"),
            "{head}"
        );
        assert_eq!(content_len, expected);
        let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
        let mut seen = 0_usize;
        while seen < content_len {
            let want = (content_len - seen).min(buf.len());
            let n = tls.read(&mut buf[..want]).unwrap();
            if n == 0 {
                break;
            }
            if buf[..n].iter().any(|&b| b != 0) {
                *saw_ref.lock().unwrap() = None;
                break;
            }
            seen += n;
        }
        if let Some(count) = saw_ref.lock().unwrap().as_mut() {
            *count = seen;
        }
        tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nServer-Timing: cfRequestDuration;dur=12.25\r\n\r\nok")
            .unwrap();
        let _ = tls.flush();
    });
    let (connector, cert_der) = StreamingTlsConnector::new("speed.example", handler);
    let client = build_transfer_client(connector, &cert_der, resolver_ip(TEST_GLOBAL_V4));
    let out = client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__up".to_owned(),
                direction: TransferDirection::Upload,
                bytes: expected as u64,
                max_ms: 5000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap();
    assert_eq!(out.status, 200);
    assert_eq!(out.bytes, expected as u64);
    assert!(!out.stopped_at_max_ms);
    assert_eq!(*saw_all_zero.lock().unwrap(), Some(expected));
    assert!(out.first_byte_ms >= 0.0 && out.first_byte_ms <= out.total_ms);
    assert_eq!(
        out.server_timing.as_deref(),
        Some("cfRequestDuration;dur=12.25")
    );
}

#[test]
fn rejects_over_cap_bytes_and_over_cap_max_ms_with_quota() {
    let handler: ServerHandler = Arc::new(|_| {});
    let (connector, cert_der) = StreamingTlsConnector::new("speed.example", handler);
    let dials = connector.clone();
    let client = build_transfer_client(connector, &cert_der, resolver_ip(TEST_GLOBAL_V4));

    let err = client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down".to_owned(),
                direction: TransferDirection::Download,
                bytes: TRANSFER_BYTES_MAX + 1,
                max_ms: 3000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap_err();
    assert_eq!(err, HttpError::Quota("transfer bytes exceed limit"));

    let err_ms = client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down".to_owned(),
                direction: TransferDirection::Download,
                bytes: 1000,
                max_ms: u32::try_from(NET_TOTAL_MS + 1).unwrap(),
            },
            &["speed.example".to_owned()],
        )
        .unwrap_err();
    assert_eq!(err_ms, HttpError::Quota("transfer maxMs exceeds limit"));
    assert_eq!(dials.dial_count(), 0);
}

#[test]
fn does_not_follow_redirects_and_blocks_private_ips() {
    let handler: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        tls.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://other.example/next\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        let _ = tls.flush();
    });
    let (connector, cert_der) = StreamingTlsConnector::new("speed.example", handler);
    let dials = connector.clone();
    let client = build_transfer_client(connector, &cert_der, resolver_ip(TEST_GLOBAL_V4));
    let out = client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down".to_owned(),
                direction: TransferDirection::Download,
                bytes: 0,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap();
    assert_eq!(out.status, 302);
    assert_eq!(dials.dial_count(), 1);

    let (priv_conn, priv_cert) = StreamingTlsConnector::new("speed.example", Arc::new(|_| {}));
    let priv_dials = priv_conn.clone();
    let priv_client = build_transfer_client(
        priv_conn,
        &priv_cert,
        resolver_ip("10.0.0.1".parse().unwrap()),
    );
    let err = priv_client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down".to_owned(),
                direction: TransferDirection::Download,
                bytes: 100,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap_err();
    assert!(matches!(err, HttpError::Denied(_)), "{err:?}");
    assert_eq!(priv_dials.dial_count(), 0);

    let plain_err = client
        .transfer(
            &TransferRequest {
                url: "http://speed.example/__down".to_owned(),
                direction: TransferDirection::Download,
                bytes: 100,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap_err();
    assert!(matches!(plain_err, HttpError::Denied(_)));

    let v6_client = build_transfer_client(
        StreamingTlsConnector::new("speed.example", Arc::new(|_| {})).0,
        &cert_der,
        resolver_ip(TEST_GLOBAL_V6),
    );
    let undeclared = v6_client
        .transfer(
            &TransferRequest {
                url: "https://undeclared.example/__down".to_owned(),
                direction: TransferDirection::Download,
                bytes: 100,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap_err();
    assert!(matches!(undeclared, HttpError::Denied(_)));
}

#[test]
fn download_timings_respect_monotonic_bounds_and_server_timing_cap() {
    let long_a = format!("a;dur=1;desc=\"{}\"", "x".repeat(700));
    let long_b = format!("b;dur=2;desc=\"{}\"", "y".repeat(700));
    let handler: ServerHandler = Arc::new(move |tls| {
        let _ = read_http_head(tls);
        thread::sleep(Duration::from_millis(15));
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nServer-Timing: {long_a}\r\nServer-Timing: {long_b}\r\n\r\n"
        );
        tls.write_all(head.as_bytes()).unwrap();
        let _ = tls.flush();
        thread::sleep(Duration::from_millis(20));
        tls.write_all(b"done").unwrap();
        let _ = tls.flush();
    });
    let (connector, cert_der) = StreamingTlsConnector::new("speed.example", handler);
    let client = build_transfer_client(connector, &cert_der, resolver_ip(TEST_GLOBAL_V4));
    let out = client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=4".to_owned(),
                direction: TransferDirection::Download,
                bytes: 4,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
        )
        .unwrap();
    assert_eq!(out.status, 200);
    assert_eq!(out.bytes, 4);
    assert!(
        out.first_byte_ms >= 10.0,
        "first_byte_ms={}",
        out.first_byte_ms
    );
    assert!(
        out.total_ms >= out.first_byte_ms + 10.0,
        "total_ms={}",
        out.total_ms
    );
    let timing = out.server_timing.unwrap();
    assert!(timing.len() <= TRANSFER_SERVER_TIMING_MAX_BYTES);
    assert!(timing.contains(", b;dur=2"));
}

#[test]
fn download_and_upload_stop_cleanly_at_max_ms() {
    let slow_down: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 5000000\r\nServer-Timing: cfRequestDuration;dur=1\r\n\r\n";
        tls.write_all(head.as_bytes()).unwrap();
        let _ = tls.flush();
        let piece = vec![b'z'; 16 * 1024];
        for _ in 0..32 {
            if tls.write_all(&piece).is_err() || tls.flush().is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    });
    let (down_conn, down_cert) = StreamingTlsConnector::new("speed.example", slow_down);
    let down_client = build_transfer_client(down_conn, &down_cert, resolver_ip(TEST_GLOBAL_V4));
    let down = down_client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=5000000".to_owned(),
                direction: TransferDirection::Download,
                bytes: 5_000_000,
                max_ms: 120,
            },
            &["speed.example".to_owned()],
        )
        .unwrap();
    assert!(down.stopped_at_max_ms);
    assert_eq!(down.status, 200);
    assert!(
        down.bytes > 0 && down.bytes < 5_000_000,
        "bytes={}",
        down.bytes
    );
    assert!(
        down.total_ms >= 95.0 && down.total_ms < 500.0,
        "total_ms={}",
        down.total_ms
    );

    let slow_up: ServerHandler = Arc::new(|tls| {
        let (_, content_len) = read_http_head(tls);
        let mut buf = vec![0u8; 32 * 1024];
        let mut read = 0;
        while read < content_len {
            match tls.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    read += n;
                    thread::sleep(Duration::from_millis(25));
                }
            }
        }
    });
    let (up_conn, up_cert) = StreamingTlsConnector::new("speed.example", slow_up);
    let up_client = build_transfer_client(up_conn, &up_cert, resolver_ip(TEST_GLOBAL_V4));
    let up = up_client
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__up".to_owned(),
                direction: TransferDirection::Upload,
                bytes: 5_000_000,
                max_ms: 120,
            },
            &["speed.example".to_owned()],
        )
        .unwrap();
    assert!(up.stopped_at_max_ms);
    assert!(up.bytes > 0 && up.bytes < 5_000_000, "bytes={}", up.bytes);
    assert!(up.first_byte_ms >= 0.0 && up.first_byte_ms <= up.total_ms);
    assert!(
        up.total_ms >= 95.0 && up.total_ms < 500.0,
        "total_ms={}",
        up.total_ms
    );
}

#[test]
fn download_caps_2xx_at_requested_bytes_fails_fast_on_content_length_and_allows_small_non_2xx() {
    // 1. Chunked 200 OK exceeding req.bytes fails with Quota and records read bytes in billed_bytes.
    let over_chunked: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        tls.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        let body = vec![b'x'; 2048];
        let hdr = format!("{:x}\r\n", body.len());
        tls.write_all(hdr.as_bytes()).unwrap();
        tls.write_all(&body).unwrap();
        tls.write_all(b"\r\n0\r\n\r\n").unwrap();
        let _ = tls.flush();
    });
    let (conn1, cert1) = StreamingTlsConnector::new("speed.example", over_chunked);
    let client1 = build_transfer_client(conn1, &cert1, resolver_ip(TEST_GLOBAL_V4));
    let billed1 = AtomicU64::new(0);
    let err1 = client1
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=1024".to_owned(),
                direction: TransferDirection::Download,
                bytes: 1024,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed1,
        )
        .unwrap_err();
    assert_eq!(err1, HttpError::Quota("transfer response exceeds limit"));
    assert!(billed1.load(Ordering::Acquire) > 1024);

    // 2. Oversized Content-Length fails fast before draining body (0 billed bytes).
    let cl_too_big: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        let _ = tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\n\r\n");
        let _ = tls.flush();
    });
    let (conn2, cert2) = StreamingTlsConnector::new("speed.example", cl_too_big);
    let client2 = build_transfer_client(conn2, &cert2, resolver_ip(TEST_GLOBAL_V4));
    let billed2 = AtomicU64::new(0);
    let err2 = client2
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=1000".to_owned(),
                direction: TransferDirection::Download,
                bytes: 1000,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed2,
        )
        .unwrap_err();
    assert_eq!(err2, HttpError::Quota("transfer response exceeds limit"));
    assert_eq!(billed2.load(Ordering::Acquire), 0);

    // 3. 200 OK with req.bytes == 0 rejects non-empty body, while 429 allows up to TRANSFER_CHUNK_BYTES.
    let zero_non_empty: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        let _ = tls.write_all(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\noops\r\n0\r\n\r\n",
        );
        let _ = tls.flush();
    });
    let (conn3, cert3) = StreamingTlsConnector::new("speed.example", zero_non_empty);
    let client3 = build_transfer_client(conn3, &cert3, resolver_ip(TEST_GLOBAL_V4));
    let billed3 = AtomicU64::new(0);
    let err3 = client3
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=0".to_owned(),
                direction: TransferDirection::Download,
                bytes: 0,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed3,
        )
        .unwrap_err();
    assert_eq!(err3, HttpError::Quota("transfer response exceeds limit"));
    assert_eq!(billed3.load(Ordering::Acquire), 4);

    let err_429: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        tls.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 12\r\n\r\nrate limited")
            .unwrap();
        let _ = tls.flush();
    });
    let (conn4, cert4) = StreamingTlsConnector::new("speed.example", err_429);
    let client4 = build_transfer_client(conn4, &cert4, resolver_ip(TEST_GLOBAL_V4));
    let billed4 = AtomicU64::new(0);
    let resp4 = client4
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=0".to_owned(),
                direction: TransferDirection::Download,
                bytes: 0,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed4,
        )
        .unwrap();
    assert_eq!(resp4.status, 429);
    assert_eq!(resp4.bytes, 12);
    assert_eq!(billed4.load(Ordering::Acquire), 12);
}

#[test]
fn upload_caps_and_bills_response_drain_and_tracks_partial_bytes_on_reset() {
    // 1. Upload response body is billed in billed_bytes while TransferResponse.bytes reports uploaded bytes.
    let ack_body = vec![b'r'; 1024];
    let ack_len = ack_body.len();
    let up_with_ack: ServerHandler = Arc::new(move |tls| {
        let (_, content_len) = read_http_head(tls);
        let mut buf = vec![0u8; 4096];
        let mut seen = 0;
        while seen < content_len {
            let n = tls.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            seen += n;
        }
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {ack_len}\r\n\r\n");
        tls.write_all(head.as_bytes()).unwrap();
        tls.write_all(&ack_body).unwrap();
        let _ = tls.flush();
    });
    let (conn1, cert1) = StreamingTlsConnector::new("speed.example", up_with_ack);
    let client1 = build_transfer_client(conn1, &cert1, resolver_ip(TEST_GLOBAL_V4));
    let billed1 = AtomicU64::new(0);
    let out1 = client1
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__up".to_owned(),
                direction: TransferDirection::Upload,
                bytes: 10_000,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed1,
        )
        .unwrap();
    assert_eq!(out1.status, 200);
    assert_eq!(out1.bytes, 10_000);
    assert_eq!(billed1.load(Ordering::Acquire), 11_024);

    // 2. Upload response body > TRANSFER_CHUNK_BYTES fails with Quota.
    let huge_ack: ServerHandler = Arc::new(|tls| {
        let (_, content_len) = read_http_head(tls);
        let mut buf = vec![0u8; 4096];
        let mut seen = 0;
        while seen < content_len {
            if let Ok(n) = tls.read(&mut buf)
                && n > 0
            {
                seen += n;
            } else {
                break;
            }
        }
        let over = TRANSFER_CHUNK_BYTES + 1;
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {over}\r\n\r\n");
        let _ = tls.write_all(head.as_bytes());
        let _ = tls.flush();
    });
    let (conn2, cert2) = StreamingTlsConnector::new("speed.example", huge_ack);
    let client2 = build_transfer_client(conn2, &cert2, resolver_ip(TEST_GLOBAL_V4));
    let billed2 = AtomicU64::new(0);
    let err2 = client2
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__up".to_owned(),
                direction: TransferDirection::Upload,
                bytes: 1000,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed2,
        )
        .unwrap_err();
    assert_eq!(err2, HttpError::Quota("transfer response exceeds limit"));
    assert_eq!(billed2.load(Ordering::Acquire), 1000);

    // 3. Download reset mid-body records partial bytes in billed_bytes on error.
    let reset_down: ServerHandler = Arc::new(|tls| {
        let _ = read_http_head(tls);
        tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\n\r\n")
            .unwrap();
        tls.write_all(&vec![b'd'; 1234]).unwrap();
        let _ = tls.flush();
        // Drop without close_notify and without sending the remaining 3766 bytes.
        panic!("abrupt close");
    });
    let (conn3, cert3) = StreamingTlsConnector::new("speed.example", reset_down);
    let client3 = build_transfer_client(conn3, &cert3, resolver_ip(TEST_GLOBAL_V4));
    let billed3 = AtomicU64::new(0);
    let err3 = client3
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__down?bytes=5000".to_owned(),
                direction: TransferDirection::Download,
                bytes: 5000,
                max_ms: 2000,
            },
            &["speed.example".to_owned()],
            &billed3,
        )
        .unwrap_err();
    assert!(matches!(err3, HttpError::Network(_)), "{err3:?}");
    assert_eq!(billed3.load(Ordering::Acquire), 1234);
}

#[test]
fn upload_deadline_edge_cases_timeout_when_zero_sent_and_succeed_when_body_finished() {
    // 1. When deadline expires before any body byte is sent (sent == 0), return timeout error.
    let slow_before_body: ServerHandler = Arc::new(|tls| {
        thread::sleep(Duration::from_millis(80));
        let _ = read_http_head(tls);
    });
    let (conn1, cert1) = StreamingTlsConnector::new("speed.example", slow_before_body);
    let client1 = build_transfer_client(conn1, &cert1, resolver_ip(TEST_GLOBAL_V4));
    let err = client1
        .transfer(
            &TransferRequest {
                url: "https://speed.example/__up".to_owned(),
                direction: TransferDirection::Upload,
                bytes: 1024,
                max_ms: 40,
            },
            &["speed.example".to_owned()],
        )
        .unwrap_err();
    assert_eq!(err, HttpError::Network("timeout"));

    // 2. When full upload body finishes and 200 OK ack drain hits deadline, stopped_at_max_ms stays false.
    let slow_ack_trailer: ServerHandler = Arc::new(|tls| {
        let (_, content_len) = read_http_head(tls);
        let mut buf = vec![0u8; 4096];
        let mut seen = 0;
        while seen < content_len {
            let n = tls.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            seen += n;
        }
        tls.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n")
            .unwrap();
        let _ = tls.flush();
        thread::sleep(Duration::from_millis(80));
        let _ = tls.write_all(b"0\r\n\r\n");
        let _ = tls.flush();
    });
    let (conn2, cert2) = StreamingTlsConnector::new("speed.example", slow_ack_trailer);
    let client2 = build_transfer_client(conn2, &cert2, resolver_ip(TEST_GLOBAL_V4));
    let billed2 = AtomicU64::new(0);
    let out = client2
        .transfer_counted(
            &TransferRequest {
                url: "https://speed.example/__up".to_owned(),
                direction: TransferDirection::Upload,
                bytes: 1024,
                max_ms: 45,
            },
            &["speed.example".to_owned()],
            &billed2,
        )
        .unwrap();
    assert_eq!(out.status, 200);
    assert_eq!(out.bytes, 1024);
    assert!(!out.stopped_at_max_ms);
    assert_eq!(billed2.load(Ordering::Acquire), 1026);
}
