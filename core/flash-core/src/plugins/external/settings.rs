//! External plugin settings: validation, TOML fragment conversion, and effective-settings evaluation.

use std::fmt;
use std::sync::Arc;

use flash_plugin_protocol::manifest::{Manifest, Setting, SettingKind};
use serde_json::{Map, Value as JsonValue};

use crate::abi::{
    MAX_SETTING_VALUE_BYTES, PLUGIN_SETTING_FLAG_MISSING, PLUGIN_SETTING_FLAG_REQUIRED,
    PLUGIN_SETTING_FLAG_SECRET_PROVIDED, PLUGIN_SETTING_FLAG_STORED,
    PLUGIN_SETTING_FLAG_STORED_INVALID, PluginSettingKind,
};
use crate::error::Error;
use crate::lists_plugin::PluginSettingItem;
use crate::settings::{Table, Value as TomlValue};

use super::secrets::PluginSecretsView;

/// Effective settings map with secret values redacted in `Debug`.
#[derive(Clone, Default)]
pub struct RedactedSettings {
    /// Effective JSON values sent to the plugin.
    pub map: Arc<Map<String, JsonValue>>,
    /// Keys whose values must be printed as `***` in `Debug`.
    pub secret_keys: Vec<String>,
}

impl fmt::Debug for RedactedSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut ds = f.debug_map();
        for (k, v) in self.map.iter() {
            if self.secret_keys.iter().any(|s| s == k) {
                ds.entry(&"***", &"***");
            } else {
                ds.entry(k, v);
            }
        }
        ds.finish()
    }
}

/// Result of evaluating a plugin's manifest against its stored TOML table and RAM secrets.
#[derive(Clone)]
pub struct EvaluatedSettings {
    /// Effective settings sent in `start.settings` and `settingsChanged`.
    pub effective: RedactedSettings,
    /// Per-setting records for `flash_plugin_settings`.
    pub records: Vec<PluginSettingItem>,
    /// Title of the first missing required setting, if any (drives `NEEDS_SETUP`).
    pub first_missing_title: Option<String>,
    /// Provided non-empty secret values for developer-mode plugin log masking.
    pub secret_values: Vec<String>,
}

impl fmt::Debug for EvaluatedSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EvaluatedSettings")
            .field("effective", &self.effective)
            .field("records", &self.records)
            .field("first_missing_title", &self.first_missing_title)
            .field(
                "secret_values",
                &format_args!("[{} redacted: ***]", self.secret_values.len()),
            )
            .finish()
    }
}

/// Converts a core TOML [`TomlValue`] into a [`JsonValue`] for [`Setting::accepts`].
#[must_use]
pub fn toml_to_json(val: &TomlValue) -> Option<JsonValue> {
    match val {
        TomlValue::String(s) => Some(JsonValue::String(s.clone())),
        TomlValue::Integer(i) => Some(JsonValue::Number((*i).into())),
        TomlValue::Float(f) => serde_json::Number::from_f64(*f).map(JsonValue::Number),
        TomlValue::Boolean(b) => Some(JsonValue::Bool(*b)),
        TomlValue::Array(_) | TomlValue::Table(_) | TomlValue::Datetime(_) => None,
    }
}

/// Formats a [`JsonValue`] as a canonical TOML value fragment.
#[must_use]
pub fn json_to_toml_fragment(val: &JsonValue) -> String {
    match val {
        JsonValue::String(s) => toml_edit::Value::from(s.as_str()).to_string(),
        JsonValue::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        JsonValue::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Parses a single TOML value fragment and returns both its `toml_edit::Value` and `serde_json::Value`.
pub fn parse_setting_fragment(fragment: &str) -> Result<(toml_edit::Value, JsonValue), Error> {
    if fragment.len() > MAX_SETTING_VALUE_BYTES {
        return Err(Error::InvalidArgument { what: "value" });
    }
    let edit: toml_edit::Value = fragment
        .parse()
        .map_err(|_| Error::InvalidArgument { what: "value" })?;
    let toml_val = TomlValue::from_edit(&edit);
    let json_val = toml_to_json(&toml_val).ok_or(Error::InvalidArgument { what: "value" })?;
    Ok((edit, json_val))
}

/// Evaluates all declared settings of `manifest` against `stored` (`[plugin_settings."<id>"]`) and
/// `secrets` (RAM secrets provided by the app).
#[must_use]
pub fn evaluate_plugin_settings(
    manifest: &Manifest,
    stored: Option<&Table>,
    secrets: Option<&PluginSecretsView>,
    secrets_enabled: bool,
) -> EvaluatedSettings {
    let mut effective_map = Map::new();
    let mut records = Vec::with_capacity(manifest.settings.len());
    let mut first_missing_title: Option<String> = None;
    let mut secret_values = Vec::new();
    let mut secret_keys = Vec::new();

    for desc in &manifest.settings {
        let mut flags = if desc.required {
            PLUGIN_SETTING_FLAG_REQUIRED
        } else {
            0
        };
        let stored_raw = stored.and_then(|t| t.get(&desc.key));
        let default_fragment = desc.default.as_ref().map_or_default(json_to_toml_fragment);

        if desc.kind == SettingKind::Secret {
            secret_keys.push(desc.key.clone());
            if stored_raw.is_some() {
                flags |= PLUGIN_SETTING_FLAG_STORED_INVALID;
            }
            let answer = if secrets_enabled {
                secrets.and_then(|s| s.get(&desc.key))
            } else {
                Some(None)
            };
            match answer {
                Some(Some(secret_val)) => {
                    flags |= PLUGIN_SETTING_FLAG_SECRET_PROVIDED;
                    effective_map
                        .insert(desc.key.clone(), JsonValue::String(secret_val.to_owned()));
                    secret_values.push(secret_val.to_owned());
                }
                Some(None) if desc.required => {
                    flags |= PLUGIN_SETTING_FLAG_MISSING;
                    first_missing_title.get_or_insert_with(|| desc.title.clone());
                }
                Some(None) | None => {}
            }
            records.push(build_record(desc, flags, String::new(), default_fragment));
            continue;
        }

        let effective_val = match stored_raw {
            Some(raw) => {
                if let Some(valid) = toml_to_json(raw).filter(|j| desc.accepts(j).is_ok()) {
                    flags |= PLUGIN_SETTING_FLAG_STORED;
                    Some(valid)
                } else {
                    flags |= PLUGIN_SETTING_FLAG_STORED_INVALID;
                    desc.default.clone()
                }
            }
            None => desc.default.clone(),
        };

        let value_fragment = if let Some(val) = effective_val {
            let frag = json_to_toml_fragment(&val);
            effective_map.insert(desc.key.clone(), val);
            frag
        } else {
            if desc.required {
                flags |= PLUGIN_SETTING_FLAG_MISSING;
                first_missing_title.get_or_insert_with(|| desc.title.clone());
            }
            String::new()
        };

        records.push(build_record(desc, flags, value_fragment, default_fragment));
    }

    EvaluatedSettings {
        effective: RedactedSettings {
            map: Arc::new(effective_map),
            secret_keys,
        },
        records,
        first_missing_title,
        secret_values,
    }
}

fn build_record(
    desc: &Setting,
    flags: u32,
    value: String,
    default_value: String,
) -> PluginSettingItem {
    let choices = desc.choices.as_ref().map_or_default(|c| c.join("\n"));
    PluginSettingItem {
        kind: PluginSettingKind::from_protocol(desc.kind),
        flags,
        key: desc.key.clone(),
        title: desc.title.clone(),
        description: desc.description.clone().unwrap_or_default(),
        placeholder: desc.placeholder.clone().unwrap_or_default(),
        value,
        default_value,
        choices,
    }
}
