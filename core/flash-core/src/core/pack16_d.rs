//! Pack-16D (Batch 2c) Workspaces plugin construction and registry wiring.

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::workspaces::{WorkspaceStore, WorkspacesPlugin};
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack16DBuiltins {
    enabled: bool,
    workspaces: Option<Arc<WorkspacesPlugin>>,
}

impl Pack16DBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.workspaces {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_pack16_d_plugins(config: &CoreConfig, search: &Arc<Shared>) -> Pack16DBuiltins {
    let store = Arc::new(WorkspaceStore::open(
        &config.data_dir,
        Some(Arc::clone(search)),
    ));
    Pack16DBuiltins {
        enabled: config.pack16_d,
        workspaces: Some(Arc::new(WorkspacesPlugin::new(config.pack16_d, store))),
    }
}
