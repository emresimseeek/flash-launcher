//! Dedicated opt-in local network HTTP/HTTPS client (`permissions.localNetwork`).
//!
//! Strictly separated from the public [`crate::HttpClient`]:
//! - Never shares a pool with public `permissions.network` traffic.
//! - Unconditionally forces direct connections (`proxy(None)`).
//! - Separates [`LocalScope::Loopback`] (`127.0.0.0/8`, `::1`, `localhost`) from
//!   [`LocalScope::Lan`] (RFC1918 + `fc00::/7` + `.local`) so loopback-only plugins never trigger
//!   macOS's Local Network TCC prompt.
//! - Rejects cloud metadata (`169.254.0.0/16`, `fe80::/10`), `0.0.0.0/8`, CGNAT (`100.64.0.0/10`),
//!   multicast, and public IPs at BOTH URL validation and DNS resolution time.
//! - Blocks public <-> local and loopback <-> LAN redirects in both directions, and strips
//!   `Authorization` / `Cookie` whenever `(scheme, host, port)` origin changes.

use std::fmt;
use std::io::Read;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flash_plugin_protocol::limits::{
    CAP_REQUEST_BODY_BYTES, NET_REDIRECTS, NET_UPLOAD_BYTES, NET_UPLOAD_TOTAL_MS, URL_BYTES,
};
use flash_plugin_protocol::web_url::{
    is_loopback_ip, is_private_lan_ip, is_valid_lan_entry, is_valid_loopback_entry,
    parse_local_endpoint,
};
use http::{Method, Uri};
use ureq::Agent;
use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{Connector, NextTimeout, RustlsConnector, TcpConnector};

use crate::client::{
    MAX_STREAM_REQUEST_BYTES, apply_redirect_method, collect_response_headers,
    execute_buffered_once, execute_stream_once, is_redirect, origin_of, read_bounded_body,
    read_stream_lines, resolve_location, strip_sensitive_headers,
};
use crate::policy::{validate_headers, validate_method};
use crate::{
    HttpError, HttpRequest, HttpResponse, HttpStreamRequest, HttpStreamSummary, HttpTimeouts,
};

/// Which local-network tier a [`LocalHttpClient`] serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalScope {
    /// Loopback only (`127.0.0.0/8`, `::1`, `localhost`). Never triggers macOS Local Network TCC.
    Loopback,
    /// Private LAN (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7`, `.local`).
    Lan,
}

impl LocalScope {
    fn allows_ip(self, ip: IpAddr) -> bool {
        match self {
            LocalScope::Loopback => is_loopback_ip(ip),
            LocalScope::Lan => is_private_lan_ip(ip),
        }
    }

    fn allows_declared_entry(self, entry: &str) -> bool {
        match self {
            LocalScope::Loopback => is_valid_loopback_entry(entry),
            LocalScope::Lan => is_valid_lan_entry(entry),
        }
    }
}

#[derive(Debug)]
pub(crate) struct LocalAddressDeniedError;

impl fmt::Display for LocalAddressDeniedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("resolved address outside declared local network scope")
    }
}

impl std::error::Error for LocalAddressDeniedError {}

#[derive(Debug)]
struct LocalOnlyResolver<R> {
    inner: R,
    scope: LocalScope,
}

impl<R: Resolver> Resolver for LocalOnlyResolver<R> {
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
        if addrs.iter().any(|addr| !self.scope.allows_ip(addr.ip())) {
            return Err(ureq::Error::Other(Box::new(LocalAddressDeniedError)));
        }
        Ok(addrs)
    }
}

/// Validates a local `http://` or `https://` URL against `declared_endpoints` for `scope`.
pub fn validate_local_url(
    raw: &str,
    declared_endpoints: &[String],
    scope: LocalScope,
) -> Result<Uri, HttpError> {
    if raw.is_empty() || raw.len() > URL_BYTES || raw.chars().any(char::is_control) {
        return Err(HttpError::Denied("invalid url"));
    }
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    let uri: Uri = without_fragment
        .parse()
        .map_err(|_| HttpError::Denied("invalid url"))?;
    let scheme = uri
        .scheme_str()
        .ok_or(HttpError::Denied("url missing scheme"))?;
    let default_port: u16 = if scheme.eq_ignore_ascii_case("http") {
        80
    } else if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        return Err(HttpError::Denied("scheme must be http or https"));
    };
    let authority = uri
        .authority()
        .ok_or(HttpError::Denied("url missing authority"))?;
    if authority.as_str().contains('@') || authority.as_str().contains('%') {
        return Err(HttpError::Denied("url authority not allowed"));
    }
    let host = authority
        .host()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or_else(|| authority.host())
        .to_ascii_lowercase();
    if host.is_empty() {
        return Err(HttpError::Denied("host not allowed"));
    }
    let port = authority.port_u16().unwrap_or(default_port);
    if port == 0 {
        return Err(HttpError::Denied("port not allowed"));
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && !scope.allows_ip(ip)
    {
        return Err(HttpError::Denied("address outside local network scope"));
    }
    let matched = declared_endpoints
        .iter()
        .filter(|entry| scope.allows_declared_entry(entry))
        .filter_map(|entry| parse_local_endpoint(entry))
        .any(|(eh, ep)| eh == host && ep == port);
    if !matched {
        return Err(HttpError::Denied("local endpoint not declared"));
    }
    Ok(uri)
}

/// Dedicated local-network HTTP/HTTPS client bound strictly to one [`LocalScope`] and direct TCP.
#[derive(Debug)]
pub struct LocalHttpClient {
    agent: Agent,
    user_agent: String,
    scope: LocalScope,
}

impl LocalHttpClient {
    /// Builds a direct-only local client enforcing `scope` on every DNS resolution.
    #[must_use]
    pub fn new(flash_version: &str, timeouts: HttpTimeouts, scope: LocalScope) -> Self {
        let config = Config::builder()
            .https_only(false)
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .timeout_connect(Some(timeouts.connect))
            .timeout_global(Some(timeouts.total))
            .max_response_header_size(64 * 1024)
            .build();
        let connector = ().chain(TcpConnector::default()).chain(RustlsConnector::default());
        let resolver = LocalOnlyResolver {
            inner: DefaultResolver::default(),
            scope,
        };
        let agent = Agent::with_parts(config, connector, resolver);
        LocalHttpClient {
            agent,
            user_agent: format!("Flash/{flash_version}"),
            scope,
        }
    }

    /// Executes `req` strictly within `self.scope` and `declared_endpoints`.
    pub fn send(
        &self,
        req: &HttpRequest,
        declared_endpoints: &[String],
    ) -> Result<HttpResponse, HttpError> {
        let mut method = validate_method(&req.method)?;
        let mut headers = validate_headers(&req.headers)?;
        let mut body = req.body.clone();
        if let Some(bytes) = &body
            && bytes.len() > CAP_REQUEST_BODY_BYTES
        {
            return Err(HttpError::Quota("request body exceeds limit"));
        }
        let mut current_uri = validate_local_url(&req.url, declared_endpoints, self.scope)?;
        let mut current_origin = origin_of(&current_uri);

        for hop in 0..=NET_REDIRECTS {
            let mut resp = execute_buffered_once(
                &self.agent,
                &self.user_agent,
                &method,
                &current_uri,
                &headers,
                body.as_deref(),
                None,
            )?;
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
                let next_uri = validate_local_url(&next_raw, declared_endpoints, self.scope)?;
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

    /// Executes `req` within `self.scope` and streams UTF-8 lines incrementally to `on_line`.
    pub fn send_lines<F>(
        &self,
        req: &HttpRequest,
        declared_endpoints: &[String],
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
        let mut current_uri = validate_local_url(&req.url, declared_endpoints, self.scope)?;
        let mut current_origin = origin_of(&current_uri);

        for hop in 0..=NET_REDIRECTS {
            if cancel.load(Ordering::Acquire) {
                return Ok(HttpStreamSummary {
                    status: 0,
                    error_body: Vec::new(),
                    cancelled: true,
                });
            }
            let mut resp = execute_buffered_once(
                &self.agent,
                &self.user_agent,
                &method,
                &current_uri,
                &headers,
                body.as_deref(),
                None,
            )?;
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
                let next_uri = validate_local_url(&next_raw, declared_endpoints, self.scope)?;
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

    /// Executes a streaming upload strictly within `self.scope` and `declared_endpoints`.
    pub fn send_stream<F>(
        &self,
        req: &HttpStreamRequest,
        declared_endpoints: &[String],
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
        let mut current_uri = validate_local_url(&req.url, declared_endpoints, self.scope)?;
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
                let next_uri = validate_local_url(&next_raw, declared_endpoints, self.scope)?;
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
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Cursor, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    #[test]
    fn validate_local_url_enforces_exact_port_and_blocks_imds_and_cross_scope() {
        let lb = vec!["127.0.0.1:11434".to_owned(), "localhost:8080".to_owned()];
        assert!(
            validate_local_url("http://127.0.0.1:11434/api/tags", &lb, LocalScope::Loopback)
                .is_ok()
        );
        assert!(
            validate_local_url("http://127.0.0.1:8080/api/tags", &lb, LocalScope::Loopback)
                .is_err()
        );
        assert!(
            validate_local_url(
                "http://169.254.169.254:80/latest",
                &lb,
                LocalScope::Loopback
            )
            .is_err()
        );
        assert!(
            validate_local_url("http://192.168.1.50:8123/", &lb, LocalScope::Loopback).is_err()
        );

        let lan = vec![
            "192.168.1.50:8123".to_owned(),
            "169.254.169.254:80".to_owned(),
            "127.0.0.1:11434".to_owned(),
        ];
        assert!(validate_local_url("http://192.168.1.50:8123/api", &lan, LocalScope::Lan).is_ok());
        // Even if mis-listed in raw vec, IMDS and loopback are unconditionally rejected for LAN.
        assert!(validate_local_url("http://169.254.169.254:80/", &lan, LocalScope::Lan).is_err());
        assert!(validate_local_url("http://127.0.0.1:11434/", &lan, LocalScope::Lan).is_err());
    }

    #[test]
    fn local_client_streams_upload_and_strips_auth_on_cross_port_redirect() {
        // Server B: target of cross-port redirect — verifies Authorization was stripped.
        let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
        let port_b = listener_b.local_addr().unwrap().port();
        let handle_b = thread::spawn(move || {
            let (mut stream, _) = listener_b.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut saw_auth = false;
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 {
                if line == "\r\n" || line == "\n" {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("authorization:") {
                    saw_auth = true;
                }
                line.clear();
            }
            let body = if saw_auth { "leaked" } else { "clean" };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        // Server A: first handles a streaming POST > 512 KiB, then a 302 redirect to Server B.
        let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
        let port_a = listener_a.local_addr().unwrap().port();
        let handle_a = thread::spawn(move || {
            // Request 1: streaming upload of 600 KiB.
            {
                let (mut stream, _) = listener_a.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut content_len = 0_usize;
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_len = rest.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut buf = vec![0u8; content_len];
                reader.read_exact(&mut buf).unwrap();
                let reply = format!("got:{content_len}");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
            // Request 2: redirect from port_a to port_b.
            {
                let (mut stream, _) = listener_a.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    line.clear();
                }
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port_b}/done\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let endpoints = vec![format!("127.0.0.1:{port_a}"), format!("127.0.0.1:{port_b}")];
        let client = LocalHttpClient::new("0.1.0", HttpTimeouts::default(), LocalScope::Loopback);

        // 1. Streaming upload of 600 KiB (> 512 KiB CAP_REQUEST_BODY_BYTES) succeeds!
        let payload_len = 600 * 1024_usize;
        let stream_resp = client
            .send_stream(
                &HttpStreamRequest {
                    method: "POST".to_owned(),
                    url: format!("http://127.0.0.1:{port_a}/upload"),
                    headers: vec![],
                    content_length: payload_len as u64,
                    timeout_total: Duration::from_secs(30),
                },
                &endpoints,
                || Ok(Box::new(Cursor::new(vec![b'x'; payload_len]))),
            )
            .unwrap();
        assert_eq!(stream_resp.status, 200);
        assert_eq!(stream_resp.body, format!("got:{payload_len}").as_bytes());

        // 2. Cross-port redirect strips Authorization header!
        let redir_resp = client
            .send(
                &HttpRequest {
                    method: "GET".to_owned(),
                    url: format!("http://127.0.0.1:{port_a}/start"),
                    headers: vec![["Authorization".to_owned(), "Bearer top-secret".to_owned()]],
                    body: None,
                },
                &endpoints,
            )
            .unwrap();
        assert_eq!(redir_resp.status, 200);
        assert_eq!(redir_resp.body, b"clean");

        handle_a.join().unwrap();
        handle_b.join().unwrap();
    }
}
