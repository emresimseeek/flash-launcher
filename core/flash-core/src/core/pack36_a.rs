//! Pack-36 Batch 1 (`PACK36_A`) plugin construction:
//! Disk Space Map & Dev Cache Hunter (`Scope::DiskCacheHunter`) and File Integrity & Hash
//! Verifier (`Scope::FileHash`).

use std::path::PathBuf;
use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::disk_cache::{DiskCachePlugin, DiskCacheState};
use crate::plugins::file_hash::{FileHashPlugin, FileHashState};
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack36ABuiltins {
    enabled: bool,
    disk_cache: Option<Arc<DiskCachePlugin>>,
    file_hash: Option<Arc<FileHashPlugin>>,
}

impl Pack36ABuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.disk_cache {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.file_hash {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_pack36_a_plugins(config: &CoreConfig, search: &Arc<Shared>) -> Pack36ABuiltins {
    let default_root = config.home_dir.clone().or_else(|| {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    });
    let roots = default_root.into_iter().collect();
    let disk_cache_state = Arc::new(DiskCacheState::new(roots, Arc::clone(search)));
    let file_hash_state = Arc::new(FileHashState::new(
        config.home_dir.clone(),
        Arc::clone(search),
    ));
    let disk_cache = Arc::new(DiskCachePlugin::new(config.pack36_a, disk_cache_state));
    let file_hash = Arc::new(FileHashPlugin::new(config.pack36_a, file_hash_state));
    Pack36ABuiltins {
        enabled: config.pack36_a,
        disk_cache: Some(disk_cache),
        file_hash: Some(file_hash),
    }
}
