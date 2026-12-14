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

/// Sizes in pixels at the current DPI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// The resting icon size.
    pub icon: f32,
    /// The gap between icons.
    pub spacing: f32,
    /// The space before the first and after the last slot.
    pub ends: f32,
    /// The space between an icon and the pill's long edges.
    pub pad: f32,
    /// A divider's slot width.
    pub divider: f32,
    /// The pill's thickness (cross axis).
    pub thickness: f32,
    /// The pill's corner radius.
    pub radius: f32,
    /// The gap between the pill and the screen edge.
    pub margin: f32,
}

impl Metrics {
    /// The metrics for an icon of `icon` DIPs with `spacing` DIPs between icons at `scale`.
    #[must_use]
    pub fn new(icon: f32, spacing: f32, scale: f32) -> Self {
        let s = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let icon = (icon * s).round();
        let pad = (icon * 0.2).round().max((8.0 * s).round());
        let thickness = icon + pad * 2.0;
        Self {
            icon,
            spacing: (spacing * s).round(),
            ends: (pad * 0.9).round(),
            pad,
            divider: (14.0 * s).round(),
            thickness,
            radius: (thickness * 0.34).round(),
            margin: (8.0 * s).round(),
        }
    }

    /// How far the pointer's influence reaches along the main axis.
    #[must_use]
    pub fn reach(&self) -> f32 {
        (self.icon + self.spacing) * 2.6
    }

    fn base(&self, kind: SlotKind) -> f32 {
        match kind {
            SlotKind::Icon => self.icon + self.spacing,
            SlotKind::Divider => self.divider,
        }
    }
}

/// One placed slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The slot's centre along the main axis, from the resting pill's start.
    pub center: f32,
    /// The slot's extent along the main axis.
    pub extent: f32,
    /// The icon's draw scale (1 at rest).
    pub scale: f32,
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
    let weight = |i: usize| {
        weights
            .get(i)
            .copied()
            .filter(|w| w.is_finite())
            .map_or(1.0, |w| w.clamp(0.0, 1.0))
    };
    let mut rest = Vec::with_capacity(kinds.len());
    let mut at = m.ends;
    for (i, &k) in kinds.iter().enumerate() {
        let b = m.base(k) * weight(i);
        rest.push(at + b / 2.0);
        at += b;
    }
    let rest_length = at + m.ends;
    let strength = magnification.max(0.0) * hover.clamp(0.0, 1.0);
    let reach = m.reach();
    let mut slots = Vec::with_capacity(kinds.len());
    let mut at = m.ends;
    for (i, (&kind, &c)) in kinds.iter().zip(&rest).enumerate() {
        let w = weight(i);
        let grow = match (kind, pointer) {
            (SlotKind::Icon, Some(p)) => strength * falloff(p - c, reach),
            _ => 0.0,
        };
        let extent = (m.base(kind) + grow * m.icon) * w;
        slots.push(Placed {
            center: at + extent / 2.0,
            extent,
            scale: 1.0 + grow,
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

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
