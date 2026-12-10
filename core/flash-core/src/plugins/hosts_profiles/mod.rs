//! Hosts & Local DNS Profiles (`Scope::HostsProfiles`, `FLASH_CONFIG_FLAG2_PACK36_C`).

pub(crate) mod parser;
mod plugin;

pub use parser::{HostsMapping, HostsProfile};
pub use plugin::{HostsProfilesPlugin, HostsProfilesState};
