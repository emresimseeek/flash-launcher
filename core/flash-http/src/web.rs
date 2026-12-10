//! Web panel URL policy and history normalization.
//!
//! One pure classifier decides whether an address may load inside Flash's web panel (`PANEL`),
//! be handed to the OS on a user click (`OS`), or be refused (`REFUSED`). The byte grammar check
//! runs before `http::Uri` so control characters, spaces, backslashes, and non-ASCII bytes never
//! reach any parser.

use flash_plugin_protocol::web_url::{is_rfc3986_ascii, panel_host_range};

/// Maximum accepted address length in bytes (8 KiB).
pub const WEB_URL_MAX_BYTES: usize = 8 * 1024;

/// `WebUrlCheck.flags` bit: the address uses plain `http` on a local host.
pub const WEB_CHECK_FLAG_NOT_SECURE: u32 = 1;

/// Decision for one address in the web panel.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebTargetKind {
    /// Never loaded; the app cancels navigation and reports why.
    Refused = 0,
    /// Allowed inside Flash's web panel.
    Panel = 1,
    /// `mailto:` handed to the OS on a user's link click.
    Os = 2,
}

/// Pure result of classifying one web address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebUrlCheck {
    /// Whether the address loads in the panel, goes to the OS, or is refused.
    pub target: WebTargetKind,
    /// `WEB_CHECK_FLAG_*` bits.
    pub flags: u32,
    /// Byte offset of the host inside the input address (0 unless `Panel`).
    pub host_offset: usize,
    /// Byte length of the host inside the input address (0 unless `Panel`).
    pub host_len: usize,
}

impl WebUrlCheck {
    const REFUSED: Self = Self {
        target: WebTargetKind::Refused,
        flags: 0,
        host_offset: 0,
        host_len: 0,
    };

    const OS: Self = Self {
        target: WebTargetKind::Os,
        flags: 0,
        host_offset: 0,
        host_len: 0,
    };
}

/// Classifies one address for the web panel. Pure, no I/O, no logging.
#[must_use]
pub fn check_web_url(url: &str) -> WebUrlCheck {
    if url.is_empty() || url.len() > WEB_URL_MAX_BYTES || !is_rfc3986_ascii(url.as_bytes()) {
        return WebUrlCheck::REFUSED;
    }

    let Some((scheme, rest)) = url.split_once(':') else {
        return WebUrlCheck::REFUSED;
    };

    if scheme.eq_ignore_ascii_case("mailto") {
        return if rest.is_empty() {
            WebUrlCheck::REFUSED
        } else {
            WebUrlCheck::OS
        };
    }

    let Some((is_https, host_offset, host_len)) = panel_host_range(url, false) else {
        return WebUrlCheck::REFUSED;
    };
    WebUrlCheck {
        target: WebTargetKind::Panel,
        flags: if is_https {
            0
        } else {
            WEB_CHECK_FLAG_NOT_SECURE
        },
        host_offset,
        host_len,
    }
}

/// Normalizes a `PANEL` address for history storage: lowercases scheme and host, drops default
/// ports (80 for `http`, 443 for `https`), drops the fragment, writes `/` for an empty path, and
/// keeps the query. Returns `None` if `check_web_url` does not answer `Panel`.
#[must_use]
pub fn normalize_web_url(url: &str) -> Option<String> {
    let checked = check_web_url(url);
    if checked.target != WebTargetKind::Panel {
        return None;
    }
    let before_frag = url.split_once('#').map_or(url, |(head, _)| head);
    let uri = http::Uri::try_from(before_frag).ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let authority = uri.authority()?;
    let host = authority.host().to_ascii_lowercase();
    let port = authority
        .port_u16()
        .filter(|&p| !((scheme == "http" && p == 80) || (scheme == "https" && p == 443)));
    let path = uri.path();
    let path = if path.is_empty() { "/" } else { path };

    let mut out = String::with_capacity(before_frag.len() + 1);
    out.push_str(&scheme);
    out.push_str("://");
    out.push_str(&host);
    if let Some(p) = port {
        use std::fmt::Write as _;
        let _ = write!(out, ":{p}");
    }
    out.push_str(path);
    if let Some(query) = uri.query() {
        out.push('?');
        out.push_str(query);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_check_targets() {
        let cases: &[(&str, WebTargetKind, u32)] = &[
            ("https://example.com", WebTargetKind::Panel, 0),
            ("HTTPS://Example.COM/docs?q=1#top", WebTargetKind::Panel, 0),
            ("https://1.1.1.1/dns", WebTargetKind::Panel, 0),
            (
                "http://localhost:3000/app",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://LOCALHOST/app",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://devbox:8080/",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://printer.local/status",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://127.0.0.1:4000/test",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://192.168.1.5/",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://10.0.0.2:8080/",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://[::1]:8080/",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            (
                "http://[fe80::1]/",
                WebTargetKind::Panel,
                WEB_CHECK_FLAG_NOT_SECURE,
            ),
            ("http://example.com/", WebTargetKind::Refused, 0),
            ("http://1.1.1.1/", WebTargetKind::Refused, 0),
            ("http://[2606:4700:4700::1111]/", WebTargetKind::Refused, 0),
            ("mailto:user@example.com", WebTargetKind::Os, 0),
            ("MAILTO:user@example.com?subject=hi", WebTargetKind::Os, 0),
            ("mailto:", WebTargetKind::Refused, 0),
            ("file:///etc/passwd", WebTargetKind::Refused, 0),
            ("data:text/html,hi", WebTargetKind::Refused, 0),
            ("blob:https://example.com/1", WebTargetKind::Refused, 0),
            ("javascript:alert(1)", WebTargetKind::Refused, 0),
            ("about:blank", WebTargetKind::Refused, 0),
            ("ftp://example.com/file", WebTargetKind::Refused, 0),
            ("zoommtg://zoom.us/join", WebTargetKind::Refused, 0),
            ("https://user:pass@example.com/", WebTargetKind::Refused, 0),
            (
                "https://good.example@evil.example/",
                WebTargetKind::Refused,
                0,
            ),
            (
                "https://evil.example\\@good.example/",
                WebTargetKind::Refused,
                0,
            ),
            ("https://example.com/with space", WebTargetKind::Refused, 0),
            ("https://example.com/\x01", WebTargetKind::Refused, 0),
            ("https:///no-host", WebTargetKind::Refused, 0),
            ("https://", WebTargetKind::Refused, 0),
            ("https://example.com/%ZZ", WebTargetKind::Refused, 0),
            ("https://example.com/café", WebTargetKind::Refused, 0),
        ];
        for &(url, expected_target, expected_flags) in cases {
            let got = check_web_url(url);
            assert_eq!(got.target, expected_target, "target mismatch for {url}");
            assert_eq!(got.flags, expected_flags, "flags mismatch for {url}");
        }

        // Exact 8 KiB allowed, 8 KiB + 1 refused.
        let prefix = "https://example.com/";
        let exact = format!("{prefix}{}", "a".repeat(WEB_URL_MAX_BYTES - prefix.len()));
        assert_eq!(exact.len(), WEB_URL_MAX_BYTES);
        assert_eq!(check_web_url(&exact).target, WebTargetKind::Panel);

        let over = format!("{exact}b");
        assert_eq!(over.len(), WEB_URL_MAX_BYTES + 1);
        assert_eq!(check_web_url(&over).target, WebTargetKind::Refused);
    }

    #[test]
    fn web_check_host_range() {
        let cases = [
            (
                "https://developer.mozilla.org/en-US/docs",
                "developer.mozilla.org",
            ),
            ("https://Example.COM:8443/path", "Example.COM"),
            ("http://[::1]:8080/page", "[::1]"),
            (
                "https://xn--bcher-kva.example/book",
                "xn--bcher-kva.example",
            ),
        ];
        for (url, expected_host) in cases {
            let got = check_web_url(url);
            assert_eq!(got.target, WebTargetKind::Panel);
            let slice = &url[got.host_offset..got.host_offset + got.host_len];
            assert_eq!(slice, expected_host);
            let uri = http::Uri::try_from(url).unwrap();
            assert_eq!(slice, uri.host().unwrap());
        }
    }

    #[test]
    fn normalize_web_url_rules() {
        assert_eq!(
            normalize_web_url("HTTPS://Example.COM:443"),
            Some("https://example.com/".to_owned())
        );
        assert_eq!(
            normalize_web_url("https://example.com:443/docs?q=1#sec"),
            Some("https://example.com/docs?q=1".to_owned())
        );
        assert_eq!(
            normalize_web_url("http://LOCALHOST:80/a#b"),
            Some("http://localhost/a".to_owned())
        );
        assert_eq!(
            normalize_web_url("http://127.0.0.1:8080/a?x=1#y"),
            Some("http://127.0.0.1:8080/a?x=1".to_owned())
        );
        assert_eq!(normalize_web_url("mailto:a@b.c"), None);
        assert_eq!(normalize_web_url("http://example.com/"), None);
    }
}
