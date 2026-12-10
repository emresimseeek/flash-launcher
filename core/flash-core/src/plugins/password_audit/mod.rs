//! Pack-30 #18 — Offline Password Strength & Entropy Auditor (`Scope::PasswordAudit`).
//!
//! 100% RAM-only entropy and weak-pattern analysis. Tested passwords are never persisted,
//! never logged, and never included in clipboard summaries.

pub mod auditor;
mod plugin;

pub use plugin::PasswordAuditPlugin;
