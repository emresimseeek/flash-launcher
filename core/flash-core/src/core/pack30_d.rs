//! Pack-30 Batch 4 (`PACK30_D`) plugin construction:
//! Offline `.env` Diff & Template Validator (`Scope::EnvDiff`) and
//! Offline HTTP/cURL & Query-String Inspector (`Scope::HttpInspector`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::env_diff::EnvDiffPlugin;
use crate::plugins::http_inspector::HttpInspectorPlugin;

#[derive(Default, Clone)]
pub(crate) struct Pack30DBuiltins {
    enabled: bool,
    env_diff: Option<Arc<EnvDiffPlugin>>,
    http_inspector: Option<Arc<HttpInspectorPlugin>>,
}

impl Pack30DBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.env_diff {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.http_inspector {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_pack30_d_plugins(config: &CoreConfig) -> Pack30DBuiltins {
    let env_diff = Arc::new(EnvDiffPlugin::new(config.pack30_d));
    let http_inspector = Arc::new(HttpInspectorPlugin::new(config.pack30_d));
    Pack30DBuiltins {
        enabled: config.pack30_d,
        env_diff: Some(env_diff),
        http_inspector: Some(http_inspector),
    }
}
