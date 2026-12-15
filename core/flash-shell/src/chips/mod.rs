//! The top bar's chips: which exist and how they read ([`model`]) and the load arithmetic
//! ([`telemetry`]) on every OS, and on Windows the samplers, detail cards and the on-screen HUD.

pub mod calendar;
pub mod model;
pub mod telemetry;

#[cfg(windows)]
#[expect(unsafe_code, reason = "the card window and its composition tree")]
pub mod card;
#[cfg(windows)]
#[expect(unsafe_code, reason = "Direct2D outlines of the popover buttons")]
pub mod card_rows;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the HUD window, its timer and its composition tree"
)]
pub mod osd;
#[cfg(windows)]
#[expect(unsafe_code, reason = "SendInput for Win+N")]
pub mod shell_keys;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "system time, power, memory, network, performance counter and Core Audio reads"
)]
pub mod sources;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "DDC/CI monitor calls and COM setup of the worker thread"
)]
pub mod worker;
