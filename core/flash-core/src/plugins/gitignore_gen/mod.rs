//! Pack-36 Batch 6 Feature 2: Composable Offline `.gitignore` Generator & Matcher
//! (`Scope::GitignoreGen`).
//!
//! 15 built-in offline stack profiles with deduplicated multi-profile composition and a pure-Rust
//! glob/negation/directory `.gitignore` rule matcher.

pub mod plugin;
pub mod profiles;

pub use plugin::GitignoreGenPlugin;
