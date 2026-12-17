//! Crash-safe native taskbar peek state machine and optional bottom-right corner dwell trigger.
//!
//! The pure state machines ([`PeekMachine`] and [`CornerTrigger`]) build and are unit-tested on
//! every OS; on Windows [`probe`] inspects the live cursor, foreground window and native tray /
//! overflow / context-menu windows without blocking Explorer.

use crate::appbar::Rect;

/// Initial travel grace after opening native taskbar peek (e.g. from the top-right Glass Tray
/// Popover's "Open Windows tray" button) before dismissing when the cursor has not reached the
/// taskbar yet.
pub const OPEN_GRACE_MS: u64 = 2_500;

/// Calm grace after the cursor leaves the taskbar / overflow area before re-hiding.
pub const LEAVE_GRACE_MS: u64 = 650;

/// Minimum elapsed time before a foreground change to a non-tray window dismisses peek.
const CLICK_AWAY_MIN_MS: u64 = 200;

/// Dwell duration at the bottom-right hot corner before optional corner peek activates.
pub const CORNER_DWELL_MS: u64 = 220;

/// Width of the bottom-right hot corner strip in physical pixels (at 100% DPI; scaled by caller).
pub const CORNER_WIDTH_DIP: i32 = 48;

/// Height of the bottom-right hot corner strip in physical pixels (at 100% DPI; scaled by caller).
pub const CORNER_HEIGHT_DIP: i32 = 8;

/// Live snapshot fed into [`PeekMachine::step`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent Win32 peek probe flags"
)]
pub struct PeekProbe {
    /// Monotonic timestamp in milliseconds.
    pub now_ms: u64,
    /// Cursor lies inside a taskbar, overflow island or `#32768` menu rectangle.
    pub cursor_in_tray: bool,
    /// A native tray overflow window or `#32768` context menu is currently visible.
    pub tray_popup_visible: bool,
    /// The foreground window is the taskbar, overflow island, context menu or shell flyout.
    pub foreground_is_tray: bool,
    /// Current foreground window handle (0 if none).
    pub foreground_hwnd: u64,
    /// Whether the Escape key is currently pressed.
    pub escape_pressed: bool,
}

/// Decision returned by [`PeekMachine::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeekAction {
    /// Keep the native taskbar peek open and continue polling.
    Keep,
    /// Dismiss the peek; the caller must perform teardown and call [`PeekMachine::stop`].
    Dismiss,
}

/// Pure auto-dismiss state machine for native Windows taskbar peek.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PeekMachine {
    active: bool,
    started_ms: u64,
    initial_fg: u64,
    entered_tray: bool,
    left_at_ms: Option<u64>,
}

impl PeekMachine {
    /// Whether native taskbar peek is currently active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Starts peeking at `now_ms`, remembering the foreground window so a click into another app
    /// dismisses peek cleanly.
    pub fn start(&mut self, now_ms: u64, foreground_hwnd: u64) {
        self.active = true;
        self.started_ms = now_ms;
        self.initial_fg = foreground_hwnd;
        self.entered_tray = false;
        self.left_at_ms = None;
    }

    /// Ends peek immediately.
    pub fn stop(&mut self) {
        self.active = false;
        self.entered_tray = false;
        self.left_at_ms = None;
    }

    /// Advances the state machine using `probe` without clearing `active`; callers invoke
    /// [`Self::stop`] inside their teardown path when [`PeekAction::Dismiss`] is returned.
    #[must_use]
    pub fn step(&mut self, probe: PeekProbe) -> PeekAction {
        if !self.active {
            return PeekAction::Dismiss;
        }
        if probe.escape_pressed {
            return PeekAction::Dismiss;
        }
        if probe.cursor_in_tray || probe.tray_popup_visible || probe.foreground_is_tray {
            if probe.cursor_in_tray || probe.tray_popup_visible {
                self.entered_tray = true;
            }
            self.left_at_ms = None;
            return PeekAction::Keep;
        }
        let elapsed = probe.now_ms.saturating_sub(self.started_ms);
        if elapsed >= CLICK_AWAY_MIN_MS
            && probe.foreground_hwnd != 0
            && probe.foreground_hwnd != self.initial_fg
        {
            return PeekAction::Dismiss;
        }
        if !self.entered_tray {
            if elapsed >= OPEN_GRACE_MS {
                return PeekAction::Dismiss;
            }
            return PeekAction::Keep;
        }
        let since = *self.left_at_ms.get_or_insert(probe.now_ms);
        if probe.now_ms.saturating_sub(since) >= LEAVE_GRACE_MS {
            return PeekAction::Dismiss;
        }
        PeekAction::Keep
    }
}

/// Optional bottom-right hot-corner dwell detector (`dock.tray_peek`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CornerTrigger {
    since_ms: Option<u64>,
}

impl CornerTrigger {
    /// Resets any pending corner dwell.
    pub fn reset(&mut self) {
        self.since_ms = None;
    }

    /// Checks whether `(x, y)` has rested inside the bottom-right corner of `bounds` for at least
    /// [`CORNER_DWELL_MS`].
    pub fn check(
        &mut self,
        (x, y): (i32, i32),
        bounds: Rect,
        (corner_w, corner_h): (i32, i32),
        now_ms: u64,
    ) -> bool {
        let in_corner = x >= bounds.right - corner_w.max(8)
            && x <= bounds.right
            && y >= bounds.bottom - corner_h.max(4)
            && y <= bounds.bottom;
        if !in_corner {
            self.since_ms = None;
            return false;
        }
        let start = *self.since_ms.get_or_insert(now_ms);
        if now_ms.saturating_sub(start) >= CORNER_DWELL_MS {
            self.since_ms = None;
            true
        } else {
            false
        }
    }
}

#[cfg(windows)]
pub use win::{foreground_hwnd, primary_bounds, probe};

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect,
        GetWindowThreadProcessId, IsWindowVisible,
    };
    use windows::core::{PCWSTR, w};

    use super::PeekProbe;
    use crate::appbar::Rect;
    use crate::dock::system;

    const MARGIN_PX: i32 = 8;

    /// Current foreground window handle as `u64` (0 if none).
    #[must_use]
    pub fn foreground_hwnd() -> u64 {
        // SAFETY: plain read-only query.
        let fg = unsafe { GetForegroundWindow() };
        (fg.0 as isize).cast_unsigned() as u64
    }

    /// Primary monitor bounds and scale, if available.
    #[must_use]
    pub fn primary_bounds() -> Option<(Rect, f32)> {
        let m = system::monitors().into_iter().next()?;
        Some((
            Rect {
                left: m.bounds.left,
                top: m.bounds.top,
                right: m.bounds.right,
                bottom: m.bounds.bottom,
            },
            crate::units::scale(m.dpi),
        ))
    }

    /// Reads the live Win32 state needed by [`super::PeekMachine::step`].
    #[must_use]
    pub fn probe(now_ms: u64) -> PeekProbe {
        let mut pt = POINT::default();
        // SAFETY: `pt` is live for the call.
        let _ = unsafe { GetCursorPos(&raw mut pt) };

        // SAFETY: plain read-only queries.
        let fg = unsafe { GetForegroundWindow() };
        let fg_class = class_name(fg);
        let foreground_is_tray = is_tray_related_class(&fg_class);
        // SAFETY: plain read-only key state query.
        let escape_key = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) };
        let escape_pressed = (escape_key & 0x8000u16.cast_signed()) != 0;

        let mut cursor_in_tray = false;
        let mut tray_popup_visible = false;

        // Check real Explorer taskbars (skipping our own process's proxy).
        let mine = std::process::id();
        for cls in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            for hwnd in find_all(cls) {
                if owner_pid(hwnd) == Some(mine) {
                    continue;
                }
                if let Some(r) = visible_rect(hwnd)
                    && contains_with_margin(r, pt, MARGIN_PX)
                {
                    cursor_in_tray = true;
                }
            }
        }

        // Check native overflow windows and classic `#32768` context menus.
        for cls in [
            w!("TopLevelWindowForOverflowXamlIsland"),
            w!("NotifyIconOverflowWindow"),
            w!("#32768"),
        ] {
            for hwnd in find_all(cls) {
                if let Some(r) = visible_rect(hwnd) {
                    tray_popup_visible = true;
                    if contains_with_margin(r, pt, MARGIN_PX) {
                        cursor_in_tray = true;
                    }
                }
            }
        }

        PeekProbe {
            now_ms,
            cursor_in_tray,
            tray_popup_visible,
            foreground_is_tray,
            foreground_hwnd: (fg.0 as isize).cast_unsigned() as u64,
            escape_pressed,
        }
    }

    fn is_tray_related_class(class: &str) -> bool {
        matches!(
            class,
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "#32768"
                | "ControlCenterWindow"
                | "Windows.UI.Core.CoreWindow"
                | "Xaml_WindowedPopupClass"
        )
    }

    fn find_all(class: PCWSTR) -> Vec<HWND> {
        let mut out = Vec::new();
        let mut after: Option<HWND> = None;
        for _ in 0..32 {
            // SAFETY: searching top-level windows with a static nul-terminated class name.
            let Ok(hwnd) = (unsafe { FindWindowExW(None, after, class, PCWSTR::null()) }) else {
                break;
            };
            if hwnd.is_invalid() {
                break;
            }
            out.push(hwnd);
            after = Some(hwnd);
        }
        out
    }

    fn visible_rect(hwnd: HWND) -> Option<RECT> {
        // SAFETY: plain read-only queries on a window handle.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return None;
            }
            let mut r = RECT::default();
            GetWindowRect(hwnd, &raw mut r).ok()?;
            (r.right > r.left && r.bottom > r.top).then_some(r)
        }
    }

    fn contains_with_margin(r: RECT, p: POINT, margin: i32) -> bool {
        p.x >= r.left - margin
            && p.x <= r.right + margin
            && p.y >= r.top - margin
            && p.y <= r.bottom + margin
    }

    fn owner_pid(hwnd: HWND) -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: `pid` is live for the call.
        let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        (tid != 0 && pid != 0).then_some(pid)
    }

    fn class_name(hwnd: HWND) -> String {
        if hwnd.is_invalid() {
            return String::new();
        }
        let mut buf = [0u16; 64];
        // SAFETY: `buf` outlives the call and its length is passed.
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_dismisses_while_cursor_or_overflow_or_context_menu_active() {
        let mut m = PeekMachine::default();
        m.start(1_000, 42);
        assert!(m.is_active());

        // Stays active while moving toward tray within open grace.
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 2_000,
                foreground_hwnd: 42,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );

        // Enters tray -> stays active indefinitely.
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 5_000,
                cursor_in_tray: true,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );

        // Cursor leaves tray, but a `#32768` menu or overflow island is visible -> stays active!
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 9_000,
                tray_popup_visible: true,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );

        // Foreground is tray / flyout -> stays active!
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 12_000,
                foreground_is_tray: true,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );
    }

    #[test]
    fn dismisses_after_leave_grace_or_escape_or_click_away_until_caller_stops() {
        let mut m = PeekMachine::default();
        m.start(100, 10);
        // Enter tray first.
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 200,
                cursor_in_tray: true,
                foreground_hwnd: 10,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );
        // Leave tray: grace starts at 300.
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 300,
                foreground_hwnd: 10,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 300 + LEAVE_GRACE_MS - 1,
                foreground_hwnd: 10,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );
        // Past leave grace -> returns Dismiss while staying active so end_peek() runs teardown!
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 300 + LEAVE_GRACE_MS,
                foreground_hwnd: 10,
                ..PeekProbe::default()
            }),
            PeekAction::Dismiss
        );
        assert!(m.is_active());
        m.stop();
        assert!(!m.is_active());

        // Escape dismisses immediately while leaving active=true for caller teardown.
        m.start(1_000, 10);
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 1_050,
                cursor_in_tray: true,
                escape_pressed: true,
                ..PeekProbe::default()
            }),
            PeekAction::Dismiss
        );
        assert!(m.is_active());
        m.stop();
        assert!(!m.is_active());

        // Clicking a different normal app dismisses immediately after brief settle while leaving
        // active=true for caller teardown.
        m.start(2_000, 10);
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 2_300,
                foreground_hwnd: 99,
                ..PeekProbe::default()
            }),
            PeekAction::Dismiss
        );
        assert!(m.is_active());
        m.stop();
        assert!(!m.is_active());
    }

    #[test]
    fn open_grace_expires_if_user_never_moves_to_taskbar() {
        let mut m = PeekMachine::default();
        m.start(1_000, 5);
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 1_000 + OPEN_GRACE_MS - 1,
                foreground_hwnd: 5,
                ..PeekProbe::default()
            }),
            PeekAction::Keep
        );
        assert_eq!(
            m.step(PeekProbe {
                now_ms: 1_000 + OPEN_GRACE_MS,
                foreground_hwnd: 5,
                ..PeekProbe::default()
            }),
            PeekAction::Dismiss
        );
        assert!(m.is_active());
        m.stop();
        assert!(!m.is_active());
    }

    #[test]
    fn corner_trigger_requires_dwell_in_bottom_right() {
        let mut c = CornerTrigger::default();
        let bounds = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(!c.check((100, 100), bounds, (48, 8), 0));
        assert!(!c.check((1910, 1078), bounds, (48, 8), 100));
        assert!(!c.check((1910, 1078), bounds, (48, 8), 100 + CORNER_DWELL_MS - 1));
        assert!(c.check((1910, 1078), bounds, (48, 8), 100 + CORNER_DWELL_MS));
        // Resets after firing.
        assert!(!c.check((1910, 1078), bounds, (48, 8), 1_000));
    }
}
