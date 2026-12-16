//! Where every slot of the dock sits and how large it draws, in pixels along the dock's main axis
//! (left to right for a bottom dock, top to bottom for a side dock). Pure: the window code maps
//! the result onto the edge.
//!
//! Magnification follows a raised-cosine falloff around the pointer. Each slot's extent grows
//! with its icon, so neighbours make room and icons never overlap; the pill grows around its
//! resting centre, so the dock never slides out from under the pointer.

/// What a slot holds, as far as geometry goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    /// An icon (app, stack, Recycle Bin).
    Icon,
    /// A thin line between sections.
    Divider,
}

/// One dock size: the pill's thickness, the icon, the cell each icon sits in and the pill's
/// corner radius, in DIPs. The icon stays near 58 % of the pill at every size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    /// The pill's thickness.
    pub pill: f32,
    /// The icon.
    pub icon: f32,
    /// The cell around one icon (the icon plus its own margin).
    pub cell: f32,
    /// The pill's corner radius.
    pub radius: f32,
}

/// The dock sizes: Compact (the Windows taskbar's height), Medium, Large and Extra large.
pub const PROFILES: [Profile; 4] = [
    Profile {
        pill: 48.0,
        icon: 28.0,
        cell: 38.0,
        radius: 16.0,
    },
    Profile {
        pill: 60.0,
        icon: 35.0,
        cell: 45.0,
        radius: 18.0,
    },
    Profile {
        pill: 68.0,
        icon: 40.0,
        cell: 52.0,
        radius: 20.0,
    },
    Profile {
        pill: 76.0,
        icon: 44.0,
        cell: 58.0,
        radius: 22.0,
    },
];

/// The gap between two cells in DIPs at the default spacing setting.
pub const CELL_GAP: f32 = 9.0;
/// The pill's inset before the first and after the last cell, in DIPs.
pub const EDGE_PAD: f32 = 14.0;
/// The gap between the pill and the screen edge, in DIPs.
pub const EDGE_GAP: f32 = 5.0;
/// How far a magnified icon rises at full magnification, in DIPs.
pub const MAGNIFY_LIFT: f32 = 4.0;
/// How much of a magnified icon's extra size its slot makes room for (in cells).
pub const SLOT_GROWTH: f32 = 0.95;
/// How far the pointer's influence reaches, in pitches (cell plus gap), never under
/// [`REACH_MIN`] DIPs.
pub const REACH_PITCHES: f32 = 2.8;
/// See [`REACH_PITCHES`].
pub const REACH_MIN: f32 = 110.0;

/// The size whose icon is nearest to `icon` DIPs (a hand-edited or older setting snaps to one).
#[must_use]
pub fn profile(icon: f32) -> Profile {
    let icon = if icon.is_finite() { icon } else { 0.0 };
    PROFILES
        .iter()
        .copied()
        .min_by(|a, b| (a.icon - icon).abs().total_cmp(&(b.icon - icon).abs()))
        .unwrap_or(PROFILES[0])
}

/// Sizes in pixels at the current DPI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// The resting icon size.
    pub icon: f32,
    /// The cell around one icon.
    pub cell: f32,
    /// The gap between two cells.
    pub gap: f32,
    /// The space before the first and after the last slot (the edge pad less half a gap).
    pub ends: f32,
    /// From the pill's screen-edge side to the bottom of a resting icon (the icon sits a little
    /// above the centre line).
    pub pad: f32,
    /// From the pill's screen-edge side to the centre of the running marks.
    pub dot: f32,
    /// A divider's slot width.
    pub divider: f32,
    /// The pill's thickness (cross axis).
    pub thickness: f32,
    /// The pill's corner radius.
    pub radius: f32,
    /// The gap between the pill and the screen edge.
    pub margin: f32,
    /// How far the pointer's influence reaches along the main axis.
    pub reach: f32,
    /// How far a fully magnified icon rises.
    pub lift: f32,
    /// The DPI scale these pixels are for.
    pub scale: f32,
}

impl Metrics {
    /// The metrics for the size nearest an icon of `icon` DIPs, with the spacing setting
    /// `spacing` DIPs (its default adds nothing to the cell gap), at `scale`.
    #[must_use]
    pub fn new(icon: f32, spacing: f32, scale: f32) -> Self {
        let s = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let p = profile(icon);
        let k = (p.pill / 48.0).clamp(0.4, 1.0);
        let extra = if spacing.is_finite() {
            spacing - super::config::SPACING
        } else {
            0.0
        };
        let gap = (CELL_GAP * k + extra).max(p.icon + 2.0 - p.cell);
        let icon_top = ((p.pill - p.icon) / 2.0 - 1.5 * k).max(4.0 * k);
        let pad = p.pill - icon_top - p.icon;
        let dot_top = (icon_top + p.icon + 3.0 * k).min(p.pill - 7.5 * k);
        let dot = p.pill - dot_top - INDICATOR.2 / 2.0;
        Self {
            icon: (p.icon * s).round(),
            cell: (p.cell * s).round(),
            gap: gap * s,
            ends: (EDGE_PAD - gap / 2.0) * s,
            pad: pad * s,
            dot: dot * s,
            divider: (14.0 * s).round(),
            thickness: (p.pill * s).round(),
            radius: (p.radius * k * s).round().min((p.pill * s).round() / 2.0),
            margin: (EDGE_GAP * s).round(),
            reach: REACH_MIN.max(REACH_PITCHES * (p.cell + gap)) * s,
            lift: MAGNIFY_LIFT * k * s,
            scale: s,
        }
    }

    fn base(&self, kind: SlotKind) -> f32 {
        match kind {
            SlotKind::Icon => self.cell + self.gap,
            SlotKind::Divider => self.divider,
        }
    }

    /// How far an icon drawn at `scale` rises, for a peak magnification of `1 + magnification`:
    /// [`Metrics::lift`] at the peak, less when the pill is too thin for the grown icon.
    #[must_use]
    pub fn lift_at(&self, scale: f32, magnification: f32) -> f32 {
        if magnification <= 0.0 || scale <= 1.0 {
            return 0.0;
        }
        let share = ((scale - 1.0) / magnification).clamp(0.0, 1.0);
        let room = self.thickness - self.icon - 5.0 * self.scale - self.icon * (scale - 1.0);
        (self.lift * share).min(room.max(0.0))
    }
}

/// The running mark: idle width, active width and height in DIPs.
pub const INDICATOR: (f32, f32, f32) = (6.0_f32, 16.0, 3.5);

/// One placed slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The slot's centre along the main axis, from the resting pill's start.
    pub center: f32,
    /// The slot's extent along the main axis.
    pub extent: f32,
    /// The icon's draw scale (1 at rest).
    pub scale: f32,
    /// How far the icon rises with its magnification, in pixels.
    pub lift: f32,
}

/// The whole row.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Every slot in order.
    pub slots: Vec<Placed>,
    /// Where the pill starts, from the resting pill's start (negative while it grows).
    pub start: f32,
    /// The pill's length now.
    pub length: f32,
    /// The pill's length at rest.
    pub rest_length: f32,
}

/// The raised-cosine falloff: 1 at the pointer, 0 at `reach` and beyond.
#[must_use]
pub fn falloff(distance: f32, reach: f32) -> f32 {
    if !distance.is_finite() || reach <= 0.0 {
        return 0.0;
    }
    let d = distance.abs();
    if d >= reach {
        0.0
    } else {
        f32::midpoint(1.0, (std::f32::consts::PI * d / reach).cos())
    }
}

/// The resting centres of `kinds`, from the pill's start.
#[must_use]
pub fn rest_centers(kinds: &[SlotKind], m: &Metrics) -> Vec<f32> {
    let mut at = m.ends;
    kinds
        .iter()
        .map(|&k| {
            let b = m.base(k);
            let c = at + b / 2.0;
            at += b;
            c
        })
        .collect()
}

/// Lays out `kinds` with the pointer at `pointer` (main axis, resting coordinates), magnifying by
/// `magnification` scaled by `hover` (0..1, the eased hover strength).
#[must_use]
pub fn lay_out(
    kinds: &[SlotKind],
    m: &Metrics,
    magnification: f32,
    pointer: Option<f32>,
    hover: f32,
) -> Layout {
    lay_out_weighted(kinds, &[], m, magnification, pointer, hover)
}

/// [`lay_out`] where slot `i` takes `weights[i]` (0..1) of its room, so an arriving or leaving icon
/// opens or closes its gap smoothly; a missing weight is 1.
#[must_use]
pub fn lay_out_weighted(
    kinds: &[SlotKind],
    weights: &[f32],
    m: &Metrics,
    magnification: f32,
    pointer: Option<f32>,
    hover: f32,
) -> Layout {
    let strength = magnification.max(0.0) * hover.clamp(0.0, 1.0);
    let scales = targets(kinds, weights, m, strength, pointer);
    lay_out_scaled(kinds, weights, m, &scales, magnification)
}

fn weight_of(weights: &[f32], i: usize) -> f32 {
    weights
        .get(i)
        .copied()
        .filter(|w| w.is_finite())
        .map_or(1.0, |w| w.clamp(0.0, 1.0))
}

/// The scale each slot grows toward with the pointer at `pointer` (main axis, resting
/// coordinates): `1 + magnification` under it, falling off as a raised cosine over
/// [`Metrics::reach`]; 1 for dividers and with no pointer.
#[must_use]
pub fn targets(
    kinds: &[SlotKind],
    weights: &[f32],
    m: &Metrics,
    magnification: f32,
    pointer: Option<f32>,
) -> Vec<f32> {
    let mut at = m.ends;
    kinds
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let b = m.base(k) * weight_of(weights, i);
            let c = at + b / 2.0;
            at += b;
            match (k, pointer) {
                (SlotKind::Icon, Some(p)) => 1.0 + magnification.max(0.0) * falloff(p - c, m.reach),
                _ => 1.0,
            }
        })
        .collect()
}

/// Lays out `kinds` with slot `i` drawn at `scales[i]` (a missing scale is 1): each slot makes
/// room for [`SLOT_GROWTH`] of a cell per unit of extra scale, so neighbours slide aside and the
/// pill grows around its resting centre. `magnification` is the configured peak, for the lift.
#[must_use]
pub fn lay_out_scaled(
    kinds: &[SlotKind],
    weights: &[f32],
    m: &Metrics,
    scales: &[f32],
    magnification: f32,
) -> Layout {
    let rest_length = kinds
        .iter()
        .enumerate()
        .map(|(i, &k)| m.base(k) * weight_of(weights, i))
        .sum::<f32>()
        + m.ends * 2.0;
    let mut slots = Vec::with_capacity(kinds.len());
    let mut at = m.ends;
    for (i, &kind) in kinds.iter().enumerate() {
        let w = weight_of(weights, i);
        let scale = match kind {
            SlotKind::Icon => scales
                .get(i)
                .copied()
                .filter(|v| v.is_finite())
                .map_or(1.0, |v| v.max(0.0)),
            SlotKind::Divider => 1.0,
        };
        let extent = (m.base(kind) + (scale - 1.0).max(0.0) * m.cell * SLOT_GROWTH) * w;
        slots.push(Placed {
            center: at + extent / 2.0,
            extent,
            scale,
            lift: m.lift_at(scale, magnification),
        });
        at += extent;
    }
    let length = at + m.ends;
    // Grow around the resting centre so the dock stays put under the pointer.
    let start = (rest_length - length) / 2.0;
    for s in &mut slots {
        s.center += start;
    }
    Layout {
        slots,
        start,
        length,
        rest_length,
    }
}

/// The slot under `main` (same coordinates as [`Placed::center`]), if any.
#[must_use]
pub fn hit(layout: &Layout, main: f32) -> Option<usize> {
    layout
        .slots
        .iter()
        .position(|s| (main - s.center).abs() <= s.extent / 2.0)
}

/// Where a dragged slot lands among `count` slots whose resting centres are `centers`: the index
/// of the first centre past `main`.
#[must_use]
pub fn drop_index(centers: &[f32], main: f32) -> usize {
    centers.iter().take_while(|&&c| c < main).count()
}

/// The main-axis start of a pill of `length` centred in a monitor work span of `span` pixels,
/// rounded consistently so `|left_gap - right_gap| <= 1.0`.
#[must_use]
pub fn centered_origin(span: f32, length: f32) -> f32 {
    ((span - length) / 2.0).round()
}

/// The pill's left and right endcap padding (from pill edge to first/last icon edge) at rest.
#[must_use]
pub fn pad_ends(layout: &Layout, icon: f32) -> Option<(f32, f32)> {
    let first = layout.slots.first()?;
    let last = layout.slots.last()?;
    let left = (first.center - icon * first.scale / 2.0) - layout.start;
    let right = (layout.start + layout.length) - (last.center + icon * last.scale / 2.0);
    Some((left, right))
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
