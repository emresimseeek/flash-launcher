//! Pack-36 Batch 4 (`PACK36_D`) plugin construction and test seams:
//! Startup & Background Services Inspector (`Scope::StartupServices`) and Universal Archive
//! Inspector & Safe Extractor (`Scope::ArchiveInspector`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::archive_inspector::{ArchiveInspectorPlugin, ArchiveInspectorState};
use crate::plugins::startup_services::{StartupServicesPlugin, StartupServicesState};

#[derive(Default, Clone)]
pub(crate) struct Pack36DBuiltins {
    enabled: bool,
    startup_services: Option<Arc<StartupServicesPlugin>>,
    archive_inspector: Option<Arc<ArchiveInspectorPlugin>>,
    #[cfg(test)]
    startup_services_state: Option<Arc<StartupServicesState>>,
}

impl Pack36DBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.startup_services {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.archive_inspector {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn startup_services_state(&self) -> Option<&Arc<StartupServicesState>> {
        self.startup_services_state.as_ref()
    }
}

pub(super) fn build_pack36_d_plugins(config: &CoreConfig) -> Pack36DBuiltins {
    let startup_services_state = Arc::new(StartupServicesState::new());
    let archive_inspector_state = Arc::new(ArchiveInspectorState::new());
    let startup_services = Arc::new(StartupServicesPlugin::new(
        config.pack36_d,
        Arc::clone(&startup_services_state),
    ));
    let archive_inspector = Arc::new(ArchiveInspectorPlugin::new(
        config.pack36_d,
        Arc::clone(&archive_inspector_state),
    ));
    Pack36DBuiltins {
        enabled: config.pack36_d,
        startup_services: Some(startup_services),
        archive_inspector: Some(archive_inspector),
        #[cfg(test)]
        startup_services_state: Some(startup_services_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the Startup & Background Services Inspector state directly.
    pub(crate) fn startup_services_state(&self) -> Option<&Arc<StartupServicesState>> {
        self.pack36_d.startup_services_state()
    }
}
