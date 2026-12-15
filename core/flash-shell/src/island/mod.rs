//! Flash's island at the top centre of the screen: the settings it reads ([`config`]), the
//! activity Flash.exe streams ([`activity`]), its shape ([`geometry`]) and sheen ([`tone`]) on every
//! OS, and on Windows the window, drawing and input that put it on screen.

pub mod activity;
pub mod config;
pub mod geometry;
pub mod tone;

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Direct2D layers and bitmaps of the island's foreground"
)]
pub mod paint;
#[cfg(windows)]
#[expect(unsafe_code, reason = "the island window's timers")]
pub mod surface;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the island window, its region and its composition tree"
)]
pub mod view;
