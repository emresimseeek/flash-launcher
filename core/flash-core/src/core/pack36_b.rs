//! Pack-36 Batch 2 (`PACK36_B`) plugin construction and test seams:
//! Rule-based Folder Automation / Mini Hazel (`Scope::FolderRules`) and One-Click LAN Drop + QR
//! (`Scope::LanDrop`).

use std::sync::Arc;

use super::CoreConfig;
use crate::clock::CoreClock;
use crate::plugin::Plugin;
use crate::plugins::folder_rules::{FolderRulesPlugin, FolderRulesState};
use crate::plugins::lan_drop::{LanDropPlugin, LanDropState};
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack36BBuiltins {
    enabled: bool,
    folder_rules: Option<Arc<FolderRulesPlugin>>,
    lan_drop: Option<Arc<LanDropPlugin>>,
    #[cfg(test)]
    folder_rules_state: Option<Arc<FolderRulesState>>,
    lan_drop_state: Option<Arc<LanDropState>>,
}

impl Pack36BBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.folder_rules {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.lan_drop {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn folder_rules_state(&self) -> Option<&Arc<FolderRulesState>> {
        self.folder_rules_state.as_ref()
    }

    pub(crate) fn lan_drop_state(&self) -> Option<&Arc<LanDropState>> {
        self.lan_drop_state.as_ref()
    }
}

pub(super) fn build_pack36_b_plugins(
    config: &CoreConfig,
    clock: &Arc<CoreClock>,
    search: &Arc<Shared>,
) -> Pack36BBuiltins {
    let folder_rules_state = Arc::new(FolderRulesState::new(
        &config.data_dir,
        Arc::clone(clock),
        Arc::clone(search),
    ));
    let lan_drop_state = Arc::new(LanDropState::new(
        config.home_dir.clone(),
        Arc::clone(search),
    ));
    let folder_rules = Arc::new(FolderRulesPlugin::new(
        config.pack36_b,
        Arc::clone(&folder_rules_state),
    ));
    let lan_drop = Arc::new(LanDropPlugin::new(
        config.pack36_b,
        config.qr_codes,
        Arc::clone(&lan_drop_state),
    ));
    Pack36BBuiltins {
        enabled: config.pack36_b,
        folder_rules: Some(folder_rules),
        lan_drop: Some(lan_drop),
        #[cfg(test)]
        folder_rules_state: Some(folder_rules_state),
        lan_drop_state: Some(lan_drop_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the Mini Hazel folder rules state directly.
    pub(crate) fn folder_rules_state(&self) -> Option<&Arc<FolderRulesState>> {
        self.pack36_b.folder_rules_state()
    }

    /// Test seam: accesses the LAN Drop server state directly.
    pub(crate) fn lan_drop_state(&self) -> Option<&Arc<LanDropState>> {
        self.pack36_b.lan_drop_state()
    }
}
