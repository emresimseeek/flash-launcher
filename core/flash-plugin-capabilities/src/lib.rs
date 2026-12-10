//! Plugin capability server: per-plugin policy, durable storage, LRU cache, sandboxed files,
//! write-rate budget, image magic sniffing, and injected HTTPS fetch.
//!
//! Kept free of `ring` so cross-OS compilation (`windows-check`) covers the Windows path and
//! junction checks on macOS.
#![forbid(unsafe_code)]

pub mod budget;
pub mod cache;
mod fetch_types;
pub mod files;
pub mod net_fixture;
pub mod path;
pub mod service;
pub mod sniff;
pub mod storage;
mod store_ops;
pub mod system;
pub mod transfer;
mod upload_stream;

use flash_plugin_protocol::message::error_code;
use thiserror::Error;

/// Fixed-message error returned by capability handlers.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
#[error("{message}")]
pub struct CapError {
    /// Protocol error code (`-32001`..=`-32006`, `-32602`, `-32603`, `-32800`).
    pub code: i64,
    /// Fixed diagnostic text (never contains URLs, hosts, paths, keys, or values).
    pub message: &'static str,
}

impl CapError {
    /// Policy refusal (`DENIED`).
    #[must_use]
    pub const fn denied(message: &'static str) -> Self {
        CapError {
            code: error_code::DENIED,
            message,
        }
    }

    /// Size or count cap exceeded (`QUOTA`).
    #[must_use]
    pub const fn quota(message: &'static str) -> Self {
        CapError {
            code: error_code::QUOTA,
            message,
        }
    }

    /// Network failure (`NETWORK`).
    #[must_use]
    pub const fn network(message: &'static str) -> Self {
        CapError {
            code: error_code::NETWORK,
            message,
        }
    }

    /// Concurrency or write-rate cap exceeded (`BUSY`).
    #[must_use]
    pub const fn busy(message: &'static str) -> Self {
        CapError {
            code: error_code::BUSY,
            message,
        }
    }

    /// Missing file or directory (`NOT_FOUND`).
    #[must_use]
    pub const fn not_found(message: &'static str) -> Self {
        CapError {
            code: error_code::NOT_FOUND,
            message,
        }
    }

    /// Plugin requires sign-in before reading a token (`SIGN_IN_REQUIRED`).
    #[must_use]
    pub const fn sign_in_required(message: &'static str) -> Self {
        CapError {
            code: error_code::SIGN_IN_REQUIRED,
            message,
        }
    }

    /// Bad request params (`-32602`).
    #[must_use]
    pub const fn invalid_params(message: &'static str) -> Self {
        CapError {
            code: error_code::INVALID_PARAMS,
            message,
        }
    }

    /// Internal I/O failure (`-32603`).
    #[must_use]
    pub const fn internal(message: &'static str) -> Self {
        CapError {
            code: error_code::INTERNAL,
            message,
        }
    }
}
