//! Pack-30 #22 — Project Folder Template Scaffolder (`Scope::FolderTemplates`).
//!
//! Built-in and JSON-extensible project folder templates with `{name}` / `{date}` placeholders,
//! dry-run preview, strict path-traversal rejection, and non-overwriting folder creation.

pub mod engine;
mod plugin;

pub use plugin::{FolderTemplatesPlugin, FolderTemplatesState};
