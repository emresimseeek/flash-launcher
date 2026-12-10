//! Environment Variables & PATH Inspector (`Scope::EnvManager`, `FLASH_CONFIG_FLAG2_PACK36_C`).

pub(crate) mod inspect;
mod plugin;

#[cfg(test)]
pub(crate) use plugin::EnvSnapshotOverride;
pub use plugin::{EnvManagerPlugin, EnvManagerState};
