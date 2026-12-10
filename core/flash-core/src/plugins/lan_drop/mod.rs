//! One-Click LAN Drop + QR (`Scope::LanDrop`, `PluginId::LAN_DROP`).
//!
//! Starts an on-demand, PIN-protected, time-limited single-file HTTP download server using
//! `std::net::TcpListener`. When idle, zero sockets are bound and zero threads run.

mod plugin;
mod server;

pub use plugin::LanDropPlugin;
pub use server::{
    ActiveShareInfo, DEFAULT_SHARE_TTL_SECS, LanDropState, MAX_SHARE_BYTES, MAX_SHARE_DOWNLOADS,
};
