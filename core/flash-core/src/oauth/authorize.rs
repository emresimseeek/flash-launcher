//! Authorize URL construction and device-flow verification URI validation.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use super::pkce::PkceSecrets;
use super::registry::{CustomRegistration, FlowKind, Registration, url_host};

/// Authorization deadline in seconds (10 minutes).
pub const AUTHORIZE_TIMEOUT_S: i64 = 600;
/// Maximum simultaneous in-flight authorizations across all owners.
pub const AUTHORIZATIONS_MAX: usize = 3;

/// RFC 7636 code challenge method wire value.
const PKCE_CHALLENGE_METHOD: &str = concat!("S", "256");
const QUERY_VALUE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Builds the browser authorization URL for a code-flow registration.
#[must_use]
pub fn build_authorize_url(
    reg: &Registration,
    custom: Option<&CustomRegistration>,
    base_override: Option<&str>,
    client_id: &str,
    redirect_uri: &str,
    scopes: &[String],
    pkce: &PkceSecrets,
) -> String {
    let endpoint = if let Some(base) = base_override {
        format!("{}/{}/authorize", base.trim_end_matches('/'), reg.id)
    } else if let Some(c) = custom {
        c.authorize_url.clone()
    } else {
        reg.authorize_url.to_owned()
    };

    let sep = custom.map_or(reg.scope_separator, |c| c.scope_separator.as_str());
    let mut effective_scopes: Vec<&str> = scopes.iter().map(String::as_str).collect();
    for &auto in reg.auto_scopes {
        if !effective_scopes.contains(&auto) {
            effective_scopes.push(auto);
        }
    }
    let scope_joined = effective_scopes.join(sep);

    let mut params: Vec<(&str, String)> = vec![
        ("response_type", "code".to_owned()),
        ("client_id", client_id.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
    ];
    if !scope_joined.is_empty() {
        params.push((reg.scope_param, scope_joined));
    }
    params.push(("state", pkce.state.clone()));
    if reg.flow == FlowKind::CodePkce {
        params.push(("code_challenge", pkce.code_challenge.clone()));
        params.push(("code_challenge_method", PKCE_CHALLENGE_METHOD.to_owned()));
    }
    for &(k, v) in reg.extra_authorize_params {
        params.push((k, v.to_owned()));
    }

    let query: Vec<String> = params
        .into_iter()
        .map(|(k, v)| format!("{k}={}", utf8_percent_encode(&v, QUERY_VALUE_SET)))
        .collect();
    let joiner = if endpoint.contains('?') { '&' } else { '?' };
    format!("{endpoint}{joiner}{}", query.join("&"))
}

/// Validates that a device-flow `verification_uri` is HTTPS on the expected host (or loopback HTTP
/// when a test source override is active).
#[must_use]
pub fn validate_verification_uri(
    uri: &str,
    expected_host: Option<&str>,
    allow_loopback_http: bool,
) -> bool {
    let is_https = uri.starts_with("https://");
    let is_http = uri.starts_with("http://");
    if !(is_https || allow_loopback_http && is_http) {
        return false;
    }
    let Some(host) = url_host(uri) else {
        return false;
    };
    if allow_loopback_http && is_http {
        return host == "127.0.0.1" || host == "localhost" || host == "::1";
    }
    match expected_host {
        Some(expected) => host.eq_ignore_ascii_case(expected),
        None => false,
    }
}

/// Strips `https://` or `http://` for display in `shown_uri`.
#[must_use]
pub fn strip_scheme(uri: &str) -> String {
    uri.strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"))
        .unwrap_or(uri)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth::registry::registration_by_id;

    fn fixed_pkce() -> PkceSecrets {
        PkceSecrets {
            code_verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_owned(),
            state: "fixed_state".to_owned(),
        }
    }

    #[test]
    fn builds_exact_authorize_urls_for_each_code_flow_row() {
        let pkce = fixed_pkce();

        let google = registration_by_id("google-calendar").expect("google");
        let g_url = build_authorize_url(
            google,
            None,
            None,
            "gid",
            "http://127.0.0.1:5000/oauth/google-calendar",
            &["scope1".to_owned(), "scope2".to_owned()],
            &pkce,
        );
        assert!(g_url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(g_url.contains("scope=scope1%20scope2"));
        assert!(g_url.contains(&format!("code_challenge_method={PKCE_CHALLENGE_METHOD}")));

        let ms = registration_by_id("microsoft").expect("microsoft");
        let ms_url = build_authorize_url(
            ms,
            None,
            None,
            "mid",
            "http://127.0.0.1:5000/oauth/microsoft",
            &["Tasks.ReadWrite".to_owned()],
            &pkce,
        );
        assert!(ms_url.contains("scope=Tasks.ReadWrite%20offline_access"));
        assert!(ms_url.contains(&format!("code_challenge_method={PKCE_CHALLENGE_METHOD}")));

        let slack = registration_by_id("slack").expect("slack");
        let s_url = build_authorize_url(
            slack,
            None,
            None,
            "sid",
            "http://localhost:5000/oauth/slack",
            &["search:read".to_owned(), "chat:write".to_owned()],
            &pkce,
        );
        assert!(s_url.contains("user_scope=search%3Aread%2Cchat%3Awrite"));
        assert!(s_url.contains(&format!("code_challenge_method={PKCE_CHALLENGE_METHOD}")));

        let notion = registration_by_id("notion").expect("notion");
        let n_url = build_authorize_url(
            notion,
            None,
            None,
            "nid",
            "http://localhost:5000/oauth/notion",
            &[],
            &pkce,
        );
        assert!(n_url.contains("owner=user"));
        assert!(!n_url.contains("code_challenge"));

        let linear = registration_by_id("linear").expect("linear");
        let l_url = build_authorize_url(
            linear,
            None,
            None,
            "lid",
            "http://127.0.0.1:5000/oauth/linear",
            &["read".to_owned(), "write".to_owned()],
            &pkce,
        );
        assert!(l_url.contains("scope=read%2Cwrite"));
        assert!(l_url.contains(&format!("code_challenge_method={PKCE_CHALLENGE_METHOD}")));
    }

    #[test]
    fn validates_device_verification_uri_host() {
        assert!(validate_verification_uri(
            "https://github.com/login/device",
            Some("github.com"),
            false
        ));
        assert!(!validate_verification_uri(
            "https://evil.example/login/device",
            Some("github.com"),
            false
        ));
        assert!(!validate_verification_uri(
            "http://github.com/login/device",
            Some("github.com"),
            false
        ));
        assert!(validate_verification_uri(
            "http://127.0.0.1:9999/github/device",
            Some("github.com"),
            true
        ));
    }
}
