//! PipeWire/WirePlumber audio control (via event-driven `pactl`), Audio Mixer HUD,
//! and click-through Microphone Mute LED overlay.

pub mod backend;
pub mod css;
pub mod mic_mute;
pub mod mixer;

pub use backend::{
    AudioService, set_default_device, step_default_volume, toggle_default_mic_mute,
    toggle_default_sink_mute,
};
pub use css::build_css;
pub use mic_mute::MicMuteOverlay;
pub use mixer::AudioMixerWindow;
