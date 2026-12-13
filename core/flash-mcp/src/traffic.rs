//! Bounded, redacted daily JSONL traffic log (`<state>/traffic/YYYY-MM-DD.jsonl`) and Live Watch
//! tailer reader.
//!
//! Privacy invariant: sensitive keys and bearer/token patterns are ALWAYS redacted *before*
//! truncating to [`MAX_TRAFFIC_BODY_BYTES`] (`2048` bytes), so partial secrets are never leaked.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::{McpPaths, ensure_dir_secure};
use crate::token::now_iso8601;

/// Maximum serialized byte length for `args` or `response` previews in traffic JSONL.
pub const MAX_TRAFFIC_BODY_BYTES: usize = 2048;

const BUILTIN_SENSITIVE_KEYS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "authorization",
    "cookie",
    "credential",
    "private_key",
    "access_key",
    "refresh_token",
    "bearer",
    "session_id",
    "x-api-key",
];

/// Canonical `mcpgw` traffic capture mode (`"off"` or `"redacted"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    /// Traffic capture disabled; nothing written to `traffic/*.jsonl`.
    Off,
    /// Redact sensitive keys/tokens before truncating to 2048B (default).
    Redacted,
}

impl CaptureMode {
    /// Parses `"off"` or `"redacted"` (defaults to `Redacted`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Self::Off,
            _ => Self::Redacted,
        }
    }

    /// Wire string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Redacted => "redacted",
        }
    }
}

/// Canonical `mcpgw` traffic event written as one JSON line in `traffic/YYYY-MM-DD.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficEvent {
    /// ISO-8601 UTC timestamp.
    pub ts: String,
    /// Session identifier.
    #[serde(default)]
    pub session: String,
    /// Downstream client tag (`?client=<kind>`, e.g. `"claude-code"`, `"flash-ai"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// Gateway endpoint path (e.g. `"/s/github"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// Target MCP server name.
    pub server: String,
    /// Tool name when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Event kind: `list`, `call`, `resources`, `resource_templates`, `resource_read`, `prompts`,
    /// `prompt_get`, `complete`, `denied`, `drift`, `throttled`.
    pub kind: String,
    /// Round-trip duration in milliseconds.
    #[serde(default)]
    pub duration_ms: u64,
    /// True when the operation succeeded.
    #[serde(default)]
    pub ok: bool,
    /// Concise error message if `!ok`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Redacted, bounded tool arguments preview (`<= 2048` bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    /// Redacted, bounded tool response preview (`<= 2048` bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<String>,
}

/// Redacts sensitive JSON fields and secret tokens, then truncates to `max_bytes` UTF-8 bytes.
#[must_use]
pub fn redact_and_truncate_json(
    value: &Value,
    extra_patterns: &[String],
    max_bytes: usize,
) -> String {
    let redacted = redact_value(value, extra_patterns);
    let raw = serde_json::to_string(&redacted).unwrap_or_default();
    let scrubbed = scrub_inline_secrets(&raw, extra_patterns);
    truncate_utf8(&scrubbed, max_bytes)
}

/// Redacts inline secret tokens from a text string, then truncates to `max_bytes` UTF-8 bytes.
#[must_use]
pub fn redact_and_truncate_text(raw: &str, extra_patterns: &[String], max_bytes: usize) -> String {
    let scrubbed = scrub_inline_secrets(raw, extra_patterns);
    truncate_utf8(&scrubbed, max_bytes)
}

fn redact_value(value: &Value, extra_patterns: &[String]) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                if is_sensitive_key(k, extra_patterns) {
                    out.insert(k.clone(), Value::String("[REDACTED]".to_owned()));
                } else {
                    out.insert(k.clone(), redact_value(v, extra_patterns));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|item| redact_value(item, extra_patterns))
                .collect(),
        ),
        Value::String(s) => Value::String(scrub_inline_secrets(s, extra_patterns)),
        other => other.clone(),
    }
}

fn is_sensitive_key(key: &str, extra_patterns: &[String]) -> bool {
    let lower = key.to_ascii_lowercase();
    if BUILTIN_SENSITIVE_KEYS.iter().any(|k| lower.contains(k)) {
        return true;
    }
    extra_patterns
        .iter()
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .any(|p| lower.contains(&p))
}

fn scrub_inline_secrets(raw: &str, extra_patterns: &[String]) -> String {
    let mut s = raw.to_owned();
    for prefix in [
        "Bearer ",
        "bearer ",
        "sk-",
        "sk_live_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AIza",
    ] {
        s = mask_token_prefix(&s, prefix);
    }
    for pat in extra_patterns {
        let trimmed = pat.trim();
        if trimmed.len() >= 3 {
            s = s.replace(trimmed, "[REDACTED]");
        }
    }
    s
}

fn mask_token_prefix(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(prefix) {
        out.push_str(&rest[..idx]);
        if prefix.ends_with(' ') {
            out.push_str(prefix);
        }
        out.push_str("[REDACTED]");
        let after = &rest[idx + prefix.len()..];
        let skip = after
            .bytes()
            .take_while(|b| {
                b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=')
            })
            .count();
        rest = &after[skip..];
    }
    out.push_str(rest);
    out
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let suffix = "…[truncated]";
    if max_bytes <= suffix.len() {
        return s.chars().take(max_bytes).collect();
    }
    let budget = max_bytes - suffix.len();
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        if idx + ch.len_utf8() > budget {
            break;
        }
        end = idx + ch.len_utf8();
    }
    let mut out = String::with_capacity(end + suffix.len());
    out.push_str(&s[..end]);
    out.push_str(suffix);
    out
}

/// Appends one redacted [`TrafficEvent`] to `<state>/traffic/YYYY-MM-DD.jsonl` when `mode` is not
/// [`CaptureMode::Off`].
pub fn append_traffic_event(paths: &McpPaths, mode: CaptureMode, event: &TrafficEvent) {
    if mode == CaptureMode::Off {
        return;
    }
    let dir = paths.traffic_dir();
    if ensure_dir_secure(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{}.jsonl", today_utc_date()));
    let Ok(mut line) = serde_json::to_string(event) else {
        return;
    };
    line.push('\n');
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut file) = opts.open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Convenience builder for a timestamped [`TrafficEvent`].
#[must_use]
pub fn make_event(
    server: &str,
    client: Option<&str>,
    tool: Option<&str>,
    kind: &str,
    duration_ms: u64,
    ok: bool,
) -> TrafficEvent {
    TrafficEvent {
        ts: now_iso8601(),
        session: format!("pid-{}", std::process::id()),
        client: client.map(str::to_owned),
        endpoint: Some(format!("/s/{server}")),
        server: server.to_owned(),
        tool: tool.map(str::to_owned),
        kind: kind.to_owned(),
        duration_ms,
        ok,
        error: None,
        args: None,
        response: None,
    }
}

/// Reads the most recent `limit` traffic events (newest last) from `<state>/traffic/*.jsonl`,
/// optionally filtered by server, client, or kind.
#[must_use]
pub fn read_recent_traffic(
    paths: &McpPaths,
    limit: usize,
    server_filter: Option<&str>,
    client_filter: Option<&str>,
    kind_filter: Option<&str>,
) -> Vec<TrafficEvent> {
    let limit = limit.clamp(1, 500);
    let mut files = list_traffic_files(paths);
    files.sort();
    files.reverse();

    let mut matched = Vec::new();
    for file in files {
        let Ok(raw) = fs::read_to_string(&file) else {
            continue;
        };
        for line in raw.lines().rev() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(ev) = serde_json::from_str::<TrafficEvent>(trimmed) else {
                continue;
            };
            if let Some(sf) = server_filter.filter(|s| !s.is_empty())
                && ev.server != sf
            {
                continue;
            }
            if let Some(cf) = client_filter.filter(|s| !s.is_empty())
                && ev.client.as_deref() != Some(cf)
            {
                continue;
            }
            if let Some(kf) = kind_filter.filter(|s| !s.is_empty())
                && ev.kind != kf
            {
                continue;
            }
            matched.push(ev);
            if matched.len() >= limit {
                matched.reverse();
                return matched;
            }
        }
    }
    matched.reverse();
    matched
}

/// Counts total traffic lines in today's JSONL file (bounded scan for state counts).
#[must_use]
pub fn count_today_traffic(paths: &McpPaths) -> usize {
    let path = paths
        .traffic_dir()
        .join(format!("{}.jsonl", today_utc_date()));
    let Ok(raw) = fs::read_to_string(&path) else {
        return 0;
    };
    raw.lines().filter(|l| !l.trim().is_empty()).count()
}

/// Returns the current modification fingerprint `(file_count, total_bytes)` of `<state>/traffic`
/// so an active Live Watch tailer only notifies the UI when new events actually arrive.
#[must_use]
pub fn traffic_fingerprint(paths: &McpPaths) -> (usize, u64) {
    let files = list_traffic_files(paths);
    let mut total = 0_u64;
    for p in &files {
        if let Ok(meta) = fs::metadata(p) {
            total = total.saturating_add(meta.len());
        }
    }
    (files.len(), total)
}

fn list_traffic_files(paths: &McpPaths) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(paths.traffic_dir()) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jsonl"))
        .collect()
}

fn today_utc_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    jiff::Timestamp::from_second(secs).map_or_else(
        |_| "1970-01-01".to_owned(),
        |ts| {
            let iso = ts.to_string();
            iso.get(..10).unwrap_or("1970-01-01").to_owned()
        },
    )
}
