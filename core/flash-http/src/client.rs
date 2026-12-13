//! `HttpClient`: one `ureq::Agent` per plugin process, with global-address-only resolution,
//! explicit `proxy(None)`, own redirect loop, and bounded body reads.

use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flash_plugin_protocol::limits::{
    CAP_REPLY_BODY_BYTES, CAP_REQUEST_BODY_BYTES, NET_CONNECT_MS, NET_REDIRECTS, NET_TOTAL_MS,
    NET_UPLOAD_BYTES, NET_UPLOAD_TOTAL_MS,
};
use http::{Method, Uri};
use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{Connector, NextTimeout, RustlsConnector, TcpConnector};
use ureq::{Agent, Proxy, ProxyProtocol, RequestExt, SendBody};

use crate::HttpError;
use crate::addr::is_globally_reachable;
use crate::connect::HttpConnectConnector;
use crate::policy::{validate_headers, validate_method, validate_url};
use crate::proxy::{ProxyChoice, ProxyEndpoint};

/// Timeouts applied to an [`HttpClient`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpTimeouts {
    /// TCP connect timeout.
    pub connect: Duration,
    /// End-to-end request timeout.
    pub total: Duration,
}

impl Default for HttpTimeouts {
    fn default() -> HttpTimeouts {
        HttpTimeouts {
            connect: Duration::from_millis(NET_CONNECT_MS),
            total: Duration::from_millis(NET_TOTAL_MS),
        }
    }
}

/// Maximum request body size for streaming endpoints (accommodates multimodal vision payloads).
pub const MAX_STREAM_REQUEST_BYTES: usize = 8 * 1024 * 1024;

/// Maximum error body bytes retained on a non-2xx streaming response.
const MAX_STREAM_ERROR_BYTES: usize = 64 * 1024;

/// Result of a line-streaming HTTP call (`send_lines`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpStreamSummary {
    /// Final HTTP status code.
    pub status: u16,
    /// Bounded UTF-8 error body when `status` is not 2xx (empty on 2xx).
    pub error_body: Vec<u8>,
    /// True when the caller stopped the stream early via `cancel` or callback return.
    pub cancelled: bool,
}

/// One validated outbound plugin HTTPS request.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    /// HTTP method (`GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE`).
    pub method: String,
    /// Target HTTPS URL.
    pub url: String,
    /// Request headers as `[name, value]` pairs.
    pub headers: Vec<[String; 2]>,
    /// Optional raw request body bytes (at most `CAP_REQUEST_BODY_BYTES`).
    pub body: Option<Vec<u8>>,
}

/// One validated streaming outbound HTTP/HTTPS upload request (up to `NET_UPLOAD_BYTES` /
/// `NET_UPLOAD_TOTAL_MS`) whose body is streamed from a reader without buffering in RAM.
#[derive(Debug, Clone)]
pub struct HttpStreamRequest {
    /// HTTP method (`POST`, `PUT`, `PATCH`, etc.).
    pub method: String,
    /// Target URL.
    pub url: String,
    /// Request headers as `[name, value]` pairs.
    pub headers: Vec<[String; 2]>,
    /// Exact wire byte length of the streamed body (`Content-Length`), at most `NET_UPLOAD_BYTES`.
    pub content_length: u64,
    /// End-to-end timeout (clamped at `NET_UPLOAD_TOTAL_MS`).
    pub timeout_total: Duration,
}

/// One bounded HTTPS response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Final URL after any redirects.
    pub url: String,
    /// Response headers as `[name, value]` pairs.
    pub headers: Vec<[String; 2]>,
    /// Response body bytes (at most `CAP_REPLY_BODY_BYTES`).
    pub body: Vec<u8>,
}

/// Marker error returned via `ureq::Error::Other` when DNS resolution yields a non-global IP.
#[derive(Debug)]
struct AddressDeniedError;

impl fmt::Display for AddressDeniedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("resolved address is not globally reachable")
    }
}

impl std::error::Error for AddressDeniedError {}

/// Wraps an inner [`Resolver`] and refuses the entire resolution if any returned address is not
/// globally reachable, exempting the configured CONNECT proxy's own URI.
#[derive(Debug)]
pub(crate) struct GlobalOnlyResolver<R> {
    inner: R,
    exempt_proxy: Option<ProxyEndpoint>,
}

impl<R> GlobalOnlyResolver<R> {
    pub(crate) fn new(inner: R, exempt_proxy: Option<ProxyEndpoint>) -> Self {
        GlobalOnlyResolver {
            inner,
            exempt_proxy,
        }
    }

    fn is_exempt_proxy(&self, uri: &Uri) -> bool {
        let Some(proxy) = &self.exempt_proxy else {
            return false;
        };
        if uri.scheme_str() != Some("http") {
            return false;
        }
        let host = uri.host().map_or_default(|h| {
            h.strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(h)
                .to_ascii_lowercase()
        });
        let port = uri.port_u16().unwrap_or(80);
        host == proxy.host && port == proxy.port
    }
}

impl<R: Resolver> Resolver for GlobalOnlyResolver<R> {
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
        if !self.is_exempt_proxy(uri) && addrs.iter().any(|addr| !is_globally_reachable(addr.ip()))
        {
            return Err(ureq::Error::Other(Box::new(AddressDeniedError)));
        }
        Ok(addrs)
    }
}

/// One HTTPS client with its own connection pool and no shared state across plugins.
#[derive(Debug)]
pub struct HttpClient {
    pub(crate) agent: Agent,
    pub(crate) user_agent: String,
    proxy_choice: ProxyChoice,
}

impl HttpClient {
    /// Builds a production HTTPS client with `proxy(None)`, `max_redirects(0)`, rustls + ring +
    /// webpki-roots, and global-address-only DNS resolution.
    #[must_use]
    pub fn new(flash_version: &str, timeouts: HttpTimeouts) -> HttpClient {
        Self::new_with_proxy(flash_version, timeouts, ProxyChoice::default())
    }

    /// Builds a production HTTPS client using `proxy_choice` (with `resolve_target(true)` so
    /// plugin targets still pass the global-address check before connecting through the proxy).
    #[must_use]
    pub fn new_with_proxy(
        flash_version: &str,
        timeouts: HttpTimeouts,
        proxy_choice: ProxyChoice,
    ) -> HttpClient {
        let (ureq_proxy, exempt_proxy) = build_box_proxy(&proxy_choice);
        let config = base_config_builder(timeouts).proxy(ureq_proxy).build();
        let connector = ()
            .chain(HttpConnectConnector::new(
                TcpConnector::default(),
                exempt_proxy.clone(),
                true,
            ))
            .chain(RustlsConnector::default());
        let resolver = GlobalOnlyResolver::new(DefaultResolver::default(), exempt_proxy);
        let agent = Agent::with_parts(config, connector, resolver);
        HttpClient {
            agent,
            user_agent: format!("Flash/{flash_version}"),
            proxy_choice,
        }
    }

    /// Returns the proxy choice this client was constructed with.
    #[must_use]
    pub fn proxy_choice(&self) -> &ProxyChoice {
        &self.proxy_choice
    }

    /// Builds a client with custom config, connector, and resolver (used by `test-hooks`).
    #[cfg(feature = "test-hooks")]
    #[must_use]
    pub fn from_parts<C, R>(
        flash_version: &str,
        config: Config,
        connector: C,
        resolver: R,
    ) -> HttpClient
    where
        C: Connector<()> + 'static,
        R: Resolver,
    {
        Self::from_parts_with_proxy(
            flash_version,
            config,
            connector,
            resolver,
            ProxyChoice::default(),
        )
    }

    /// Builds a test client with an explicit proxy choice so `GlobalOnlyResolver` exempts the
    /// configured proxy's own URI.
    #[cfg(feature = "test-hooks")]
    #[must_use]
    pub fn from_parts_with_proxy<C, R>(
        flash_version: &str,
        config: Config,
        connector: C,
        resolver: R,
        proxy_choice: ProxyChoice,
    ) -> HttpClient
    where
        C: Connector<()> + 'static,
        R: Resolver,
    {
        let exempt_proxy = match &proxy_choice {
            ProxyChoice::Proxy(ep) => Some(ep.clone()),
            ProxyChoice::Direct { .. } => None,
        };
        let wrapped = GlobalOnlyResolver::new(resolver, exempt_proxy);
        let agent = Agent::with_parts(config, connector, wrapped);
        HttpClient {
            agent,
            user_agent: format!("Flash/{flash_version}"),
            proxy_choice,
        }
    }

    /// Executes `req` against `declared_hosts`, following at most `NET_REDIRECTS` hops.
    pub fn send(
        &self,
        req: &HttpRequest,
        declared_hosts: &[String],
    ) -> Result<HttpResponse, HttpError> {
        let mut method = validate_method(&req.method)?;
        let mut headers = validate_headers(&req.headers)?;
        let mut body = req.body.clone();
        if let Some(bytes) = &body
            && bytes.len() > CAP_REQUEST_BODY_BYTES
        {
            return Err(HttpError::Quota("request body exceeds limit"));
        }
        let (mut current_uri, _host) = validate_url(&req.url, declared_hosts)?;
        let mut current_origin = origin_of(&current_uri);

        for hop in 0..=NET_REDIRECTS {
            let mut resp = self.execute_once(&method, &current_uri, &headers, body.as_deref())?;
            let status = resp.status().as_u16();
            if is_redirect(status)
                && let Some(loc_val) = resp.headers().get(http::header::LOCATION)
            {
                if hop == NET_REDIRECTS {
                    return Err(HttpError::Denied("too many redirects"));
                }
                let loc = loc_val
                    .to_str()
                    .map_err(|_| HttpError::Denied("invalid redirect location"))?;
                let next_raw = resolve_location(&current_uri, loc)?;
                let (next_uri, _next_host) = validate_url(&next_raw, declared_hosts)?;
                let next_origin = origin_of(&next_uri);
                if next_origin != current_origin {
                    strip_sensitive_headers(&mut headers);
                }
                apply_redirect_method(status, &mut method, &mut body);
                current_uri = next_uri;
                current_origin = next_origin;
                continue;
            }

            let resp_headers = collect_response_headers(resp.headers());
            let resp_body = read_bounded_body(resp.body_mut())?;
            return Ok(HttpResponse {
                status,
                url: current_uri.to_string(),
                headers: resp_headers,
                body: resp_body,
            });
        }
        Err(HttpError::Denied("too many redirects"))
    }

    /// Executes `req` against `declared_hosts` and streams UTF-8 lines incrementally to `on_line`.
    ///
    /// On non-2xx status codes, reads a bounded error body and returns without invoking `on_line`.
    /// Stops cleanly when `cancel` becomes `true` or `on_line` returns `false`.
    pub fn send_lines<F>(
        &self,
        req: &HttpRequest,
        declared_hosts: &[String],
        cancel: &AtomicBool,
        on_line: F,
    ) -> Result<HttpStreamSummary, HttpError>
    where
        F: FnMut(&str) -> bool,
    {
        let mut method = validate_method(&req.method)?;
        let mut headers = validate_headers(&req.headers)?;
        let mut body = req.body.clone();
        if let Some(bytes) = &body
            && bytes.len() > MAX_STREAM_REQUEST_BYTES
        {
            return Err(HttpError::Quota("request body exceeds limit"));
        }
        let (mut current_uri, _host) = validate_url(&req.url, declared_hosts)?;
        let mut current_origin = origin_of(&current_uri);

        for hop in 0..=NET_REDIRECTS {
            if cancel.load(Ordering::Acquire) {
                return Ok(HttpStreamSummary {
                    status: 0,
                    error_body: Vec::new(),
                    cancelled: true,
                });
            }
            let mut resp = self.execute_once(&method, &current_uri, &headers, body.as_deref())?;
            let status = resp.status().as_u16();
            if is_redirect(status)
                && let Some(loc_val) = resp.headers().get(http::header::LOCATION)
            {
                if hop == NET_REDIRECTS {
                    return Err(HttpError::Denied("too many redirects"));
                }
                let loc = loc_val
                    .to_str()
                    .map_err(|_| HttpError::Denied("invalid redirect location"))?;
                let next_raw = resolve_location(&current_uri, loc)?;
                let (next_uri, _next_host) = validate_url(&next_raw, declared_hosts)?;
                let next_origin = origin_of(&next_uri);
                if next_origin != current_origin {
                    strip_sensitive_headers(&mut headers);
                }
                apply_redirect_method(status, &mut method, &mut body);
                current_uri = next_uri;
                current_origin = next_origin;
                continue;
            }
            return read_stream_lines(status, resp.body_mut(), cancel, on_line);
        }
        Err(HttpError::Denied("too many redirects"))
    }

    /// Executes a streaming upload request (`bodyParts`, up to `NET_UPLOAD_BYTES` /
    /// `NET_UPLOAD_TOTAL_MS`) against `declared_hosts` without buffering the body in RAM.
    pub fn send_stream<F>(
        &self,
        req: &HttpStreamRequest,
        declared_hosts: &[String],
        open_body: F,
    ) -> Result<HttpResponse, HttpError>
    where
        F: Fn() -> Result<Box<dyn Read + Send>, HttpError>,
    {
        if req.content_length > NET_UPLOAD_BYTES {
            return Err(HttpError::Quota("upload body exceeds limit"));
        }
        let timeout = req
            .timeout_total
            .min(Duration::from_millis(NET_UPLOAD_TOTAL_MS));
        let mut method = validate_method(&req.method)?;
        let mut headers = validate_headers(&req.headers)?;
        let (mut current_uri, _host) = validate_url(&req.url, declared_hosts)?;
        let mut current_origin = origin_of(&current_uri);
        let mut send_body = true;

        for hop in 0..=NET_REDIRECTS {
            let mut resp = if send_body {
                let reader = open_body()?;
                execute_stream_once(
                    &self.agent,
                    &self.user_agent,
                    &method,
                    &current_uri,
                    &headers,
                    reader,
                    req.content_length,
                    timeout,
                )?
            } else {
                execute_buffered_once(
                    &self.agent,
                    &self.user_agent,
                    &method,
                    &current_uri,
                    &headers,
                    None,
                    Some(timeout),
                )?
            };
            let status = resp.status().as_u16();
            if is_redirect(status)
                && let Some(loc_val) = resp.headers().get(http::header::LOCATION)
            {
                if hop == NET_REDIRECTS {
                    return Err(HttpError::Denied("too many redirects"));
                }
                let loc = loc_val
                    .to_str()
                    .map_err(|_| HttpError::Denied("invalid redirect location"))?;
                let next_raw = resolve_location(&current_uri, loc)?;
                let (next_uri, _next_host) = validate_url(&next_raw, declared_hosts)?;
                let next_origin = origin_of(&next_uri);
                if next_origin != current_origin {
                    strip_sensitive_headers(&mut headers);
                }
                if matches!(status, 301..=303) && method != Method::HEAD {
                    method = Method::GET;
                    send_body = false;
                }
                current_uri = next_uri;
                current_origin = next_origin;
                continue;
            }

            let resp_headers = collect_response_headers(resp.headers());
            let resp_body = read_bounded_body(resp.body_mut())?;
            return Ok(HttpResponse {
                status,
                url: current_uri.to_string(),
                headers: resp_headers,
                body: resp_body,
            });
        }
        Err(HttpError::Denied("too many redirects"))
    }

    fn execute_once(
        &self,
        method: &Method,
        uri: &Uri,
        headers: &[(String, String)],
        body: Option<&[u8]>,
    ) -> Result<http::Response<ureq::Body>, HttpError> {
        execute_buffered_once(
            &self.agent,
            &self.user_agent,
            method,
            uri,
            headers,
            body,
            None,
        )
    }
}

pub(crate) fn execute_buffered_once(
    agent: &Agent,
    user_agent: &str,
    method: &Method,
    uri: &Uri,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    timeout_override: Option<Duration>,
) -> Result<http::Response<ureq::Body>, HttpError> {
    let mut builder = http::Request::builder()
        .method(method.clone())
        .uri(uri.clone());
    let mut has_ua = false;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        }
        builder = builder.header(name.as_str(), value.as_str());
    }
    if !has_ua {
        builder = builder.header("user-agent", user_agent);
    }
    let payload = body.unwrap_or(&[]);
    let request = builder
        .body(payload)
        .map_err(|_| HttpError::Denied("invalid request"))?;
    let res = if let Some(timeout) = timeout_override {
        request
            .with_agent(agent)
            .configure()
            .timeout_global(Some(timeout))
            .run()
    } else {
        agent.run(request)
    };
    res.map_err(|err| map_ureq_error(&err))
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal single-hop streaming helper shared by public and local HTTP clients"
)]
pub(crate) fn execute_stream_once(
    agent: &Agent,
    user_agent: &str,
    method: &Method,
    uri: &Uri,
    headers: &[(String, String)],
    reader: Box<dyn Read + Send>,
    content_length: u64,
    timeout: Duration,
) -> Result<http::Response<ureq::Body>, HttpError> {
    let mut builder = http::Request::builder()
        .method(method.clone())
        .uri(uri.clone())
        .header(http::header::CONTENT_LENGTH, content_length.to_string());
    let mut has_ua = false;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        }
        builder = builder.header(name.as_str(), value.as_str());
    }
    if !has_ua {
        builder = builder.header("user-agent", user_agent);
    }
    let request = builder
        .body(SendBody::from_owned_reader(reader))
        .map_err(|_| HttpError::Denied("invalid request"))?;
    request
        .with_agent(agent)
        .configure()
        .timeout_global(Some(timeout))
        .run()
        .map_err(|err| map_ureq_error(&err))
}

pub(crate) fn build_box_proxy(choice: &ProxyChoice) -> (Option<Proxy>, Option<ProxyEndpoint>) {
    match choice {
        ProxyChoice::Direct { .. } => (None, None),
        ProxyChoice::Proxy(ep) => {
            let host = if ep.host.contains(':') {
                format!("[{}]", ep.host)
            } else {
                ep.host.clone()
            };
            let proxy = Proxy::builder(ProxyProtocol::Http)
                .host(&host)
                .port(ep.port)
                .resolve_target(true)
                .build()
                .ok();
            let exempt = proxy.as_ref().map(|_| ep.clone());
            (proxy, exempt)
        }
    }
}

pub(crate) fn base_config_builder(
    timeouts: HttpTimeouts,
) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Config::builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .timeout_connect(Some(timeouts.connect))
        .timeout_global(Some(timeouts.total))
        .max_response_header_size(64 * 1024)
}

pub(crate) fn origin_of(uri: &Uri) -> (String, String, u16) {
    let scheme = uri.scheme_str().unwrap_or("https").to_ascii_lowercase();
    let host = uri.host().map_or_default(|h| {
        h.strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(h)
            .to_ascii_lowercase()
    });
    let default_port = if scheme == "http" { 80 } else { 443 };
    let port = uri.port_u16().unwrap_or(default_port);
    (scheme, host, port)
}

pub(crate) fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

pub(crate) fn apply_redirect_method(status: u16, method: &mut Method, body: &mut Option<Vec<u8>>) {
    if matches!(status, 301..=303) && *method != Method::HEAD {
        *method = Method::GET;
        *body = None;
    }
}

pub(crate) fn strip_sensitive_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(name, _)| {
        !name.eq_ignore_ascii_case("authorization") && !name.eq_ignore_ascii_case("cookie")
    });
}

/// Returns true if `s` starts with a valid RFC 3986 scheme (`ALPHA *( ALPHA / DIGIT / "+" / "-" / "." ) ":"`)
/// before any `/`, `?`, or `#`.
fn has_rfc3986_scheme(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    for b in bytes {
        if b == b':' {
            return true;
        }
        if !b.is_ascii_alphanumeric() && !matches!(b, b'+' | b'-' | b'.') {
            return false;
        }
    }
    false
}

pub(crate) fn resolve_location(base: &Uri, location: &str) -> Result<String, HttpError> {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return Err(HttpError::Denied("empty redirect location"));
    }
    if has_rfc3986_scheme(trimmed) {
        return Ok(trimmed.to_owned());
    }
    let scheme = base.scheme_str().unwrap_or("https");
    let authority = base
        .authority()
        .ok_or(HttpError::Denied("base url missing authority"))?;
    if let Some(rest) = trimmed.strip_prefix("//") {
        return Ok(format!("{scheme}://{rest}"));
    }
    if trimmed.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{trimmed}"));
    }
    if trimmed.starts_with('?') {
        return Ok(format!("{scheme}://{authority}{}{trimmed}", base.path()));
    }
    if trimmed.starts_with('#') {
        let base_pq = base
            .path_and_query()
            .map_or("/", http::uri::PathAndQuery::as_str);
        return Ok(format!("{scheme}://{authority}{base_pq}{trimmed}"));
    }
    let base_path = base.path();
    let dir = match base_path.rfind('/') {
        Some(idx) => &base_path[..=idx],
        None => "/",
    };
    Ok(format!("{scheme}://{authority}{dir}{trimmed}"))
}

pub(crate) fn collect_response_headers(map: &http::HeaderMap) -> Vec<[String; 2]> {
    map.iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|val| [k.as_str().to_owned(), val.to_owned()])
        })
        .collect()
}

pub(crate) fn read_bounded_body(body: &mut ureq::Body) -> Result<Vec<u8>, HttpError> {
    let mut reader = body.as_reader().take((CAP_REPLY_BODY_BYTES + 1) as u64);
    let mut out = Vec::new();
    reader
        .read_to_end(&mut out)
        .map_err(|_| HttpError::Network("body read failed"))?;
    if out.len() > CAP_REPLY_BODY_BYTES {
        return Err(HttpError::Quota("response body exceeds limit"));
    }
    Ok(out)
}

pub(crate) fn read_stream_lines<F>(
    status: u16,
    body: &mut ureq::Body,
    cancel: &AtomicBool,
    mut on_line: F,
) -> Result<HttpStreamSummary, HttpError>
where
    F: FnMut(&str) -> bool,
{
    if !(200..300).contains(&status) {
        let mut reader = body.as_reader().take(MAX_STREAM_ERROR_BYTES as u64);
        let mut error_body = Vec::new();
        let _ = reader.read_to_end(&mut error_body);
        return Ok(HttpStreamSummary {
            status,
            error_body,
            cancelled: false,
        });
    }
    let mut reader = BufReader::new(body.as_reader().take((CAP_REPLY_BODY_BYTES + 1) as u64));
    let mut line = String::new();
    let mut total_bytes: usize = 0;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Ok(HttpStreamSummary {
                status,
                error_body: Vec::new(),
                cancelled: true,
            });
        }
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|_| HttpError::Network("stream read failed"))?;
        if n == 0 {
            break;
        }
        total_bytes = total_bytes.saturating_add(n);
        if total_bytes > CAP_REPLY_BODY_BYTES {
            return Err(HttpError::Quota("streaming response exceeded limit"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if !on_line(trimmed) {
            return Ok(HttpStreamSummary {
                status,
                error_body: Vec::new(),
                cancelled: true,
            });
        }
    }
    Ok(HttpStreamSummary {
        status,
        error_body: Vec::new(),
        cancelled: false,
    })
}

pub(crate) fn map_ureq_error(err: &ureq::Error) -> HttpError {
    match err {
        ureq::Error::Other(inner) if inner.is::<AddressDeniedError>() => {
            HttpError::Denied("resolved address is not globally reachable")
        }
        ureq::Error::Other(inner) if inner.is::<crate::local::LocalAddressDeniedError>() => {
            HttpError::Denied("resolved address outside declared local network scope")
        }
        ureq::Error::Timeout(_) => HttpError::Network("timeout"),
        ureq::Error::HostNotFound => HttpError::Network("host not found"),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) => {
            HttpError::Network("tls error")
        }
        ureq::Error::ConnectProxyFailed(_) => HttpError::Network("proxy refused connection"),
        ureq::Error::ConnectionFailed | ureq::Error::Io(_) => {
            HttpError::Network("connection failed")
        }
        ureq::Error::BodyStalled => HttpError::Network("body stalled"),
        ureq::Error::LargeResponseHeader(_, _) => HttpError::Quota("response headers too large"),
        _ => HttpError::Network("request failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_location;

    #[test]
    fn resolve_location_handles_query_with_scheme_and_query_only_targets() {
        let base: http::Uri = "https://api.example/v1/items?page=1".parse().unwrap();
        assert_eq!(
            resolve_location(&base, "/next?callback=https://other.example/cb").unwrap(),
            "https://api.example/next?callback=https://other.example/cb"
        );
        assert_eq!(
            resolve_location(&base, "?page=2").unwrap(),
            "https://api.example/v1/items?page=2"
        );
        assert_eq!(
            resolve_location(&base, "https://other.example/path").unwrap(),
            "https://other.example/path"
        );
    }
}
