//! Calendar HTTP transport abstraction (production `FirstPartyClient` vs offline fixture folder).

use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_http::{
    FirstPartyClient, FirstPartyConfig, FirstPartyError, FirstPartyResponse, HttpTimeouts,
    ProxyChoice, is_icloud_caldav_partition,
};

use super::model::{CALENDAR_REPLY_BYTES, CalendarProvider, CalendarReason};

/// Connect timeout for calendar requests (10 s).
const CALENDAR_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Total request timeout for calendar requests (30 s).
const CALENDAR_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

/// Canonical API host for Google Calendar v3.
pub const GOOGLE_API_HOST: &str = "www.googleapis.com";
/// Canonical API host for Microsoft Graph.
pub const GRAPH_API_HOST: &str = "graph.microsoft.com";
/// Canonical root host for iCloud `CalDAV` discovery.
pub const ICLOUD_CALDAV_HOST: &str = "caldav.icloud.com";

/// Normalized transport error mapped directly to a [`CalendarReason`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError {
    pub reason: CalendarReason,
    /// True when the server returned a 3xx redirect (refused by `FirstPartyClient`).
    pub is_redirect: bool,
}

impl TransportError {
    #[must_use]
    pub const fn new(reason: CalendarReason) -> Self {
        Self {
            reason,
            is_redirect: false,
        }
    }
}

impl From<FirstPartyError> for TransportError {
    fn from(err: FirstPartyError) -> Self {
        let is_redirect = matches!(err, FirstPartyError::Server("unexpected redirect"));
        let reason = match err {
            FirstPartyError::Offline => CalendarReason::Offline,
            FirstPartyError::Proxy => CalendarReason::Proxy,
            FirstPartyError::ProxyAutoUnsupported => CalendarReason::ProxyAutoUnsupported,
            FirstPartyError::Tls => CalendarReason::Tls,
            FirstPartyError::Server(_) => CalendarReason::Server,
        };
        Self {
            reason,
            is_redirect,
        }
    }
}

/// Bounded HTTP response returned by a [`CalendarTransport`].
#[derive(Debug, Clone)]
pub struct CalendarHttpReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl CalendarHttpReply {
    /// Returns the first header value matching `name` (ASCII case-insensitive).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

impl From<FirstPartyResponse> for CalendarHttpReply {
    fn from(r: FirstPartyResponse) -> Self {
        Self {
            status: r.status,
            headers: r.headers,
            body: r.body,
        }
    }
}

/// Validates that `url` is an HTTPS URL targeting an allowed host for `provider`.
#[must_use]
pub fn is_allowed_provider_url(provider: CalendarProvider, url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if authority.is_empty() || authority.contains('@') || authority.starts_with('[') {
        return false;
    }
    let host = authority
        .split_once(':')
        .map_or(authority, |(h, _)| h)
        .to_ascii_lowercase();
    match provider {
        CalendarProvider::Google => host == GOOGLE_API_HOST,
        CalendarProvider::Microsoft => host == GRAPH_API_HOST,
        CalendarProvider::Icloud => host == ICLOUD_CALDAV_HOST || is_icloud_caldav_partition(&host),
    }
}

/// Transport seam for calendar providers: production `FirstPartyClient`, offline fixture folder,
/// or in-memory test double.
pub trait CalendarTransport: Send + Sync {
    /// Executes a `GET` request.
    fn get(
        &self,
        provider: CalendarProvider,
        url: &str,
        headers: &[(&str, &str)],
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError>;

    /// Executes a `WebDAV` `PROPFIND` or `REPORT` request.
    fn webdav(
        &self,
        provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError>;

    /// Executes a standard write request (`POST`, `PATCH`, `PUT`, or `DELETE`).
    fn send(
        &self,
        provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError>;
}

/// Production transport creating a fresh [`FirstPartyClient`] per request and dropping it on return.
pub struct LiveCalendarTransport {
    proxy: ProxyChoice,
    user_agent: String,
}

impl LiveCalendarTransport {
    /// Builds a live transport with `proxy` and `user_agent`.
    #[must_use]
    pub fn new(proxy: ProxyChoice, user_agent: String) -> Self {
        Self { proxy, user_agent }
    }

    fn build_client(&self, provider: CalendarProvider) -> Result<FirstPartyClient, TransportError> {
        let hosts = match provider {
            CalendarProvider::Google => vec![GOOGLE_API_HOST.to_owned()],
            CalendarProvider::Microsoft => vec![GRAPH_API_HOST.to_owned()],
            CalendarProvider::Icloud => vec![ICLOUD_CALDAV_HOST.to_owned()],
        };
        let cfg = FirstPartyConfig {
            hosts,
            allowed_port: None,
            allow_loopback_http: false,
            proxy: self.proxy.clone(),
            user_agent: self.user_agent.clone(),
            timeouts: HttpTimeouts {
                connect: CALENDAR_CONNECT_TIMEOUT,
                total: CALENDAR_TOTAL_TIMEOUT,
            },
        };
        match provider {
            CalendarProvider::Icloud => FirstPartyClient::new_webdav(cfg, true).map_err(Into::into),
            CalendarProvider::Google | CalendarProvider::Microsoft => {
                FirstPartyClient::new(cfg).map_err(Into::into)
            }
        }
    }
}

impl CalendarTransport for LiveCalendarTransport {
    fn get(
        &self,
        provider: CalendarProvider,
        url: &str,
        headers: &[(&str, &str)],
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        if !is_allowed_provider_url(provider, url) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        let client = self.build_client(provider)?;
        client
            .get_with_headers(url, "application/json", headers, max_body_bytes)
            .map(Into::into)
            .map_err(Into::into)
    }

    fn webdav(
        &self,
        provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        if provider != CalendarProvider::Icloud || !is_allowed_provider_url(provider, url) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        let client = self.build_client(provider)?;
        client
            .send_webdav(method, url, headers, body, max_body_bytes)
            .map(Into::into)
            .map_err(Into::into)
    }

    fn send(
        &self,
        provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        if !is_allowed_provider_url(provider, url) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        let client = self.build_client(provider)?;
        client
            .send_with_headers(method, url, headers, body, max_body_bytes)
            .map(Into::into)
            .map_err(Into::into)
    }
}

/// Offline fixture-folder transport driven by `flash_test_set_calendar_source`.
///
/// Looks up files under `<folder>/<provider>/`:
/// - `google/calendarList.json`, `google/events_<calendarId>.json` (or `google/events.json`)
/// - `microsoft/calendars.json`, `microsoft/events_<calendarId>.json` (or `microsoft/events.json`)
/// - `icloud/principal.xml`, `icloud/home.xml`, `icloud/calendars.xml`, `icloud/report_<cal>.xml`
///   (or `icloud/report.xml`), plus optional `<name>.status` file containing an HTTP status code.
pub struct FixtureCalendarTransport {
    root: PathBuf,
}

impl FixtureCalendarTransport {
    /// Creates a fixture transport rooted at `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn provider_dir(&self, provider: CalendarProvider) -> PathBuf {
        let sub = match provider {
            CalendarProvider::Google => "google",
            CalendarProvider::Microsoft => "microsoft",
            CalendarProvider::Icloud => "icloud",
        };
        self.root.join(sub)
    }

    fn read_fixture_file(
        path: &Path,
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        let status_path = path.with_extension("status");
        let status = std::fs::read_to_string(&status_path)
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(200);
        let body = std::fs::read(path).map_err(|_| TransportError::new(CalendarReason::Offline))?;
        if body.len() > max_body_bytes.min(CALENDAR_REPLY_BYTES) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        Ok(CalendarHttpReply {
            status,
            headers: Vec::new(),
            body,
        })
    }
}

impl CalendarTransport for FixtureCalendarTransport {
    fn get(
        &self,
        provider: CalendarProvider,
        url: &str,
        _headers: &[(&str, &str)],
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        if !is_allowed_provider_url(provider, url) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        let dir = self.provider_dir(provider);
        let candidate = match provider {
            CalendarProvider::Google => {
                if url.contains("/calendarList") {
                    dir.join("calendarList.json")
                } else {
                    let cal_id = extract_google_cal_id(url).unwrap_or("primary");
                    let specific = dir.join(format!("events_{}.json", sanitize_filename(cal_id)));
                    if specific.exists() {
                        specific
                    } else {
                        dir.join("events.json")
                    }
                }
            }
            CalendarProvider::Microsoft => {
                if url.contains("/calendarView") {
                    let cal_id = extract_graph_cal_id(url).unwrap_or("default");
                    let specific = dir.join(format!("events_{}.json", sanitize_filename(cal_id)));
                    if specific.exists() {
                        specific
                    } else {
                        dir.join("events.json")
                    }
                } else {
                    dir.join("calendars.json")
                }
            }
            CalendarProvider::Icloud => dir.join("get.ics"),
        };
        Self::read_fixture_file(&candidate, max_body_bytes)
    }

    fn webdav(
        &self,
        provider: CalendarProvider,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        if provider != CalendarProvider::Icloud || !is_allowed_provider_url(provider, url) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        let dir = self.provider_dir(provider);
        let body_str = std::str::from_utf8(body).unwrap_or("");
        let depth = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("Depth"))
            .map_or("", |(_, v)| *v);
        let candidate = if method == "PROPFIND" {
            if body_str.contains("current-user-principal") {
                dir.join("principal.xml")
            } else if body_str.contains("calendar-home-set") {
                dir.join("home.xml")
            } else if depth == "1" {
                dir.join("calendars.xml")
            } else {
                dir.join("propfind.xml")
            }
        } else {
            let tail = url
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("default");
            let specific = dir.join(format!("report_{}.xml", sanitize_filename(tail)));
            if specific.exists() {
                specific
            } else {
                dir.join("report.xml")
            }
        };
        let mut reply = Self::read_fixture_file(&candidate, max_body_bytes)?;
        if reply.status == 200 {
            reply.status = 207;
        }
        Ok(reply)
    }

    fn send(
        &self,
        provider: CalendarProvider,
        method: &str,
        url: &str,
        _headers: &[(&str, &str)],
        _body: Option<&[u8]>,
        max_body_bytes: usize,
    ) -> Result<CalendarHttpReply, TransportError> {
        if !is_allowed_provider_url(provider, url) {
            return Err(TransportError::new(CalendarReason::Server));
        }
        let provider_name = match provider {
            CalendarProvider::Google => "google",
            CalendarProvider::Microsoft => "microsoft",
            CalendarProvider::Icloud => "icloud",
        };
        let path_kind = classify_write_path(provider, method, url);
        let log_path = self.root.join("writes.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            use std::io::Write;
            let _ = writeln!(file, "{provider_name} {method} {path_kind}");
        }
        let dir = self.provider_dir(provider);
        let lower_method = method.to_ascii_lowercase();
        let override_body = dir.join(format!("write_{lower_method}.json"));
        let override_status = dir.join(format!("write_{lower_method}.status"));
        if override_body.exists() || override_status.exists() {
            let status = std::fs::read_to_string(&override_status)
                .ok()
                .and_then(|s| s.trim().parse::<u16>().ok())
                .unwrap_or(200);
            let body = std::fs::read(&override_body).unwrap_or_default();
            if body.len() > max_body_bytes.min(CALENDAR_REPLY_BYTES) {
                return Err(TransportError::new(CalendarReason::Server));
            }
            return Ok(CalendarHttpReply {
                status,
                headers: Vec::new(),
                body,
            });
        }
        let status = match method {
            "POST" | "PUT" => 201,
            "DELETE" => 204,
            _ => 200,
        };
        let headers = if provider == CalendarProvider::Icloud && method == "PUT" {
            vec![("etag".to_owned(), "\"fixture-etag-new\"".to_owned())]
        } else {
            Vec::new()
        };
        Ok(CalendarHttpReply {
            status,
            headers,
            body: Vec::new(),
        })
    }
}

fn classify_write_path(provider: CalendarProvider, method: &str, url: &str) -> &'static str {
    match provider {
        CalendarProvider::Google => {
            if method == "POST" {
                "events"
            } else {
                "event"
            }
        }
        CalendarProvider::Microsoft => {
            if url.ends_with("/accept") {
                "accept"
            } else if url.ends_with("/tentativelyAccept") {
                "tentativelyAccept"
            } else if url.ends_with("/decline") {
                "decline"
            } else if method == "POST" {
                "events"
            } else {
                "event"
            }
        }
        CalendarProvider::Icloud => "ics",
    }
}

fn extract_google_cal_id(url: &str) -> Option<&str> {
    let after = url.split("/calendars/").nth(1)?;
    after.split('/').next()
}

fn extract_graph_cal_id(url: &str) -> Option<&str> {
    let after = url.split("/me/calendars/").nth(1)?;
    after.split('/').next()
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
