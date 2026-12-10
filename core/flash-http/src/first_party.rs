//! First-party HTTPS client for Flash's own cloud and service calls.
//!
//! Enforces exact host allow-listing, HTTPS-only transport (except loopback HTTP when explicitly
//! enabled for a development origin, checked again after DNS resolution), no redirects, bounded
//! reply bodies, and explicit proxy handling with error classification by variant.

use std::fmt;
use std::io::Read;
#[cfg(feature = "test-hooks")]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};

use http::Uri;
use thiserror::Error;
use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{Connector, NextTimeout, RustlsConnector, TcpConnector};
use ureq::{Agent, Proxy, ProxyProtocol};

use crate::HttpTimeouts;
use crate::connect::HttpConnectConnector;
use crate::proxy::{ProxyChoice, ProxyEndpoint, is_loopback_host};

/// Maximum response header bytes accepted on a first-party call.
const MAX_RESPONSE_HEADER_BYTES: usize = 64 * 1024;
/// Chunk size used for streaming body reads so cancellation and byte caps act promptly.
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[cfg(feature = "test-hooks")]
static AGENTS_CREATED: AtomicUsize = AtomicUsize::new(0);
#[cfg(feature = "test-hooks")]
static AGENTS_LIVE: AtomicUsize = AtomicUsize::new(0);

/// Snapshot of first-party agent lifecycle counters for idle-cost verification.
#[cfg(feature = "test-hooks")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstPartyAgentStats {
    /// Total first-party agents constructed since reset.
    pub created: usize,
    /// First-party agents currently alive in RAM.
    pub live: usize,
}

/// Returns the current first-party agent counters.
#[cfg(feature = "test-hooks")]
#[must_use]
pub fn first_party_agent_stats() -> FirstPartyAgentStats {
    FirstPartyAgentStats {
        created: AGENTS_CREATED.load(Ordering::Acquire),
        live: AGENTS_LIVE.load(Ordering::Acquire),
    }
}

/// Resets the cumulative `created` counter (the `live` count reflects active instances).
#[cfg(feature = "test-hooks")]
pub fn reset_first_party_agent_created() {
    AGENTS_CREATED.store(0, Ordering::Release);
}

#[cfg(feature = "test-hooks")]
#[derive(Debug)]
struct AgentGuard;

#[cfg(feature = "test-hooks")]
impl AgentGuard {
    fn new() -> Self {
        AGENTS_CREATED.fetch_add(1, Ordering::AcqRel);
        AGENTS_LIVE.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

#[cfg(feature = "test-hooks")]
impl Drop for AgentGuard {
    fn drop(&mut self) {
        AGENTS_LIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Configuration for one [`FirstPartyClient`] operation.
#[derive(Debug, Clone)]
pub struct FirstPartyConfig {
    /// Exact lowercased host names (without IPv6 brackets) this client may contact.
    pub hosts: Vec<String>,
    /// Allowed port; `None` restricts requests to port 443.
    pub allowed_port: Option<u16>,
    /// Permits plain `http://` only to loopback addresses (verified again after DNS resolution).
    pub allow_loopback_http: bool,
    /// Effective proxy choice for this operation.
    pub proxy: ProxyChoice,
    /// `User-Agent` header value (`Flash/<build version>`).
    pub user_agent: String,
    /// Connect and total request timeouts.
    pub timeouts: HttpTimeouts,
}

/// Classified failure of a first-party HTTP request.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FirstPartyError {
    /// Transport, DNS, timeout, or non-loopback plain-HTTP failure.
    #[error("offline")]
    Offline,
    /// Proxy refused `CONNECT` (including 407).
    #[error("proxy refused connection")]
    Proxy,
    /// Direct connection failed while the OS reports automatic proxy configuration only.
    #[error("automatic proxy configuration is not supported")]
    ProxyAutoUnsupported,
    /// TLS handshake or certificate verification failure.
    #[error("tls verification failed")]
    Tls,
    /// Policy refusal, unexpected redirect, oversized body, or protocol error.
    #[error("server error: {0}")]
    Server(&'static str),
}

/// Bounded HTTP response from a first-party request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstPartyResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response headers as lowercased `(name, value)` pairs.
    pub headers: Vec<(String, String)>,
    /// Response body bytes (at most the caller's cap).
    pub body: Vec<u8>,
}

impl FirstPartyResponse {
    /// Returns the first header matching `name` (ASCII case-insensitive).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Marker error when a plain `http://` development origin resolves to a non-loopback address.
#[derive(Debug)]
struct NonLoopbackHttpError;

impl fmt::Display for NonLoopbackHttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("plain http resolved to a non-loopback address")
    }
}

impl std::error::Error for NonLoopbackHttpError {}

/// Wraps a [`Resolver`] so plain `http://` targets only ever connect to loopback IPs, even if a
/// hosts-file entry maps `localhost` elsewhere.
#[derive(Debug)]
struct LoopbackCheckResolver<R> {
    inner: R,
    proxy: Option<ProxyEndpoint>,
}

impl<R> LoopbackCheckResolver<R> {
    fn new(inner: R, proxy: Option<ProxyEndpoint>) -> Self {
        Self { inner, proxy }
    }

    fn is_proxy_uri(&self, uri: &Uri) -> bool {
        let Some(proxy) = &self.proxy else {
            return false;
        };
        if uri.scheme_str() != Some("http") {
            return false;
        }
        let host = uri.host().map_or_default(strip_brackets_lowercase);
        let port = uri.port_u16().unwrap_or(80);
        host == proxy.host && port == proxy.port
    }
}

impl<R: Resolver> Resolver for LoopbackCheckResolver<R> {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        if addrs.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        if uri.scheme_str() == Some("http")
            && !self.is_proxy_uri(uri)
            && addrs.iter().any(|addr| !addr.ip().is_loopback())
        {
            return Err(ureq::Error::Other(Box::new(NonLoopbackHttpError)));
        }
        Ok(addrs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebDavMode {
    Off,
    Standard,
    IcloudPartitions,
}

/// First-party HTTP client created per operation and dropped when the operation finishes.
#[derive(Debug)]
pub struct FirstPartyClient {
    agent: Agent,
    hosts: Vec<String>,
    allowed_port: Option<u16>,
    allow_loopback_http: bool,
    webdav: WebDavMode,
    auto_only: bool,
    user_agent: String,
    #[cfg(feature = "test-hooks")]
    _guard: AgentGuard,
}

impl FirstPartyClient {
    /// Builds a production first-party client from `cfg`.
    pub fn new(cfg: FirstPartyConfig) -> Result<Self, FirstPartyError> {
        Self::build(cfg, WebDavMode::Off)
    }

    /// Builds a first-party client configured for `CalDAV` (`PROPFIND` and `REPORT` methods, plus
    /// optional iCloud partition host matching `p<1..4 digits>-caldav.icloud.com`).
    pub fn new_webdav(
        cfg: FirstPartyConfig,
        allow_icloud_partitions: bool,
    ) -> Result<Self, FirstPartyError> {
        let mode = if allow_icloud_partitions {
            WebDavMode::IcloudPartitions
        } else {
            WebDavMode::Standard
        };
        Self::build(cfg, mode)
    }

    fn build(cfg: FirstPartyConfig, webdav: WebDavMode) -> Result<Self, FirstPartyError> {
        let (ureq_proxy, proxy_ep, auto_only) = build_first_party_proxy(&cfg.proxy)?;
        let mut builder =
            first_party_config_builder(cfg.timeouts, cfg.allow_loopback_http, ureq_proxy);
        if webdav != WebDavMode::Off {
            builder = builder.allow_non_standard_methods(true);
        }
        let config = builder.build();
        let connector = ()
            .chain(HttpConnectConnector::new(
                TcpConnector::default(),
                proxy_ep.clone(),
                false,
            ))
            .chain(RustlsConnector::default());
        let resolver = LoopbackCheckResolver::new(DefaultResolver::default(), proxy_ep);
        let agent = Agent::with_parts(config, connector, resolver);
        Ok(Self {
            agent,
            hosts: cfg
                .hosts
                .into_iter()
                .map(|h| strip_brackets_lowercase(&h))
                .collect(),
            allowed_port: cfg.allowed_port,
            allow_loopback_http: cfg.allow_loopback_http,
            webdav,
            auto_only,
            user_agent: cfg.user_agent,
            #[cfg(feature = "test-hooks")]
            _guard: AgentGuard::new(),
        })
    }

    /// Builds a first-party client with custom TLS config, connector, and resolver for tests.
    #[cfg(feature = "test-hooks")]
    pub fn from_parts<C, R>(
        cfg: FirstPartyConfig,
        tls: ureq::tls::TlsConfig,
        connector: C,
        resolver: R,
    ) -> Result<Self, FirstPartyError>
    where
        C: Connector<()> + 'static,
        R: Resolver,
    {
        let (ureq_proxy, proxy_ep, auto_only) = build_first_party_proxy(&cfg.proxy)?;
        let config = first_party_config_builder(cfg.timeouts, cfg.allow_loopback_http, ureq_proxy)
            .tls_config(tls)
            .build();
        let wrapped = LoopbackCheckResolver::new(resolver, proxy_ep);
        let agent = Agent::with_parts(config, connector, wrapped);
        Ok(Self {
            agent,
            hosts: cfg
                .hosts
                .into_iter()
                .map(|h| strip_brackets_lowercase(&h))
                .collect(),
            allowed_port: cfg.allowed_port,
            allow_loopback_http: cfg.allow_loopback_http,
            webdav: WebDavMode::Off,
            auto_only,
            user_agent: cfg.user_agent,
            _guard: AgentGuard::new(),
        })
    }

    /// Sends a `WebDAV` `PROPFIND` or `REPORT` request with a strict reply byte cap.
    ///
    /// Requires a client constructed via [`Self::new_webdav`]. Any method outside the `PROPFIND` /
    /// `REPORT` allow list is refused before touching the network.
    pub fn send_webdav(
        &self,
        method: &str,
        url: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        if self.webdav == WebDavMode::Off || !matches!(method, "PROPFIND" | "REPORT") {
            return Err(FirstPartyError::Server("unsupported method"));
        }
        self.validate_url(url)?;
        let mut builder = http::Request::builder()
            .method(method)
            .uri(url)
            .header("User-Agent", &self.user_agent);
        for &(name, value) in extra_headers {
            builder = builder.header(name, value);
        }
        let req = builder
            .body(body)
            .map_err(|_| FirstPartyError::Server("invalid request"))?;
        let resp = self.agent.run(req).map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    /// Sends a `GET` request with optional Bearer authorization and a strict reply byte cap.
    pub fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        let auth = bearer.map(|token| format!("Bearer {token}"));
        let extra = auth.as_deref().map(|v| ("Authorization", v));
        let headers = extra.as_slice();
        self.get_with_headers(url, "application/json", headers, max_body_bytes)
    }

    /// Sends a `GET` request with an explicit `Accept` header, optional extra headers, and a strict
    /// reply byte cap.
    pub fn get_with_headers(
        &self,
        url: &str,
        accept: &str,
        extra_headers: &[(&str, &str)],
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.validate_url(url)?;
        let mut req = self
            .agent
            .get(url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", accept);
        for &(name, value) in extra_headers {
            req = req.header(name, value);
        }
        let resp = req.call().map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    /// Sends a `POST` request with `application/x-www-form-urlencoded` body and a strict reply cap.
    pub fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.validate_url(url)?;
        let mut req = self
            .agent
            .post(url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", "application/json");
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let resp = req
            .send_form(fields.iter().copied())
            .map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    /// Sends a conditional `GET` request (used for store index checks) with optional `If-None-Match`
    /// and a strict reply byte cap. `304 Not Modified` is returned with an empty body.
    pub fn get_conditional(
        &self,
        url: &str,
        if_none_match: Option<&str>,
        max_body_bytes: usize,
        cancel: Option<&AtomicBool>,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.validate_url(url)?;
        let mut req = self.agent.get(url).header("User-Agent", &self.user_agent);
        if let Some(etag) = if_none_match {
            req = req.header("If-None-Match", etag);
        }
        let resp = req.call().map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, true, cancel)
    }

    /// Sends a `POST` request with raw bytes, an explicit `Content-Type`, optional Bearer token,
    /// and a strict reply byte cap.
    pub fn post_bytes(
        &self,
        url: &str,
        content_type: &str,
        body: &[u8],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.validate_url(url)?;
        let mut req = self
            .agent
            .post(url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", "application/json")
            .header("Content-Type", content_type);
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let resp = req.send(body).map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    /// Sends a `POST` request with an `application/json` body and a strict reply byte cap.
    pub fn post_json(
        &self,
        url: &str,
        body: &[u8],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.validate_url(url)?;
        let mut req = self
            .agent
            .post(url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json");
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let resp = req.send(body).map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    /// Sends a `DELETE` request with optional Bearer authorization and a strict reply byte cap.
    pub fn delete(
        &self,
        url: &str,
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.validate_url(url)?;
        let mut req = self
            .agent
            .delete(url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", "application/json");
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let resp = req.call().map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    /// Sends a standard write request (`POST`, `PATCH`, `PUT`, or `DELETE`) with explicit headers,
    /// optional request body bytes, and a strict reply byte cap.
    pub fn send_with_headers(
        &self,
        method: &str,
        url: &str,
        extra_headers: &[(&str, &str)],
        body: Option<&[u8]>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        if !matches!(method, "POST" | "PATCH" | "PUT" | "DELETE") {
            return Err(FirstPartyError::Server("unsupported method"));
        }
        self.validate_url(url)?;
        let mut builder = http::Request::builder()
            .method(method)
            .uri(url)
            .header("User-Agent", &self.user_agent);
        for &(name, value) in extra_headers {
            builder = builder.header(name, value);
        }
        let payload = body.unwrap_or(&[]);
        let req = builder
            .body(payload)
            .map_err(|_| FirstPartyError::Server("invalid request"))?;
        let resp = self.agent.run(req).map_err(|e| self.classify_error(&e))?;
        finish_response(resp, max_body_bytes, false, None)
    }

    fn validate_url(&self, url: &str) -> Result<(), FirstPartyError> {
        let uri: Uri = url
            .parse()
            .map_err(|_| FirstPartyError::Server("invalid url"))?;
        let scheme = uri
            .scheme_str()
            .ok_or(FirstPartyError::Server("missing url scheme"))?;
        let raw_host = uri
            .host()
            .ok_or(FirstPartyError::Server("missing url host"))?;
        let host = strip_brackets_lowercase(raw_host);
        let host_allowed = self.hosts.iter().any(|allowed| allowed == &host)
            || (self.webdav == WebDavMode::IcloudPartitions && is_icloud_caldav_partition(&host));
        if !host_allowed {
            return Err(FirstPartyError::Server("host not allowed"));
        }
        match scheme {
            "https" => {
                let port = uri.port_u16().unwrap_or(443);
                let expected = self.allowed_port.unwrap_or(443);
                if port != expected {
                    return Err(FirstPartyError::Server("port not allowed"));
                }
            }
            "http" => {
                if !self.allow_loopback_http || !is_loopback_host(&host) {
                    return Err(FirstPartyError::Server("https required"));
                }
                let port = uri.port_u16().unwrap_or(80);
                if let Some(expected) = self.allowed_port
                    && port != expected
                {
                    return Err(FirstPartyError::Server("port not allowed"));
                }
            }
            _ => return Err(FirstPartyError::Server("unsupported url scheme")),
        }
        Ok(())
    }

    fn classify_error(&self, err: &ureq::Error) -> FirstPartyError {
        match err {
            ureq::Error::ConnectProxyFailed(_) => FirstPartyError::Proxy,
            ureq::Error::Tls(_)
            | ureq::Error::Rustls(_)
            | ureq::Error::Pem(_)
            | ureq::Error::TlsRequired => FirstPartyError::Tls,
            ureq::Error::Other(inner) if inner.is::<NonLoopbackHttpError>() => {
                FirstPartyError::Offline
            }
            ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Io(_)
            | ureq::Error::BodyStalled => {
                if self.auto_only {
                    FirstPartyError::ProxyAutoUnsupported
                } else {
                    FirstPartyError::Offline
                }
            }
            ureq::Error::LargeResponseHeader(_, _) => {
                FirstPartyError::Server("response headers too large")
            }
            _ => FirstPartyError::Server("request failed"),
        }
    }
}

fn build_first_party_proxy(
    choice: &ProxyChoice,
) -> Result<(Option<Proxy>, Option<ProxyEndpoint>, bool), FirstPartyError> {
    match choice {
        ProxyChoice::Direct { auto_only } => Ok((None, None, *auto_only)),
        ProxyChoice::Proxy(ep) => {
            let host = if ep.host.contains(':') {
                format!("[{}]", ep.host)
            } else {
                ep.host.clone()
            };
            let proxy = Proxy::builder(ProxyProtocol::Http)
                .host(&host)
                .port(ep.port)
                .resolve_target(false)
                .build()
                .map_err(|_| FirstPartyError::Server("invalid proxy configuration"))?;
            Ok((Some(proxy), Some(ep.clone()), false))
        }
    }
}

fn first_party_config_builder(
    timeouts: HttpTimeouts,
    allow_loopback_http: bool,
    proxy: Option<Proxy>,
) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Config::builder()
        .https_only(!allow_loopback_http)
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(proxy)
        .timeout_connect(Some(timeouts.connect))
        .timeout_global(Some(timeouts.total))
        .max_response_header_size(MAX_RESPONSE_HEADER_BYTES)
}

fn finish_response(
    mut resp: http::Response<ureq::Body>,
    max_body_bytes: usize,
    allow_not_modified: bool,
    cancel: Option<&AtomicBool>,
) -> Result<FirstPartyResponse, FirstPartyError> {
    let status = resp.status().as_u16();
    if (300..400).contains(&status) && !(allow_not_modified && status == 304) {
        return Err(FirstPartyError::Server("unexpected redirect"));
    }
    let headers = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|val| (k.as_str().to_ascii_lowercase(), val.to_owned()))
        })
        .collect();
    if status == 304 {
        return Ok(FirstPartyResponse {
            status,
            headers,
            body: Vec::new(),
        });
    }
    let mut reader = resp
        .body_mut()
        .with_config()
        .limit((max_body_bytes.saturating_add(1)) as u64)
        .reader();
    let mut body = Vec::new();
    let mut chunk = vec![0u8; STREAM_CHUNK_BYTES].into_boxed_slice();
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Err(FirstPartyError::Offline);
        }
        let n = reader.read(&mut chunk).map_err(|err| {
            let exceeded = err
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<ureq::Error>())
                .is_some_and(|e| matches!(e, ureq::Error::BodyExceedsLimit(_)));
            if exceeded {
                FirstPartyError::Server("response body exceeds limit")
            } else {
                FirstPartyError::Offline
            }
        })?;
        if n == 0 {
            break;
        }
        if body.len().saturating_add(n) > max_body_bytes {
            return Err(FirstPartyError::Server("response body exceeds limit"));
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(FirstPartyResponse {
        status,
        headers,
        body,
    })
}

fn strip_brackets_lowercase(host: &str) -> String {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
        .to_ascii_lowercase()
}

/// Returns true only for lowercased iCloud `CalDAV` partition hosts of the exact form
/// `p<1..=4 ASCII digits>-caldav.icloud.com`.
#[must_use]
pub fn is_icloud_caldav_partition(host: &str) -> bool {
    let Some(rest) = host.strip_prefix('p') else {
        return false;
    };
    let Some(digits) = rest.strip_suffix("-caldav.icloud.com") else {
        return false;
    };
    (1..=4).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod webdav_tests {
    use super::is_icloud_caldav_partition;

    #[test]
    fn icloud_caldav_partition_pattern_is_strict() {
        let host = |n: &str| format!("p{n}-caldav.icloud.com");
        assert!(is_icloud_caldav_partition(&host("1")));
        assert!(is_icloud_caldav_partition(&host("42")));
        assert!(is_icloud_caldav_partition(&host("1234")));
        assert!(!is_icloud_caldav_partition("caldav.icloud.com"));
        assert!(!is_icloud_caldav_partition("p-caldav.icloud.com"));
        assert!(!is_icloud_caldav_partition(&host("12345")));
        assert!(!is_icloud_caldav_partition(&format!(
            "{}.evil.test",
            host("42")
        )));
        assert!(!is_icloud_caldav_partition(&host("4a")));
    }
}
