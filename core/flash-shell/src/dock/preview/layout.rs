//! Geometry of the window preview popup, in pixels at a monitor's scale: how many cards fit
//! side by side, where each card's header, icon, title, close button and thumbnail go, the
//! "+N" badge for the windows that do not fit, and how a live thumbnail is fitted into its area.

#![expect(
    clippy::many_single_char_names,
    reason = "geometry code names its corners and axes"
)]

/// Card width in DIPs.
pub const CARD_W: f32 = 228.0;
/// Card height in DIPs, header included.
pub const CARD_H: f32 = 154.0;
/// The title bar on top of each card, in DIPs.
pub const HEADER: f32 = 32.0;
/// Space between cards, in DIPs.
pub const GAP: f32 = 8.0;
/// Space between the popup's edge and its cards, in DIPs.
pub const PAD: f32 = 8.0;
/// Space between a card's edge and its thumbnail, in DIPs.
pub const INNER: f32 = 9.0;
/// The popup's corner radius, in DIPs.
pub const POPUP_RADIUS: f32 = 14.0;
/// A card's corner radius, in DIPs.
pub const CARD_RADIUS: f32 = 10.0;
/// The close button's side, in DIPs.
pub const CLOSE: f32 = 22.0;
/// The close button's corner radius, in DIPs.
pub const CLOSE_RADIUS: f32 = 6.0;
/// The app icon in a card's header, in DIPs.
pub const ICON: f32 = 16.0;
/// Width of the "+N" badge, in DIPs.
pub const MORE_W: f32 = 34.0;
/// At most this many cards show; the rest are counted on the badge.
pub const MAX_CARDS: usize = 6;
/// The popup keeps this far from the work area's edges, in DIPs.
pub const EDGE: f32 = 6.0;

/// A rectangle: left, top, right, bottom.
pub type Rect = (f32, f32, f32, f32);

/// Where one card's parts go, relative to the popup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardRects {
    /// The whole card.
    pub card: Rect,
    /// The app icon in the header.
    pub icon: Rect,
    /// The title text box (left of the close button).
    pub title: Rect,
    /// The close button.
    pub close: Rect,
    /// The area the thumbnail is fitted into.
    pub thumb: Rect,
}

/// The popup's layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Popup width.
    pub width: f32,
    /// Popup height.
    pub height: f32,
    /// One entry per card shown, left to right.
    pub cards: Vec<CardRects>,
    /// The "+N" badge and N, when some windows did not fit.
    pub more: Option<(Rect, usize)>,
}

fn dip(v: f32, scale: f32) -> f32 {
    (v * scale).round()
}

/// The popup's width for `cards` cards, with or without the badge.
fn width_for(cards: usize, badge: bool, scale: f32) -> f32 {
    let n = crate::units::fz(cards);
    let mut w = dip(PAD, scale) * 2.0 + dip(CARD_W, scale) * n + dip(GAP, scale) * (n - 1.0);
    if badge {
        w += dip(GAP, scale) + dip(MORE_W, scale);
    }
    w
}

/// How many of `count` windows get a card when the popup may be `room` pixels wide; the rest go
/// on the badge. One card always shows.
#[must_use]
pub fn fit(count: usize, scale: f32, room: f32) -> usize {
    if count == 0 {
        return 0;
    }
    if count <= MAX_CARDS && width_for(count, false, scale) <= room {
        return count;
    }
    let mut k = count.min(MAX_CARDS);
    while k > 1 && (k >= count || width_for(k, true, scale) > room) {
        k -= 1;
    }
    k
}

/// Lays out the popup for `count` windows at `scale` in at most `room` pixels of width.
#[must_use]
pub fn plan(count: usize, scale: f32, room: f32) -> Plan {
    let shown = fit(count, scale, room);
    let more = count.saturating_sub(shown);
    let (pad, gap) = (dip(PAD, scale), dip(GAP, scale));
    let (cw, ch) = (dip(CARD_W, scale), dip(CARD_H, scale));
    let header = dip(HEADER, scale);
    let inner = dip(INNER, scale);
    let close = dip(CLOSE, scale);
    let icon = dip(ICON, scale);
    let close_inset = ((header - close) / 2.0).round();
    let icon_left = dip(10.0, scale);
    let cards = (0..shown)
        .map(|i| {
            let l = pad + crate::units::fz(i) * (cw + gap);
            let (t, r, b) = (pad, l + cw, pad + ch);
            let close_rect = (
                r - close_inset - close,
                t + close_inset,
                r - close_inset,
                t + close_inset + close,
            );
            let icon_top = t + ((header - icon) / 2.0).round();
            let icon_rect = (
                l + icon_left,
                icon_top,
                l + icon_left + icon,
                icon_top + icon,
            );
            CardRects {
                card: (l, t, r, b),
                icon: icon_rect,
                title: (
                    icon_rect.2 + dip(8.0, scale),
                    t,
                    close_rect.0 - dip(6.0, scale),
                    t + header,
                ),
                close: close_rect,
                thumb: (l + inner, t + header, r - inner, b - inner),
            }
        })
        .collect::<Vec<_>>();
    let width = width_for(shown.max(1), more > 0, scale);
    let height = pad * 2.0 + ch;
    let more = (more > 0).then(|| {
        let l = width - pad - dip(MORE_W, scale);
        ((l, pad, width - pad, pad + ch), more)
    });
    Plan {
        width,
        height,
        cards,
        more,
    }
}

/// Fits a `(w, h)` source into `area`, keeping its aspect ratio, never enlarging it, centred.
#[must_use]
pub fn fit_thumb((sw, sh): (f32, f32), (l, t, r, b): Rect) -> Rect {
    let (aw, ah) = ((r - l).max(0.0), (b - t).max(0.0));
    if sw <= 0.0 || sh <= 0.0 {
        return (l, t, l, t);
    }
    let k = (aw / sw).min(ah / sh).min(1.0);
    let (w, h) = ((sw * k).round(), (sh * k).round());
    let x = (l + (aw - w) / 2.0).round();
    let y = (t + (ah - h) / 2.0).round();
    (x, y, x + w, y + h)
}

/// The popup's top-left on screen: centred on `anchor_x`, its bottom at `bottom`, kept `edge`
/// pixels inside the work area `(left, top, right, bottom)`.
#[must_use]
pub fn place(
    anchor_x: i32,
    bottom: i32,
    (w, h): (i32, i32),
    (wl, wt, wr, wb): (i32, i32, i32, i32),
    edge: i32,
) -> (i32, i32) {
    let x = (anchor_x - w / 2).clamp(wl + edge, (wr - w - edge).max(wl + edge));
    let y = (bottom - h).clamp(wt + edge, (wb - h - edge).max(wt + edge));
    (x, y)
}

/// Which side of the anchor the popup opens on: above a bottom dock, beside a side dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Above the anchor (a dock along the bottom edge).
    Above,
    /// To the right of the anchor (a dock along the left edge).
    Right,
    /// To the left of the anchor (a dock along the right edge).
    Left,
}

/// The popup's top-left on screen for `side`: above the anchor as [`place`], or beside it,
/// centred on its height, always kept `edge` pixels inside the work area.
#[must_use]
pub fn place_on(
    side: Side,
    (ax, ay): (i32, i32),
    (w, h): (i32, i32),
    work: (i32, i32, i32, i32),
    edge: i32,
) -> (i32, i32) {
    let (wl, wt, wr, wb) = work;
    let clamp_y = |y: i32| y.clamp(wt + edge, (wb - h - edge).max(wt + edge));
    let clamp_x = |x: i32| x.clamp(wl + edge, (wr - w - edge).max(wl + edge));
    match side {
        Side::Above => place(ax, ay, (w, h), work, edge),
        Side::Right => (clamp_x(ax), clamp_y(ay - h / 2)),
        Side::Left => (clamp_x(ax - w), clamp_y(ay - h / 2)),
    }
}

/// The index of the card under `(x, y)`, if any.
#[must_use]
pub fn card_at(plan: &Plan, x: f32, y: f32) -> Option<usize> {
    plan.cards.iter().position(|c| inside(c.card, x, y))
}

/// Whether `(x, y)` is in `r`.
#[must_use]
pub fn inside((l, t, r, b): Rect, x: f32, y: f32) -> bool {
    x >= l && x < r && y >= t && y < b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i16, t: i16, right: i16, b: i16) -> Rect {
        (f32::from(l), f32::from(t), f32::from(right), f32::from(b))
    }

    #[test]
    fn cards_are_228_by_154_with_a_32_header_and_22_close() {
        let p = plan(2, 1.0, 4000.0);
        assert_eq!(p.cards.len(), 2);
        assert!(p.more.is_none());
        let c = p.cards[0];
        assert_eq!(c.card, r(8, 8, 236, 162));
        assert_eq!(c.close.2 - c.close.0, 22.0);
        assert_eq!(c.close.3 - c.close.1, 22.0);
        // The close button sits centred in the header, at the card's right.
        assert_eq!(c.close.1 - c.card.1, 5.0);
        assert_eq!(c.card.2 - c.close.2, 5.0);
        assert_eq!(c.thumb, r(17, 40, 227, 153));
        assert_eq!(p.cards[1].card.0, 236.0 + 8.0);
        assert_eq!(p.width, 8.0 * 2.0 + 228.0 * 2.0 + 8.0);
        assert_eq!(p.height, 170.0);
        // The title runs from after the icon to before the close button.
        assert!(c.title.0 > c.icon.2 && c.title.2 < c.close.0);
    }

    #[test]
    fn six_cards_then_a_badge() {
        let p = plan(9, 1.0, 4000.0);
        assert_eq!(p.cards.len(), 6);
        let (rect, n) = p.more.unwrap_or((r(0, 0, 0, 0), 0));
        assert_eq!(n, 3);
        assert_eq!(rect.2 - rect.0, 34.0);
        assert_eq!(rect.2, p.width - 8.0);
        assert_eq!(plan(6, 1.0, 4000.0).cards.len(), 6);
        assert!(plan(6, 1.0, 4000.0).more.is_none());
    }

    #[test]
    fn a_narrow_monitor_shows_fewer_cards() {
        // 1920 px at 150 %: 6 cards need 2104 px, so some go on the badge.
        let room = 1920.0 - 18.0;
        let shown = fit(6, 1.5, room);
        assert!((1..6).contains(&shown));
        let p = plan(6, 1.5, room);
        assert!(p.width <= room);
        assert_eq!(p.more.map(|m| m.1), Some(6 - shown));
        // Even a tiny room shows one card.
        assert_eq!(fit(3, 1.0, 10.0), 1);
        assert_eq!(fit(0, 1.0, 10.0), 0);
    }

    #[test]
    fn scales_with_dpi() {
        let p = plan(1, 1.5, 4000.0);
        let c = p.cards[0];
        assert_eq!(c.card.2 - c.card.0, 342.0);
        assert_eq!(c.card.3 - c.card.1, 231.0);
        assert_eq!(c.close.2 - c.close.0, 33.0);
    }

    #[test]
    fn thumbnails_keep_their_shape_and_never_grow() {
        let area = r(0, 0, 200, 100);
        // A wide window fills the width.
        assert_eq!(fit_thumb((1920.0, 1080.0), area), r(11, 0, 189, 100));
        // A tall one fills the height, centred.
        let tall = fit_thumb((500.0, 1000.0), area);
        assert_eq!(tall.3 - tall.1, 100.0);
        assert_eq!(tall.2 - tall.0, 50.0);
        assert_eq!(tall.0, 75.0);
        // A small one keeps its size.
        assert_eq!(fit_thumb((100.0, 50.0), area), r(50, 25, 150, 75));
        assert_eq!(fit_thumb((0.0, 50.0), area), r(0, 0, 0, 0));
    }

    #[test]
    fn the_popup_stays_in_the_work_area() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(place(960, 980, (400, 170), work, 6), (760, 810));
        assert_eq!(place(10, 980, (400, 170), work, 6), (6, 810));
        assert_eq!(place(1910, 980, (400, 170), work, 6), (1514, 810));
        // A secondary monitor to the right keeps its own origin.
        let right = (1920, 0, 4480, 1400);
        assert_eq!(place(1930, 1300, (400, 170), right, 6), (1926, 1130));
    }

    #[test]
    fn side_docks_open_the_popup_beside_them() {
        let work = (0, 0, 1920, 1080);
        assert_eq!(
            place_on(Side::Right, (90, 540), (400, 170), work, 6),
            (90, 455)
        );
        assert_eq!(
            place_on(Side::Left, (1830, 540), (400, 170), work, 6),
            (1430, 455)
        );
        // Near the top it stays inside the work area.
        assert_eq!(
            place_on(Side::Right, (90, 20), (400, 170), work, 6),
            (90, 6)
        );
        assert_eq!(
            place_on(Side::Above, (960, 980), (400, 170), work, 6),
            place(960, 980, (400, 170), work, 6)
        );
    }

    #[test]
    fn hit_tests_cards() {
        let p = plan(2, 1.0, 4000.0);
        assert_eq!(card_at(&p, 20.0, 20.0), Some(0));
        assert_eq!(card_at(&p, 240.0, 20.0), None);
        assert_eq!(card_at(&p, 250.0, 20.0), Some(1));
        assert_eq!(card_at(&p, 2.0, 2.0), None);
    }
}
