//! What a store plugin version may reach, read from its manifest or its signed listing, and the
//! one rule for whether a version reaches more than the installed one.

use flash_plugin_protocol::manifest::Permissions;
use flash_types::store::{IndexPermissions, IndexPermissionsParts};

use crate::store::catalog::rights_covered;

/// Every permission one plugin version declares: its network hosts and all other kinds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginRights {
    /// Declared network hosts (exact or wildcard).
    pub network: Vec<String>,
    /// Every other kind, in the signed index's canonical form.
    pub other: IndexPermissions,
}

impl PluginRights {
    /// The rights a manifest's `permissions` declares (none when it has no `permissions`).
    #[must_use]
    pub fn of_manifest(permissions: Option<&Permissions>) -> Self {
        let Some(perms) = permissions else {
            return Self::default();
        };
        let local = perms.local_network.clone().unwrap_or_default();
        Self {
            network: perms.network.clone(),
            other: IndexPermissions::new(IndexPermissionsParts {
                files: perms.files.clone(),
                input: perms.input.iter().map(|s| s.as_str().to_owned()).collect(),
                measure: perms.measure,
                loopback: local.loopback,
                lan: local.lan,
                system: perms.system.iter().map(|p| p.as_str().to_owned()).collect(),
                data: perms.data.iter().map(|p| p.as_str().to_owned()).collect(),
            }),
        }
    }

    /// True when these rights reach anything `installed` does not.
    #[must_use]
    pub fn widens(&self, installed: &Self) -> bool {
        !rights_covered(&self.network, &installed.network)
            || other_rights_widen(&self.other, &installed.other)
    }
}

/// True when `offered` declares a non-network permission `installed` lacks.
#[must_use]
pub fn other_rights_widen(offered: &IndexPermissions, installed: &IndexPermissions) -> bool {
    adds(&offered.files, &installed.files)
        || adds(&offered.input, &installed.input)
        || (offered.measure && !installed.measure)
        || adds(
            &offered.local_network.loopback,
            &installed.local_network.loopback,
        )
        || adds(&offered.local_network.lan, &installed.local_network.lan)
        || adds(&offered.system, &installed.system)
        || adds(&offered.data, &installed.data)
}

/// True when `offered` holds an entry `installed` lacks.
#[must_use]
pub fn adds(offered: &[String], installed: &[String]) -> bool {
    offered.iter().any(|entry| !installed.contains(entry))
}
