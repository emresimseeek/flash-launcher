//! Pack-36 Batch 6 (`PACK36_F`) plugin construction and test seams:
//! Folder Diff & BLAKE3 Content Compare (`Scope::DirCompare`) and Composable Offline `.gitignore`
//! Generator & Matcher (`Scope::GitignoreGen`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::dir_compare::{DirComparePlugin, DirCompareState};
use crate::plugins::gitignore_gen::GitignoreGenPlugin;

#[derive(Default, Clone)]
pub(crate) struct Pack36FBuiltins {
    enabled: bool,
    dir_compare: Option<Arc<DirComparePlugin>>,
    gitignore_gen: Option<Arc<GitignoreGenPlugin>>,
    #[cfg(test)]
    dir_compare_state: Option<Arc<DirCompareState>>,
}

impl Pack36FBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.dir_compare {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.gitignore_gen {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn dir_compare_state(&self) -> Option<&Arc<DirCompareState>> {
        self.dir_compare_state.as_ref()
    }
}

pub(super) fn build_pack36_f_plugins(config: &CoreConfig) -> Pack36FBuiltins {
    let dir_compare_state = Arc::new(DirCompareState::new());
    let dir_compare = Arc::new(DirComparePlugin::new(
        config.pack36_f,
        Arc::clone(&dir_compare_state),
    ));
    let gitignore_gen = Arc::new(GitignoreGenPlugin::new(config.pack36_f));
    Pack36FBuiltins {
        enabled: config.pack36_f,
        dir_compare: Some(dir_compare),
        gitignore_gen: Some(gitignore_gen),
        #[cfg(test)]
        dir_compare_state: Some(dir_compare_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the Folder Diff & BLAKE3 Content Compare state directly.
    pub(crate) fn dir_compare_state(&self) -> Option<&Arc<DirCompareState>> {
        self.pack36_f.dir_compare_state()
    }
}
