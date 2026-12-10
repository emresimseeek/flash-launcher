//! One-Click Desktop Tidy (`Scope::DesktopTidy`):
//! Categorizes top-level Desktop files with mandatory dry-run preview, conflict-safe
//! target naming, and atomic JSON undo (`desktop_tidy_undo.json`).

pub mod engine;
pub mod plugin;

pub use plugin::{DesktopTidyPlugin, DesktopTidyState};
