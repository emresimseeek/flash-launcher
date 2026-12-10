//! Validation rules for the manifest `oauth` block (`manifest/oauth-shape`,
//! `manifest/oauth-registration`, `manifest/oauth-hosts`, `oauth/api-host`).

use flash_plugin_protocol::manifest::{Manifest, SettingKind};

use crate::json_pos::ManifestPositions;
use crate::rules::Finding;

const MANIFEST_FILE: &str = "plugin.json";
const MAX_OAUTH_SCOPES: usize = 32;
const MAX_OAUTH_SCOPE_BYTES: usize = 256;
const MAX_CLIENT_ID_BYTES: usize = 128;

const FLASH_REGISTRATIONS: &[&str] = &["google-calendar", "microsoft", "notion"];

const ALL_REGISTRATIONS: &[&str] = &["google-calendar", "microsoft", "notion", "custom"];

fn api_hosts_for(reg_id: &str) -> &'static [&'static str] {
    match reg_id {
        "google-calendar" => &["www.googleapis.com"],
        "microsoft" => &["graph.microsoft.com"],
        "notion" => &["api.notion.com"],
        _ => &[],
    }
}

fn default_separator_for(_reg_id: &str) -> &'static str {
    " "
}

/// Checks all `oauth` manifest rules and appends positioned findings.
pub fn check_oauth_rules(
    manifest: &Manifest,
    include_warnings: bool,
    pos_map: &ManifestPositions,
    findings: &mut Vec<Finding>,
) {
    let Some(oauth) = &manifest.oauth else {
        return;
    };
    let pos = pos_map.top_or_start("oauth");

    let reg = oauth.registration.as_str();
    if !ALL_REGISTRATIONS.contains(&reg) {
        findings.push(Finding::error(
            "manifest/oauth-registration",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "unknown oauth registration",
        ));
        return;
    }

    if FLASH_REGISTRATIONS.contains(&reg) && !is_first_party_plugin(&manifest.id) {
        findings.push(Finding::error(
            "manifest/oauth-registration",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "Flash's own OAuth registrations are restricted to first-party plugins",
        ));
    }

    if reg != "custom" && oauth.custom.is_some() {
        findings.push(Finding::error(
            "manifest/oauth-registration",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "oauth.custom is allowed only when registration is \"custom\"",
        ));
    }

    if reg == "custom" && oauth.custom.is_none() {
        findings.push(Finding::error(
            "manifest/oauth-registration",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "registration \"custom\" requires an oauth.custom object",
        ));
    }

    if let Some(key) = &oauth.client_id_setting {
        let valid_setting = manifest
            .settings
            .iter()
            .any(|s| s.key == *key && s.kind == SettingKind::Text);
        if !valid_setting {
            findings.push(Finding::error(
                "manifest/oauth-shape",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                "oauth.clientIdSetting must name a declared text setting",
            ));
        }
    }

    let sep = oauth
        .custom
        .as_ref()
        .map_or(default_separator_for(reg), |c| c.scope_separator.as_str());
    if sep.is_empty() || sep.len() > 4 || sep.bytes().any(|b| !(0x20..=0x7E).contains(&b)) {
        findings.push(Finding::error(
            "manifest/oauth-shape",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "oauth.custom.scopeSeparator must be 1 to 4 printable ASCII bytes",
        ));
    }

    check_scopes(reg, &oauth.scopes, sep, pos, findings);
    check_custom_block(manifest, oauth, pos, findings);
    if include_warnings {
        check_api_host_warnings(manifest, reg, pos, findings);
    }
}

fn check_custom_block(
    manifest: &Manifest,
    oauth: &flash_plugin_protocol::manifest::ManifestOAuth,
    pos: crate::json_pos::Pos,
    findings: &mut Vec<Finding>,
) {
    let Some(custom) = &oauth.custom else {
        return;
    };
    if oauth.client_id_setting.is_none() && custom.client_id.is_none() {
        findings.push(Finding::error(
            "manifest/oauth-registration",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "custom oauth requires either clientIdSetting or custom.clientId",
        ));
    }
    if let Some(cid) = &custom.client_id
        && !is_valid_client_id(cid)
    {
        findings.push(Finding::error(
            "manifest/oauth-shape",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "oauth.custom.clientId must be 1 to 128 printable ASCII bytes without spaces",
        ));
    }
    check_custom_endpoints(manifest, custom, pos, findings);
}

fn check_api_host_warnings(
    manifest: &Manifest,
    reg: &str,
    pos: crate::json_pos::Pos,
    findings: &mut Vec<Finding>,
) {
    let declared_hosts: Vec<&str> = manifest
        .permissions
        .as_ref()
        .map_or_default(|p| p.network.iter().map(String::as_str).collect());
    for &required_host in api_hosts_for(reg) {
        if !declared_hosts
            .iter()
            .any(|h| h.eq_ignore_ascii_case(required_host))
        {
            findings.push(Finding::warning(
                "oauth/api-host",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                format!(
                    "permissions.network does not declare {required_host}, which this OAuth registration calls"
                ),
            ));
        }
    }
}

fn check_scopes(
    reg: &str,
    scopes: &[String],
    sep: &str,
    pos: crate::json_pos::Pos,
    findings: &mut Vec<Finding>,
) {
    let allow_empty = reg == "notion";
    if (!allow_empty && scopes.is_empty()) || scopes.len() > MAX_OAUTH_SCOPES {
        findings.push(Finding::error(
            "manifest/oauth-shape",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "oauth.scopes must have 1 to 32 entries (empty allowed for notion)",
        ));
        return;
    }
    for scope in scopes {
        if scope.is_empty()
            || scope.len() > MAX_OAUTH_SCOPE_BYTES
            || !scope.bytes().all(|b| (0x21..=0x7E).contains(&b))
            || (!sep.is_empty() && scope.contains(sep))
        {
            findings.push(Finding::error(
                "manifest/oauth-shape",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                "each oauth scope must be 1 to 256 printable ASCII bytes without spaces or the scope separator",
            ));
            break;
        }
    }
}

fn check_custom_endpoints(
    manifest: &Manifest,
    custom: &flash_plugin_protocol::manifest::ManifestOAuthCustom,
    pos: crate::json_pos::Pos,
    findings: &mut Vec<Finding>,
) {
    let declared: Vec<&str> = manifest
        .permissions
        .as_ref()
        .map_or_default(|p| p.network.iter().map(String::as_str).collect());

    let urls: [(&str, Option<&str>); 3] = [
        ("authorize", Some(custom.authorize.as_str())),
        ("token", Some(custom.token.as_str())),
        ("revoke", custom.revoke.as_deref()),
    ];
    for (field, maybe_url) in urls {
        let Some(url) = maybe_url else {
            continue;
        };
        let Some(host) = extract_https_host(url) else {
            findings.push(Finding::error(
                "manifest/oauth-shape",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                format!("oauth.custom.{field} must be a valid https:// URL"),
            ));
            continue;
        };
        if !declared.iter().any(|h| h.eq_ignore_ascii_case(host)) {
            findings.push(Finding::error(
                "manifest/oauth-hosts",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                format!("oauth.custom.{field} host is not declared in permissions.network"),
            ));
        }
    }
}

fn extract_https_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = authority.split(':').next()?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return None;
    }
    Some(host)
}

fn is_first_party_plugin(id: &str) -> bool {
    id.split_once('/')
        .is_some_and(|(author, _)| author == "flash")
}

fn is_valid_client_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_CLIENT_ID_BYTES && s.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

#[cfg(test)]
mod tests {
    use flash_plugin_protocol::manifest::{
        Manifest, ManifestOAuth, ManifestOAuthCustom, Permissions, Setting, SettingKind,
    };

    use crate::json_pos::ManifestPositions;
    use crate::rules::Severity;

    use super::check_oauth_rules;

    fn base_manifest(id: &str, api: &str, oauth: ManifestOAuth) -> Manifest {
        Manifest {
            id: id.to_owned(),
            name: "Demo".to_owned(),
            version: "1.0.0".to_owned(),
            description: String::new(),
            author: "Test".to_owned(),
            api: api.to_owned(),
            platforms: None,
            keyword: Some("dm".to_owned()),
            icon: None,
            runtime: None,
            main: None,
            exec: None,
            permissions: Some(Permissions {
                network: vec!["api.spotify.com".to_owned()],
                local_network: None,
                system: Vec::new(),
                data: Vec::new(),
                files: Vec::new(),
                input: Vec::new(),
                measure: false,
            }),
            settings: vec![Setting {
                key: "client_id".to_owned(),
                kind: SettingKind::Text,
                title: "Client ID".to_owned(),
                default: None,
                choices: None,
                required: true,
                description: None,
                placeholder: None,
            }],
            menu_bar: None,
            oauth: Some(oauth),
            instant: false,
            window: None,
            commands: Vec::new(),
        }
    }

    #[test]
    fn rejects_third_party_flash_registration() {
        let m = base_manifest(
            "community/notion",
            "1.0",
            ManifestOAuth {
                registration: "notion".to_owned(),
                scopes: vec![],
                required: true,
                client_id_setting: None,
                custom: None,
            },
        );
        let mut findings = Vec::new();
        check_oauth_rules(&m, true, &ManifestPositions::scan("{}"), &mut findings);
        assert!(
            findings
                .iter()
                .any(|f| f.rule == "manifest/oauth-registration")
        );
        assert!(
            findings
                .iter()
                .any(|f| f.rule == "oauth/api-host" && f.severity == Severity::Warning)
        );
    }

    #[test]
    fn accepts_valid_custom_and_rejects_undeclared_custom_host() {
        let mut ok = base_manifest(
            "community/custom-ok",
            "1.0",
            ManifestOAuth {
                registration: "custom".to_owned(),
                scopes: vec!["read".to_owned()],
                required: true,
                client_id_setting: Some("client_id".to_owned()),
                custom: Some(ManifestOAuthCustom {
                    authorize: "https://api.example.com/auth".to_owned(),
                    token: "https://api.example.com/token".to_owned(),
                    revoke: None,
                    client_id: None,
                    scope_separator: " ".to_owned(),
                }),
            },
        );
        ok.permissions = Some(flash_plugin_protocol::manifest::Permissions {
            network: vec!["api.example.com".to_owned()],
            ..Default::default()
        });
        let mut findings = Vec::new();
        check_oauth_rules(&ok, true, &ManifestPositions::scan("{}"), &mut findings);
        assert!(findings.is_empty(), "{findings:?}");

        let bad_custom = base_manifest(
            "community/custom",
            "1.0",
            ManifestOAuth {
                registration: "custom".to_owned(),
                scopes: vec!["read".to_owned()],
                required: true,
                client_id_setting: Some("client_id".to_owned()),
                custom: Some(ManifestOAuthCustom {
                    authorize: "https://undeclared.example/auth".to_owned(),
                    token: "https://undeclared.example/token".to_owned(),
                    revoke: None,
                    client_id: None,
                    scope_separator: " ".to_owned(),
                }),
            },
        );
        let mut custom_findings = Vec::new();
        check_oauth_rules(
            &bad_custom,
            true,
            &ManifestPositions::scan("{}"),
            &mut custom_findings,
        );
        assert!(
            custom_findings
                .iter()
                .any(|f| f.rule == "manifest/oauth-hosts")
        );
    }
}
