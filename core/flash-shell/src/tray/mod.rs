//! System tray icon mirror, click dispatch, context-menu watch and crash-safe native taskbar peek
//! fallback.
//!
//! [`model`], [`menu_watch`] and [`peek`] hold the cross-platform pure data types, `SHELLTRAYDATA`
//! wire parser, icon store, right-click menu watch and peek auto-dismiss state machines; on
//! Windows, `proxy` runs a lightweight `Shell_TrayWnd` `WM_COPYDATA` proxy that forwards every
//! message unchanged to Explorer while mirroring live icons to the UI thread, and `dispatch`
//! forwards tile clicks back to each app.

#[cfg_attr(
    windows,
    expect(
        unsafe_code,
        reason = "Win32 foreground, process ID and popup menu visibility queries for tray context-menu watch"
    )
)]
pub mod menu_watch;
pub mod model;
#[cfg_attr(
    windows,
    expect(
        unsafe_code,
        reason = "Win32 UIA chevron invocation and SetWinEventHook anchoring for Windows 11 native overflow"
    )
)]
pub mod overflow;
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
