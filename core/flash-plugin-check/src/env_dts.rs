//! Generates `flash/env.d.ts` from a plugin's `plugin.json` settings and checks for staleness.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use flash_plugin_protocol::manifest::{Manifest, Setting, SettingKind};

use crate::rules::Finding;
use crate::sdk_ts::needs_tsc;

const ENV_DTS_HEADER: &str = "// Written by `flash sdk` from plugin.json. Do not edit; run `flash sdk` again after changing settings.\n";

/// Generates the contents of `flash/env.d.ts` for `manifest`, in manifest setting order.
#[must_use]
pub fn generate_env_dts(manifest: &Manifest) -> String {
    let mut out = String::from(ENV_DTS_HEADER);
    if manifest.settings.is_empty() {
        out.push_str("export interface PluginSettings {}\n");
        return out;
    }
    out.push_str("export interface PluginSettings {\n");
    for setting in &manifest.settings {
        let key = format_ts_property_key(&setting.key);
        let optional = if setting.required || setting.default.is_some() {
            ""
        } else {
            "?"
        };
        let ts_type = setting_ts_type(setting);
        let _ = writeln!(out, "  readonly {key}{optional}: {ts_type};");
    }
    out.push_str("}\n");
    out
}

/// Checks `<folder>/flash/env.d.ts` against [`generate_env_dts`] for TypeScript Node plugins.
#[must_use]
pub fn check_env_dts(folder: &Path, manifest: &Manifest) -> Option<Finding> {
    if !needs_tsc(manifest) {
        return None;
    }
    let want = generate_env_dts(manifest);
    let path = folder.join("flash").join("env.d.ts");
    match fs::read(&path) {
        Ok(bytes) if bytes == want.as_bytes() => None,
        Ok(_) => Some(Finding::warning(
            "sdk/env-stale",
            "flash/env.d.ts",
            0,
            0,
            "differs from plugin.json; run `flash sdk`",
        )),
        Err(_) => Some(Finding::warning(
            "sdk/env-stale",
            "flash/env.d.ts",
            0,
            0,
            "missing from flash/; run `flash sdk`",
        )),
    }
}

fn setting_ts_type(setting: &Setting) -> String {
    match setting.kind {
        SettingKind::Text | SettingKind::Secret => "string".to_owned(),
        SettingKind::Number => "number".to_owned(),
        SettingKind::Toggle => "boolean".to_owned(),
        SettingKind::Choice => {
            let Some(choices) = &setting.choices else {
                return "string".to_owned();
            };
            if choices.is_empty() {
                return "string".to_owned();
            }
            choices
                .iter()
                .map(|c| quote_ts_string(c))
                .collect::<Vec<_>>()
                .join(" | ")
        }
    }
}

fn format_ts_property_key(key: &str) -> String {
    if is_ts_identifier(key) {
        key.to_owned()
    } else {
        quote_ts_string(key)
    }
}

fn is_ts_identifier(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let first_ok = first.is_ascii_alphabetic() || first == '_' || first == '$';
    first_ok && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn quote_ts_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}
