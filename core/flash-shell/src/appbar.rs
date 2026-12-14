//! app bar geometry and the taskbar identity lease, without the OS.
//!
//! An app bar reserves a strip of the work area along one screen edge: the bar proposes a rectangle
//! (`ABM_QUERYPOS`), the system moves it clear of the bars already there, and the bar keeps the side
//! the system chose and sets its thickness from it before it commits (`ABM_SETPOS`). Before it
//! unregisters, the bar commits a zero-thickness strip so the work area grows back at once.

/// A screen edge, numbered as `ABE_LEFT`, `ABE_TOP`, `ABE_RIGHT` and `ABE_BOTTOM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// `ABE_LEFT`.
    Left = 0,
    /// `ABE_TOP`.
    Top = 1,
    /// `ABE_RIGHT`.
    Right = 2,
    /// `ABE_BOTTOM`.
    Bottom = 3,
}

impl Edge {
    /// The `ABE_*` value.
    #[must_use]
    pub fn abe(self) -> u32 {
        self as u32
    }
}

/// A rectangle in physical screen pixels, right and bottom exclusive (a Win32 `RECT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge (exclusive).
    pub right: i32,
    /// Bottom edge (exclusive).
    pub bottom: i32,
}

impl Rect {
    /// The width, never negative.
    #[must_use]
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    /// The height, never negative.
    #[must_use]
    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }
}

/// The thickest strip a bar may reserve: half the monitor across the edge, so a bad setting can
/// never take the whole work area.
#[must_use]
pub fn clamp_thickness(edge: Edge, monitor: Rect, thickness: i32) -> i32 {
    let across = match edge {
        Edge::Left | Edge::Right => monitor.width(),
        Edge::Top | Edge::Bottom => monitor.height(),
    };
    thickness.clamp(0, across / 2)
}

/// The strip to propose: the whole length of `edge` on `monitor`, `thickness` pixels deep.
#[must_use]
pub fn propose(edge: Edge, monitor: Rect, thickness: i32) -> Rect {
    strip(edge, monitor, clamp_thickness(edge, monitor, thickness))
}

/// The strip to commit after `ABM_QUERYPOS` returned `queried`: the system's side of the edge is
/// kept and the opposite side moved by the same amount, so the bar keeps its thickness.
#[must_use]
pub fn settle(edge: Edge, monitor: Rect, queried: Rect, thickness: i32) -> Rect {
    strip(edge, queried, clamp_thickness(edge, monitor, thickness))
}

// `t` pixels of `base` along `edge`, measured from that edge.
fn strip(edge: Edge, base: Rect, t: i32) -> Rect {
    let mut rc = base;
    match edge {
        Edge::Left => rc.right = rc.left + t,
        Edge::Top => rc.bottom = rc.top + t,
        Edge::Right => rc.left = rc.right - t,
        Edge::Bottom => rc.top = rc.bottom - t,
    }
    rc
}

/// The taskbar window and the Explorer process that owns it. A window handle alone is not an
/// identity: Explorer can restart and a new window can reuse the number, so a hide or show is only
/// sent while both still match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayIdentity {
    /// The `Shell_TrayWnd` handle, as a number.
    pub hwnd: usize,
    /// Explorer's process id.
    pub pid: u32,
}

/// How the taskbar's identity changed between two looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseChange {
    /// The same window of the same Explorer.
    Same,
    /// A taskbar appeared where there was none (Explorer started).
    Appeared,
    /// Another window or another Explorer (Explorer restarted).
    Replaced,
    /// The taskbar is gone (Explorer exited or crashed).
    Gone,
    /// There was none and there is none.
    Absent,
}

impl LeaseChange {
    /// Whether a held hide and app bar must be applied again.
    #[must_use]
    pub fn needs_reconcile(self) -> bool {
        matches!(self, Self::Appeared | Self::Replaced)
    }
}

/// Compares the identity seen before with the one seen now.
#[must_use]
pub fn lease_change(before: Option<TrayIdentity>, now: Option<TrayIdentity>) -> LeaseChange {
    match (before, now) {
        (Some(a), Some(b)) if a == b => LeaseChange::Same,
        (Some(_), Some(_)) => LeaseChange::Replaced,
        (None, Some(_)) => LeaseChange::Appeared,
        (Some(_), None) => LeaseChange::Gone,
        (None, None) => LeaseChange::Absent,
    }
}

#[cfg(test)]
#[path = "appbar_tests.rs"]
mod tests;
