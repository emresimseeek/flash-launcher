//! Pure address-bar text-to-URL parser used when reading the active tab from a Windows
//! browser address bar.
//!
//! Nothing here reads disk, opens sockets, or logs input text or hosts.

use crate::error::Error;

use super::limits::MAX_URL_BYTES;
use super::readers::has_control_char;

/// Parses and normalizes address-bar text into an HTTP(S) URL.
///
/// Trims surrounding white space, accepts explicit `http://` or `https://` URLs with a valid
/// host as written, prepends `https://` to schemeless web hosts containing `.` or equal to
/// `localhost` (with optional port and path), and refuses search queries, internal browser schemes
/// (`chrome://`, `edge://`, `about:`, `file:`), empty text (`Error::NotFound`), or input over
/// 8,192 bytes (`Error::InvalidArgument`).
pub fn address_bar_url(text: &str) -> Result<String, Error> {
    if text.len() > MAX_URL_BYTES {
        return Err(Error::InvalidArgument { what: "text" });
    }
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) || has_control_char(trimmed) {
        return Err(Error::NotFound {
            what: "no web address",
        });
    }
    if let Some((scheme, rest)) = trimmed.split_once("://")
        && !scheme.contains(['/', '?', '#'])
    {
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return Err(Error::NotFound {
                what: "no web address",
            });
        }
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if !is_valid_url_authority(authority) {
            return Err(Error::NotFound {
                what: "no web address",
            });
        }
        return Ok(trimmed.to_owned());
    }

    let authority_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let head = &trimmed[..authority_end];
    if head.is_empty() {
        return Err(Error::NotFound {
            what: "no web address",
        });
    }
    if let Some((host, port)) = head.split_once(':') {
        if port.is_empty()
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err()
        {
            return Err(Error::NotFound {
                what: "no web address",
            });
        }
        if !is_valid_schemeless_host(host) {
            return Err(Error::NotFound {
                what: "no web address",
            });
        }
    } else if !is_valid_schemeless_host(head) {
        return Err(Error::NotFound {
            what: "no web address",
        });
    }

    Ok(format!("https://{trimmed}"))
}

fn is_valid_url_authority(authority: &str) -> bool {
    if authority.is_empty() || authority.contains('\\') {
        return false;
    }
    let host_part = authority.rsplit('@').next().unwrap_or(authority);
    if host_part.starts_with('[') {
        let Some(close) = host_part.find(']') else {
            return false;
        };
        let inner = &host_part[1..close];
        if inner.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let tail = &host_part[close + 1..];
        if let Some(port) = tail.strip_prefix(':') {
            return !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok();
        }
        return tail.is_empty();
    }
    let (host, port) = match host_part.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_part, None),
    };
    if host.is_empty() || host.contains(['[', ']', ':']) {
        return false;
    }
    if let Some(p) = port {
        return !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok();
    }
    true
}

fn is_valid_schemeless_host(host: &str) -> bool {
    if host.is_empty() || host.contains(['@', '[', ']', '\\', ':', ';', ',', '"', '\'', '<', '>']) {
        return false;
    }
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|c| !c.is_ascii() || c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::address_bar_url;
    use crate::error::ErrorKind;
    use crate::plugins::browsers::limits::MAX_URL_BYTES;

    #[test]
    fn address_bar_text_to_url() {
        let accepted = [
            ("github.com/x", "https://github.com/x"),
            ("https://a.b/c?d", "https://a.b/c?d"),
            ("http://a.b/c", "http://a.b/c"),
            ("  https://example.com/path\t\n", "https://example.com/path"),
            ("localhost:8080/x", "https://localhost:8080/x"),
            ("localhost", "https://localhost"),
            ("www.example.com", "https://www.example.com"),
            ("127.0.0.1:8080/test", "https://127.0.0.1:8080/test"),
            (
                "  github.com/emresimseeek/flash ",
                "https://github.com/emresimseeek/flash",
            ),
            (
                "web.archive.org/web/https://example.com",
                "https://web.archive.org/web/https://example.com",
            ),
            (
                "example.com/?next=https://foo.com",
                "https://example.com/?next=https://foo.com",
            ),
            (
                "example.com?next=https://foo.com",
                "https://example.com?next=https://foo.com",
            ),
            (
                "example.com#https://foo.com",
                "https://example.com#https://foo.com",
            ),
        ];
        for (input, want) in accepted {
            assert_eq!(address_bar_url(input).unwrap(), want, "{input:?}");
        }

        let not_found = [
            "",
            "   ",
            "search words",
            "flash app",
            "chrome://settings",
            "edge://settings/profiles",
            "about:blank",
            "file:///C:/x",
            "file:/C:/x",
            "blob:https://example.com/123",
            "ftp://example.com/a",
            "mailto:user@example.com",
            "foo/https://example.com",
            "https://",
            "http:///path",
            "localhost:",
            "example.com:99999",
            ".hidden",
            "trailing.",
            "a..b",
            "/relative/path",
        ];
        for input in not_found {
            assert_eq!(
                address_bar_url(input).unwrap_err().kind(),
                ErrorKind::NotFound,
                "{input:?}"
            );
        }

        let too_long = format!("https://example.com/{}", "a".repeat(MAX_URL_BYTES));
        assert!(too_long.len() > MAX_URL_BYTES);
        let at_cap = format!("https://example.com/{}", "a".repeat(MAX_URL_BYTES - 20));
        assert_eq!(at_cap.len(), MAX_URL_BYTES);
        assert_eq!(address_bar_url(&at_cap).unwrap(), at_cap);
        let over_cap = format!("{at_cap}x");
        assert_eq!(over_cap.len(), MAX_URL_BYTES + 1);
        assert_eq!(
            address_bar_url(&over_cap).unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
    }
}
