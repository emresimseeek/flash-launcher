//! Pack-36 #22 — App Leftover & Data Inspector (`Scope::AppLeftovers`).
//!
//! Safe, read-only inspection of per-app data folders with bounded size calculation and
//! cross-checking against installed applications (zero silent deletion).

mod plugin;
pub mod scanner;

pub use plugin::{AppLeftoversPlugin, AppLeftoversState};
