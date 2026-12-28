//! Thin typed facade over `Core::setting_get`, `Core::setting_set`, and `Core::setting_descriptors`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use flash_core::Core;
use flash_core::settings::SettingDescriptor;

use crate::settings::toml_frag;

pub struct SettingStore {
    core: Arc<Core>,
    descriptors: HashMap<String, &'static SettingDescriptor>,
}

impl SettingStore {
    pub fn new(core: Arc<Core>) -> Self {
        let descriptors = core.setting_descriptors().into_iter().collect();
        Self { core, descriptors }
    }

    pub fn describe(&self, key: &str) -> Option<&'static SettingDescriptor> {
        self.descriptors.get(key).copied()
    }

    pub fn get_raw(&self, key: &str) -> Option<String> {
        self.core
            .setting_get(key)
            .ok()
            .or_else(|| self.describe(key).map(|d| d.default.to_owned()))
    }

    pub fn set_raw(&self, key: &str, value: &str) -> Result<(), String> {
        self.core.setting_set(key, value).map_err(|e| e.to_string())
    }

    pub fn get_string(&self, key: &str) -> String {
        self.get_raw(key)
            .and_then(|raw| toml_frag::decode_string(&raw))
            .or_else(|| {
                self.describe(key)
                    .and_then(|d| toml_frag::decode_string(d.default))
            })
            .unwrap_or_default()
    }

    pub fn set_string(&self, key: &str, value: &str) -> Result<(), String> {
        self.set_raw(key, &toml_frag::encode_string(value))
    }

    pub fn get_bool(&self, key: &str) -> bool {
        self.get_raw(key)
            .and_then(|raw| toml_frag::decode_bool(&raw))
            .or_else(|| {
                self.describe(key)
                    .and_then(|d| toml_frag::decode_bool(d.default))
            })
            .unwrap_or(false)
    }

    pub fn set_bool(&self, key: &str, value: bool) -> Result<(), String> {
        self.set_raw(key, if value { "true" } else { "false" })
    }

    pub fn get_int(&self, key: &str) -> i64 {
        self.get_raw(key)
            .and_then(|raw| toml_frag::decode_int(&raw))
            .or_else(|| {
                self.describe(key)
                    .and_then(|d| toml_frag::decode_int(d.default))
            })
            .unwrap_or(0)
    }

    pub fn set_int(&self, key: &str, value: i64) -> Result<(), String> {
        self.set_raw(key, &value.to_string())
    }

    pub fn get_string_list(&self, key: &str) -> Vec<String> {
        self.get_raw(key)
            .and_then(|raw| toml_frag::decode_string_list(&raw))
            .or_else(|| {
                self.describe(key)
                    .and_then(|d| toml_frag::decode_string_list(d.default))
            })
            .unwrap_or_default()
    }

    pub fn set_string_list(&self, key: &str, items: &[String]) -> Result<(), String> {
        self.set_raw(key, &toml_frag::encode_string_list(items))
    }

    pub fn get_string_map(&self, key: &str) -> BTreeMap<String, String> {
        self.get_raw(key)
            .and_then(|raw| toml_frag::decode_string_map(&raw))
            .or_else(|| {
                self.describe(key)
                    .and_then(|d| toml_frag::decode_string_map(d.default))
            })
            .unwrap_or_default()
    }

    pub fn set_string_map(&self, key: &str, map: &BTreeMap<String, String>) -> Result<(), String> {
        self.set_raw(key, &toml_frag::encode_string_map(map))
    }
}
