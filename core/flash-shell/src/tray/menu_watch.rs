//! Context-menu watch state machine for the Glass System Tray Popover.
//!
//! Keeps `TrayPopup` open behind a tray icon's native right-click context menu (matching Windows
//! 11's native tray overflow UX), then restores focus cleanly if the user clicks back onto the
//! popover or closes the popover once the menu dismisses elsewhere.
//!
//! The pure state machine ([`MenuWatch`], [`MenuProbe`], [`MenuAction`]) compiles and is
//! unit-tested on every OS; on Windows `probe` inspects `#32768` popup menus, XAML popups and
//! the foreground window's owning process without blocking.

/// Grace period after dispatching a right-click while the target app spawns its context menu.
pub const MENU_OPEN_GRACE_MS: u64 = 700;

/// Polling interval in milliseconds while [`MenuWatch`] is active.
pub const MENU_WATCH_POLL_MS: u32 = 120;

/// Live Win32 snapshot fed into [`MenuWatch::step`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuProbe {
    /// Monotonic timestamp in milliseconds.
    pub now_ms: u64,
    /// A Win32 `#32768` popup menu (or owner XAML popup) is currently visible.
    pub popup_menu_visible: bool,
    /// The foreground window is a visible menu/popup owned by the right-clicked icon's process
    /// (excluding normal or maximized main application windows).
    pub owner_menu_foreground: bool,
    /// The foreground window is our own Glass System Tray Popover.
    pub foreground_is_popup: bool,
}

/// Decision returned by [`MenuWatch::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    /// Keep the popover open and continue polling the context menu.
    KeepWatching,
    /// Stop watching, restore topmost Z-order, and keep the popover open (focus returned to it).
    ReturnToPopup,
    /// Stop watching and close the popover cleanly (menu dismissed elsewhere or never opened).
    ClosePopup,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Opening {
        started_ms: u64,
        owner_pid: u32,
    },
    MenuOpen {
        owner_pid: u32,
    },
}

/// Pure state machine tracking an active tray icon right-click context menu.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MenuWatch {
    phase: Phase,
}

impl MenuWatch {
    /// Whether a right-click context menu watch is currently active (`Opening` or `MenuOpen`).
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Process ID of the tray icon whose context menu is currently being watched.
    #[must_use]
    pub const fn owner_pid(&self) -> Option<u32> {
        match self.phase {
            Phase::Idle => None,
            Phase::Opening { owner_pid, .. } | Phase::MenuOpen { owner_pid } => Some(owner_pid),
        }
    }

    /// Starts (or resets, e.g. on a second right-click) watching a context menu owned by
    /// `owner_pid` in the `Opening` grace window.
    pub fn start(&mut self, now_ms: u64, owner_pid: u32) {
        self.phase = Phase::Opening {
            started_ms: now_ms,
            owner_pid,
        };
    }

    /// Stops watching immediately and returns to idle.
    pub fn stop(&mut self) {
        self.phase = Phase::Idle;
    }

    /// Advances the watch state using `probe`.
    #[must_use]
    pub fn step(&mut self, probe: MenuProbe) -> MenuAction {
        let menu_active = probe.popup_menu_visible || probe.owner_menu_foreground;
        match self.phase {
            Phase::Idle => MenuAction::ReturnToPopup,
            Phase::Opening {
                started_ms,
                owner_pid,
            } => {
                if menu_active {
                    self.phase = Phase::MenuOpen { owner_pid };
                    return MenuAction::KeepWatching;
                }
                if probe.now_ms.saturating_sub(started_ms) < MENU_OPEN_GRACE_MS {
                    return MenuAction::KeepWatching;
                }
                self.phase = Phase::Idle;
                if probe.foreground_is_popup {
                    MenuAction::ReturnToPopup
                } else {
                    MenuAction::ClosePopup
                }
            }
            Phase::MenuOpen { .. } => {
                if menu_active {
                    return MenuAction::KeepWatching;
                }
                self.phase = Phase::Idle;
                if probe.foreground_is_popup {
                    MenuAction::ReturnToPopup
                } else {
                    MenuAction::ClosePopup
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win::probe;

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GWL_STYLE, GetForegroundWindow, GetWindowLongW, GetWindowRect,
        GetWindowThreadProcessId, IsWindowVisible, IsZoomed, WS_CAPTION, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_THICKFRAME,
    };
    use windows::core::{PCWSTR, w};

    use super::MenuProbe;

    /// Captures the live Win32 menu/foreground snapshot for [`super::MenuWatch::step`].
    #[must_use]
    pub fn probe(now_ms: u64, popup_hwnd: HWND, owner_pid: u32) -> MenuProbe {
        // SAFETY: plain read-only foreground window query.
        let fg = unsafe { GetForegroundWindow() };
        let foreground_is_popup = !fg.is_invalid() && fg == popup_hwnd;
        let popup_menu_visible = has_visible_popup_menu(owner_pid);
        let owner_menu_foreground = !foreground_is_popup
            && owner_pid != 0
            && !fg.is_invalid()
            && window_pid(fg) == Some(owner_pid)
            && is_menu_like_window(fg);

        MenuProbe {
            now_ms,
            popup_menu_visible,
            owner_menu_foreground,
            foreground_is_popup,
        }
    }

    /// Returns `true` when any classic Win32 `#32768` menu window is visible, or when `owner_pid`
    /// currently displays a visible `Xaml_WindowedPopupClass` context menu.
    fn has_visible_popup_menu(owner_pid: u32) -> bool {
        if has_visible_class(w!("#32768"), None) {
            return true;
        }
        owner_pid != 0 && has_visible_class(w!("Xaml_WindowedPopupClass"), Some(owner_pid))
    }

    fn has_visible_class(class: PCWSTR, required_pid: Option<u32>) -> bool {
        let mut after: Option<HWND> = None;
        for _ in 0..32 {
            // SAFETY: enumerating top-level windows with a static nul-terminated class name.
            let Ok(hwnd) = (unsafe { FindWindowExW(None, after, class, PCWSTR::null()) }) else {
                break;
            };
            if hwnd.is_invalid() {
                break;
            }
            after = Some(hwnd);
            if let Some(pid) = required_pid
                && window_pid(hwnd) != Some(pid)
            {
                continue;
            }
            if is_visible_non_empty(hwnd) {
                return true;
            }
        }
        false
    }

    fn is_visible_non_empty(hwnd: HWND) -> bool {
        // SAFETY: plain read-only visibility and geometry queries.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return false;
            }
            let mut r = RECT::default();
            GetWindowRect(hwnd, &raw mut r).is_ok() && r.right > r.left && r.bottom > r.top
        }
    }

    /// Distinguishes a visible custom context menu / popup owned by `owner_pid` from a normal or
    /// maximized main application window (e.g. after clicking "Open" in the app's tray menu).
    fn is_menu_like_window(hwnd: HWND) -> bool {
        // SAFETY: plain read-only window state and style queries.
        unsafe {
            if !is_visible_non_empty(hwnd) || IsZoomed(hwnd).as_bool() {
                return false;
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE).cast_unsigned();
            if (style & (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0 | WS_THICKFRAME.0)) != 0 {
                return false;
            }
            (style & WS_CAPTION.0) != WS_CAPTION.0
        }
    }

    fn window_pid(hwnd: HWND) -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: `pid` is live for the call.
        let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        (tid != 0 && pid != 0).then_some(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_grace_waits_for_menu_then_stays_open_while_menu_active() {
        let mut watch = MenuWatch::default();
        assert!(!watch.is_active());
        assert_eq!(watch.owner_pid(), None);

        watch.start(1_000, 4242);
        assert!(watch.is_active());
        assert_eq!(watch.owner_pid(), Some(4242));

        // During opening grace, even after TrayPopup loses foreground, keep watching.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 1_200,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );

        // Native `#32768` menu appears -> transitions to MenuOpen and stays open indefinitely.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 1_320,
                popup_menu_visible: true,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 15_000,
                popup_menu_visible: true,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );
        assert!(watch.is_active());
    }

    #[test]
    fn menu_closed_and_clicked_outside_closes_popup() {
        let mut watch = MenuWatch::default();
        watch.start(100, 777);

        // Custom owner popup menu detected.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 220,
                popup_menu_visible: false,
                owner_menu_foreground: true,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );

        // User clicked outside (desktop / another app) or selected a menu item -> close popup.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 340,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::ClosePopup
        );
        assert!(!watch.is_active());
        assert_eq!(watch.owner_pid(), None);
    }

    #[test]
    fn menu_closed_and_clicked_back_on_popup_returns_to_popup() {
        let mut watch = MenuWatch::default();
        watch.start(500, 9001);

        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 620,
                popup_menu_visible: true,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );

        // Menu dismissed because the user clicked back onto TrayPopup -> stay open & restore topmost.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 800,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: true,
            }),
            MenuAction::ReturnToPopup
        );
        assert!(!watch.is_active());
    }

    #[test]
    fn opening_timeout_without_menu_closes_unless_foreground_stayed_on_popup() {
        let mut watch = MenuWatch::default();
        watch.start(2_000, 123);

        // Just before grace expires -> still watching.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 2_000 + MENU_OPEN_GRACE_MS - 1,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );

        // Grace expires with foreground elsewhere -> close cleanly.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 2_000 + MENU_OPEN_GRACE_MS,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::ClosePopup
        );
        assert!(!watch.is_active());

        // If an icon ignored right-click and focus never left TrayPopup, return to popup cleanly.
        watch.start(5_000, 456);
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 5_000 + MENU_OPEN_GRACE_MS,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: true,
            }),
            MenuAction::ReturnToPopup
        );
        assert!(!watch.is_active());
    }

    #[test]
    fn second_right_click_resets_watch_to_new_owner_and_fresh_grace() {
        let mut watch = MenuWatch::default();
        watch.start(1_000, 111);

        // First menu opens.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 1_120,
                popup_menu_visible: true,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );
        assert_eq!(watch.owner_pid(), Some(111));

        // User right-clicks a second tray icon directly -> resets to Opening with fresh grace.
        watch.start(2_000, 222);
        assert_eq!(watch.owner_pid(), Some(222));

        // Brief gap while the first menu closes and the second menu spawns stays open!
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 2_250,
                popup_menu_visible: false,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );

        // Second menu appears and stays open.
        assert_eq!(
            watch.step(MenuProbe {
                now_ms: 2_400,
                popup_menu_visible: true,
                owner_menu_foreground: false,
                foreground_is_popup: false,
            }),
            MenuAction::KeepWatching
        );
        assert_eq!(watch.owner_pid(), Some(222));
    }
}
