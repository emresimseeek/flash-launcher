use std::collections::HashSet;

use super::{Manifest, Refusal, SettingKind, invalid, len_ok};
use crate::limits::{
    MAX_SETTINGS, NET_MAX_LOCAL_ENDPOINTS, SETTING_DESCRIPTION_BYTES, SETTING_PLACEHOLDER_BYTES,
};
use crate::message::Os;
use crate::web_url::{is_valid_lan_entry, is_valid_loopback_entry};

impl Manifest {
    /// Validates the optional `platforms` array.
    pub fn check_platforms(&self) -> Result<(), Refusal> {
        let Some(platforms) = &self.platforms else {
            return Ok(());
        };
        if platforms.is_empty() {
            return Err(invalid("platforms", "must not be empty"));
        }
        let mut seen = HashSet::new();
        for item in platforms {
            if Os::parse(item).is_none() {
                return Err(invalid("platforms", "use \"macos\" or \"windows\""));
            }
            if !seen.insert(item.as_str()) {
                return Err(invalid("platforms", "repeated platform value"));
            }
        }
        Ok(())
    }

    /// Validates `permissions.localNetwork` (`loopback` and `lan` endpoint syntax and cap).
    pub fn check_local_network_permission(&self) -> Result<(), Refusal> {
        let Some(ln) = self
            .permissions
            .as_ref()
            .and_then(|p| p.local_network.as_ref())
        else {
            return Ok(());
        };
        if ln.loopback.len().saturating_add(ln.lan.len()) > NET_MAX_LOCAL_ENDPOINTS {
            return Err(invalid(
                "permissions.localNetwork",
                "at most 16 local network endpoints per plugin",
            ));
        }
        for entry in &ln.loopback {
            if !is_valid_loopback_entry(entry) {
                return Err(invalid(
                    "permissions.localNetwork",
                    "loopback entries must be localhost:<port>, 127.x.x.x:<port>, or [::1]:<port>",
                ));
            }
        }
        for entry in &ln.lan {
            if !is_valid_lan_entry(entry) {
                return Err(invalid(
                    "permissions.localNetwork",
                    "lan entries must be an RFC1918/ULA IP:<port> or <name>.local:<port>",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn check_settings(&self) -> Result<(), Refusal> {
        if self.settings.len() > MAX_SETTINGS {
            return Err(invalid("settings", "at most 32 settings per plugin"));
        }
        let mut keys = HashSet::new();
        for setting in &self.settings {
            if !len_ok(&setting.key, 1, 64) || !keys.insert(setting.key.as_str()) {
                return Err(invalid("settings", "keys are 1-64 bytes and unique"));
            }
            if !len_ok(&setting.title, 1, 256) {
                return Err(invalid("settings", "titles are 1-256 bytes"));
            }
            if let Some(desc) = &setting.description
                && (desc.len() > SETTING_DESCRIPTION_BYTES || desc.chars().any(char::is_control))
            {
                return Err(invalid(
                    "settings",
                    "description is at most 256 bytes without control characters",
                ));
            }
            if let Some(ph) = &setting.placeholder {
                let allowed = matches!(
                    setting.kind,
                    SettingKind::Text | SettingKind::Secret | SettingKind::Number
                );
                if !allowed
                    || ph.len() > SETTING_PLACEHOLDER_BYTES
                    || ph.chars().any(char::is_control)
                {
                    return Err(invalid(
                        "settings",
                        "placeholder is text, secret or number only, at most 64 bytes without control characters",
                    ));
                }
            }
            let choices_ok = match (&setting.kind, &setting.choices) {
                (SettingKind::Choice, Some(choices)) => !choices.is_empty(),
                (SettingKind::Choice, None) => false,
                (_, choices) => choices.is_none(),
            };
            if !choices_ok {
                return Err(invalid(
                    "settings",
                    "choices belong to choice settings only",
                ));
            }
            if setting.kind == SettingKind::Secret && setting.default.is_some() {
                return Err(invalid("settings", "secret settings cannot have a default"));
            }
            if let Some(default) = &setting.default
                && setting.accepts(default).is_err()
            {
                return Err(invalid("settings", "a default does not fit its type"));
            }
        }
        Ok(())
    }
}
