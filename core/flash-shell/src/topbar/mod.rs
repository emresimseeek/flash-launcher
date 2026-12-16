//! Flash's top bar: the settings it reads ([`config`]) and where its parts sit ([`layout`]) on
//! every OS, and on Windows the glass strip, its chips' input and its app bar.

pub mod config;
pub mod layout;
#[cfg_attr(
    windows,
    expect(
        unsafe_code,
        reason = "DirectComposition frosted glass system tray popover window and Direct2D drawing"
    )
)]
pub mod tray_popup;

#[cfg(windows)]
pub mod cards;
#[cfg(windows)]
#[expect(unsafe_code, reason = "Direct2D drawing of the bar's foreground")]
pub mod paint;
#[cfg(windows)]
#[expect(unsafe_code, reason = "the bar window's timers")]
pub mod surface;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the bar window, its region and its composition tree"
)]
pub mod view;
