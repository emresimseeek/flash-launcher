//! Native Windows 11 system tray overflow (`TopLevelWindowForOverflowXamlIsland`) anchoring
//! and directional slide controller.
//!
//! The pure state machine ([`OverflowState`]), directional slide planner ([`SlidePlan`]) and
//! chevron glyph matcher ([`is_chevron_glyph`]) build and are unit-tested on every OS. On Windows,
//! [`NativeOverflow`] toggles Explorer's real overflow flyout through UI Automation
//! (`IUIAutomation` `InvokePattern` on the `SystemTray` chevron inside `Shell_TrayWnd`'s XAML
//! bridge — which works even while `Shell_TrayWnd` is hidden via `ABS_AUTOHIDE` + `SW_HIDE`,
//! without flashing the native taskbar), masks any bottom-right flash, and drives a compositor-
//! paced directional entrance:
//!
//! - **Top Bar (`above == false`):** masks Explorer's built-in upward XAML entrance with an empty
//!   region while it settles invisibly (`TOP_BAR_REVEAL_DELAY_MS`), then drops the flyout smoothly
//!   **top-to-bottom** from beneath the Top Bar bottom edge (`SetWindowPos` + top-edge
//!   `SetWindowRgn` clip) and restores `SetWindowRgn(None)` once settled.
//! - **Dock (`above == true`):** positions immediately above the Dock `^` button with zero bottom-
//!   right jump and glides **bottom-to-top** in lockstep with Explorer's native upward entrance,
//!   clipping any overlap below the Dock anchor edge and restoring `SetWindowRgn(None)` once clear.
//!
//! If UIA invocation fails or the native overflow window never appears within
//! [`OPEN_TIMEOUT_MS`], the caller cleanly falls back to the Glass System Tray Popover.

use crate::topbar::tray_popup::popover_origin;
use crate::units;

/// How long we wait for `TopLevelWindowForOverflowXamlIsland` to become visible after invoking
/// Explorer's chevron before falling back to the Glass System Tray Popover.
pub const OPEN_TIMEOUT_MS: u64 = 450;

/// How long Top Bar (`above == false`) masks the overflow window with an empty region so
/// Explorer's built-in bottom-to-top XAML entrance completes off-screen before the downward drop
/// begins.
pub const TOP_BAR_REVEAL_DELAY_MS: u64 = 120;

/// Duration of the Top Bar top-to-bottom drop animation in milliseconds.
pub const TOP_BAR_SLIDE_MS: u64 = 175;

/// Reveal delay for the Dock (`above == true`): zero because Explorer's native XAML entrance
/// already animates bottom-to-top.
pub const DOCK_REVEAL_DELAY_MS: u64 = 0;

/// Duration of the Dock bottom-to-top rise animation in milliseconds.
pub const DOCK_SLIDE_MS: u64 = 165;

/// Upward HWND travel in DIPs for the Dock bottom-to-top entrance.
pub const DOCK_RISE_DIP: f32 = 18.0;

/// Vertical gap in DIPs between the Top Bar's bottom edge and the Top Bar tray anchor (`anchor.y`),
/// matching `topbar::surface`'s `6.0 * scale` spacing so the clip line aligns with the bar bottom.
pub const TOP_BAR_CLIP_INSET_DIP: f32 = 6.0;

/// How long after the directional entrance finishes we keep the ephemeral anchor hook armed
/// (catching any trailing layout/DPI location change from Explorer before unhooking cleanly).
pub const ANCHOR_SETTLE_MS: u64 = 120;

/// How long we ignore duplicate toggle-close requests while Windows 11's ~170 ms close fade-out
/// animation completes.
pub const CLOSE_DEBOUNCE_MS: u64 = 260;

/// Polling cadence in milliseconds while waiting for open, settling or closing.
/// Stopped immediately once [`OverflowState`] returns to idle.
pub const OVERFLOW_POLL_MS: u32 = 25;

/// Locale-independent Segoe Fluent Icons glyph check for Explorer's "Show Hidden Icons" chevron
/// button (`ChevronUpSmall`, `ChevronDownSmall`, `ChevronUp`, `ChevronDown`).
#[must_use]
pub fn is_chevron_glyph(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|ch| matches!(ch, '\u{E971}' | '\u{E972}' | '\u{E70E}' | '\u{E70D}'))
}

/// Smooth cubic ease-out (`1 - (1 - t)^3`), clamped to `0.0..=1.0`.
#[must_use]
pub fn ease_out_cubic(t: f32) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let p = t.clamp(0.0, 1.0);
    let inv = 1.0 - p;
    1.0 - inv * inv * inv
}

/// Window-local clipping region applied during a directional slide, always restored to
/// [`ClipRegion::None`] (`SetWindowRgn(hwnd, None, true)`) once clear or finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipRegion {
    /// No clipping region — native window shape, rounded corners and shadow untouched.
    None,
    /// Empty region `(0, 0, 0, 0)` — hides the window completely while Explorer settles off-screen.
    Hidden,
    /// Rectangular clip in window-local pixel coordinates `(left, top, right, bottom)`.
    Rect {
        /// Left edge in window pixels.
        left: i32,
        /// Top edge in window pixels.
        top: i32,
        /// Right edge in window pixels.
        right: i32,
        /// Bottom edge in window pixels.
        bottom: i32,
    },
}

/// One sampled frame of a [`SlidePlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlideFrame {
    /// Window left X in screen pixels.
    pub x: i32,
    /// Window top Y in screen pixels.
    pub y: i32,
    /// Window-local clip region for this frame.
    pub clip: ClipRegion,
    /// Whether the slide has reached its final resting position.
    pub done: bool,
}

/// Pure directional entrance geometry for Top Bar (top-to-bottom) and Dock (bottom-to-top).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlidePlan {
    /// Resting window X in screen pixels.
    pub x: i32,
    /// Starting window Y in screen pixels (`start_y < target_y` for Top Bar; `start_y > target_y`
    /// for Dock).
    pub start_y: i32,
    /// Final resting window Y in screen pixels.
    pub target_y: i32,
    /// Window width in pixels.
    pub width: i32,
    /// Window height in pixels.
    pub height: i32,
    /// Screen Y line that clips overlap against the owning bar (`bar_bottom` when `!above`,
    /// `dock_top` when `above`).
    pub clip_edge_y: i32,
    /// Direction flag: `false` = Top Bar (top-to-bottom), `true` = Dock (bottom-to-top).
    pub above: bool,
    /// Initial hidden wait in milliseconds before moving.
    pub reveal_delay_ms: u64,
    /// Active slide duration in milliseconds after `reveal_delay_ms`.
    pub slide_ms: u64,
}

impl SlidePlan {
    /// Computes the directional slide plan for an overflow window of `size` `(width, height)`
    /// anchored at `anchor` `(x, y)` inside `work` `(left, top, right, bottom)`.
    #[must_use]
    pub fn compute(
        anchor: (i32, i32),
        size: (i32, i32),
        work: (i32, i32, i32, i32),
        scale: f32,
        above: bool,
    ) -> Self {
        let width = size.0.max(1);
        let height = size.1.max(1);
        let safe_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let (x, target_y) = popover_origin(anchor, (width, height), work, safe_scale, above);
        let (_, work_top, _, work_bottom) = work;

        if above {
            // Dock: strictly bottom-to-top (`start_y > target_y`), clipped above the dock edge.
            let rise = units::px(DOCK_RISE_DIP * safe_scale).max(1);
            let max_start = work_bottom.max(target_y + 1);
            let start_y = target_y.saturating_add(rise).min(max_start);
            let clip_edge_y = anchor.1.min(work_bottom);
            Self {
                x,
                start_y,
                target_y,
                width,
                height,
                clip_edge_y,
                above: true,
                reveal_delay_ms: DOCK_REVEAL_DELAY_MS,
                slide_ms: DOCK_SLIDE_MS,
            }
        } else {
            // Top Bar: strictly top-to-bottom (`start_y < target_y`), emerging cleanly from
            // beneath the Top Bar bottom edge (`clip_edge_y`).
            let inset = units::px(TOP_BAR_CLIP_INSET_DIP * safe_scale).max(0);
            let clip_edge_y = target_y.saturating_sub(inset).max(work_top);
            let start_y = clip_edge_y.saturating_sub(height);
            Self {
                x,
                start_y,
                target_y,
                width,
                height,
                clip_edge_y,
                above: false,
                reveal_delay_ms: TOP_BAR_REVEAL_DELAY_MS,
                slide_ms: TOP_BAR_SLIDE_MS,
            }
        }
    }

    /// Total duration of the directional entrance (reveal delay + slide) in milliseconds.
    #[must_use]
    pub const fn total_duration_ms(&self) -> u64 {
        self.reveal_delay_ms.saturating_add(self.slide_ms)
    }

    /// Samples the window position and clip region at `elapsed_ms` since the window became visible.
    #[must_use]
    pub fn sample(&self, elapsed_ms: u64) -> SlideFrame {
        if elapsed_ms < self.reveal_delay_ms {
            return SlideFrame {
                x: self.x,
                y: self.start_y,
                clip: ClipRegion::Hidden,
                done: false,
            };
        }
        let slide_elapsed = elapsed_ms - self.reveal_delay_ms;
        if slide_elapsed >= self.slide_ms || self.slide_ms == 0 {
            return SlideFrame {
                x: self.x,
                y: self.target_y,
                clip: ClipRegion::None,
                done: true,
            };
        }
        let progress = units::share(slide_elapsed, self.slide_ms);
        let eased = ease_out_cubic(progress);
        let delta = units::f(self.target_y - self.start_y);
        let y = self.start_y + units::px(delta * eased);
        let clip = if self.above {
            let clip_bottom = (self.clip_edge_y - y).clamp(0, self.height);
            if clip_bottom >= self.height {
                ClipRegion::None
            } else if clip_bottom == 0 {
                ClipRegion::Hidden
            } else {
                ClipRegion::Rect {
                    left: 0,
                    top: 0,
                    right: self.width,
                    bottom: clip_bottom,
                }
            }
        } else {
            let clip_top = (self.clip_edge_y - y).clamp(0, self.height);
            if clip_top == 0 {
                ClipRegion::None
            } else if clip_top >= self.height {
                ClipRegion::Hidden
            } else {
                ClipRegion::Rect {
                    left: 0,
                    top: clip_top,
                    right: self.width,
                    bottom: self.height,
                }
            }
        };
        SlideFrame {
            x: self.x,
            y,
            clip,
            done: false,
        }
    }
}

/// Decision returned by [`OverflowState::on_toggle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleDecision {
    /// Open native overflow and anchor it; `seq` correlates any asynchronous invoke failure.
    Open(u64),
    /// Toggle the currently visible native overflow closed.
    Close,
    /// A close fade-out animation is already in flight; ignore the duplicate click.
    Ignore,
}

/// Decision returned by [`OverflowState::on_tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickDecision {
    /// Keep the poll timer running and wait.
    KeepWaiting,
    /// Native overflow just became visible; begin the directional entrance animation now.
    BeginAnimation,
    /// Directional entrance animation is actively playing (driven by the compositor frame loop).
    Animating,
    /// Native overflow is visible during post-slide settle; re-assert its resting position if
    /// Explorer shifted it.
    EnsureAnchored,
    /// Native overflow failed to appear before [`OPEN_TIMEOUT_MS`]; disarm and fall back to Glass.
    FallbackToGlass,
    /// Transition finished; restore native window state, disarm the hook and stop the poll timer.
    Disarm,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Opening {
        seq: u64,
        started_ms: u64,
    },
    Animating {
        shown_ms: u64,
    },
    Settling {
        settled_ms: u64,
    },
    Closing {
        started_ms: u64,
    },
}

/// Pure transition state machine for anchoring and animating Windows 11's native overflow flyout.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OverflowState {
    next_seq: u64,
    phase: Phase,
}

impl OverflowState {
    /// Whether any open, animation, settle or close transition is currently active.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Whether the directional entrance animation is currently running and needs compositor frames.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        matches!(self.phase, Phase::Animating { .. })
    }

    /// Elapsed milliseconds since the overflow window became visible while animating.
    #[must_use]
    pub fn anim_elapsed_ms(&self, now_ms: u64) -> Option<u64> {
        match self.phase {
            Phase::Animating { shown_ms } => Some(now_ms.saturating_sub(shown_ms)),
            _ => None,
        }
    }

    /// Computes what clicking the Top Bar or Dock `^` tray button should do.
    pub fn on_toggle(&mut self, now_ms: u64, currently_visible: bool) -> ToggleDecision {
        if let Phase::Closing { started_ms } = self.phase
            && currently_visible
            && now_ms.saturating_sub(started_ms) < CLOSE_DEBOUNCE_MS
        {
            return ToggleDecision::Ignore;
        }
        if currently_visible {
            self.phase = Phase::Closing { started_ms: now_ms };
            return ToggleDecision::Close;
        }
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        let seq = self.next_seq;
        self.phase = Phase::Opening {
            seq,
            started_ms: now_ms,
        };
        ToggleDecision::Open(seq)
    }

    /// Records that the ephemeral `WinEvent` hook already caught and positioned the window at
    /// `shown_ms`.
    pub fn on_hook_shown(&mut self, shown_ms: u64) {
        if matches!(self.phase, Phase::Opening { .. }) {
            self.phase = Phase::Animating { shown_ms };
        }
    }

    /// Transitions from `Animating` into the short post-slide `Settling` window once the slide
    /// reaches its resting position.
    pub fn on_animation_done(&mut self, now_ms: u64) {
        if matches!(self.phase, Phase::Animating { .. }) {
            self.phase = Phase::Settling { settled_ms: now_ms };
        }
    }

    /// Records that asynchronous UIA chevron invocation failed for `seq`.
    /// Returns `true` when `seq` matches the active `Opening` attempt and the caller should fall
    /// back to the Glass System Tray Popover immediately.
    pub fn on_invoke_failed(&mut self, seq: u64) -> bool {
        if matches!(self.phase, Phase::Opening { seq: active, .. } if active == seq) {
            self.phase = Phase::Idle;
            true
        } else {
            false
        }
    }

    /// Advances the active transition on a timer tick.
    pub fn on_tick(&mut self, now_ms: u64, currently_visible: bool) -> TickDecision {
        match self.phase {
            Phase::Idle => TickDecision::Disarm,
            Phase::Opening { started_ms, .. } => {
                if currently_visible {
                    self.phase = Phase::Animating { shown_ms: now_ms };
                    TickDecision::BeginAnimation
                } else if now_ms.saturating_sub(started_ms) >= OPEN_TIMEOUT_MS {
                    self.phase = Phase::Idle;
                    TickDecision::FallbackToGlass
                } else {
                    TickDecision::KeepWaiting
                }
            }
            Phase::Animating { .. } => {
                if currently_visible {
                    TickDecision::Animating
                } else {
                    self.phase = Phase::Idle;
                    TickDecision::Disarm
                }
            }
            Phase::Settling { settled_ms } => {
                if !currently_visible || now_ms.saturating_sub(settled_ms) >= ANCHOR_SETTLE_MS {
                    self.phase = Phase::Idle;
                    TickDecision::Disarm
                } else {
                    TickDecision::EnsureAnchored
                }
            }
            Phase::Closing { started_ms } => {
                if !currently_visible || now_ms.saturating_sub(started_ms) >= CLOSE_DEBOUNCE_MS {
                    self.phase = Phase::Idle;
                    TickDecision::Disarm
                } else {
                    TickDecision::KeepWaiting
                }
            }
        }
    }

    /// Immediately resets to idle (for shutdown or explicit cancel).
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }
}

#[cfg(windows)]
#[path = "overflow_win.rs"]
mod win;

#[cfg(windows)]
pub use win::{NativeOverflow, ToggleOutcome};

#[cfg(test)]
#[path = "overflow_tests.rs"]
mod tests;
