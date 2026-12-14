//! Where Start goes when the dock's Start button opens it while the Windows taskbar is hidden:
//! next to the dock on the dock's monitor instead of over the empty taskbar strip. Pure: the
//! position from the rectangles; the Windows side only moves a Start window it can measure and
//! leaves Start alone otherwise.

use super::config::Edge;

/// A rectangle in screen pixels (left, top, right, bottom).
pub type Rect = (i32, i32, i32, i32);

/// Start closer than this to the wanted place is left where it is.
pub const SETTLED: i32 = 2;

fn width(r: Rect) -> i32 {
    r.2 - r.0
}

fn height(r: Rect) -> i32 {
    r.3 - r.1
}

/// The top-left corner Start should move to: `gap` pixels off the dock's pill `pill` on `edge`,
/// lined up with the pill's start and kept inside `monitor`. `None` when Start does not fit
/// beside the dock, any rectangle is empty, or Start is already there.
#[must_use]
pub fn place(start: Rect, pill: Rect, edge: Edge, monitor: Rect, gap: i32) -> Option<(i32, i32)> {
    let (w, h) = (width(start), height(start));
    if w <= 0 || h <= 0 || width(pill) <= 0 || height(pill) <= 0 {
        return None;
    }
    if width(monitor) < w + gap * 2 || height(monitor) < h + gap * 2 {
        return None;
    }
    let clamp_x = |x: i32| x.clamp(monitor.0 + gap, monitor.2 - gap - w);
    let clamp_y = |y: i32| y.clamp(monitor.1 + gap, monitor.3 - gap - h);
    let (x, y) = match edge {
        Edge::Bottom => (clamp_x(pill.0), pill.1 - gap - h),
        Edge::Left => (pill.2 + gap, clamp_y(pill.1)),
        Edge::Right => (pill.0 - gap - w, clamp_y(pill.1)),
    };
    let inside = x >= monitor.0 && y >= monitor.1 && x + w <= monitor.2 && y + h <= monitor.3;
    if !inside {
        return None;
    }
    if (x - start.0).abs() <= SETTLED && (y - start.1).abs() <= SETTLED {
        return None;
    }
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = (0, 0, 1920, 1080);
    const START: Rect = (660, 300, 1260, 1000);

    #[test]
    fn bottom_dock_puts_start_above_the_pill_at_its_start() {
        let pill = (700, 1000, 1200, 1064);
        assert_eq!(place(START, pill, Edge::Bottom, MON, 12), Some((700, 288)));
    }

    #[test]
    fn a_wide_pill_keeps_start_on_screen() {
        let pill = (1700, 1000, 1900, 1064);
        assert_eq!(
            place(START, pill, Edge::Bottom, MON, 12),
            Some((1920 - 12 - 600, 288))
        );
    }

    #[test]
    fn side_docks_put_start_beside_the_pill() {
        let left = (12, 300, 76, 800);
        assert_eq!(place(START, left, Edge::Left, MON, 12), Some((88, 300)));
        let right = (1844, 300, 1908, 800);
        assert_eq!(place(START, right, Edge::Right, MON, 12), Some((1232, 300)));
        let low = (12, 900, 76, 1060);
        assert_eq!(
            place(START, low, Edge::Left, MON, 12),
            Some((88, 1080 - 12 - 700))
        );
    }

    #[test]
    fn already_there_or_no_room_leaves_start_alone() {
        let pill = (700, 1000, 1200, 1064);
        let there = (701, 289, 1301, 989);
        assert_eq!(place(there, pill, Edge::Bottom, MON, 12), None);
        let tall = (0, 0, 600, 1070);
        assert_eq!(place(tall, pill, Edge::Bottom, MON, 12), None);
        assert_eq!(place((0, 0, 0, 0), pill, Edge::Bottom, MON, 12), None);
        assert_eq!(place(START, (5, 5, 5, 5), Edge::Bottom, MON, 12), None);
        let high_pill = (700, 100, 1200, 164);
        assert_eq!(place(START, high_pill, Edge::Bottom, MON, 12), None);
    }
}
