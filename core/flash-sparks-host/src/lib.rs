//! Headless multi-platform Flash Sparks Host Daemon (`flash-sparks-host`).
//!
//! Runs the same Rust `flash-core` E2EE remote daemon, SQLite store, worktree engine, and T3
//! Connect session sync protocol on Linux VPS, macOS, and Windows machines without requiring a
//! desktop GUI or OS keychain.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod daemon;
pub mod keystore;

pub use cli::{HostCommand, StartArgs, default_data_dir, parse_args, usage_text};
pub use daemon::{ConsoleOutcome, HeadlessHost, HostError, offline_status_summary};
pub use keystore::FileSecretStore;
