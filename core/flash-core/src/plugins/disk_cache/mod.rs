//! Disk Space Map & Dev Cache Hunter (`Scope::DiskCacheHunter`, `PluginId::DISK_CACHE_HUNTER`).
//!
//! Scans configured user/project roots for reproducible developer build/cache folders
//! (`node_modules`, `target`, `.gradle`, `DerivedData`, `__pycache__`, `.venv`, `dist`, `build`,
//! `.next`, `.turbo`), ranks them by disk size, and offers safe root-confined cleanup alongside
//! reveal and path copy actions. Names users also give their own folders count only beside a
//! matching project file.

mod plugin;
mod scan;
#[cfg(test)]
mod scan_tests;

pub use plugin::DiskCachePlugin;
pub use scan::{
    CacheEntry, DEV_CACHE_DIRS, DiskCacheState, format_bytes, is_forbidden_system_root,
    is_safe_cache_target, safe_remove_cache_dir, scan_roots,
};
