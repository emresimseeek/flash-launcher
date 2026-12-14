//! Flash's Windows shell helper (`flash-shell.exe`), started by Flash.exe from `helpers\`.
//!
//! It owns the native taskbar while Flash's dock replaces it: the hide and verified restore, the
//! app bar strip, the crash-safe recovery journal and a watchdog mode that gives the taskbar back
//! when the helper dies or hangs. Flash.exe speaks to it over stdio ([`ipc`]).
//!
//! The protocol, journal, geometry and recovery logic build and are tested on every OS; only
//! `taskbar` and `watchdog` call Windows, and `unsafe` is denied everywhere else.
#![deny(unsafe_code)]

pub mod appbar;
pub mod cli;
pub mod ipc;
pub mod journal;
pub mod recovery;
pub mod session;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 calls for the taskbar windows, SHAppBarMessage and the shell watcher window"
)]
pub mod taskbar;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the heartbeat event, the process wait and their handles"
)]
pub mod watchdog;
