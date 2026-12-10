//! Pack-16 Batch 2e (`PACK16_F`) plugin construction and test seams:
//! Hyper Key (`Scope::HyperKey`). `Scope::FloatingWebDocs` is retired (ABI slot reserved).

use std::sync::Arc;

use super::CoreConfig;
use crate::clock::CoreClock;
use crate::plugin::Plugin;
use crate::plugins::hyperkey::{HyperKeyPlugin, HyperKeyState};
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack16FBuiltins {
    enabled: bool,
    hyperkey: Option<Arc<HyperKeyPlugin>>,
    #[cfg(test)]
    hyperkey_state: Option<Arc<HyperKeyState>>,
}

impl Pack16FBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.hyperkey {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn hyperkey_state(&self) -> Option<&Arc<HyperKeyState>> {
        self.hyperkey_state.as_ref()
    }
}

pub(super) fn build_pack16_f_plugins(
    config: &CoreConfig,
    _clock: &Arc<CoreClock>,
    search: &Arc<Shared>,
) -> Pack16FBuiltins {
    let hyperkey_state = Arc::new(HyperKeyState::new(&config.data_dir, Arc::clone(search)));
    let hyperkey = Arc::new(HyperKeyPlugin::new(
        config.pack16_f,
        Arc::clone(&hyperkey_state),
    ));
    Pack16FBuiltins {
        enabled: config.pack16_f,
        hyperkey: Some(hyperkey),
        #[cfg(test)]
        hyperkey_state: Some(hyperkey_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Returns the Hyper Key state for unit tests.
    pub(crate) fn hyperkey_state(&self) -> Option<&Arc<HyperKeyState>> {
        self.pack16_f.hyperkey_state()
    }
}
