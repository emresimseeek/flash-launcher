//! Pack-30 Batch 1 (`PACK30_A`) plugin construction and test seams:
//! Duplicate File & Photo Finder (`Scope::DuplicateFinder`) and One-Click Desktop Tidy
//! (`Scope::DesktopTidy`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::desktop_tidy::{DesktopTidyPlugin, DesktopTidyState};
use crate::plugins::duplicate_finder::{DuplicateFinderPlugin, DuplicateFinderState};

#[derive(Default, Clone)]
pub(crate) struct Pack30ABuiltins {
    enabled: bool,
    duplicate_finder: Option<Arc<DuplicateFinderPlugin>>,
    desktop_tidy: Option<Arc<DesktopTidyPlugin>>,
    #[cfg(test)]
    duplicate_finder_state: Option<Arc<DuplicateFinderState>>,
    #[cfg(test)]
    desktop_tidy_state: Option<Arc<DesktopTidyState>>,
}

impl Pack30ABuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.duplicate_finder {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.desktop_tidy {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    #[cfg(test)]
    pub(crate) fn duplicate_finder_state(&self) -> Option<&Arc<DuplicateFinderState>> {
        self.duplicate_finder_state.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn desktop_tidy_state(&self) -> Option<&Arc<DesktopTidyState>> {
        self.desktop_tidy_state.as_ref()
    }
}

pub(super) fn build_pack30_a_plugins(config: &CoreConfig) -> Pack30ABuiltins {
    let duplicate_finder_state = Arc::new(DuplicateFinderState::new());
    let desktop_tidy_state = Arc::new(DesktopTidyState::new(config.data_dir.clone()));
    let duplicate_finder = Arc::new(DuplicateFinderPlugin::new(
        config.pack30_a,
        Arc::clone(&duplicate_finder_state),
    ));
    let desktop_tidy = Arc::new(DesktopTidyPlugin::new(
        config.pack30_a,
        Arc::clone(&desktop_tidy_state),
    ));
    Pack30ABuiltins {
        enabled: config.pack30_a,
        duplicate_finder: Some(duplicate_finder),
        desktop_tidy: Some(desktop_tidy),
        #[cfg(test)]
        duplicate_finder_state: Some(duplicate_finder_state),
        #[cfg(test)]
        desktop_tidy_state: Some(desktop_tidy_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: accesses the Duplicate File Finder state directly.
    pub(crate) fn duplicate_finder_state(&self) -> Option<&Arc<DuplicateFinderState>> {
        self.pack30_a.duplicate_finder_state()
    }

    /// Test seam: accesses the One-Click Desktop Tidy state directly.
    pub(crate) fn desktop_tidy_state(&self) -> Option<&Arc<DesktopTidyState>> {
        self.pack30_a.desktop_tidy_state()
    }
}
