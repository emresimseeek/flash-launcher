//! Pack-30 #27: Universal Archive Inspector & Safe Extractor (`Scope::ArchiveInspector`).
//!
//! Pure-Rust ZIP Central Directory and TAR (POSIX ustar) inspector with strict ZIP-slip and
//! ZIP-bomb protection and safe non-overwriting sibling folder extraction.

pub mod parser;
#[cfg(test)]
mod parser_tests;
mod plugin;

pub use plugin::{ArchiveInspectorPlugin, ArchiveInspectorState};
