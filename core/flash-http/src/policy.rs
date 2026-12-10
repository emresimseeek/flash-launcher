//! Declared host syntax, URL validation, and HTTP method/header policy.

use flash_plugin_protocol::limits::{
    NET_MAX_HEADER_BYTES, NET_MAX_HEADERS, NET_MAX_HOSTS, URL_BYTES,
};
pub use flash_plugin_protocol::manifest::{is_valid_declared_host, is_valid_hostname};
use http::{Method, Uri};

use crate::HttpError;

const FORBIDDEN_HEADERS: &[&str] = &[
    "host",
    "connection",
    "keep-alive",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "content-length",
    "expect",
    "accept-encoding",
];

/// Validates the `permissions.network` list (1 to `NET_MAX_HOSTS` valid entries).
pub fn validate_declared_hosts(hosts: &[String]) -> Result<Vec<String>, HttpError> {
    if hosts.is_empty() || hosts.len() > NET_MAX_HOSTS {
        return Err(HttpError::Denied("invalid declared host list"));
    }
    for host in hosts {
        if !is_valid_declared_host(host) {
            return Err(HttpError::Denied("invalid declared host entry"));
        }
    }
    Ok(hosts.to_vec())
}

/// Returns true when `request_host` (already lowercased, no trailing dot) matches any declared
/// host entry. `*.example.com` matches `a.example.com` and `a.b.example.com`, never `example.com`.
#[must_use]
pub fn match_declared_host(request_host: &str, declared: &[String]) -> bool {
    for entry in declared {
        if let Some(suffix) = entry.strip_prefix("*.") {
            if request_host.len() > suffix.len() + 1
                && request_host.ends_with(suffix)
                && request_host.as_bytes()[request_host.len() - suffix.len() - 1] == b'.'
            {
                return true;
            }
        } else if request_host == entry {
            return true;
        }
    }
    false
}

/// Parses `raw` once as an `http::Uri` (without fragment), validates scheme, authority, port, and
/// declared host membership, and returns the exact `Uri` to pass to `ureq` alongside the
/// lowercased host.
pub fn validate_url(raw: &str, declared: &[String]) -> Result<(Uri, String), HttpError> {
    if raw.is_empty() || raw.len() > URL_BYTES || raw.chars().any(char::is_control) {
        return Err(HttpError::Denied("invalid url"));
    }
    // Strip fragment before parsing so it is never sent on the wire.
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    let uri: Uri = without_fragment
        .parse()
        .map_err(|_| HttpError::Denied("invalid url"))?;

    if uri.scheme_str() != Some("https") {
        return Err(HttpError::Denied("scheme must be https"));
    }
    let authority = uri
        .authority()
        .ok_or(HttpError::Denied("url missing authority"))?;
    // Refuse userinfo and zone ids in authority.
    if authority.as_str().contains('@') || authority.as_str().contains('%') {
        return Err(HttpError::Denied("url authority not allowed"));
    }
    if let Some(port) = authority.port_u16()
        && port != 443
    {
        return Err(HttpError::Denied("port must be 443"));
    }
    let host_raw = authority.host();
    if host_raw.starts_with('[') || !is_valid_hostname(host_raw, false) {
        return Err(HttpError::Denied("host not allowed"));
    }
    let host_lower = host_raw.to_ascii_lowercase();
    if !match_declared_host(&host_lower, declared) {
        return Err(HttpError::Denied("host not declared"));
    }
    Ok((uri, host_lower))
}

/// Validates the HTTP method against the allowed set.
pub fn validate_method(method: &str) -> Result<Method, HttpError> {
    match method {
        "GET" => Ok(Method::GET),
        "HEAD" => Ok(Method::HEAD),
        "POST" => Ok(Method::POST),
        "PUT" => Ok(Method::PUT),
        "PATCH" => Ok(Method::PATCH),
        "DELETE" => Ok(Method::DELETE),
        _ => Err(HttpError::Denied("http method not allowed")),
    }
}

/// Validates request headers: count, total bytes, RFC 9110 token syntax, control characters, and
/// forbidden hop-by-hop/framing header names.
pub fn validate_headers(headers: &[[String; 2]]) -> Result<Vec<(String, String)>, HttpError> {
    if headers.len() > NET_MAX_HEADERS {
        return Err(HttpError::Quota("too many request headers"));
    }
    let mut total_bytes: usize = 0;
    let mut out = Vec::with_capacity(headers.len());
    for [name, value] in headers {
        total_bytes = total_bytes
            .saturating_add(name.len())
            .saturating_add(value.len());
        if total_bytes > NET_MAX_HEADER_BYTES {
            return Err(HttpError::Quota("request headers exceed size limit"));
        }
        if !is_rfc9110_token(name) {
            return Err(HttpError::Denied("invalid header name"));
        }
        if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
            return Err(HttpError::Denied("invalid header value"));
        }
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("proxy-") || FORBIDDEN_HEADERS.contains(&lower.as_str()) {
            return Err(HttpError::Denied("forbidden header name"));
        }
        out.push((name.clone(), value.clone()));
    }
    Ok(out)
}

fn is_rfc9110_token(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_host_rules() {
        for good in ["api.example.com", "*.example.com", "a-1.b-2.example.co.uk"] {
            assert!(is_valid_declared_host(good), "{good}");
        }
        for bad in [
            "",
            "*",
            "*.com",
            "a.*.com",
            "allowed.com.",
            "allowed.com:443",
            "https://allowed.com",
            "allowed.com/path",
            "ALLOWED.com",
            "127.0.0.1",
            "127.1",
            "2130706433",
            "0x7f.0.0.1",
            "::1",
            "-bad.example.com",
            "bad-.example.com",
            "singlelabel",
        ] {
            assert!(!is_valid_declared_host(bad), "{bad} should be refused");
        }
    }

    #[test]
    fn url_and_host_matching_rules() {
        let exact = vec!["allowed.com".to_owned()];
        let wild = vec!["*.allowed.com".to_owned()];

        assert!(validate_url("https://ALLOWED.com/path?a=1#frag", &exact).is_ok());
        assert!(validate_url("https://allowed.com:443/ok", &exact).is_ok());
        assert!(validate_url("https://a.b.allowed.com/ok", &wild).is_ok());

        for bad in [
            "http://allowed.com/",
            "ftp://allowed.com/",
            "data:text/plain,hi",
            "https://allowed.com@evil.com/",
            "https://evil.com@allowed.com/",
            "https://allowed.com:8443/",
            "https://allowed.com./",
            "https://allowed.com.evil.com/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://[fe80::1%25en0]/",
        ] {
            assert!(validate_url(bad, &exact).is_err(), "{bad} should be denied");
        }
        assert!(validate_url("https://allowed.com/", &wild).is_err());
        assert!(validate_url("https://evilallowed.com/", &wild).is_err());
    }

    #[test]
    fn header_validation_rules() {
        assert!(validate_headers(&[["X-Api-Key".to_owned(), "secret".to_owned()]]).is_ok());
        for bad_name in [
            "Host",
            "Transfer-Encoding",
            "Accept-Encoding",
            "Proxy-Authorization",
            "Bad Name",
            "",
        ] {
            assert!(
                validate_headers(&[[bad_name.to_owned(), "v".to_owned()]]).is_err(),
                "{bad_name}"
            );
        }
        for bad_val in ["a\r\nb", "a\nb", "a\0b"] {
            assert!(validate_headers(&[["X-Test".to_owned(), bad_val.to_owned()]]).is_err());
        }
        let too_many: Vec<[String; 2]> = (0..65)
            .map(|i| [format!("X-H-{i}"), "v".to_owned()])
            .collect();
        assert!(validate_headers(&too_many).is_err());
        let too_big = vec![["X-Big".to_owned(), "a".repeat(NET_MAX_HEADER_BYTES)]];
        assert!(validate_headers(&too_big).is_err());
    }
}
