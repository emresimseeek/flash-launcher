//! Flash's Windows shell helper (`flash-shell.exe`), started by Flash.exe from `helpers\`.
//!
//! It runs Flash's dock on live glass ([`glass`], [`dock`]) and owns the native taskbar while the
//! dock replaces it: the hide and verified restore, the app bar strip, the crash-safe recovery
//! journal and a watchdog mode that gives the taskbar back when the helper dies or hangs. Flash.exe
//! speaks to it over stdio ([`ipc`]).
//!
//! The protocol, journal, settings, geometry, motion, glass numbers and recovery logic build and
//! are tested on every OS; the modules that call Windows are compiled on Windows only, and
//! `unsafe` is denied everywhere else.
#![deny(unsafe_code)]

pub mod appbar;
pub mod chips;
pub mod cli;
pub mod dock;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Direct3D, Direct2D, DirectComposition, DirectWrite and WIC device setup"
)]
pub mod gfx;
pub mod glass;
pub mod icon_fit;
#[cfg_attr(
    windows,
    expect(
        unsafe_code,
        reason = "icon resources, stock shell icons and icon bitmaps"
    )
)]
pub mod icon_res;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "WIC decoding, shell images and GDI bitmap reads"
)]
pub mod icons;
#[cfg(windows)]
#[expect(unsafe_code, reason = "DirectWrite layouts and Direct2D shapes")]
pub mod ink;
pub mod ipc;
pub mod island;
pub mod journal;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "COM calls of the shell's documented jump list interfaces"
)]
pub mod jumplist;
pub mod keep_awake;
#[cfg_attr(
    windows,
    expect(unsafe_code, reason = "package queries through the app model API")
)]
pub mod package_icon;
pub mod privacy;
pub mod radios;
pub mod recovery;
#[cfg(windows)]
pub mod root;
pub mod session;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 calls for the taskbar windows, SHAppBarMessage and the shell watcher window"
)]
pub mod taskbar;
pub mod theme;
#[cfg(windows)]
pub mod top;
pub mod topbar;
pub mod tray;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the UI thread's message loop, window class and window procedure"
)]
pub mod ui;
pub mod units;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the heartbeat event, the process wait and their handles"
)]
pub mod watchdog;
pub mod wireless_battery;
