//! Pack-30 Batch 4 Feature 1: Offline `.env` Diff & Template Validator (`Scope::EnvDiff`).
//!
//! Strictly privacy-preserving: raw `.env` values are never retained, rendered, copied, or logged.

pub mod engine;
pub mod plugin;

pub use plugin::EnvDiffPlugin;
