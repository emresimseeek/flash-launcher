//! Hyper Key plugin (`Scope::HyperKey`, `PluginId::HYPER_KEY`).
//!
//! Persists Caps Lock -> Hyper+Key chord-to-target mappings in `<data_dir>/hyperkey.json`
//! (opt-in disabled by default) and lets users search, bind, test, and remove mappings from
//! the launcher.

mod plugin;
mod store;

pub use plugin::HyperKeyPlugin;
pub use store::{
    HyperBinding, HyperKeyState, HyperTargetKind, MAX_HYPER_BINDINGS, normalize_hyper_key,
};
