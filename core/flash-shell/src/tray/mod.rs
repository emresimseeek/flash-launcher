//! System tray icon mirror, click dispatch and crash-safe native taskbar peek fallback.
//!
//! [`model`] and [`peek`] hold the cross-platform pure data types, `SHELLTRAYDATA` wire parser,
//! icon store and peek auto-dismiss state machine; on Windows, [`proxy`] runs a lightweight
//! `Shell_TrayWnd` `WM_COPYDATA` proxy that forwards every message unchanged to Explorer while
//! mirroring live icons to the UI thread, and [`dispatch`] forwards tile clicks back to each app.

pub mod model;
#[cfg_attr(
    windows,
    expect(
        unsafe_code,
        reason = "Win32 cursor, foreground and tray-window visibility queries for peek auto-dismiss"
    )
)]
pub mod peek;

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 AllowSetForegroundWindow and PostMessageW dispatch for tray icon clicks"
)]
pub mod dispatch;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Win32 Shell_TrayWnd WM_COPYDATA proxy forwarding and HICON pixel capture"
)]
pub mod proxy;
