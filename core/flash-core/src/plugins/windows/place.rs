//! Pure window placement geometry and bounded in-memory placement history.
//!
//! Operates in a single top-left-origin coordinate space (y grows downward) supplied by the app.
//! Placement computation performs no I/O and allocates nothing on the heap.

use super::builtins::BuiltinId;

/// Maximum number of displays accepted in one placement or layout-save request.
pub const MAX_SCREENS: usize = 16;
/// Number of distinct windows remembered for Restore and repeat cycling.
pub const MEMORY_CAP: usize = 64;
/// Maximum windows kept per display slot in a saved layout.
pub const MAX_LAYOUT_ENTRIES_PER_DISPLAY: usize = 8;
/// Maximum total windows kept across all displays in a saved layout.
pub const MAX_LAYOUT_ENTRIES: usize = 32;

/// Placement flag: target frame equals the current frame within 1 unit, so nothing is set.
pub const PLACEMENT_FLAG_UNCHANGED: u32 = 1;
/// Placement flag: Restore was requested for a window with no saved prior frame.
pub const PLACEMENT_FLAG_NOTHING_TO_RESTORE: u32 = 2;
/// Placement flag: a display move or display-repeat command ran with only one screen.
pub const PLACEMENT_FLAG_NO_OTHER_SCREEN: u32 = 4;

/// Maximum shortfall (in points) where a stepped-size window (such as a terminal grid) still
/// counts as sitting where Flash placed it.
const STEPPED_SIZE_SLACK_UNITS: f64 = 64.0;
/// Position and size tolerance (in screen units) for equality checks.
const FRAME_TOLERANCE_UNITS: f64 = 1.0;

/// A rectangle in top-left-origin screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowRect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width (positive).
    pub width: f64,
    /// Height (positive).
    pub height: f64,
}

impl WindowRect {
    /// Right edge (`x + width`).
    #[must_use]
    pub fn right(self) -> f64 {
        self.x + self.width
    }

    /// Bottom edge (`y + height`).
    #[must_use]
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// True when all four coordinates are finite and width and height are positive.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    /// True when `self` lies completely inside `outer`.
    #[must_use]
    pub fn is_inside(self, outer: WindowRect) -> bool {
        self.x >= outer.x
            && self.y >= outer.y
            && self.right() <= outer.right()
            && self.bottom() <= outer.bottom()
    }

    /// Overlap area between `self` and `other`, or `0.0` when disjoint.
    #[must_use]
    fn overlap_area(self, other: WindowRect) -> f64 {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 > x0 && y1 > y0 {
            (x1 - x0) * (y1 - y0)
        } else {
            0.0
        }
    }

    /// True when the point `(px, py)` lies inside `self` (half-open on right/bottom).
    #[must_use]
    fn contains_point(self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

/// One display's geometry in the app's coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowScreen {
    /// Full display frame.
    pub frame: WindowRect,
    /// Usable display frame (excluding menu bar, Dock or taskbar), inside `frame`.
    pub visible: WindowRect,
    /// Units per point (1.0 on macOS, DPI / 96.0 on Windows).
    pub scale: f64,
}

impl WindowScreen {
    /// True when both rects are valid, `visible` lies inside `frame` and `scale` is positive.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.frame.is_valid()
            && self.visible.is_valid()
            && self.visible.is_inside(self.frame)
            && self.scale.is_finite()
            && self.scale > 0.0
    }
}

/// Nine anchor points of a screen's usable area, for custom window commands.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAnchor {
    /// Top-left corner.
    TopLeft = 0,
    /// Top center.
    Top = 1,
    /// Top-right corner.
    TopRight = 2,
    /// Left center.
    Left = 3,
    /// Screen center.
    Center = 4,
    /// Right center.
    Right = 5,
    /// Bottom-left corner.
    BottomLeft = 6,
    /// Bottom center.
    Bottom = 7,
    /// Bottom-right corner.
    BottomRight = 8,
}

impl WindowAnchor {
    /// Decodes a raw ABI anchor index.
    #[must_use]
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::TopLeft),
            1 => Some(Self::Top),
            2 => Some(Self::TopRight),
            3 => Some(Self::Left),
            4 => Some(Self::Center),
            5 => Some(Self::Right),
            6 => Some(Self::BottomLeft),
            7 => Some(Self::Bottom),
            8 => Some(Self::BottomRight),
            _ => None,
        }
    }

    fn horizontal_fraction(self) -> f64 {
        match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => 0.0,
            Self::Top | Self::Center | Self::Bottom => 0.5,
            Self::TopRight | Self::Right | Self::BottomRight => 1.0,
        }
    }

    fn vertical_fraction(self) -> f64 {
        match self {
            Self::TopLeft | Self::Top | Self::TopRight => 0.0,
            Self::Left | Self::Center | Self::Right => 0.5,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => 1.0,
        }
    }
}

/// Unit of a custom command's size or offset.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowUnit {
    /// Percentage of the screen's usable dimension.
    Percent = 0,
    /// Points, multiplied by the screen's `scale`.
    Points = 1,
}

impl WindowUnit {
    /// Decodes a raw ABI unit value.
    #[must_use]
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Percent),
            1 => Some(Self::Points),
            _ => None,
        }
    }
}

/// A scalar value paired with its unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowLength {
    /// Numeric value.
    pub value: f64,
    /// Unit (percent or points).
    pub unit: WindowUnit,
}

/// Geometry specification of a custom window command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomGeometry {
    /// Anchor point on the target screen.
    pub anchor: WindowAnchor,
    /// Target width.
    pub width: WindowLength,
    /// Target height.
    pub height: WindowLength,
    /// Horizontal offset (positive right).
    pub offset_x: WindowLength,
    /// Vertical offset (positive down).
    pub offset_y: WindowLength,
}

/// Geometry of one saved layout entry, stored as fractions of its display's visible frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutEntryGeometry {
    /// Display slot in left-to-right, top-to-bottom order.
    pub display: u32,
    /// Fractional left edge.
    pub x: f64,
    /// Fractional top edge.
    pub y: f64,
    /// Fractional width.
    pub width: f64,
    /// Fractional height.
    pub height: f64,
}

/// What pressing a repeatable built-in window command again does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepeatMode {
    /// Place the same frame again (results in `UNCHANGED`).
    #[default]
    None,
    /// Cycle widths on halves (`1/2 -> 2/3 -> 1/3`) and thirds across positions.
    Sizes,
    /// Walk halves across displays.
    Displays,
}

impl RepeatMode {
    /// Parses the `[windows] repeat` setting value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "none" => Some(Self::None),
            "sizes" => Some(Self::Sizes),
            "displays" => Some(Self::Displays),
            _ => None,
        }
    }
}

/// Placement result returned to the app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowPlacement {
    /// Index into the request's `screens` slice.
    pub screen: u32,
    /// Target window frame in the app's coordinate space.
    pub frame: WindowRect,
    /// Bitmask of `PLACEMENT_FLAG_*`.
    pub flags: u32,
}

/// Zero-allocation identity of the last command applied to a window token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacedCommand {
    /// A built-in command.
    Builtin(BuiltinId),
    /// A custom command by database id.
    Custom(i64),
    /// A layout entry by `(layout_id, entry_index)`.
    LayoutEntry(i64, u32),
}

/// Chooses the screen index that owns `window`: largest overlap with `frame`, tie to lower index,
/// else screen containing the top-left corner, else screen 0.
#[must_use]
pub fn choose_screen(screens: &[WindowScreen], window: WindowRect) -> usize {
    let mut best_idx = 0;
    let mut best_area = 0.0_f64;
    for (idx, screen) in screens.iter().enumerate() {
        let area = screen.frame.overlap_area(window);
        if area > best_area {
            best_area = area;
            best_idx = idx;
        }
    }
    if best_area > 0.0 {
        return best_idx;
    }
    for (idx, screen) in screens.iter().enumerate() {
        if screen.frame.contains_point(window.x, window.y) {
            return idx;
        }
    }
    0
}

/// Returns the indices `0..screens.len()` sorted by `(frame.x, frame.y)` into a stack buffer.
#[must_use]
pub fn sorted_screen_indices(screens: &[WindowScreen]) -> ([usize; MAX_SCREENS], usize) {
    let len = screens.len().min(MAX_SCREENS);
    let mut order = [0_usize; MAX_SCREENS];
    for (i, slot) in order.iter_mut().enumerate().take(len) {
        *slot = i;
    }
    order[..len].sort_by(|&a, &b| {
        let sa = screens[a].frame;
        let sb = screens[b].frame;
        sa.x.total_cmp(&sb.x)
            .then_with(|| sa.y.total_cmp(&sb.y))
            .then_with(|| a.cmp(&b))
    });
    (order, len)
}

/// Insets `screen.visible` by `gap_points * screen.scale` on every side.
#[must_use]
fn inset_visible(screen: WindowScreen, gap_points: u32) -> WindowRect {
    let g = f64::from(gap_points) * screen.scale;
    if g <= 0.0 {
        return screen.visible;
    }
    let max_inset_x = ((screen.visible.width - 1.0) / 2.0).max(0.0);
    let max_inset_y = ((screen.visible.height - 1.0) / 2.0).max(0.0);
    let ix = g.min(max_inset_x);
    let iy = g.min(max_inset_y);
    WindowRect {
        x: screen.visible.x + ix,
        y: screen.visible.y + iy,
        width: (screen.visible.width - 2.0 * ix).max(1.0),
        height: (screen.visible.height - 2.0 * iy).max(1.0),
    }
}

/// Splits `[origin, origin + span]` into `parts` equal segments separated by `gap` and returns
/// `(start_edge, size)` for segments `[start..end)` with rounded edges.
fn band(origin: f64, span: f64, parts: u32, start: u32, end: u32, gap: f64) -> (f64, f64) {
    let k = f64::from(parts);
    let gap_count = f64::from(parts - 1);
    let eff_gap = if gap_count > 0.0 && span <= gap_count * gap + k {
        ((span - k) / gap_count).max(0.0)
    } else {
        gap
    };
    let inner_gaps = gap_count * eff_gap;
    let avail = (span - inner_gaps).max(1.0);
    let e0 = if start == 0 {
        origin.round()
    } else {
        (origin + f64::from(start) * avail / k + f64::from(start) * eff_gap).round()
    };
    let e1 = if end == parts {
        (origin + span).round()
    } else {
        (origin + f64::from(end) * avail / k + f64::from(end - 1) * eff_gap).round()
    };
    (e0, (e1 - e0).max(1.0))
}

/// Clamps `rect` so it never extends outside `bounds`.
#[must_use]
fn clamp_to(rect: WindowRect, bounds: WindowRect) -> WindowRect {
    let b_left = bounds.x.round();
    let b_top = bounds.y.round();
    let b_right = bounds.right().round();
    let b_bottom = bounds.bottom().round();
    let b_width = (b_right - b_left).max(1.0);
    let b_height = (b_bottom - b_top).max(1.0);
    let width = rect.width.round().clamp(1.0, b_width);
    let height = rect.height.round().clamp(1.0, b_height);
    let max_x = (b_right - width).max(b_left);
    let max_y = (b_bottom - height).max(b_top);
    let x = rect.x.round().clamp(b_left, max_x);
    let y = rect.y.round().clamp(b_top, max_y);
    WindowRect {
        x,
        y,
        width,
        height,
    }
}

/// Computes a grid slice `(col_start..col_end of cols, row_start..row_end of rows)` inside `G`.
fn grid_rect(
    screen: WindowScreen,
    gap_points: u32,
    cols: (u32, u32, u32),
    rows: (u32, u32, u32),
) -> WindowRect {
    let bounds = inset_visible(screen, gap_points);
    let g = f64::from(gap_points) * screen.scale;
    let (x, width) = band(bounds.x, bounds.width, cols.0, cols.1, cols.2, g);
    let (y, height) = band(bounds.y, bounds.height, rows.0, rows.1, rows.2, g);
    clamp_to(
        WindowRect {
            x,
            y,
            width,
            height,
        },
        bounds,
    )
}

/// Computes a third or two-thirds slice, rotating into rows on portrait screens.
fn third_rect(screen: WindowScreen, gap_points: u32, start: u32, end: u32) -> WindowRect {
    let portrait = screen.visible.height > screen.visible.width;
    if portrait {
        grid_rect(screen, gap_points, (1, 0, 1), (3, start, end))
    } else {
        grid_rect(screen, gap_points, (3, start, end), (1, 0, 1))
    }
}

/// Computes the next or previous screen index in sorted order, wrapping around.
fn step_screen(screens: &[WindowScreen], current_idx: usize, forward: bool) -> Option<usize> {
    if screens.len() <= 1 {
        return None;
    }
    let (order, len) = sorted_screen_indices(screens);
    let pos = order[..len].iter().position(|&idx| idx == current_idx)?;
    let next_pos = if forward {
        (pos + 1) % len
    } else {
        (pos + len - 1) % len
    };
    Some(order[next_pos])
}

/// Maps `window`'s fractional position and size from `src` onto `dst`'s gap-inset usable frame.
fn move_to_screen(
    window: WindowRect,
    src: WindowScreen,
    dst: WindowScreen,
    gap_points: u32,
) -> WindowRect {
    let fx = (window.x - src.visible.x) / src.visible.width;
    let fy = (window.y - src.visible.y) / src.visible.height;
    let fw = window.width / src.visible.width;
    let fh = window.height / src.visible.height;
    let dst_g = inset_visible(dst, gap_points);
    let mapped = WindowRect {
        x: dst_g.x + fx * dst_g.width,
        y: dst_g.y + fy * dst_g.height,
        width: fw * dst_g.width,
        height: fh * dst_g.height,
    };
    clamp_to(mapped, dst_g)
}

/// Computes the target screen, frame and extra flags for a built-in command (excluding Restore).
fn compute_builtin(
    id: BuiltinId,
    screens: &[WindowScreen],
    cur_idx: usize,
    window: WindowRect,
    gap_points: u32,
    repeat: RepeatMode,
    repeat_step: u32,
) -> (usize, WindowRect, u32) {
    let screen = screens[cur_idx];
    if repeat == RepeatMode::Displays
        && repeat_step > 0
        && matches!(id, BuiltinId::LeftHalf | BuiltinId::RightHalf)
    {
        return compute_displays_repeat(id, screens, cur_idx, window, gap_points, repeat_step);
    }
    if repeat == RepeatMode::Sizes
        && repeat_step > 0
        && let Some(frame) = compute_sizes_repeat(id, screen, gap_points, repeat_step)
    {
        return (cur_idx, frame, 0);
    }
    match id {
        BuiltinId::LeftHalf => (
            cur_idx,
            grid_rect(screen, gap_points, (2, 0, 1), (1, 0, 1)),
            0,
        ),
        BuiltinId::RightHalf => (
            cur_idx,
            grid_rect(screen, gap_points, (2, 1, 2), (1, 0, 1)),
            0,
        ),
        BuiltinId::TopHalf => (
            cur_idx,
            grid_rect(screen, gap_points, (1, 0, 1), (2, 0, 1)),
            0,
        ),
        BuiltinId::BottomHalf => (
            cur_idx,
            grid_rect(screen, gap_points, (1, 0, 1), (2, 1, 2)),
            0,
        ),
        BuiltinId::TopLeftQuarter => (
            cur_idx,
            grid_rect(screen, gap_points, (2, 0, 1), (2, 0, 1)),
            0,
        ),
        BuiltinId::TopRightQuarter => (
            cur_idx,
            grid_rect(screen, gap_points, (2, 1, 2), (2, 0, 1)),
            0,
        ),
        BuiltinId::BottomLeftQuarter => (
            cur_idx,
            grid_rect(screen, gap_points, (2, 0, 1), (2, 1, 2)),
            0,
        ),
        BuiltinId::BottomRightQuarter => (
            cur_idx,
            grid_rect(screen, gap_points, (2, 1, 2), (2, 1, 2)),
            0,
        ),
        BuiltinId::FirstThird => (cur_idx, third_rect(screen, gap_points, 0, 1), 0),
        BuiltinId::CenterThird => (cur_idx, third_rect(screen, gap_points, 1, 2), 0),
        BuiltinId::LastThird => (cur_idx, third_rect(screen, gap_points, 2, 3), 0),
        BuiltinId::FirstTwoThirds => (cur_idx, third_rect(screen, gap_points, 0, 2), 0),
        BuiltinId::LastTwoThirds => (cur_idx, third_rect(screen, gap_points, 1, 3), 0),
        BuiltinId::Maximize => (
            cur_idx,
            grid_rect(screen, gap_points, (1, 0, 1), (1, 0, 1)),
            0,
        ),
        BuiltinId::Center => {
            let bounds = inset_visible(screen, gap_points);
            let w = window.width.min(bounds.width);
            let h = window.height.min(bounds.height);
            let rect = WindowRect {
                x: bounds.x + (bounds.width - w) / 2.0,
                y: bounds.y + (bounds.height - h) / 2.0,
                width: w,
                height: h,
            };
            (cur_idx, clamp_to(rect, bounds), 0)
        }
        BuiltinId::NextDisplay => match step_screen(screens, cur_idx, true) {
            Some(dst) => (
                dst,
                move_to_screen(window, screen, screens[dst], gap_points),
                0,
            ),
            None => (cur_idx, window, PLACEMENT_FLAG_NO_OTHER_SCREEN),
        },
        BuiltinId::PreviousDisplay => match step_screen(screens, cur_idx, false) {
            Some(dst) => (
                dst,
                move_to_screen(window, screen, screens[dst], gap_points),
                0,
            ),
            None => (cur_idx, window, PLACEMENT_FLAG_NO_OTHER_SCREEN),
        },
        BuiltinId::Restore => (cur_idx, window, PLACEMENT_FLAG_NOTHING_TO_RESTORE),
    }
}

fn compute_sizes_repeat(
    id: BuiltinId,
    screen: WindowScreen,
    gap_points: u32,
    repeat_step: u32,
) -> Option<WindowRect> {
    let phase = repeat_step % 3;
    match id {
        BuiltinId::LeftHalf => Some(match phase {
            1 => grid_rect(screen, gap_points, (3, 0, 2), (1, 0, 1)),
            2 => grid_rect(screen, gap_points, (3, 0, 1), (1, 0, 1)),
            _ => grid_rect(screen, gap_points, (2, 0, 1), (1, 0, 1)),
        }),
        BuiltinId::RightHalf => Some(match phase {
            1 => grid_rect(screen, gap_points, (3, 1, 3), (1, 0, 1)),
            2 => grid_rect(screen, gap_points, (3, 2, 3), (1, 0, 1)),
            _ => grid_rect(screen, gap_points, (2, 1, 2), (1, 0, 1)),
        }),
        BuiltinId::FirstThird => Some(match phase {
            1 => third_rect(screen, gap_points, 1, 2),
            2 => third_rect(screen, gap_points, 2, 3),
            _ => third_rect(screen, gap_points, 0, 1),
        }),
        BuiltinId::LastThird => Some(match phase {
            1 => third_rect(screen, gap_points, 1, 2),
            2 => third_rect(screen, gap_points, 0, 1),
            _ => third_rect(screen, gap_points, 2, 3),
        }),
        _ => None,
    }
}

fn compute_displays_repeat(
    id: BuiltinId,
    screens: &[WindowScreen],
    cur_idx: usize,
    window: WindowRect,
    gap_points: u32,
    repeat_step: u32,
) -> (usize, WindowRect, u32) {
    if screens.len() <= 1 {
        return (cur_idx, window, PLACEMENT_FLAG_NO_OTHER_SCREEN);
    }
    let forward = id == BuiltinId::RightHalf;
    // Odd repeat steps jump to the opposite half of the adjacent screen; even steps take the
    // matching half on the current screen, walking across displays smoothly.
    if repeat_step % 2 == 1
        && let Some(dst) = step_screen(screens, cur_idx, forward)
    {
        let cols = if forward { (2, 0, 1) } else { (2, 1, 2) };
        return (dst, grid_rect(screens[dst], gap_points, cols, (1, 0, 1)), 0);
    }
    let cols = if forward { (2, 1, 2) } else { (2, 0, 1) };
    (
        cur_idx,
        grid_rect(screens[cur_idx], gap_points, cols, (1, 0, 1)),
        0,
    )
}

/// Computes the target frame for a custom command (ignores `[windows] gap`).
#[must_use]
fn compute_custom(geom: CustomGeometry, screen: WindowScreen) -> WindowRect {
    let bounds = screen.visible;
    let resolve = |len: WindowLength, dim: f64| match len.unit {
        WindowUnit::Percent => dim * (len.value / 100.0),
        WindowUnit::Points => len.value * screen.scale,
    };
    let width = resolve(geom.width, bounds.width);
    let height = resolve(geom.height, bounds.height);
    let ox = resolve(geom.offset_x, bounds.width);
    let oy = resolve(geom.offset_y, bounds.height);
    let ax = geom.anchor.horizontal_fraction();
    let ay = geom.anchor.vertical_fraction();
    let x = bounds.x + ax * (bounds.width - width) + ox;
    let y = bounds.y + ay * (bounds.height - height) + oy;
    clamp_to(
        WindowRect {
            x,
            y,
            width,
            height,
        },
        bounds,
    )
}

/// Computes the target screen and frame for a layout entry (ignores `[windows] gap`).
#[must_use]
fn compute_layout_entry(
    entry: LayoutEntryGeometry,
    screens: &[WindowScreen],
) -> (usize, WindowRect) {
    let (order, len) = sorted_screen_indices(screens);
    let slot = usize::try_from(entry.display)
        .unwrap_or(len - 1)
        .min(len - 1);
    let screen_idx = order[slot];
    let bounds = screens[screen_idx].visible;
    let rect = WindowRect {
        x: bounds.x + entry.x * bounds.width,
        y: bounds.y + entry.y * bounds.height,
        width: entry.width * bounds.width,
        height: entry.height * bounds.height,
    };
    (screen_idx, clamp_to(rect, bounds))
}

/// Converts raw captured windows into display-slot + fractional layout entries, keeping at most
/// `MAX_LAYOUT_ENTRIES_PER_DISPLAY` per display slot and `MAX_LAYOUT_ENTRIES` in all.
#[must_use]
pub fn draft_entries<'a>(
    screens: &[WindowScreen],
    windows: &[(&'a str, WindowRect)],
) -> (Vec<(&'a str, LayoutEntryGeometry)>, u32) {
    let (order, len) = sorted_screen_indices(screens);
    let mut slot_of_screen = [0_usize; MAX_SCREENS];
    for (slot, &screen_idx) in order[..len].iter().enumerate() {
        slot_of_screen[screen_idx] = slot;
    }
    let mut per_slot = [0_usize; MAX_SCREENS];
    let mut kept = Vec::new();
    let mut dropped: u32 = 0;
    for &(app, rect) in windows {
        let screen_idx = choose_screen(screens, rect);
        let slot = slot_of_screen[screen_idx];
        if kept.len() >= MAX_LAYOUT_ENTRIES || per_slot[slot] >= MAX_LAYOUT_ENTRIES_PER_DISPLAY {
            dropped = dropped.saturating_add(1);
            continue;
        }
        let vis = screens[screen_idx].visible;
        let geom = LayoutEntryGeometry {
            display: u32::try_from(slot).unwrap_or(0),
            x: (rect.x - vis.x) / vis.width,
            y: (rect.y - vis.y) / vis.height,
            width: rect.width / vis.width,
            height: rect.height / vis.height,
        };
        per_slot[slot] += 1;
        kept.push((app, geom));
    }
    (kept, dropped)
}

fn frames_equal(a: WindowRect, b: WindowRect) -> bool {
    (a.x - b.x).abs() <= FRAME_TOLERANCE_UNITS
        && (a.y - b.y).abs() <= FRAME_TOLERANCE_UNITS
        && (a.width - b.width).abs() <= FRAME_TOLERANCE_UNITS
        && (a.height - b.height).abs() <= FRAME_TOLERANCE_UNITS
}

fn matches_placed(current: WindowRect, placed: WindowRect, scale: f64) -> bool {
    let slack = STEPPED_SIZE_SLACK_UNITS * scale;
    let width_short = placed.width - current.width;
    let height_short = placed.height - current.height;
    (current.x - placed.x).abs() <= FRAME_TOLERANCE_UNITS
        && (current.y - placed.y).abs() <= FRAME_TOLERANCE_UNITS
        && current.width <= placed.width + FRAME_TOLERANCE_UNITS
        && (width_short <= FRAME_TOLERANCE_UNITS || width_short < slack)
        && current.height <= placed.height + FRAME_TOLERANCE_UNITS
        && (height_short <= FRAME_TOLERANCE_UNITS || height_short < slack)
}

#[derive(Debug, Clone, Copy)]
struct MemorySlot {
    token: u64,
    restore: WindowRect,
    last_command: PlacedCommand,
    last_frame: WindowRect,
    repeat_step: u32,
    seq: u64,
}

/// Bounded in-memory placement history for Restore and repeat cycling.
///
/// Pre-allocates its full [`MEMORY_CAP`] capacity at construction so placements never allocate.
#[derive(Debug)]
pub struct PlacementMemory {
    slots: Vec<MemorySlot>,
    next_seq: u64,
}

impl Default for PlacementMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl PlacementMemory {
    /// Creates an empty memory with capacity reserved for [`MEMORY_CAP`] windows.
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: Vec::with_capacity(MEMORY_CAP),
            next_seq: 1,
        }
    }

    fn take_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        seq
    }

    fn find(&self, token: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.token == token)
    }

    fn upsert(&mut self, slot: MemorySlot) {
        if let Some(idx) = self.find(slot.token) {
            self.slots[idx] = slot;
            return;
        }
        if self.slots.len() < MEMORY_CAP {
            self.slots.push(slot);
            return;
        }
        // Evict the least recently placed window so the table stays bounded without allocation.
        if let Some((lru_idx, _)) = self.slots.iter().enumerate().min_by_key(|(_, s)| s.seq) {
            self.slots[lru_idx] = slot;
        }
    }

    /// Places a built-in command using this memory for Restore and repeat cycling.
    pub fn place_builtin(
        &mut self,
        id: BuiltinId,
        screens: &[WindowScreen],
        window: WindowRect,
        token: u64,
        gap_points: u32,
        repeat: RepeatMode,
    ) -> WindowPlacement {
        let cur_idx = choose_screen(screens, window);
        if id == BuiltinId::Restore {
            return self.apply_restore(screens, cur_idx, window, token);
        }
        let cmd = PlacedCommand::Builtin(id);
        let (restore, repeat_step) = self.begin_move(token, cmd, window, screens[cur_idx].scale);
        let (dst_idx, frame, extra_flags) = compute_builtin(
            id,
            screens,
            cur_idx,
            window,
            gap_points,
            repeat,
            repeat_step,
        );
        if extra_flags & PLACEMENT_FLAG_NO_OTHER_SCREEN != 0 {
            return WindowPlacement {
                screen: u32::try_from(cur_idx).unwrap_or(0),
                frame: window,
                flags: PLACEMENT_FLAG_UNCHANGED | PLACEMENT_FLAG_NO_OTHER_SCREEN,
            };
        }
        let seq = self.take_seq();
        self.upsert(MemorySlot {
            token,
            restore,
            last_command: cmd,
            last_frame: frame,
            repeat_step,
            seq,
        });
        let unchanged = if frames_equal(frame, window) {
            PLACEMENT_FLAG_UNCHANGED
        } else {
            0
        };
        WindowPlacement {
            screen: u32::try_from(dst_idx).unwrap_or(0),
            frame,
            flags: unchanged | extra_flags,
        }
    }

    /// Places a custom window command using this memory for Restore.
    pub fn place_custom(
        &mut self,
        id: i64,
        geom: CustomGeometry,
        screens: &[WindowScreen],
        window: WindowRect,
        token: u64,
    ) -> WindowPlacement {
        let cur_idx = choose_screen(screens, window);
        let cmd = PlacedCommand::Custom(id);
        let (restore, _) = self.begin_move(token, cmd, window, screens[cur_idx].scale);
        let frame = compute_custom(geom, screens[cur_idx]);
        let seq = self.take_seq();
        self.upsert(MemorySlot {
            token,
            restore,
            last_command: cmd,
            last_frame: frame,
            repeat_step: 0,
            seq,
        });
        let flags = if frames_equal(frame, window) {
            PLACEMENT_FLAG_UNCHANGED
        } else {
            0
        };
        WindowPlacement {
            screen: u32::try_from(cur_idx).unwrap_or(0),
            frame,
            flags,
        }
    }

    /// Places a layout entry using this memory for Restore.
    pub fn place_layout_entry(
        &mut self,
        layout_id: i64,
        entry_index: u32,
        geom: LayoutEntryGeometry,
        screens: &[WindowScreen],
        window: WindowRect,
        token: u64,
    ) -> WindowPlacement {
        let cur_idx = choose_screen(screens, window);
        let cmd = PlacedCommand::LayoutEntry(layout_id, entry_index);
        let (restore, _) = self.begin_move(token, cmd, window, screens[cur_idx].scale);
        let (dst_idx, frame) = compute_layout_entry(geom, screens);
        let seq = self.take_seq();
        self.upsert(MemorySlot {
            token,
            restore,
            last_command: cmd,
            last_frame: frame,
            repeat_step: 0,
            seq,
        });
        let flags = if frames_equal(frame, window) {
            PLACEMENT_FLAG_UNCHANGED
        } else {
            0
        };
        WindowPlacement {
            screen: u32::try_from(dst_idx).unwrap_or(0),
            frame,
            flags,
        }
    }

    fn begin_move(
        &self,
        token: u64,
        cmd: PlacedCommand,
        window: WindowRect,
        scale: f64,
    ) -> (WindowRect, u32) {
        if let Some(idx) = self.find(token) {
            let slot = self.slots[idx];
            if matches_placed(window, slot.last_frame, scale) {
                let next_step = if slot.last_command == cmd {
                    slot.repeat_step.saturating_add(1)
                } else {
                    0
                };
                return (slot.restore, next_step);
            }
        }
        (window, 0)
    }

    fn apply_restore(
        &mut self,
        screens: &[WindowScreen],
        cur_idx: usize,
        window: WindowRect,
        token: u64,
    ) -> WindowPlacement {
        let Some(idx) = self.find(token) else {
            return WindowPlacement {
                screen: u32::try_from(cur_idx).unwrap_or(0),
                frame: window,
                flags: PLACEMENT_FLAG_UNCHANGED | PLACEMENT_FLAG_NOTHING_TO_RESTORE,
            };
        };
        let slot = self.slots.swap_remove(idx);
        let target_screen = choose_screen(screens, slot.restore);
        let flags = if frames_equal(slot.restore, window) {
            PLACEMENT_FLAG_UNCHANGED
        } else {
            0
        };
        WindowPlacement {
            screen: u32::try_from(target_screen).unwrap_or(0),
            frame: slot.restore,
            flags,
        }
    }
}
