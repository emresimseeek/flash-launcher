//! Pack-36 #23 — Startup & Background Services Inspector (`Scope::StartupServices`).
//!
//! 100% read-only inspection of macOS `LaunchAgents` XML plists and Windows Startup folders.

mod plugin;
pub mod scanner;

pub use plugin::{StartupServicesPlugin, StartupServicesState};
