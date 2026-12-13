//! Core-owned Flash Browser Extension (`[browser]`) settings schema.
//!
//! Appended as a late section after `[mcp]` so no earlier setting index shifts. Distinct from
//! existing `[browsers]` (which configures local browser history/bookmarks indexing).

use crate::abi::SettingKind;
use crate::browser_bridge::ALLOWED_TAB_MATCH_MODES;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_SENSITIVE_DOMAINS: usize = 64;
const MAX_DOMAIN_BYTES: usize = 253;

/// The `[browser]` section for the Flash Browser Extension, Native Messaging bridge,
/// Focus website blocking, Quicklink tab matching, and `@browser` / `{browser-tab}` context.
pub const BROWSER_EXTENSION_SCHEMA: Schema = Schema {
    section: "browser",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Enable the Flash Browser Extension loopback bridge and tab context features.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "allow_page_content",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Allow on-demand sanitized page Markdown extraction for @browser and {browser-tab:markdown}.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "allow_incognito_context",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Allow reading URL, title, and page content from incognito/private browser windows.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "focus_website_blocking",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Automatically push active Flash Focus website rules to connected browser extensions.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "prefer_existing_tab_match",
            kind: SettingKind::String,
            default: "\"origin_path\"",
            doc: "Tab matching rule for Quicklinks Prefer Existing Tab: \"exact\", \"origin_path\", or \"host\".",
            check: Some(check_tab_match_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "sensitive_domains",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Additional domains excluded from browser tab context and page Markdown extraction.",
            check: Some(check_sensitive_domains),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_tab_match_mode(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_TAB_MATCH_MODES.contains(&s) => Ok(()),
        _ => Err("must be \"exact\", \"origin_path\", or \"host\""),
    }
}

fn check_sensitive_domains(val: &Value) -> Result<(), &'static str> {
    let Some(list) = val.as_array() else {
        return Err("sensitive_domains must be a list of domain strings");
    };
    if list.len() > MAX_SENSITIVE_DOMAINS {
        return Err("sensitive_domains allows at most 64 domains");
    }
    for item in list {
        let Some(entry) = item.as_str() else {
            return Err("each sensitive domain must be a non-empty single-line hostname");
        };
        let trimmed = entry.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_DOMAIN_BYTES
            || trimmed.chars().any(char::is_control)
        {
            return Err("each sensitive domain must be a non-empty single-line hostname");
        }
    }
    Ok(())
}
