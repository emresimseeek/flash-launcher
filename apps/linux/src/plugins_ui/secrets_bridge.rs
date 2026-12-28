//! Bridges external plugin secrets between `flash-core` and Freedesktop Secret Service.
//!
//! All D-Bus calls run off the GTK main thread. Neither secret values nor key names are logged.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use flash_core::Core;
use flash_core::abi::PluginSettingKind;
use flash_core::cloud::{HostServices, SECRET_KEY_BYTES, SecretReadResult};

use crate::panel::spawn_worker;
use crate::plugins_ui::decoders::decode_plugins;
use crate::secrets::{SecretServiceHost, describe_error};

/// Builds a deterministic ASCII Secret Service key fitting `SECRET_KEY_BYTES` (128).
pub fn secret_key(plugin_id: &str, key: &str) -> String {
    let raw = format!("plugin-secret:{plugin_id}:{key}");
    if raw.is_ascii() && raw.len() <= SECRET_KEY_BYTES {
        return raw;
    }
    // FNV-1a 128-bit split hash for non-ASCII or over-length ids/keys so lookups stay stable.
    let h1 = fnv1a_64(raw.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let h2 = fnv1a_64(raw.as_bytes(), 0x8422_2325_cbf2_9ce4);
    format!("plugin-secret-h:{h1:016x}{h2:016x}")
}

fn fnv1a_64(bytes: &[u8], seed: u64) -> u64 {
    let mut hash = seed;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Answers `Event::PluginSecretsWanted` off the GTK thread and tracks settled plugin ids.
#[derive(Clone, Default)]
pub struct PluginSecretsBridge {
    last_known_ids: Arc<Mutex<Option<HashSet<String>>>>,
}

impl PluginSecretsBridge {
    pub fn handle_secrets_wanted(&self, core: Arc<Core>, plugin_id: String) {
        spawn_worker("flash-plugin-secrets", move || {
            let Ok(raw) = core.plugin_settings(&plugin_id) else {
                return;
            };
            let settings = crate::plugins_ui::decoders::decode_plugin_settings(&raw);
            let host = SecretServiceHost::new();
            for setting in settings {
                if setting.kind != PluginSettingKind::Secret {
                    continue;
                }
                let k = secret_key(&plugin_id, &setting.key);
                let value = match host.secret_read(&k) {
                    SecretReadResult::Found(bytes) => String::from_utf8(bytes).unwrap_or_default(),
                    _ => String::new(),
                };
                if let Err(e) = core.plugin_secret_provide(&plugin_id, &setting.key, &value) {
                    crate::panel::report_core_error("plugin_secret_provide", &e);
                }
            }
        });
    }

    pub fn save_secret(
        core: Arc<Core>,
        plugin_id: String,
        key: String,
        value: String,
        on_done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        spawn_worker("flash-plugin-secret-save", move || {
            let host = SecretServiceHost::new();
            let k = secret_key(&plugin_id, &key);
            let store_res = if value.is_empty() {
                host.secret_delete(&k)
            } else {
                host.secret_write(&k, value.as_bytes())
            };
            if let Err((_, code)) = store_res {
                on_done(Err(describe_error(code).to_owned()));
                return;
            }
            let provide_res = core
                .plugin_secret_provide(&plugin_id, &key, &value)
                .map_err(|e| e.to_string());
            on_done(provide_res);
        });
    }

    pub fn remove_secrets(plugin_id: String, keys: Vec<String>) {
        if keys.is_empty() {
            return;
        }
        spawn_worker("flash-plugin-secret-rm", move || {
            let host = SecretServiceHost::new();
            let mut failed = None;
            for key in keys {
                if let Err((_, code)) = host.secret_delete(&secret_key(&plugin_id, &key)) {
                    failed = Some(code);
                }
            }
            if let Some(code) = failed {
                crate::panel::show_status_from_worker(format!(
                    "A secret of the removed plugin is still in the keyring: {}",
                    describe_error(code)
                ));
            }
        });
    }

    /// Updates the settled plugin id set whenever `Event::PluginsChanged` arrives.
    pub fn observe_plugins(&self, core: &Core) {
        let Ok(raw) = core.plugin_list() else {
            return;
        };
        let plugins = decode_plugins(&raw);
        let unsettled = plugins.iter().any(|p| {
            p.id.is_empty()
                || matches!(
                    p.state,
                    flash_core::abi::PluginState::Loading
                        | flash_core::abi::PluginState::Invalid
                        | flash_core::abi::PluginState::NeedsNewerFlash
                        | flash_core::abi::PluginState::Downloading
                        | flash_core::abi::PluginState::Changed
                        | flash_core::abi::PluginState::StartFailed
                )
        });
        if unsettled {
            return;
        }
        let current: HashSet<String> = plugins.into_iter().map(|p| p.id).collect();
        if let Ok(mut prev) = self.last_known_ids.lock() {
            *prev = Some(current);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_key_stays_ascii_and_bounded() {
        let short = secret_key("acme/demo", "api_key");
        assert_eq!(short, "plugin-secret:acme/demo:api_key");
        assert!(short.is_ascii() && short.len() <= SECRET_KEY_BYTES);

        let long = secret_key(&"a".repeat(SECRET_KEY_BYTES), "key");
        assert!(long.is_ascii() && long.len() <= SECRET_KEY_BYTES);
        assert!(long.starts_with("plugin-secret-h:"));

        let unicode = secret_key("acme/ç", "key");
        assert!(unicode.is_ascii() && unicode.len() <= SECRET_KEY_BYTES);
    }
}
