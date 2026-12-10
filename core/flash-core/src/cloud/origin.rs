//! Cloud API and website origin resolution and validation.
//!
//! A build carries production origins only when it is built with `FLASH_CLOUD_ORIGIN` set (an
//! official release); a build from source without it, a fork included, never talks to a Flash
//! server unless developer mode names a development origin.

use flash_http::proxy::is_loopback_host;

/// A validated URL origin (`scheme`, `host`, optional non-default `port`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Origin {
    /// `"https"` or (for loopback development servers only) `"http"`.
    pub scheme: String,
    /// Lowercased host name or bare IP literal (without IPv6 brackets).
    pub host: String,
    /// Effective TCP port (443 for https, 80 for http, or an explicit port).
    pub port: u16,
}

impl Origin {
    /// Formats the canonical origin (`scheme://host[:port]`), omitting the scheme's default port.
    #[must_use]
    pub fn canonical(&self) -> String {
        let host_part = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let default_port = if self.scheme == "https" { 443 } else { 80 };
        if self.port == default_port {
            format!("{}://{host_part}", self.scheme)
        } else {
            format!("{}://{host_part}:{}", self.scheme, self.port)
        }
    }

    /// Returns true if `url` has the exact same scheme, host, and effective port as this origin.
    #[must_use]
    pub fn matches_url(&self, url: &str) -> bool {
        let Some((scheme, rest)) = url.split_once("://") else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case(&self.scheme) {
            return false;
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return false;
        }
        let Some((host, port)) = parse_authority(authority, &self.scheme) else {
            return false;
        };
        host == self.host && port == self.port
    }
}

/// Active origins for API, website, and store assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudOrigins {
    /// API server origin (`POST /oauth/*`, `GET /v1/account`, `POST /v1/store/submissions`).
    pub api: Origin,
    /// Website origin (`<site>/device`, `<site>/account`).
    pub site: Origin,
    /// Store asset origin (`GET /store/index`, `GET /store/blobs/<sha256>`).
    pub store: Origin,
    /// True when resolved from the developer-mode `[cloud] origin` setting.
    pub is_development: bool,
}

/// The production origins as the build environment gave them, read at compile time.
///
/// `FLASH_CLOUD_ORIGIN` names the website and is the default for the other two;
/// `FLASH_CLOUD_API_ORIGIN` and `FLASH_CLOUD_STORE_ORIGIN` name the API and the store assets when
/// they live on their own hosts. Without `FLASH_CLOUD_ORIGIN` the build has no production origins.
pub const BUILD_ORIGINS: BuildOrigins = BuildOrigins {
    site: option_env!("FLASH_CLOUD_ORIGIN"),
    api: option_env!("FLASH_CLOUD_API_ORIGIN"),
    store: option_env!("FLASH_CLOUD_STORE_ORIGIN"),
};

/// Raw production origin values a build was given, before validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BuildOrigins {
    /// Website origin; when absent or empty the build has no production origins at all.
    pub site: Option<&'static str>,
    /// API origin; the website origin when absent or empty.
    pub api: Option<&'static str>,
    /// Store asset origin; the website origin when absent or empty.
    pub store: Option<&'static str>,
}

impl BuildOrigins {
    /// The production origins, or `None` when no website origin was given or any given value is not
    /// a plain `https://<host>[:port]` origin: a malformed release build stays offline rather than
    /// guessing a server.
    #[must_use]
    pub fn resolve(&self) -> Option<CloudOrigins> {
        let site = parse_production_origin(non_empty(self.site)?)?;
        let api = match non_empty(self.api) {
            Some(raw) => parse_production_origin(raw)?,
            None => site.clone(),
        };
        let store = match non_empty(self.store) {
            Some(raw) => parse_production_origin(raw)?,
            None => site.clone(),
        };
        Some(CloudOrigins {
            api,
            site,
            store,
            is_development: false,
        })
    }
}

fn non_empty(raw: Option<&'static str>) -> Option<&'static str> {
    raw.filter(|value| !value.trim().is_empty())
}

/// A production origin is an `https` origin; loopback `http` is for development servers only. One
/// trailing slash is accepted, since a site address is often written with it.
fn parse_production_origin(raw: &str) -> Option<Origin> {
    let trimmed = raw.trim();
    parse_development_origin(trimmed.strip_suffix('/').unwrap_or(trimmed))
        .ok()
        .filter(|origin| origin.scheme == "https")
}

/// Validates the `[cloud] origin` setting value. Empty string is allowed (disables dev origin).
pub fn validate_development_origin_setting(raw: &str) -> Result<(), &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    parse_development_origin(trimmed).map(|_| ())
}

/// Parses a non-empty development origin (`https://<host>[:port]`, or `http://` on loopback only).
pub fn parse_development_origin(raw: &str) -> Result<Origin, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("origin must not be empty");
    }
    let Some((scheme_raw, rest)) = trimmed.split_once("://") else {
        return Err("origin must start with https:// or loopback http://");
    };
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err("origin scheme must be https or loopback http");
    }
    if rest.contains('@') {
        return Err("origin must not contain userinfo");
    }
    if rest.contains(['/', '?', '#']) {
        return Err("origin must not contain a path, query, or fragment");
    }
    let (host, port) =
        parse_authority(rest, &scheme).ok_or("origin must have a valid host and port")?;
    if scheme == "http" && !is_loopback_host(&host) {
        return Err("plain http origin is allowed only for localhost, 127.0.0.1, or [::1]");
    }
    Ok(Origin { scheme, host, port })
}

/// Computes the active origins from `developer_mode`, `[cloud] origin` and the build's origins.
#[must_use]
pub fn active_origins(developer_mode: bool, dev_origin_raw: &str) -> Option<CloudOrigins> {
    resolve_origins(developer_mode, dev_origin_raw, &BUILD_ORIGINS)
}

/// [`active_origins`] over the given build origins: a development origin in developer mode wins,
/// then the build's production origins.
#[must_use]
pub fn resolve_origins(
    developer_mode: bool,
    dev_origin_raw: &str,
    build: &BuildOrigins,
) -> Option<CloudOrigins> {
    if developer_mode
        && !dev_origin_raw.trim().is_empty()
        && let Ok(origin) = parse_development_origin(dev_origin_raw)
    {
        return Some(CloudOrigins {
            api: origin.clone(),
            site: origin.clone(),
            store: origin,
            is_development: true,
        });
    }
    build.resolve()
}

fn parse_authority(authority: &str, scheme: &str) -> Option<(String, u16)> {
    if authority.is_empty() || authority.chars().any(char::is_whitespace) {
        return None;
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    if let Some(rest) = authority.strip_prefix('[') {
        let (ipv6, after) = rest.split_once(']')?;
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return None;
        }
        let port = if after.is_empty() {
            default_port
        } else {
            let p: u16 = after.strip_prefix(':')?.parse().ok()?;
            if p == 0 {
                return None;
            }
            p
        };
        return Some((ipv6.to_ascii_lowercase(), port));
    }
    let (host, port) = if let Some((h, p_str)) = authority.rsplit_once(':') {
        if h.contains(':') {
            return None;
        }
        let p: u16 = p_str.parse().ok()?;
        if p == 0 {
            return None;
        }
        (h, p)
    } else {
        (authority, default_port)
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
    {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}
