//! Workspaces scene launcher plugin (`Scope::Workspaces`, `PluginId::WORKSPACES`).
//!
//! Persists named workspace scenes (apps, URLs, folders, window layout, keep-awake preference)
//! in `<data_dir>/workspaces.json` without changing the SQLite schema or adding C exports.

pub mod plugin;
pub mod store;

pub use plugin::WorkspacesPlugin;
pub use store::{WorkspaceScene, WorkspaceStore, parse_create_shorthand};
