//! Privacy, sensitivity filtering, and bounded sanitization for browser tab context.
//!
//! Never logs URLs, titles, or page content.

/// Hard byte cap for cached or returned page Markdown (16 KiB).
pub const MAX_TAB_MARKDOWN_BYTES: usize = 16 * 1024;
/// Hard byte cap for URL strings accepted over the bridge.
pub const MAX_TAB_URL_BYTES: usize = 4096;
/// Hard byte cap for tab titles accepted over the bridge.
pub const MAX_TAB_TITLE_BYTES: usize = 512;

/// Built-in sensitive domains (password managers, identity/SSO providers, banking & payments)
/// excluded from automatic tab context and page Markdown extraction.
pub const DEFAULT_SENSITIVE_DOMAINS: &[&str] = &[
    "1password.com",
    "1password.eu",
    "1password.ca",
    "bitwarden.com",
    "vault.bitwarden.com",
    "vault.bitwarden.eu",
    "lastpass.com",
    "dashlane.com",
    "keepersecurity.com",
    "proton.me",
    "account.proton.me",
    "accounts.google.com",
    "login.microsoftonline.com",
    "login.live.com",
    "appleid.apple.com",
    "idmsa.apple.com",
    "okta.com",
    "auth0.com",
    "duo.com",
    "duosecurity.com",
    "paypal.com",
    "stripe.com",
    "dashboard.stripe.com",
    "chase.com",
    "bankofamerica.com",
    "wellsfargo.com",
    "citi.com",
    "capitalone.com",
    "americanexpress.com",
    "usbank.com",
    "hsbc.com",
    "barclays.co.uk",
    "revolut.com",
    "wise.com",
    "vanguard.com",
    "fidelity.com",
    "schwab.com",
    "coinbase.com",
    "kraken.com",
    "binance.com",
];

const INTERNAL_SCHEMES: &[&str] = &[
    "chrome://",
    "chrome-extension://",
    "edge://",
    "brave://",
    "arc://",
    "opera://",
    "vivaldi://",
    "about:",
    "moz-extension://",
    "safari-web-extension://",
    "file://",
    "view-source:",
    "data:",
    "javascript:",
    "blob:",
];

/// Extracts a normalized lowercase hostname from a URL or domain pattern.
#[must_use]
pub fn extract_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let after_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    if authority.is_empty() {
        return None;
    }
    // Strip optional userinfo (`user:pass@host`).
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if host_port.starts_with('[') {
        host_port
            .strip_prefix('[')
            .and_then(|s| s.split(']').next())
            .unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let clean = host
        .trim_start_matches("*.")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if clean.is_empty() || clean.len() > 253 {
        return None;
    }
    if !clean
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
    {
        return None;
    }
    Some(clean)
}

/// Returns `true` if `url` uses an internal browser or non-web scheme.
#[must_use]
pub fn is_internal_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if INTERNAL_SCHEMES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    !(lower.starts_with("http://") || lower.starts_with("https://"))
}

/// Returns `true` if `host` equals `domain` or is a subdomain of `domain`.
#[must_use]
pub fn host_matches_domain(host: &str, domain: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let d = domain
        .trim()
        .trim_start_matches("*.")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if h.is_empty() || d.is_empty() {
        return false;
    }
    h == d || (h.len() > d.len() && h.ends_with(&d) && h.as_bytes()[h.len() - d.len() - 1] == b'.')
}

/// Returns a static blocked reason when a tab URL is internal or matches a built-in/user
/// sensitive domain; returns `None` when the URL is eligible for context.
#[must_use]
pub fn blocked_reason_for_url(
    url: &str,
    user_sensitive_domains: &[String],
) -> Option<&'static str> {
    if is_internal_url(url) {
        return Some("internal_url");
    }
    let host = extract_host(url)?;
    if DEFAULT_SENSITIVE_DOMAINS
        .iter()
        .any(|d| host_matches_domain(&host, d))
    {
        return Some("sensitive_domain");
    }
    for raw in user_sensitive_domains {
        let Some(norm) = extract_host(raw) else {
            continue;
        };
        if host_matches_domain(&host, &norm) {
            return Some("sensitive_domain");
        }
    }
    None
}

/// Truncates `text` to at most `max_bytes` on a UTF-8 character boundary.
#[must_use]
pub fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// Sanitizes and caps extracted page Markdown to `MAX_TAB_MARKDOWN_BYTES`.
#[must_use]
pub fn sanitize_markdown(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect();
    truncate_utf8_bytes(cleaned.trim(), MAX_TAB_MARKDOWN_BYTES)
}
