//! 1Password and Bitwarden password-manager plugins over one shared [`Passwords`] service.

pub mod bitwarden;
pub mod onepassword;
pub(crate) mod service;
mod service_jobs;
pub mod settings;
pub(crate) mod view;
pub(crate) mod words;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use flash_search::FoldedQuery;

use crate::abi::{Pick, PluginId, Scope, SecretKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply};
use crate::row_actions::{ActionsOut, RowPlace, Shortcut};
use crate::settings::Schema;

pub(crate) use service::Passwords;
pub use settings::{BITWARDEN_SCHEMA, ONEPASSWORD_SCHEMA};
pub(crate) use view::ParsedItem;
use view::{
    BW_LOCK_ID, BW_SEARCH_ID, OP_SEARCH_ID, STATUS_ID, entry_row_actions, item_row_actions,
    push_password_shortcuts, status_row_actions,
};

/// Maximum vault items kept per provider.
pub const MAX_VAULT_ITEMS: usize = 20_000;
/// Maximum secret bytes captured for one password or one-time code.
pub const SECRET_CAP: usize = 64 * 1024;
/// Maximum stderr bytes kept for one password CLI run; excess is drained and dropped.
pub const PASSWORD_STDERR_CAP: usize = 4 * 1024;
/// Maximum pending secret requests kept in memory before the oldest is dropped.
pub const MAX_SECRET_REQUESTS: usize = 8;
/// Maximum waiting runs queued per provider behind the active run.
pub const MAX_QUEUED_PASSWORD_RUNS: usize = 4;
/// Lifetime of an unfetched secret request in milliseconds on the core clock.
pub const SECRET_REQUEST_TTL_MS: i64 = 60_000;

/// Supported password-manager CLI providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    /// 1Password through its `op` CLI and desktop app integration.
    OnePassword,
    /// Bitwarden through its `bw` CLI and in-memory session key.
    Bitwarden,
}

impl Provider {
    /// Plugin name and item-key prefix.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Provider::OnePassword => "onepassword",
            Provider::Bitwarden => "bitwarden",
        }
    }

    /// Fixed [`PluginId`] for this provider.
    #[must_use]
    pub const fn plugin_id(self) -> u16 {
        match self {
            Provider::OnePassword => PluginId::ONEPASSWORD,
            Provider::Bitwarden => PluginId::BITWARDEN,
        }
    }

    /// Home [`Scope`] for this provider.
    #[must_use]
    pub const fn scope(self) -> Scope {
        match self {
            Provider::OnePassword => Scope::OnePassword,
            Provider::Bitwarden => Scope::Bitwarden,
        }
    }

    /// Provider serving `scope`, if any.
    #[must_use]
    pub const fn from_scope(scope: Scope) -> Option<Self> {
        match scope {
            Scope::OnePassword => Some(Provider::OnePassword),
            Scope::Bitwarden => Some(Provider::Bitwarden),
            _ => None,
        }
    }
}

/// Built-in plugin registered once for 1Password and once for Bitwarden.
pub struct PasswordPlugin {
    provider: Provider,
    service: Arc<Passwords>,
}

impl PasswordPlugin {
    pub(crate) fn new(provider: Provider, service: Arc<Passwords>) -> Self {
        Self { provider, service }
    }
}

impl Plugin for PasswordPlugin {
    fn id(&self) -> u16 {
        self.provider.plugin_id()
    }

    fn name(&self) -> &'static str {
        self.provider.name()
    }

    fn scope(&self) -> Scope {
        self.provider.scope()
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Root || scope == self.provider.scope()
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        if !self.service.is_feature_enabled(self.provider) {
            return false;
        }
        if scope == Scope::Root {
            return self.service.is_enabled(self.provider);
        }
        scope == self.provider.scope()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.service.view(self.provider, false)
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        self.service
            .view(self.provider, scope == self.provider.scope())
    }

    fn learns(&self) -> bool {
        true
    }

    fn learns_queries(&self, stable_id: &str) -> bool {
        !stable_id.starts_with("item.")
    }

    fn allows_shortcut(&self, stable_id: &str) -> bool {
        !stable_id.starts_with("item.")
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(match self.provider {
            Provider::OnePassword => &ONEPASSWORD_SCHEMA,
            Provider::Bitwarden => &BITWARDEN_SCHEMA,
        })
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == self.provider.name()
        {
            self.service.apply_settings(self.provider, values);
            return Ok(Reply::Changed);
        }
        Ok(Reply::None)
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.service.is_feature_enabled(self.provider) {
            return Err(Error::NotFound { what: "password" });
        }
        match (self.provider, stable_id) {
            (Provider::OnePassword, OP_SEARCH_ID) => {
                if !self.service.is_enabled(Provider::OnePassword) {
                    return Err(Error::NotFound { what: "password" });
                }
                Ok(Action::ShowList("onepassword".to_owned()))
            }
            (Provider::Bitwarden, BW_SEARCH_ID) => {
                if !self.service.is_enabled(Provider::Bitwarden) {
                    return Err(Error::NotFound { what: "password" });
                }
                Ok(Action::ShowList("bitwarden".to_owned()))
            }
            (Provider::Bitwarden, BW_LOCK_ID) => {
                if !self.service.is_enabled(Provider::Bitwarden) {
                    return Err(Error::NotFound { what: "password" });
                }
                self.service.lock_bitwarden()?;
                Ok(Action::None)
            }
            (_, STATUS_ID) => {
                let catalog = self.service.catalog(self.provider);
                let Some(status) = &catalog.status else {
                    return Ok(Action::None);
                };
                if status.action == view::StatusAction::Retry {
                    self.service.on_scope_entered(self.provider, true);
                }
                Ok(status.activate(self.provider))
            }
            _ => self.activate_item(stable_id, pick),
        }
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        match stable_id {
            OP_SEARCH_ID | BW_SEARCH_ID | BW_LOCK_ID => entry_row_actions(place, out),
            STATUS_ID => status_row_actions(&self.service.catalog(self.provider), out),
            _ => item_row_actions(&self.service.catalog(self.provider), stable_id, out),
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        push_password_shortcuts(out);
    }
}

impl PasswordPlugin {
    fn activate_item(&self, stable_id: &str, pick: Pick) -> Result<Action, Error> {
        let catalog = self.service.catalog(self.provider);
        let Some(item) = catalog.find_by_stable_id(stable_id) else {
            return Err(Error::NotFound { what: "password" });
        };
        if item.asks_master_password {
            return Ok(Action::None);
        }
        match pick {
            Pick::Primary => {
                let req_id = self.service.register_secret_request(
                    self.provider,
                    item.account_id,
                    item.vault_id,
                    item.item_id,
                    SecretKind::Password,
                );
                Ok(Action::CopySecret(req_id.to_string()))
            }
            Pick::Alternate => {
                if !item.has_code {
                    return Ok(Action::None);
                }
                let req_id = self.service.register_secret_request(
                    self.provider,
                    item.account_id,
                    item.vault_id,
                    item.item_id,
                    SecretKind::OneTimeCode,
                );
                Ok(Action::CopySecret(req_id.to_string()))
            }
            Pick::Username => {
                if item.username.is_empty() {
                    return Ok(Action::None);
                }
                Ok(Action::CopyText(item.username.to_owned()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}
