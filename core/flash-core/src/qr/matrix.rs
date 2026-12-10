//! QR matrix layout, data placement, masking, BCH format/version words, and penalty scoring.

use super::tables::{alignment_positions, grid_size};

/// Error correction level M format bits (`00` in ISO/IEC 18004 Table 12).
const EC_FORMAT_BITS_M: u32 = 0;
/// XOR mask applied to the 15-bit format information word.
const FORMAT_MASK: u32 = 0x5412;
/// BCH(15, 5) generator polynomial for format information.
const FORMAT_BCH_POLY: u32 = 0x537;
/// BCH(18, 6) generator polynomial for version information (versions 7..=40).
const VERSION_BCH_POLY: u32 = 0x1F25;

/// Computes the 15-bit masked format information word for Level M and `mask` (0..8).
#[must_use]
pub(crate) fn format_bits(mask: u8) -> u32 {
    let data = (EC_FORMAT_BITS_M << 3) | u32::from(mask);
    let mut rem = data << 10;
    for i in (0..5).rev() {
        if (rem >> (i + 10)) & 1 != 0 {
            rem ^= FORMAT_BCH_POLY << i;
        }
    }
    ((data << 10) | rem) ^ FORMAT_MASK
}

/// Computes the 18-bit version information word for `version` (7..=40).
#[must_use]
pub(crate) fn version_bits(version: usize) -> u32 {
    let data = u32::try_from(version).unwrap_or(0);
    let mut rem = data << 12;
    for i in (0..6).rev() {
        if (rem >> (i + 12)) & 1 != 0 {
            rem ^= VERSION_BCH_POLY << i;
        }
    }
    (data << 12) | rem
}

/// Builds the best-masked QR matrix (`size * size` bools, row-major top-to-bottom).
#[must_use]
pub(crate) fn build_matrix(version: usize, codewords: &[u8]) -> Vec<bool> {
    let size = grid_size(version);
    let mut modules = vec![false; size * size];
    let mut is_function = vec![false; size * size];

    draw_function_patterns(version, size, &mut modules, &mut is_function);
    draw_codewords(size, codewords, &mut modules, &is_function);

    let mut best_mask = 0_u8;
    let mut best_penalty = u32::MAX;
    let mut best_modules = modules.clone();
    for mask in 0..8_u8 {
        let mut candidate = modules.clone();
        apply_mask(size, mask, &mut candidate, &is_function);
        draw_format_bits(size, mask, &mut candidate, &mut is_function);
        let penalty = penalty_score(size, &candidate);
        if penalty < best_penalty {
            best_penalty = penalty;
            best_mask = mask;
            best_modules = candidate;
        }
    }
    let _ = best_mask;
    best_modules
}

fn set_fn(
    size: usize,
    modules: &mut [bool],
    is_function: &mut [bool],
    x: usize,
    y: usize,
    dark: bool,
) {
    let idx = y * size + x;
    modules[idx] = dark;
    is_function[idx] = true;
}

fn draw_function_patterns(
    version: usize,
    size: usize,
    modules: &mut [bool],
    is_function: &mut [bool],
) {
    // Timing patterns along row 6 and column 6.
    for i in 0..size {
        let dark = i % 2 == 0;
        set_fn(size, modules, is_function, 6, i, dark);
        set_fn(size, modules, is_function, i, 6, dark);
    }

    // Three 7x7 finder patterns with 1-module white separators.
    draw_finder(size, modules, is_function, 3, 3);
    draw_finder(size, modules, is_function, size - 4, 3);
    draw_finder(size, modules, is_function, 3, size - 4);

    // Alignment patterns (skipping the three finder corners).
    let align = alignment_positions(version);
    let last = align.len().saturating_sub(1);
    for (iy, &cy) in align.iter().enumerate() {
        for (ix, &cx) in align.iter().enumerate() {
            let in_finder = (ix == 0 && (iy == 0 || iy == last)) || (ix == last && iy == 0);
            if !in_finder {
                draw_alignment(size, modules, is_function, cx, cy);
            }
        }
    }

    // Reserve format information areas (placeholder mask 0; overwritten per mask).
    draw_format_bits(size, 0, modules, is_function);

    // Version information blocks for version 7 and above.
    if version >= 7 {
        draw_version_bits(version, size, modules, is_function);
    }
}

fn draw_finder(size: usize, modules: &mut [bool], is_function: &mut [bool], cx: usize, cy: usize) {
    for dy in -4_isize..=4 {
        for dx in -4_isize..=4 {
            let x = cx.checked_add_signed(dx);
            let y = cy.checked_add_signed(dy);
            let (Some(x), Some(y)) = (x, y) else {
                continue;
            };
            if x < size && y < size {
                let dist = dx.abs().max(dy.abs());
                let dark = dist != 2 && dist != 4;
                set_fn(size, modules, is_function, x, y, dark);
            }
        }
    }
}

fn draw_alignment(
    size: usize,
    modules: &mut [bool],
    is_function: &mut [bool],
    cx: usize,
    cy: usize,
) {
    for dy in -2_isize..=2 {
        for dx in -2_isize..=2 {
            let x = cx.wrapping_add_signed(dx);
            let y = cy.wrapping_add_signed(dy);
            let dist = dx.abs().max(dy.abs());
            set_fn(size, modules, is_function, x, y, dist != 1);
        }
    }
}

fn draw_format_bits(size: usize, mask: u8, modules: &mut [bool], is_function: &mut [bool]) {
    let bits = format_bits(mask);
    // First copy: around top-left finder pattern.
    for i in 0..=5 {
        set_fn(size, modules, is_function, 8, i, ((bits >> i) & 1) != 0);
    }
    set_fn(size, modules, is_function, 8, 7, ((bits >> 6) & 1) != 0);
    set_fn(size, modules, is_function, 8, 8, ((bits >> 7) & 1) != 0);
    set_fn(size, modules, is_function, 7, 8, ((bits >> 8) & 1) != 0);
    for i in 9..15 {
        set_fn(
            size,
            modules,
            is_function,
            14 - i,
            8,
            ((bits >> i) & 1) != 0,
        );
    }
    // Second copy: split across top-right and bottom-left, plus the fixed dark module.
    for i in 0..8 {
        set_fn(
            size,
            modules,
            is_function,
            size - 1 - i,
            8,
            ((bits >> i) & 1) != 0,
        );
    }
    for i in 8..15 {
        set_fn(
            size,
            modules,
            is_function,
            8,
            size - 15 + i,
            ((bits >> i) & 1) != 0,
        );
    }
    set_fn(size, modules, is_function, 8, size - 8, true);
}

fn draw_version_bits(version: usize, size: usize, modules: &mut [bool], is_function: &mut [bool]) {
    let bits = version_bits(version);
    for i in 0..18 {
        let dark = ((bits >> i) & 1) != 0;
        let a = size - 11 + (i % 3);
        let b = i / 3;
        set_fn(size, modules, is_function, a, b, dark);
        set_fn(size, modules, is_function, b, a, dark);
    }
}

fn draw_codewords(size: usize, codewords: &[u8], modules: &mut [bool], is_function: &[bool]) {
    let mut bit_idx = 0_usize;
    let total_bits = codewords.len() * 8;
    let mut right = size.cast_signed() - 1;
    let mut upward = true;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for vert in 0..size {
            let y = if upward { size - 1 - vert } else { vert };
            for dx in 0..2 {
                let x = (right - dx).cast_unsigned();
                let idx = y * size + x;
                if !is_function[idx] {
                    let dark = bit_idx < total_bits
                        && ((codewords[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0;
                    modules[idx] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }
}

fn apply_mask(size: usize, mask: u8, modules: &mut [bool], is_function: &[bool]) {
    for y in 0..size {
        for x in 0..size {
            let idx = y * size + x;
            if is_function[idx] {
                continue;
            }
            let invert = match mask {
                0 => (y + x) % 2 == 0,
                1 => y % 2 == 0,
                2 => x % 3 == 0,
                3 => (y + x) % 3 == 0,
                4 => (y / 2 + x / 3) % 2 == 0,
                5 => (y * x) % 2 + (y * x) % 3 == 0,
                6 => ((y * x) % 2 + (y * x) % 3) % 2 == 0,
                7 => ((y + x) % 2 + (y * x) % 3) % 2 == 0,
                _ => false,
            };
            if invert {
                modules[idx] = !modules[idx];
            }
        }
    }
}

/// Evaluates the four ISO/IEC 18004 masking penalty rules.
#[must_use]
pub(crate) fn penalty_score(size: usize, modules: &[bool]) -> u32 {
    let mut penalty = 0_u32;
    penalty += penalty_runs_and_finder(size, modules, true);
    penalty += penalty_runs_and_finder(size, modules, false);
    penalty += penalty_blocks(size, modules);
    penalty += penalty_balance(size, modules);
    penalty
}

fn penalty_runs_and_finder(size: usize, modules: &[bool], horizontal: bool) -> u32 {
    let mut score = 0_u32;
    let mut line = Vec::with_capacity(size);
    for a in 0..size {
        line.clear();
        for b in 0..size {
            let idx = if horizontal {
                a * size + b
            } else {
                b * size + a
            };
            line.push(modules[idx]);
        }
        // Rule 1: adjacent modules of the same colour (5 or more).
        let mut run_color = line[0];
        let mut run_len = 1_u32;
        for &cell in &line[1..] {
            if cell == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_color = cell;
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
        // Rule 3: finder-like 1:1:3:1:1 ratio with 4 light modules on either side.
        for w in line.windows(11) {
            if w == [
                true, false, true, true, true, false, true, false, false, false, false,
            ] || w
                == [
                    false, false, false, false, true, false, true, true, true, false, true,
                ]
            {
                score += 40;
            }
        }
    }
    score
}

fn penalty_blocks(size: usize, modules: &[bool]) -> u32 {
    let mut score = 0_u32;
    for y in 0..size.saturating_sub(1) {
        for x in 0..size.saturating_sub(1) {
            let c = modules[y * size + x];
            if c == modules[y * size + x + 1]
                && c == modules[(y + 1) * size + x]
                && c == modules[(y + 1) * size + x + 1]
            {
                score += 3;
            }
        }
    }
    score
}

fn penalty_balance(size: usize, modules: &[bool]) -> u32 {
    let dark = modules.iter().filter(|&&m| m).count();
    let total = size * size;
    // Absolute deviation from 50% in 5% increments: floor(|20 * dark - 10 * total| / total).
    let diff = (dark * 20).abs_diff(total * 10);
    let steps = u32::try_from(diff / total).unwrap_or(0);
    steps * 10
}
