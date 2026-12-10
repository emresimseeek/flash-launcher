//! File Integrity & Hash Verifier (`Scope::FileHash`, `PluginId::FILE_HASH`).
//!
//! Computes streaming SHA-256 and BLAKE3 digests for any local file in a single O(1)-RAM pass
//! and verifies pasted expected hashes using constant-time comparison.

mod compute;
#[cfg(test)]
mod compute_tests;
mod plugin;

pub use compute::{
    FileDigests, FileHashState, HASH_TOO_LARGE, MAX_HASH_FILE_BYTES, VerifyStatus,
    constant_time_hex_eq, hash_file, verify_against,
};
pub use plugin::FileHashPlugin;
