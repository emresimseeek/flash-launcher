//! Pack-30 Batch 4 Feature 2: Offline HTTP/cURL & URL Query-String Inspector
//! (`Scope::HttpInspector`).
//!
//! 100% offline parser (0 network calls, 0 sockets) with strict redaction of sensitive headers,
//! basic auth credentials, sensitive query parameters, and raw payload values.

pub mod parser;
pub mod plugin;

pub use plugin::HttpInspectorPlugin;
