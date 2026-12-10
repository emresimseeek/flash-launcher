//! Pack-36 Batch 6 Feature 1: Folder Diff & BLAKE3 Content Compare (`Scope::DirCompare`).
//!
//! Strictly read-only bounded comparison of two local directories (`left | right`), skipping
//! symlinks, `.git`, `node_modules`, `target`, and macOS `SF_DATALESS` cloud placeholders.

pub mod engine;
#[cfg(test)]
mod engine_tests;
pub mod plugin;

pub use plugin::{DirComparePlugin, DirCompareState};
