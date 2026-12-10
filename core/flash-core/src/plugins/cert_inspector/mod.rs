//! Pack-36 #31 — Local X.509 PEM/DER Certificate Inspector (`Scope::CertInspector`).
//!
//! Pure-Rust ASN.1 DER/PEM X.509 certificate parser with SHA-256 fingerprint (`ring`),
//! SAN DNS extraction, expiry badges, and strict private-key redaction.

pub mod parser;
mod plugin;

pub use plugin::{CertInspectorPlugin, CertInspectorState};
