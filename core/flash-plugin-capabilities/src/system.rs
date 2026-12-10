//! System & desktop capability seam (`api >= 1.9`, `permissions.system`) and temporary read-only
//! file handle registry (`att:N`, `sel:N`, `pick:N`, `clip:<id>`).

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use flash_plugin_protocol::capability::{CapMethod, ChannelKind};
use serde_json::Value;

use crate::CapError;

/// Returns true when `path` is a host-minted read-only file handle reference (`att:`, `sel:`,
/// `pick:`, or `clip:`) rather than a relative path inside the plugin's data folder.
#[must_use]
pub fn is_handle_ref(path: &str) -> bool {
    path.starts_with("att:")
        || path.starts_with("sel:")
        || path.starts_with("pick:")
        || path.starts_with("clip:")
}

/// One registered temporary handle backed by an already-opened read-only file descriptor.
#[derive(Debug, Clone)]
pub struct HandleRecord {
    /// Open read-only file handle verified against symlinks/TCC/iCloud materialization.
    pub file: Arc<File>,
    /// Verified host filesystem path when trash/openWith is permitted on this handle.
    pub path: Option<PathBuf>,
}

/// Per-plugin handle table shared between capability workers and `files.read` / `bodyParts`.
#[derive(Debug, Default)]
pub struct HandleTable {
    entries: Mutex<HashMap<String, HandleRecord>>,
}

impl HandleTable {
    /// Creates an empty handle table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces all handles starting with `prefix` (for example `"att:"`, `"sel:"`, `"pick:"`,
    /// or `"clip:"`) with `fresh`, leaving handles of other prefixes intact.
    pub fn replace_prefix(&self, prefix: &str, fresh: Vec<(String, HandleRecord)>) {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        guard.retain(|k, _| !k.starts_with(prefix));
        for (k, v) in fresh {
            guard.insert(k, v);
        }
    }

    /// Inserts or replaces one handle without disturbing other keys.
    pub fn insert(&self, key: String, record: HandleRecord) {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        guard.insert(key, record);
    }

    /// Removes one handle by key.
    pub fn remove(&self, key: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        guard.remove(key);
    }

    /// Removes all handles starting with `prefix`.
    pub fn clear_prefix(&self, prefix: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        guard.retain(|k, _| !k.starts_with(prefix));
    }

    /// Drops every handle held for this plugin.
    pub fn clear(&self) {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        guard.clear();
    }

    /// Looks up the open read-only file descriptor for `ref_id`.
    #[must_use]
    pub fn get_file(&self, ref_id: &str) -> Option<Arc<File>> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(ref_id)
            .map(|r| Arc::clone(&r.file))
    }

    /// Looks up the verified host path associated with `ref_id` (for `files.trash` / `apps.openWith`).
    #[must_use]
    pub fn get_path(&self, ref_id: &str) -> Option<PathBuf> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(ref_id)
            .and_then(|r| r.path.clone())
    }
}

/// Context passed to [`SystemCapsProvider::call`] after permission checking.
pub struct SystemCapContext<'a> {
    /// Plugin id (`author/name`).
    pub plugin_id: &'a str,
    /// Channel (`Local` or `Box` — Box omits raw host paths on handles).
    pub channel: ChannelKind,
    /// Plugin's own sandboxed data folder (for resolving plugin-owned relative paths in `trash`/`openWith`).
    pub data_dir: &'a PathBuf,
    /// Per-plugin handle table for minting `sel:`, `pick:`, `clip:` handles or resolving them.
    pub handles: &'a Arc<HandleTable>,
    /// True when the calling plugin declared `commands:launch` in `permissions.data`.
    pub can_launch_external: bool,
}

/// Injected provider serving `permissions.system` capabilities (`flash-core` wires Core RAM + OS RPC).
pub trait SystemCapsProvider: Send + Sync + 'static {
    /// Executes one permission-checked system capability `method` with optional JSON `params_json`.
    fn call(
        &self,
        ctx: &SystemCapContext<'_>,
        method: CapMethod,
        params_json: Option<&str>,
    ) -> Result<Value, CapError>;

    /// Cancels any pending host/OS RPC requests for `plugin_id` when the plugin stops.
    fn cancel_plugin(&self, _plugin_id: &str) {}
}

/// Default [`SystemCapsProvider`] refusing every system capability call with `DENIED`.
#[derive(Debug, Default)]
pub struct NoopSystemCapsProvider;

impl SystemCapsProvider for NoopSystemCapsProvider {
    fn call(
        &self,
        _ctx: &SystemCapContext<'_>,
        _method: CapMethod,
        _params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        Err(CapError::denied("system capabilities unavailable"))
    }
}
