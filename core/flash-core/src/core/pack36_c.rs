//! Pack-36 Batch 3 (`PACK36_C`) plugin construction and test seams:
//! Hosts & Local DNS Profiles (`Scope::HostsProfiles`) and Env & PATH Inspector
//! (`Scope::EnvManager`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::env_manager::{EnvManagerPlugin, EnvManagerState};
use crate::plugins::hosts_profiles::{HostsProfilesPlugin, HostsProfilesState};

#[derive(Default, Clone)]
pub(crate) struct Pack36CBuiltins {
    enabled: bool,
    hosts_profiles: Option<Arc<HostsProfilesPlugin>>,
    env_manager: Option<Arc<EnvManagerPlugin>>,
    #[cfg(test)]
    hosts_profiles_state: Option<Arc<HostsProfilesState>>,
    #[cfg(test)]
    env_manager_state: Option<Arc<EnvManagerState>>,
}

impl Pack36CBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.hosts_profiles {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.env_manager {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn hosts_profiles_state(&self) -> Option<&Arc<HostsProfilesState>> {
        self.hosts_profiles_state.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn env_manager_state(&self) -> Option<&Arc<EnvManagerState>> {
        self.env_manager_state.as_ref()
    }
}

pub(super) fn build_pack36_c_plugins(config: &CoreConfig) -> Pack36CBuiltins {
    let hosts_profiles_state = Arc::new(HostsProfilesState::new(config.data_dir.clone()));
    let env_manager_state = Arc::new(EnvManagerState::new());
    let hosts_profiles = Arc::new(HostsProfilesPlugin::new(
        config.pack36_c,
        Arc::clone(&hosts_profiles_state),
    ));
    let env_manager = Arc::new(EnvManagerPlugin::new(
        config.pack36_c,
        Arc::clone(&env_manager_state),
    ));
    Pack36CBuiltins {
        enabled: config.pack36_c,
        hosts_profiles: Some(hosts_profiles),
        env_manager: Some(env_manager),
        #[cfg(test)]
        hosts_profiles_state: Some(hosts_profiles_state),
        #[cfg(test)]
        env_manager_state: Some(env_manager_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the Hosts Profiles state directly.
    pub(crate) fn hosts_profiles_state(&self) -> Option<&Arc<HostsProfilesState>> {
        self.pack36_c.hosts_profiles_state()
    }

    /// Test seam: accesses the Env & PATH Inspector state directly.
    pub(crate) fn env_manager_state(&self) -> Option<&Arc<EnvManagerState>> {
        self.pack36_c.env_manager_state()
    }
}
