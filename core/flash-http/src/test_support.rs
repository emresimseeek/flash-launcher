//! Test-only fake resolver, recording in-memory connector, and self-signed TLS test server.
//!
//! Uses in-memory full-duplex pipes with read timeouts so the real `RustlsConnector` TLS handshake
//! and `ureq` HTTP/1.1 stack run without binding or dialing any OS TCP sockets.
//! Banned from shipped builds by `release-deps-check`.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use http::Uri;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use ureq::config::Config;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, RustlsConnector, Transport,
};

use crate::client::{base_config_builder, build_box_proxy};
use crate::connect::HttpConnectConnector;
use crate::{
    FirstPartyClient, FirstPartyConfig, FirstPartyError, HttpClient, HttpTimeouts, ProxyChoice,
};

/// Globally-reachable IPv4 test address intercepted by [`TestConnector`] and routed to the test
/// server.
pub const TEST_GLOBAL_V4: IpAddr = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));
/// Globally-reachable IPv6 test address intercepted by [`TestConnector`] and routed to the test
/// server.
pub const TEST_GLOBAL_V6: IpAddr = IpAddr::V6(Ipv6Addr::new(
    0x2606, 0x2800, 0x0220, 0x0001, 0x0248, 0x1893, 0x25c8, 0x1946,
));

#[derive(Default)]
struct PipeHalf {
    buf: VecDeque<u8>,
    closed: bool,
}

#[derive(Default)]
struct PipeChannel {
    state: Mutex<PipeHalf>,
    ready: Condvar,
}

impl PipeChannel {
    fn write_bytes(&self, data: &[u8]) -> io::Result<usize> {
        let Ok(mut g) = self.state.lock() else {
            return Err(io::Error::other("pipe poisoned"));
        };
        if g.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "peer closed"));
        }
        g.buf.extend(data);
        self.ready.notify_all();
        Ok(data.len())
    }

    fn read_bytes(&self, out: &mut [u8], timeout: Option<Duration>) -> io::Result<usize> {
        let Ok(mut g) = self.state.lock() else {
            return Err(io::Error::other("pipe poisoned"));
        };
        let deadline = timeout.map(|d| Instant::now() + d);
        while g.buf.is_empty() && !g.closed {
            if let Some(dl) = deadline {
                let now = Instant::now();
                if now >= dl {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe read timeout"));
                }
                let Ok((ng, _)) = self.ready.wait_timeout(g, dl - now) else {
                    return Err(io::Error::other("pipe poisoned"));
                };
                g = ng;
            } else {
                let Ok(ng) = self.ready.wait(g) else {
                    return Err(io::Error::other("pipe poisoned"));
                };
                g = ng;
            }
        }
        let n = out.len().min(g.buf.len());
        for slot in &mut out[..n] {
            if let Some(b) = g.buf.pop_front() {
                *slot = b;
            }
        }
        Ok(n)
    }

    fn close(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.closed = true;
            self.ready.notify_all();
        }
    }
}

/// Full-duplex in-memory stream with optional read timeout.
struct DuplexStream {
    rx: Arc<PipeChannel>,
    tx: Arc<PipeChannel>,
    read_timeout: Option<Duration>,
}

impl DuplexStream {
    fn pair() -> (Self, Self) {
        let a_to_b = Arc::new(PipeChannel::default());
        let b_to_a = Arc::new(PipeChannel::default());
        (
            DuplexStream {
                rx: Arc::clone(&b_to_a),
                tx: Arc::clone(&a_to_b),
                read_timeout: None,
            },
            DuplexStream {
                rx: a_to_b,
                tx: b_to_a,
                read_timeout: None,
            },
        )
    }
}

impl Drop for DuplexStream {
    fn drop(&mut self) {
        self.tx.close();
    }
}

impl Read for DuplexStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.rx.read_bytes(buf, self.read_timeout)
    }
}

impl Write for DuplexStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tx.write_bytes(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Programmed resolver that yields scripted `Vec<SocketAddr>` answers in order or by host.
#[derive(Debug, Clone)]
pub struct FakeResolver {
    answers: Arc<Mutex<VecDeque<Vec<SocketAddr>>>>,
    by_host: Vec<(String, Vec<SocketAddr>)>,
    fallback: Vec<SocketAddr>,
}

impl FakeResolver {
    /// Always answers with `addrs`.
    #[must_use]
    pub fn fixed(addrs: Vec<SocketAddr>) -> Self {
        FakeResolver {
            answers: Arc::new(Mutex::new(VecDeque::new())),
            by_host: Vec::new(),
            fallback: addrs,
        }
    }

    /// Answers with each element of `sequence` in order, then `fallback`.
    #[must_use]
    pub fn sequence(sequence: Vec<Vec<SocketAddr>>, fallback: Vec<SocketAddr>) -> Self {
        FakeResolver {
            answers: Arc::new(Mutex::new(sequence.into())),
            by_host: Vec::new(),
            fallback,
        }
    }

    /// Answers according to the requested URI's host (lowercased), falling back to `fallback`.
    #[must_use]
    pub fn by_host(entries: Vec<(&str, Vec<SocketAddr>)>, fallback: Vec<SocketAddr>) -> Self {
        FakeResolver {
            answers: Arc::new(Mutex::new(VecDeque::new())),
            by_host: entries
                .into_iter()
                .map(|(h, addrs)| (h.to_ascii_lowercase(), addrs))
                .collect(),
            fallback,
        }
    }
}

impl Resolver for FakeResolver {
    fn resolve(
        &self,
        uri: &Uri,
        _config: &Config,
        _timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let host = uri.host().unwrap_or_default().to_ascii_lowercase();
        let next = self
            .answers
            .lock()
            .ok()
            .and_then(|mut q| q.pop_front())
            .or_else(|| {
                self.by_host
                    .iter()
                    .find(|(h, _)| h == &host)
                    .map(|(_, addrs)| addrs.clone())
            })
            .unwrap_or_else(|| self.fallback.clone());
        let mut out = self.empty();
        for addr in next {
            if out.len() < 16 {
                out.push(addr);
            }
        }
        if out.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(out)
    }
}

/// Transport wrapping an in-memory [`DuplexStream`] for [`TestConnector`].
pub struct InMemoryTransport {
    stream: DuplexStream,
    buffers: LazyBuffers,
}

impl std::fmt::Debug for InMemoryTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InMemoryTransport")
    }
}

impl Transport for InMemoryTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, _timeout: NextTimeout) -> Result<(), ureq::Error> {
        let output = &self.buffers.output()[..amount];
        self.stream.write_all(output).map_err(ureq::Error::Io)?;
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        self.stream.read_timeout = (!timeout.after.is_not_happening()).then_some(*timeout.after);
        let input = self.buffers.input_append_buf();
        match self.stream.read(input) {
            Ok(n) => {
                self.buffers.input_appended(n);
                Ok(n > 0)
            }
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                Err(ureq::Error::Timeout(timeout.reason))
            }
            Err(e) => Err(ureq::Error::Io(e)),
        }
    }

    fn is_open(&mut self) -> bool {
        self.stream.rx.state.lock().is_ok_and(|g| !g.closed)
    }
}

/// One parsed HTTP/1.1 request received by [`LoopbackTlsServer`].
#[derive(Debug, Clone)]
pub struct ReceivedRequest {
    /// Request method (`GET`, `POST`, ...).
    pub method: String,
    /// Request target path + query.
    pub target: String,
    /// Lowercased header name -> value pairs.
    pub headers: Vec<(String, String)>,
    /// Request body bytes.
    pub body: Vec<u8>,
}

/// One HTTP/1.1 response returned by a test handler.
#[derive(Debug, Clone)]
pub struct CannedResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response headers.
    pub headers: Vec<(String, String)>,
    /// Response body bytes.
    pub body: Vec<u8>,
    /// Optional delay before writing response (for timeout tests).
    pub delay: Duration,
}

impl CannedResponse {
    /// 200 OK with plain body.
    #[must_use]
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        CannedResponse {
            status: 200,
            headers: vec![(
                "Content-Type".to_owned(),
                "application/octet-stream".to_owned(),
            )],
            body: body.into(),
            delay: Duration::ZERO,
        }
    }
}

/// A self-signed Ed25519 X.509 v3 certificate and PKCS#8 private key.
pub struct SelfSignedCert {
    /// DER-encoded X.509 v3 certificate.
    pub cert_der: Vec<u8>,
    /// DER-encoded PKCS#8 private key.
    pub key_pkcs8: Vec<u8>,
}

/// Generates a self-signed Ed25519 X.509 v3 certificate for `dns_names` valid from `not_before` to
/// `not_after` (`UTCTime` `YYMMDDHHMMSSZ` strings).
#[must_use]
pub fn generate_self_signed_cert(
    dns_names: &[&str],
    not_before: &str,
    not_after: &str,
) -> SelfSignedCert {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .ok()
        .map_or_else(Vec::new, |b| b.as_ref().to_vec());
    let key_pair = Ed25519KeyPair::from_pkcs8(&pkcs8).ok();
    let pub_key = key_pair
        .as_ref()
        .map_or_else(Vec::new, |k| k.public_key().as_ref().to_vec());

    // Ed25519 OID: 1.3.101.112
    let alg_id = der_seq(&[der_oid(&[0x2b, 0x65, 0x70])]);
    let version = der_explicit(0, &der_int(&[0x02])); // v3
    let serial = der_int(&[0x01]);
    let cn = der_seq(&[der_set(&[der_seq(&[
        der_oid(&[0x55, 0x04, 0x03]),
        der_utf8("Flash Test"),
    ])])]);
    let validity = der_seq(&[der_utc_time(not_before), der_utc_time(not_after)]);
    let spki = der_seq(&[alg_id.clone(), der_bit_string(&pub_key)]);

    let mut san_entries = Vec::new();
    for name in dns_names {
        san_entries.push(der_tag(0x82, name.as_bytes()));
    }
    let san_ext = der_seq(&[
        der_oid(&[0x55, 0x1d, 0x11]),
        der_octet_string(&der_seq(&san_entries)),
    ]);
    let extensions = der_explicit(3, &der_seq(&[san_ext]));

    let tbs = der_seq(&[
        version,
        serial,
        alg_id.clone(),
        cn.clone(),
        validity,
        cn,
        spki,
        extensions,
    ]);
    let sig_bytes = key_pair
        .as_ref()
        .map_or_else(Vec::new, |k| k.sign(&tbs).as_ref().to_vec());
    let cert_der = der_seq(&[tbs, alg_id, der_bit_string(&sig_bytes)]);
    SelfSignedCert {
        cert_der,
        key_pkcs8: pkcs8,
    }
}

fn der_tag(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 5);
    out.push(tag);
    if body.len() < 128 {
        out.push(u8::try_from(body.len()).unwrap_or(0));
    } else if body.len() < 256 {
        out.push(0x81);
        out.push(u8::try_from(body.len()).unwrap_or(0));
    } else {
        out.push(0x82);
        out.push(u8::try_from((body.len() >> 8) & 0xFF).unwrap_or(0));
        out.push(u8::try_from(body.len() & 0xFF).unwrap_or(0));
    }
    out.extend_from_slice(body);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tag(0x30, &body)
}

fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tag(0x31, &body)
}

fn der_explicit(tag_num: u8, inner: &[u8]) -> Vec<u8> {
    der_tag(0xA0 | tag_num, inner)
}

fn der_int(bytes: &[u8]) -> Vec<u8> {
    der_tag(0x02, bytes)
}

fn der_oid(bytes: &[u8]) -> Vec<u8> {
    der_tag(0x06, bytes)
}

fn der_utf8(s: &str) -> Vec<u8> {
    der_tag(0x0C, s.as_bytes())
}

fn der_utc_time(s: &str) -> Vec<u8> {
    der_tag(0x17, s.as_bytes())
}

fn der_octet_string(bytes: &[u8]) -> Vec<u8> {
    der_tag(0x04, bytes)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(0x00);
    body.extend_from_slice(bytes);
    der_tag(0x03, &body)
}

type ServerHandler = Arc<dyn Fn(ReceivedRequest) -> CannedResponse + Send + Sync>;

/// In-memory TLS HTTP/1.1 test server.
#[derive(Clone)]
pub struct LoopbackTlsServer {
    server_cfg: Arc<rustls::ServerConfig>,
    handler: ServerHandler,
}

impl LoopbackTlsServer {
    /// Creates an in-memory TLS server using `cert` and `handler`.
    pub fn start<F>(cert: &SelfSignedCert, handler: F) -> io::Result<Self>
    where
        F: Fn(ReceivedRequest) -> CannedResponse + Send + Sync + 'static,
    {
        #[expect(
            deprecated,
            reason = "loopback test server matches ureq's ring crypto provider"
        )]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cert_der = CertificateDer::from(cert.cert_der.clone());
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pkcs8.clone()));
        let server_cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| io::Error::other("tls protocol versions"))?
            .with_no_client_auth()
            .with_single_cert(vec![cert_der], key_der)
            .map_err(|_| io::Error::other("invalid test cert"))?;
        Ok(LoopbackTlsServer {
            server_cfg: Arc::new(server_cfg),
            handler: Arc::new(handler),
        })
    }

    fn spawn_connection(&self) -> DuplexStream {
        let (client_end, server_end) = DuplexStream::pair();
        let cfg = Arc::clone(&self.server_cfg);
        let handler = Arc::clone(&self.handler);
        thread::spawn(move || serve_conn(server_end, cfg, &*handler));
        client_end
    }
}

/// In-memory HTTP CONNECT proxy for tests: records each `CONNECT` target and, on 200, forwards
/// bytes bidirectionally to [`LoopbackTlsServer`].
#[derive(Clone)]
pub struct TestConnectProxy {
    server: LoopbackTlsServer,
    status: u16,
    connect_lines: Arc<Mutex<Vec<String>>>,
}

impl TestConnectProxy {
    /// Creates a proxy returning `status` (200 tunnels to `server`; any other status rejects).
    #[must_use]
    pub fn new(server: LoopbackTlsServer, status: u16) -> (Self, Arc<Mutex<Vec<String>>>) {
        let connect_lines = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                server,
                status,
                connect_lines: Arc::clone(&connect_lines),
            },
            connect_lines,
        )
    }

    fn spawn_connection(&self) -> DuplexStream {
        let (client_end, proxy_end) = DuplexStream::pair();
        let server = self.server.clone();
        let status = self.status;
        let log = Arc::clone(&self.connect_lines);
        thread::spawn(move || serve_connect_proxy(proxy_end, &server, status, &log));
        client_end
    }
}

fn serve_connect_proxy(
    mut client: DuplexStream,
    server: &LoopbackTlsServer,
    status: u16,
    log: &Mutex<Vec<String>>,
) {
    client.read_timeout = Some(Duration::from_secs(5));
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    while header.len() < 4096 {
        match client.read(&mut byte) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                header.push(byte[0]);
                if header.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    let text = String::from_utf8_lossy(&header);
    if let Some(first_line) = text.lines().next()
        && let Ok(mut guard) = log.lock()
    {
        guard.push(first_line.to_owned());
    }
    if status != 200 {
        let reply = format!(
            "HTTP/1.1 {status} Proxy Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = client.write_all(reply.as_bytes());
        let _ = client.flush();
        return;
    }
    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
    {
        return;
    }
    let _ = client.flush();
    let mut upstream = server.spawn_connection();
    upstream.read_timeout = Some(Duration::from_secs(5));
    let client_rx = DuplexStream {
        rx: Arc::clone(&client.rx),
        tx: Arc::clone(&client.tx),
        read_timeout: client.read_timeout,
    };
    let upstream_tx = DuplexStream {
        rx: Arc::clone(&upstream.rx),
        tx: Arc::clone(&upstream.tx),
        read_timeout: upstream.read_timeout,
    };
    let c2s = thread::spawn(move || pump(client_rx, upstream_tx));
    pump(upstream, client);
    let _ = c2s.join();
}

fn pump(mut reader: DuplexStream, mut writer: DuplexStream) {
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if writer.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    writer.tx.close();
}

/// Records every dialed `SocketAddr` and connects only `TEST_GLOBAL_V4:443` / `TEST_GLOBAL_V6:443`
/// to `server` (plus an optional `TestConnectProxy` address), failing on any other address so
/// tests never touch the network.
#[derive(Clone)]
pub struct TestConnector {
    server: LoopbackTlsServer,
    proxy: Option<(SocketAddr, TestConnectProxy)>,
    dialed: Arc<Mutex<Vec<SocketAddr>>>,
}

impl std::fmt::Debug for TestConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TestConnector")
    }
}

impl TestConnector {
    /// Creates a connector forwarding `TEST_GLOBAL_V4:443` and `TEST_GLOBAL_V6:443` to `server`.
    #[must_use]
    pub fn new(server: LoopbackTlsServer) -> (Self, Arc<Mutex<Vec<SocketAddr>>>) {
        let dialed = Arc::new(Mutex::new(Vec::new()));
        (
            TestConnector {
                server,
                proxy: None,
                dialed: Arc::clone(&dialed),
            },
            dialed,
        )
    }

    /// Creates a connector that also routes `proxy_addr` to `proxy`.
    #[must_use]
    pub fn with_proxy(
        server: LoopbackTlsServer,
        proxy_addr: SocketAddr,
        proxy: TestConnectProxy,
    ) -> (Self, Arc<Mutex<Vec<SocketAddr>>>) {
        let dialed = Arc::new(Mutex::new(Vec::new()));
        (
            TestConnector {
                server,
                proxy: Some((proxy_addr, proxy)),
                dialed: Arc::clone(&dialed),
            },
            dialed,
        )
    }
}

impl Connector<()> for TestConnector {
    type Out = InMemoryTransport;

    fn connect(
        &self,
        details: &ConnectionDetails,
        _chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let mut allowed_server = false;
        let mut hit_proxy = false;
        if let Ok(mut log) = self.dialed.lock() {
            for &addr in &details.addrs {
                log.push(addr);
                if self.proxy.as_ref().is_some_and(|(pa, _)| *pa == addr) {
                    hit_proxy = true;
                } else if (addr.ip() == TEST_GLOBAL_V4 || addr.ip() == TEST_GLOBAL_V6)
                    && addr.port() == 443
                {
                    allowed_server = true;
                }
            }
        }
        let stream = if hit_proxy {
            let Some((_, proxy)) = &self.proxy else {
                return Err(ureq::Error::ConnectionFailed);
            };
            proxy.spawn_connection()
        } else if allowed_server {
            self.server.spawn_connection()
        } else {
            return Err(ureq::Error::ConnectionFailed);
        };
        let buffers = LazyBuffers::new(
            details.config.input_buffer_size(),
            details.config.output_buffer_size(),
        );
        Ok(Some(InMemoryTransport { stream, buffers }))
    }
}

fn serve_conn(
    mut stream: DuplexStream,
    cfg: Arc<rustls::ServerConfig>,
    handler: &(dyn Fn(ReceivedRequest) -> CannedResponse + Send + Sync),
) {
    stream.read_timeout = Some(Duration::from_secs(5));
    let Ok(conn) = rustls::ServerConnection::new(cfg) else {
        return;
    };
    let mut tls = rustls::StreamOwned::new(conn, stream);
    let mut reader = BufReader::new(&mut tls);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].to_owned();
    let target = parts[1].to_owned();
    let mut headers = Vec::new();
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if key == "content-length" {
                content_len = val.parse().unwrap_or(0);
            }
            headers.push((key, val));
        }
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }
    let resp = handler(ReceivedRequest {
        method,
        target,
        headers,
        body,
    });
    if !resp.delay.is_zero() {
        thread::sleep(resp.delay);
    }
    let mut head = format!(
        "HTTP/1.1 {} Test\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        resp.body.len()
    );
    for (k, v) in &resp.headers {
        let _ = write!(head, "{k}: {v}\r\n");
    }
    head.push_str("\r\n");
    let _ = tls.write_all(head.as_bytes());
    let _ = tls.write_all(&resp.body);
    let _ = tls.flush();
}

/// Builds an [`HttpClient`] trusting `root_cert_der`, resolving through `resolver`, and dialing
/// through [`TestConnector`] to `server`.
#[must_use]
pub fn test_client(
    server: LoopbackTlsServer,
    root_cert_der: &[u8],
    resolver: FakeResolver,
    timeouts: HttpTimeouts,
) -> (HttpClient, Arc<Mutex<Vec<SocketAddr>>>) {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&[Certificate::from_der(
            root_cert_der,
        )
        .to_owned()]))
        .build();
    let config = base_config_builder(timeouts).tls_config(tls).build();
    let (tcp, dialed) = TestConnector::new(server);
    let connector = ().chain(tcp).chain(RustlsConnector::default());
    let client = HttpClient::from_parts("0.1.0-test", config, connector, resolver);
    (client, dialed)
}

/// Builds a box-plugin [`HttpClient`] wired through [`HttpConnectConnector`] and `proxy_choice`.
#[must_use]
pub fn test_client_with_proxy(
    tcp: TestConnector,
    root_cert_der: &[u8],
    resolver: FakeResolver,
    timeouts: HttpTimeouts,
    proxy_choice: ProxyChoice,
) -> HttpClient {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&[Certificate::from_der(
            root_cert_der,
        )
        .to_owned()]))
        .build();
    let (ureq_proxy, proxy_ep) = build_box_proxy(&proxy_choice);
    let config = base_config_builder(timeouts)
        .proxy(ureq_proxy)
        .tls_config(tls)
        .build();
    let connector =
        ().chain(HttpConnectConnector::new(tcp, proxy_ep, true))
            .chain(RustlsConnector::default());
    HttpClient::from_parts_with_proxy("0.1.0-test", config, connector, resolver, proxy_choice)
}

/// Builds a [`FirstPartyClient`] trusting `root_cert_der` and dialing through `tcp` + `resolver`.
pub fn test_first_party_client(
    cfg: FirstPartyConfig,
    root_cert_der: &[u8],
    tcp: TestConnector,
    resolver: FakeResolver,
) -> Result<FirstPartyClient, FirstPartyError> {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&[Certificate::from_der(
            root_cert_der,
        )
        .to_owned()]))
        .build();
    let proxy_ep = match &cfg.proxy {
        ProxyChoice::Proxy(ep) => Some(ep.clone()),
        ProxyChoice::Direct { .. } => None,
    };
    let connector =
        ().chain(HttpConnectConnector::new(tcp, proxy_ep, false))
            .chain(RustlsConnector::default());
    FirstPartyClient::from_parts(cfg, tls, connector, resolver)
}
