//! Compiled-in OAuth provider registration table and custom registration descriptors.
//!
//! One home for every provider's endpoints, flow kind, redirect rules, scope separator, API hosts,
//! and manage-access links. Production client IDs remain `None` until launch-prep sets and pins
//! them.

use flash_types::oauth_relay::RelayProvider;

/// Public client IDs for a Flash-registered OAuth app per environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistrationIds {
    /// Client ID used only in developer mode before launch-prep.
    pub development: Option<&'static str>,
    /// Client ID used in shipped builds; `None` until launch-prep.
    pub production: Option<&'static str>,
}

/// Authorization flow used by a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    /// Authorization code flow with PKCE SHA-256.
    CodePkce,
    /// Authorization code flow without PKCE (Notion).
    CodeNoPkce,
    /// RFC 8628 device authorization grant (GitHub).
    Device,
}

/// How client authentication is performed on token and revoke calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientAuth {
    /// Public client with no client secret.
    None,
    /// Confidential client proxied through Flash's stateless API relay.
    Relay(RelayProvider),
}

/// Loopback redirect mode for browser code flows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectMode {
    /// `http://127.0.0.1:<port>/oauth/<id>`, IPv4 only.
    LoopbackIpv4,
    /// `http://localhost:<port>/oauth/<id>`, bound on `127.0.0.1` and `[::1]` when available.
    LocalhostDualStack,
    /// No redirect listener (device flow).
    None,
}

/// Token endpoint response mapper shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyShape {
    /// Standard RFC 6749 section 5.1 / 5.2 JSON.
    Rfc6749,
    /// Slack `oauth.v2.access` (`ok`, `authed_user`).
    SlackV2,
}

/// Where the `client_id` comes from for a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientIdSource {
    /// Compiled-in Flash registration IDs.
    Flash(RegistrationIds),
    /// Provided by the user via a plugin `text` setting (Spotify).
    UserSetting,
    /// Provided by a community plugin manifest or its setting (`custom`).
    Custom,
}

/// Compiled-in OAuth provider registration entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registration {
    /// Stable registration identifier referenced in manifests and native owners.
    pub id: &'static str,
    /// Human-readable provider display name ("Spotify", "GitHub", ...).
    pub display_name: &'static str,
    /// Authorization flow kind.
    pub flow: FlowKind,
    /// Client ID source.
    pub client_id_source: ClientIdSource,
    /// Client authentication strategy.
    pub client_auth: ClientAuth,
    /// Loopback redirect mode.
    pub redirect: RedirectMode,
    /// Authorize URL (code flow) or device authorization URL (device flow).
    pub authorize_url: &'static str,
    /// Token exchange and refresh URL (empty for `custom`, direct or relay upstream for Flash rows).
    pub token_url: &'static str,
    /// Optional revocation endpoint URL.
    pub revoke_url: Option<&'static str>,
    /// Query parameter name for scopes (`"scope"` or `"user_scope"` for Slack).
    pub scope_param: &'static str,
    /// Separator used to join scopes (`" "` or `","`).
    pub scope_separator: &'static str,
    /// Extra fixed query parameters appended to the authorize URL.
    pub extra_authorize_params: &'static [(&'static str, &'static str)],
    /// Extra scopes automatically added by the engine when not already present.
    pub auto_scopes: &'static [&'static str],
    /// Token reply mapper shape.
    pub reply_shape: ReplyShape,
    /// Expected host for device-flow `verification_uri` validation.
    pub device_verification_host: Option<&'static str>,
    /// Provider page where the user can manually remove Flash's access.
    pub manage_url_template: Option<&'static str>,
    /// API hosts a plugin using this registration should declare in `permissions.network`.
    pub api_hosts: &'static [&'static str],
    /// Human-readable scope titles for review sheets (`(raw_scope, title)`).
    pub scope_titles: &'static [(&'static str, &'static str)],
}

/// Custom registration endpoints supplied by a community plugin manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomRegistration {
    /// HTTPS authorization endpoint URL.
    pub authorize_url: String,
    /// HTTPS token endpoint URL.
    pub token_url: String,
    /// Optional HTTPS revocation endpoint URL.
    pub revoke_url: Option<String>,
    /// Static client ID from manifest (empty if `clientIdSetting` is used).
    pub client_id: Option<String>,
    /// Scope separator (defaults to `" "`).
    pub scope_separator: String,
}

#[cfg(test)]
const NO_IDS: RegistrationIds = RegistrationIds {
    development: None,
    production: None,
};

const GOOGLE_CALENDAR_IDS: RegistrationIds = RegistrationIds {
    development: option_env!("FLASH_OAUTH_GOOGLE_CALENDAR_CLIENT_ID"),
    production: option_env!("FLASH_OAUTH_GOOGLE_CALENDAR_CLIENT_ID"),
};

/// Returns `true` when a Google Calendar OAuth client id was compiled into this build.
#[must_use]
pub const fn google_calendar_oauth_available() -> bool {
    GOOGLE_CALENDAR_IDS.development.is_some() || GOOGLE_CALENDAR_IDS.production.is_some()
}

const MICROSOFT_IDS: RegistrationIds = RegistrationIds {
    development: option_env!("FLASH_OAUTH_MICROSOFT_CLIENT_ID"),
    production: option_env!("FLASH_OAUTH_MICROSOFT_CLIENT_ID"),
};

const NOTION_IDS: RegistrationIds = RegistrationIds {
    development: option_env!("FLASH_OAUTH_NOTION_CLIENT_ID"),
    production: option_env!("FLASH_OAUTH_NOTION_CLIENT_ID"),
};

/// Optional build-time Google desktop OAuth client secret required by Google's token endpoint.
pub const GOOGLE_CALENDAR_CLIENT_SECRET: Option<&str> =
    option_env!("FLASH_OAUTH_GOOGLE_CALENDAR_CLIENT_SECRET");

/// All compiled-in OAuth registrations.
pub const REGISTRATIONS: &[Registration] = &[
    Registration {
        id: "google-calendar",
        display_name: "Google",
        flow: FlowKind::CodePkce,
        client_id_source: ClientIdSource::Flash(GOOGLE_CALENDAR_IDS),
        client_auth: ClientAuth::None,
        redirect: RedirectMode::LoopbackIpv4,
        authorize_url: "https://accounts.google.com/o/oauth2/v2/auth",
        token_url: "https://oauth2.googleapis.com/token",
        revoke_url: Some("https://oauth2.googleapis.com/revoke"),
        scope_param: "scope",
        scope_separator: " ",
        extra_authorize_params: &[],
        auto_scopes: &[],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: None,
        manage_url_template: Some("https://myaccount.google.com/permissions"),
        api_hosts: &["www.googleapis.com"],
        scope_titles: &[
            (
                "https://www.googleapis.com/auth/calendar.readonly",
                "read your calendars",
            ),
            (
                "https://www.googleapis.com/auth/calendar.events",
                "view and edit your calendar events",
            ),
        ],
    },
    Registration {
        id: "microsoft",
        display_name: "Microsoft",
        flow: FlowKind::CodePkce,
        client_id_source: ClientIdSource::Flash(MICROSOFT_IDS),
        client_auth: ClientAuth::None,
        redirect: RedirectMode::LoopbackIpv4,
        authorize_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        revoke_url: None,
        scope_param: "scope",
        scope_separator: " ",
        extra_authorize_params: &[],
        auto_scopes: &["offline_access"],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: None,
        manage_url_template: Some("https://account.live.com/consent/Manage"),
        api_hosts: &["graph.microsoft.com"],
        scope_titles: &[
            ("Calendars.ReadWrite", "read and edit your calendars"),
            ("Tasks.ReadWrite", "read and edit your tasks"),
            ("Contacts.Read", "read your contacts"),
        ],
    },
    Registration {
        id: "notion",
        display_name: "Notion",
        flow: FlowKind::CodeNoPkce,
        client_id_source: ClientIdSource::Flash(NOTION_IDS),
        client_auth: ClientAuth::Relay(RelayProvider::Notion),
        redirect: RedirectMode::LocalhostDualStack,
        authorize_url: "https://api.notion.com/v1/oauth/authorize",
        token_url: "https://api.notion.com/v1/oauth/token",
        revoke_url: Some("https://api.notion.com/v1/oauth/revoke"),
        scope_param: "scope",
        scope_separator: " ",
        extra_authorize_params: &[("owner", "user")],
        auto_scopes: &[],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: None,
        manage_url_template: Some("https://www.notion.so/my-integrations"),
        api_hosts: &["api.notion.com"],
        scope_titles: &[],
    },
    Registration {
        id: "custom",
        display_name: "Custom",
        flow: FlowKind::CodePkce,
        client_id_source: ClientIdSource::Custom,
        client_auth: ClientAuth::None,
        redirect: RedirectMode::LoopbackIpv4,
        authorize_url: "",
        token_url: "",
        revoke_url: None,
        scope_param: "scope",
        scope_separator: " ",
        extra_authorize_params: &[],
        auto_scopes: &[],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: None,
        manage_url_template: None,
        api_hosts: &[],
        scope_titles: &[],
    },
];

/// Test-only OAuth registrations retained strictly under `#[cfg(test)]` to exercise PKCE,
/// device-flow, user-client-id, and `SlackV2` reply-shape coverage without shipping retired presets.
#[cfg(test)]
const TEST_REGISTRATIONS: &[Registration] = &[
    Registration {
        id: "slack",
        display_name: "Slack",
        flow: FlowKind::CodePkce,
        client_id_source: ClientIdSource::Flash(NO_IDS),
        client_auth: ClientAuth::None,
        redirect: RedirectMode::LocalhostDualStack,
        authorize_url: "https://slack.com/oauth/v2/authorize",
        token_url: "https://slack.com/api/oauth.v2.access",
        revoke_url: Some("https://slack.com/api/auth.revoke"),
        scope_param: "user_scope",
        scope_separator: ",",
        extra_authorize_params: &[],
        auto_scopes: &[],
        reply_shape: ReplyShape::SlackV2,
        device_verification_host: None,
        manage_url_template: Some("https://slack.com/apps/manage"),
        api_hosts: &["slack.com"],
        scope_titles: &[("search:read", "search your workspace messages")],
    },
    Registration {
        id: "linear",
        display_name: "Linear",
        flow: FlowKind::CodePkce,
        client_id_source: ClientIdSource::Flash(NO_IDS),
        client_auth: ClientAuth::None,
        redirect: RedirectMode::LoopbackIpv4,
        authorize_url: "https://linear.app/oauth/authorize",
        token_url: "https://api.linear.app/oauth/token",
        revoke_url: Some("https://api.linear.app/oauth/revoke"),
        scope_param: "scope",
        scope_separator: ",",
        extra_authorize_params: &[],
        auto_scopes: &[],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: None,
        manage_url_template: Some("https://linear.app/settings/account/security"),
        api_hosts: &["api.linear.app"],
        scope_titles: &[("read", "read your issues and teams")],
    },
    Registration {
        id: "github",
        display_name: "GitHub",
        flow: FlowKind::Device,
        client_id_source: ClientIdSource::Flash(NO_IDS),
        client_auth: ClientAuth::None,
        redirect: RedirectMode::None,
        authorize_url: "https://github.com/login/device/code",
        token_url: "https://github.com/login/oauth/access_token",
        revoke_url: None,
        scope_param: "scope",
        scope_separator: " ",
        extra_authorize_params: &[],
        auto_scopes: &[],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: Some("github.com"),
        manage_url_template: Some(
            "https://github.com/settings/connections/applications/{client_id}",
        ),
        api_hosts: &["api.github.com"],
        scope_titles: &[(
            "repo",
            "read and change your public and private repositories",
        )],
    },
    Registration {
        id: "spotify",
        display_name: "Spotify",
        flow: FlowKind::CodePkce,
        client_id_source: ClientIdSource::UserSetting,
        client_auth: ClientAuth::None,
        redirect: RedirectMode::LoopbackIpv4,
        authorize_url: "https://accounts.spotify.com/authorize",
        token_url: "https://accounts.spotify.com/api/token",
        revoke_url: None,
        scope_param: "scope",
        scope_separator: " ",
        extra_authorize_params: &[],
        auto_scopes: &[],
        reply_shape: ReplyShape::Rfc6749,
        device_verification_host: None,
        manage_url_template: Some("https://www.spotify.com/account/apps/"),
        api_hosts: &["api.spotify.com"],
        scope_titles: &[
            ("user-read-playback-state", "read your playback"),
            ("user-modify-playback-state", "control playback"),
        ],
    },
];

impl Registration {
    /// Returns true if this row is a Flash-owned registration (restricted to first-party plugins
    /// and native features).
    #[must_use]
    pub const fn is_flash_owned(&self) -> bool {
        matches!(self.client_id_source, ClientIdSource::Flash(_))
    }

    /// Returns true if token exchange and revocation route through Flash's relay server.
    #[must_use]
    pub const fn is_relay(&self) -> bool {
        matches!(self.client_auth, ClientAuth::Relay(_))
    }

    /// Returns the redirect URI template without a port to show when the user registers their own
    /// app (for example `http://127.0.0.1/oauth/spotify`).
    #[must_use]
    pub fn setup_redirect_uri(&self) -> String {
        match self.redirect {
            RedirectMode::LoopbackIpv4 => format!("http://127.0.0.1/oauth/{}", self.id),
            RedirectMode::LocalhostDualStack => format!("http://localhost/oauth/{}", self.id),
            RedirectMode::None => String::new(),
        }
    }

    /// Returns the concrete redirect URI with the ephemeral port bound for an authorization.
    #[must_use]
    pub fn redirect_uri_for_port(&self, port: u16) -> String {
        match self.redirect {
            RedirectMode::LoopbackIpv4 => format!("http://127.0.0.1:{port}/oauth/{}", self.id),
            RedirectMode::LocalhostDualStack => {
                format!("http://localhost:{port}/oauth/{}", self.id)
            }
            RedirectMode::None => String::new(),
        }
    }

    /// Resolves the provider's manage-access URL, substituting `{client_id}` when present.
    #[must_use]
    pub fn manage_url(&self, client_id: Option<&str>) -> String {
        let Some(template) = self.manage_url_template else {
            return String::new();
        };
        if template.contains("{client_id}") {
            match client_id {
                Some(id) if !id.is_empty() => template.replace("{client_id}", id),
                _ => "https://github.com/settings/applications".to_owned(),
            }
        } else {
            template.to_owned()
        }
    }

    /// Looks up a human-readable title for `scope`, falling back to `scope` itself.
    #[must_use]
    pub fn scope_title<'a>(&self, scope: &'a str) -> &'a str {
        self.scope_titles
            .iter()
            .find(|(raw, _)| *raw == scope)
            .map_or(scope, |(_, title)| *title)
    }

    /// Resolves the Flash client ID for this build, returning `(client_id, is_development)`.
    ///
    /// When `override_active` is true (test source override), a synthetic test client ID is
    /// returned in development mode so fakes work without real provider IDs.
    #[must_use]
    pub fn resolve_flash_client_id(
        &self,
        developer_mode: bool,
        has_api_origin: bool,
        override_active: bool,
    ) -> Option<(&'static str, bool)> {
        let ClientIdSource::Flash(ids) = self.client_id_source else {
            return None;
        };
        if self.is_relay() && !has_api_origin && !override_active {
            return None;
        }
        if override_active {
            return Some(("flash-test-client", true));
        }
        if let Some(prod) = ids.production {
            return Some((prod, false));
        }
        if developer_mode {
            return ids.development.map(|dev| (dev, true));
        }
        None
    }

    /// Extracts the host of `authorize_url` for display in review sheets.
    #[must_use]
    pub fn authorize_host(&self) -> &str {
        url_host(self.authorize_url).unwrap_or("")
    }
}

/// Looks up a compiled-in registration by its id.
#[must_use]
pub fn registration_by_id(id: &str) -> Option<&'static Registration> {
    if let Some(found) = REGISTRATIONS.iter().find(|r| r.id == id) {
        return Some(found);
    }
    #[cfg(test)]
    if let Some(found) = TEST_REGISTRATIONS.iter().find(|r| r.id == id) {
        return Some(found);
    }
    None
}

/// Extracts the lowercased host from an `http://` or `https://` URL.
#[must_use]
pub fn url_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if let Some(stripped) = authority.strip_prefix('[') {
        let (ipv6, _) = stripped.split_once(']')?;
        return Some(ipv6);
    }
    Some(authority.split(':').next().unwrap_or(authority))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_flash_rows_are_inactive_without_dev_mode_or_prod_id() {
        for reg in REGISTRATIONS {
            if reg.is_flash_owned() {
                assert_eq!(reg.resolve_flash_client_id(false, true, false), None);
                assert_eq!(reg.resolve_flash_client_id(true, true, false), None);
                assert!(reg.resolve_flash_client_id(false, false, true).is_some());
            }
        }
    }

    #[test]
    fn spotify_uses_ipv4_loopback_not_localhost() {
        let spotify = registration_by_id("spotify").expect("spotify");
        assert_eq!(
            spotify.setup_redirect_uri(),
            "http://127.0.0.1/oauth/spotify"
        );
        assert_eq!(
            spotify.redirect_uri_for_port(51234),
            "http://127.0.0.1:51234/oauth/spotify"
        );
    }

    #[test]
    fn github_uses_device_flow_with_github_host() {
        let gh = registration_by_id("github").expect("github");
        assert_eq!(gh.flow, FlowKind::Device);
        assert_eq!(gh.device_verification_host, Some("github.com"));
        assert_eq!(
            gh.manage_url(Some("abc")),
            "https://github.com/settings/connections/applications/abc"
        );
    }

    #[test]
    fn scope_titles_cover_every_manifest_scope() {
        let manifests = [(
            "notion",
            include_str!("../../../../plugins/notion/plugin.json"),
        )];
        for (expected_reg, raw) in manifests {
            let doc: serde_json::Value = serde_json::from_str(raw).expect("valid plugin.json");
            let oauth = doc.get("oauth").expect("oauth block");
            let reg_id = oauth["registration"].as_str().expect("registration");
            assert_eq!(reg_id, expected_reg);
            let reg = registration_by_id(reg_id).expect("compiled-in registration");
            let scopes = oauth["scopes"].as_array().expect("scopes array");
            if reg_id != "notion" {
                assert!(!scopes.is_empty(), "{reg_id} declares scopes");
            }
            for scope_val in scopes {
                let scope = scope_val.as_str().expect("scope string");
                assert!(
                    reg.scope_titles
                        .iter()
                        .any(|(k, title)| *k == scope && !title.is_empty()),
                    "{reg_id} missing human scope title for {scope}"
                );
            }
        }
    }
}
