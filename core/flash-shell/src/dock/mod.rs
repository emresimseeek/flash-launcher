//! Flash's dock: the settings it reads ([`config`]), its geometry ([`layout`]), motion
//! ([`motion`]) and contents ([`model`]) on every OS, and on Windows the windows, rendering and
//! input that put it on screen.

pub mod animator;
pub mod config;
pub mod edit_mode;
pub mod effects;
pub mod genie;
pub mod jump;
pub mod layout;
pub mod model;
pub mod motion;
pub mod shell_buttons;
pub mod start_menu;

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "ShellExecuteEx, window activation and the Recycle Bin"
)]
pub mod actions;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "window pictures, DWM transitions and the overlay's composition tree"
)]
pub mod genie_fx;
#[cfg(windows)]
#[expect(unsafe_code, reason = "Direct2D drawing of the shell button glyphs")]
pub mod glyphs;
#[cfg(windows)]
#[expect(unsafe_code, reason = "the glass menu window and its composition tree")]
pub mod menu;
#[cfg(windows)]
#[expect(unsafe_code, reason = "Direct2D and DirectWrite drawing")]
pub mod paint;
#[cfg(windows)]
#[expect(unsafe_code, reason = "DWM thumbnails and the preview window")]
pub mod preview;
#[cfg(windows)]
#[expect(unsafe_code, reason = "window order and timers of the dock windows")]
pub mod shell;
#[cfg(windows)]
#[expect(unsafe_code, reason = "monitors, DPI, the registry and window queries")]
pub mod system;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "window enumeration, process queries and WinEvent hooks"
)]
pub mod tracker;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the dock window, its composition tree and its region"
)]
pub mod view;
