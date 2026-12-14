//! Where everything sits on the top bar: the Flash mark and the app name from the left, the chips
//! from the right, and a gap in the middle the island owns. Chips that do not fit go in their
//! priority order (the clock stays last); the app name gives up its width before any chip goes.
//! Pure, tested on every OS.

/// One chip to place: its width and how long it holds on when room runs out (higher stays).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Want {
    /// Its natural width in pixels.
    pub width: f32,
    /// Its priority (see `Chip::keep`).
    pub keep: u8,
}

/// What the bar has to fit.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    /// The bar's inner width in pixels (inside its padding).
    pub width: f32,
    /// The Flash mark's width.
    pub mark: f32,
    /// The app name's natural width (0: none).
    pub name: f32,
    /// The space between items.
    pub spacing: f32,
    /// The island's gap, `(left, right)` from the bar's inner left edge, if an island sits there.
    pub gap: Option<(f32, f32)>,
    /// The chips in bar order.
    pub chips: Vec<Want>,
}

/// The result.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The app name's width after trimming (0: hidden).
    pub name: f32,
    /// The left edge of each chip in bar order (`None`: did not fit).
    pub chips: Vec<Option<f32>>,
}

/// The narrowest an app name is still worth showing.
pub const MIN_NAME: f32 = 40.0;

/// Places everything.
#[must_use]
pub fn plan(input: &Input) -> Plan {
    let left_end = input.mark;
    // The chips run from the right edge to the gap's right side (or to the left cluster).
    let floor = input
        .gap
        .map_or(left_end + input.spacing, |(_, r)| r + input.spacing);
    let room = (input.width - floor).max(0.0);
    let mut shown: Vec<bool> = vec![true; input.chips.len()];
    let used = |shown: &[bool]| -> f32 {
        let widths: Vec<f32> = input
            .chips
            .iter()
            .zip(shown)
            .filter(|(_, s)| **s)
            .map(|(c, _)| c.width)
            .collect();
        widths.iter().sum::<f32>()
            + input.spacing * crate::units::fz(widths.len().saturating_sub(1))
    };
    while used(&shown) > room {
        let drop = input
            .chips
            .iter()
            .enumerate()
            .filter(|(i, _)| shown[*i])
            .min_by_key(|(_, c)| c.keep)
            .map(|(i, _)| i);
        match drop {
            Some(i) => shown[i] = false,
            None => break,
        }
    }
    let mut chips = vec![None; input.chips.len()];
    let mut x = input.width;
    for (i, c) in input.chips.iter().enumerate().rev() {
        if shown[i] {
            x -= c.width;
            chips[i] = Some(x);
            x -= input.spacing;
        }
    }
    let leftmost_chip = chips.iter().flatten().copied().fold(input.width, f32::min);
    // The name ends before the gap, or before the first chip when there is no gap.
    let name_end = input.gap.map_or(leftmost_chip, |(l, _)| l) - input.spacing;
    let name_room = (name_end - left_end - input.spacing).max(0.0);
    let name = if input.name <= 0.0 || name_room < MIN_NAME {
        0.0
    } else {
        input.name.min(name_room)
    };
    Plan { name, chips }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
