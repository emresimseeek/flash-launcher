//! Pack-36 Batch 5 (`PACK36_E`) plugin construction and test seams:
//! App Leftover & Data Inspector (`Scope::AppLeftovers`) and Local X.509 PEM/DER Certificate
//! Inspector (`Scope::CertInspector`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::app_leftovers::{AppLeftoversPlugin, AppLeftoversState};
use crate::plugins::cert_inspector::{CertInspectorPlugin, CertInspectorState};

#[derive(Default, Clone)]
pub(crate) struct Pack36EBuiltins {
    enabled: bool,
    app_leftovers_enabled: bool,
    app_leftovers: Option<Arc<AppLeftoversPlugin>>,
    cert_inspector: Option<Arc<CertInspectorPlugin>>,
    #[cfg(test)]
    app_leftovers_state: Option<Arc<AppLeftoversState>>,
}

impl Pack36EBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn app_leftovers_enabled(&self) -> bool {
        self.app_leftovers_enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.app_leftovers {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.cert_inspector {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn app_leftovers_state(&self) -> Option<&Arc<AppLeftoversState>> {
        self.app_leftovers_state.as_ref()
    }
}

pub(super) fn build_pack36_e_plugins(config: &CoreConfig) -> Pack36EBuiltins {
    // On Linux, only `.desktop` entries identify installed apps, so CLI tools, keyrings, gnupg,
    // containers, and shell/runtime folders have no reliable owner and would be flagged as
    // leftovers. Keep App Leftovers off on Linux while keeping Cert Inspector active.
    let app_leftovers_enabled = config.pack36_e && !cfg!(target_os = "linux");
    let app_leftovers_state = Arc::new(AppLeftoversState::new());
    let cert_inspector_state = Arc::new(CertInspectorState::new());
    let app_leftovers = Arc::new(AppLeftoversPlugin::new(
        app_leftovers_enabled,
        Arc::clone(&app_leftovers_state),
    ));
    let cert_inspector = Arc::new(CertInspectorPlugin::new(
        config.pack36_e,
        Arc::clone(&cert_inspector_state),
    ));
    Pack36EBuiltins {
        enabled: config.pack36_e,
        app_leftovers_enabled,
        app_leftovers: Some(app_leftovers),
        cert_inspector: Some(cert_inspector),
        #[cfg(test)]
        app_leftovers_state: Some(app_leftovers_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the App Leftover & Data Inspector state directly.
    pub(crate) fn app_leftovers_state(&self) -> Option<&Arc<AppLeftoversState>> {
        self.pack36_e.app_leftovers_state()
    }
}
