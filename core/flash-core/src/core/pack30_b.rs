//! Pack-30 Batch 2 (`PACK30_B`) plugin construction and test seams:
//! Project Folder Template Scaffolder (`Scope::FolderTemplates`) and Offline Password Strength
//! & Entropy Auditor (`Scope::PasswordAudit`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::folder_templates::{FolderTemplatesPlugin, FolderTemplatesState};
use crate::plugins::password_audit::PasswordAuditPlugin;

#[derive(Default, Clone)]
pub(crate) struct Pack30BBuiltins {
    enabled: bool,
    folder_templates: Option<Arc<FolderTemplatesPlugin>>,
    password_audit: Option<Arc<PasswordAuditPlugin>>,
    #[cfg(test)]
    folder_templates_state: Option<Arc<FolderTemplatesState>>,
}

impl Pack30BBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.folder_templates {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.password_audit {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn folder_templates_state(&self) -> Option<&Arc<FolderTemplatesState>> {
        self.folder_templates_state.as_ref()
    }
}

pub(super) fn build_pack30_b_plugins(config: &CoreConfig) -> Pack30BBuiltins {
    let folder_templates_state = Arc::new(FolderTemplatesState::new(config.data_dir.clone()));
    let folder_templates = Arc::new(FolderTemplatesPlugin::new(
        config.pack30_b,
        Arc::clone(&folder_templates_state),
    ));
    let password_audit = Arc::new(PasswordAuditPlugin::new(config.pack30_b));
    Pack30BBuiltins {
        enabled: config.pack30_b,
        folder_templates: Some(folder_templates),
        password_audit: Some(password_audit),
        #[cfg(test)]
        folder_templates_state: Some(folder_templates_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the Project Folder Template Scaffolder state directly.
    pub(crate) fn folder_templates_state(&self) -> Option<&Arc<FolderTemplatesState>> {
        self.pack30_b.folder_templates_state()
    }
}
