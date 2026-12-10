//! Pure-Rust offline cURL and URL inspector with automatic secret redaction.

use std::fmt::Write as _;

/// Redaction placeholder used for all sensitive header/auth/query values.
pub const REDACTED: &str = "[REDACTED]";

/// Sensitive header name fragments always redacted by default.
const SENSITIVE_HEADER_FRAGS: &[&str] = &[
    "AUTHORIZATION",
    "COOKIE",
    "API-KEY",
    "APIKEY",
    "TOKEN",
    "SECRET",
    "PASS",
    "SESSION",
    "KEY",
];

/// Sensitive query parameter name fragments always redacted by default.
const SENSITIVE_QUERY_FRAGS: &[&str] = &[
    "TOKEN", "KEY", "SECRET", "PASS", "AUTH", "SIG", "CRED", "JWT",
];

/// One parsed and redacted HTTP header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedHeader {
    /// Header name.
    pub name: String,
    /// Header value (`[REDACTED]` when sensitive).
    pub value: String,
    /// True when the value was masked.
    pub redacted: bool,
}

/// One decoded and sorted query parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedQueryParam {
    /// Percent-decoded parameter name.
    pub name: String,
    /// Percent-decoded parameter value (`[REDACTED]` when sensitive).
    pub value: String,
    /// True when the value was masked.
    pub redacted: bool,
}

/// Privacy-safe summary of a request body (never exposes raw body values).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodySummary {
    /// Raw byte length of the body payload.
    pub byte_len: usize,
    /// Sorted top-level JSON object keys if the body is a JSON object.
    pub json_keys: Vec<String>,
}

/// Complete offline inspection result for a `curl` command or URL.
#[derive(Clone, Debug)]
pub struct InspectedRequest {
    /// HTTP method (`GET`, `POST`, etc.).
    pub method: String,
    /// URL scheme (`http` or `https`).
    pub scheme: String,
    /// Host (and optional port), with any `user:pass@` stripped.
    pub host: String,
    /// Path component (always starts with `/`).
    pub path: String,
    /// Clean URL with query string and embedded auth stripped (`scheme://host/path`).
    pub clean_url: String,
    /// Sorted, percent-decoded query parameters (sensitive values redacted).
    pub query_params: Vec<ParsedQueryParam>,
    /// Redacted headers (including `Authorization: [REDACTED]` for `-u`).
    pub headers: Vec<ParsedHeader>,
    /// Optional body summary (byte size + JSON top-level keys only).
    pub body: Option<BodySummary>,
}

impl InspectedRequest {
    /// Generates a safe `fetch(...)` snippet with redacted sensitive headers and no raw secrets.
    #[must_use]
    pub fn format_fetch_snippet(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "fetch(\"{}\", {{", self.clean_url);
        let _ = writeln!(out, "  method: \"{}\",", self.method);
        if !self.headers.is_empty() {
            let _ = writeln!(out, "  headers: {{");
            for h in &self.headers {
                let _ = writeln!(out, "    \"{}\": \"{}\",", h.name, h.value);
            }
            let _ = writeln!(out, "  }},");
        }
        if let Some(body) = &self.body {
            if body.json_keys.is_empty() {
                let _ = writeln!(out, "  body: \"/* {} bytes redacted */\",", body.byte_len);
            } else {
                let keys = body.json_keys.join(", ");
                let _ = writeln!(
                    out,
                    "  body: JSON.stringify({{ /* keys: {keys} ({} bytes) */ }}),",
                    body.byte_len
                );
            }
        }
        out.push_str("});");
        out
    }

    /// Generates a complete redacted inspection report for clipboard export.
    #[must_use]
    pub fn format_report(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Flash Offline HTTP/cURL Report");
        let _ = writeln!(out, "Method:    {}", self.method);
        let _ = writeln!(out, "Clean URL: {}", self.clean_url);
        let _ = writeln!(
            out,
            "Target:    {}://{}  path={}",
            self.scheme, self.host, self.path
        );
        if !self.query_params.is_empty() {
            let _ = writeln!(out, "Query Params ({}):", self.query_params.len());
            for q in &self.query_params {
                let _ = writeln!(out, "  {} = {}", q.name, q.value);
            }
        }
        if !self.headers.is_empty() {
            let _ = writeln!(out, "Headers ({}):", self.headers.len());
            for h in &self.headers {
                let _ = writeln!(out, "  {}: {}", h.name, h.value);
            }
        }
        if let Some(body) = &self.body {
            if body.json_keys.is_empty() {
                let _ = writeln!(out, "Body: {} bytes (redacted)", body.byte_len);
            } else {
                let _ = writeln!(
                    out,
                    "Body: {} bytes, JSON keys: {}",
                    body.byte_len,
                    body.json_keys.join(", ")
                );
            }
        }
        out.trim_end().to_owned()
    }
}

struct RawCurlParts {
    method: Option<String>,
    headers: Vec<ParsedHeader>,
    raw_body: Option<String>,
    url_token: Option<String>,
}

fn parse_curl_tokens(tokens: &[String]) -> RawCurlParts {
    let is_curl = tokens[0].eq_ignore_ascii_case("curl");
    let mut method: Option<String> = None;
    let mut headers: Vec<ParsedHeader> = Vec::new();
    let mut raw_body: Option<String> = None;
    let mut url_token: Option<String> = None;
    let mut has_user_auth = false;

    let mut i = usize::from(is_curl);
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        match tok {
            "-X" | "--request" if i + 1 < tokens.len() => {
                method = Some(tokens[i + 1].trim().to_ascii_uppercase());
                i += 2;
                continue;
            }
            "-H" | "--header" if i + 1 < tokens.len() => {
                if let Some(parsed) = parse_header_line(&tokens[i + 1]) {
                    headers.push(parsed);
                }
                i += 2;
                continue;
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-urlencode"
                if i + 1 < tokens.len() =>
            {
                raw_body = Some(tokens[i + 1].clone());
                i += 2;
                continue;
            }
            "-u" | "--user" => {
                has_user_auth = true;
                i += 2;
                continue;
            }
            _ if tok.starts_with('-') => {}
            _ if url_token.is_none()
                && (tok.starts_with("http://") || tok.starts_with("https://")) =>
            {
                url_token = Some(tok.to_owned());
            }
            _ => {}
        }
        i += 1;
    }

    if has_user_auth {
        headers.push(ParsedHeader {
            name: "Authorization".to_owned(),
            value: REDACTED.to_owned(),
            redacted: true,
        });
    }

    RawCurlParts {
        method,
        headers,
        raw_body,
        url_token,
    }
}

/// Parses a `curl ...` command or plain `http://`/`https://` URL completely offline.
///
/// # Errors
/// Returns an error when no valid `http://` or `https://` URL can be extracted.
pub fn inspect_input(raw: &str) -> Result<InspectedRequest, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty HTTP/cURL input".to_owned());
    }

    let tokens = shell_split(trimmed);
    if tokens.is_empty() {
        return Err("Empty HTTP/cURL input".to_owned());
    }

    let RawCurlParts {
        method,
        mut headers,
        raw_body,
        url_token,
    } = parse_curl_tokens(&tokens);

    let raw_url =
        url_token.ok_or_else(|| "Enter a curl command or an http:// / https:// URL".to_owned())?;
    let (scheme, host, path, mut query_params, had_url_auth) = parse_http_url(&raw_url)?;
    if had_url_auth
        && !headers
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case("Authorization"))
    {
        headers.push(ParsedHeader {
            name: "Authorization".to_owned(),
            value: REDACTED.to_owned(),
            redacted: true,
        });
    }

    query_params.sort_by(|a, b| a.name.cmp(&b.name));
    let final_method = method.unwrap_or_else(|| {
        if raw_body.is_some() {
            "POST".to_owned()
        } else {
            "GET".to_owned()
        }
    });
    let body = raw_body.map(|b| summarize_body(&b));
    let clean_url = format!("{scheme}://{host}{path}");

    Ok(InspectedRequest {
        method: final_method,
        scheme,
        host,
        path,
        clean_url,
        query_params,
        headers,
        body,
    })
}

fn parse_header_line(raw: &str) -> Option<ParsedHeader> {
    let (name_raw, val_raw) = raw.split_once(':')?;
    let name = name_raw.trim().to_owned();
    if name.is_empty() {
        return None;
    }
    let sensitive = is_sensitive_header(&name);
    let value = if sensitive {
        REDACTED.to_owned()
    } else {
        val_raw.trim().to_owned()
    };
    Some(ParsedHeader {
        name,
        value,
        redacted: sensitive,
    })
}

fn is_sensitive_header(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    SENSITIVE_HEADER_FRAGS
        .iter()
        .any(|frag| upper.contains(frag))
}

fn is_sensitive_query(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    SENSITIVE_QUERY_FRAGS
        .iter()
        .any(|frag| upper.contains(frag))
}

type ParsedUrlParts = (String, String, String, Vec<ParsedQueryParam>, bool);

fn parse_http_url(raw: &str) -> Result<ParsedUrlParts, String> {
    let (scheme, rest) = if let Some(r) = raw.strip_prefix("https://") {
        ("https".to_owned(), r)
    } else if let Some(r) = raw.strip_prefix("http://") {
        ("http".to_owned(), r)
    } else {
        return Err("Only http:// and https:// URLs are supported".to_owned());
    };

    // Drop fragment `#...` first.
    let no_frag = rest.split_once('#').map_or(rest, |(a, _)| a);
    let (authority_and_path, query_part) = no_frag
        .split_once('?')
        .map_or((no_frag, None), |(a, q)| (a, Some(q)));

    let (authority_raw, path_raw) = authority_and_path
        .find('/')
        .map_or((authority_and_path, "/"), |idx| {
            (&authority_and_path[..idx], &authority_and_path[idx..])
        });

    let (host, had_auth) = authority_raw
        .rsplit_once('@')
        .map_or((authority_raw, false), |(_, h)| (h, true));
    if host.is_empty() {
        return Err("URL is missing a host".to_owned());
    }

    let mut params = Vec::new();
    if let Some(qs) = query_part {
        for pair in qs.split('&').filter(|p| !p.is_empty()) {
            let (k_raw, v_raw) = pair.split_once('=').unwrap_or((pair, ""));
            let name = percent_decode_query(k_raw);
            let sensitive = is_sensitive_query(&name);
            let value = if sensitive {
                REDACTED.to_owned()
            } else {
                percent_decode_query(v_raw)
            };
            params.push(ParsedQueryParam {
                name,
                value,
                redacted: sensitive,
            });
        }
    }

    Ok((
        scheme,
        host.to_owned(),
        path_raw.to_owned(),
        params,
        had_auth,
    ))
}

fn percent_decode_query(input: &str) -> String {
    let plus_spaces = input.replace('+', " ");
    percent_encoding::percent_decode_str(&plus_spaces)
        .decode_utf8_lossy()
        .into_owned()
}

fn summarize_body(raw_body: &str) -> BodySummary {
    let byte_len = raw_body.len();
    let mut json_keys = Vec::new();
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw_body)
    {
        json_keys = map.keys().cloned().collect();
        json_keys.sort();
    }
    BodySummary {
        byte_len,
        json_keys,
    }
}

/// Minimal shell-style tokenizer supporting single quotes, double quotes, and backslash escapes.
fn shell_split(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
        } else if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\'
                && let Some(&next) = chars.peek()
                && matches!(next, '"' | '\\' | '$' | '`')
            {
                current.push(chars.next().unwrap_or(ch));
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '\'' => in_single = true,
                '"' => in_double = true,
                '\\' => {
                    if let Some(next) = chars.next()
                        && next != '\n'
                    {
                        current.push(next);
                    }
                }
                c if c.is_whitespace() => {
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(ch),
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}
