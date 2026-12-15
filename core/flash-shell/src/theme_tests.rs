use super::*;

fn hex(rgb: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[test]
fn space_black_matte_values_are_exact() {
    let expected = [
        (DEEPEST, "#060606"),
        (OBSIDIAN, "#0B0B0B"),
        (ELEVATED, "#0C0C0C"),
        (HUD_BG, "#0D0D0F"),
        (CARD, "#0F0F0F"),
        (CONTROL, "#171717"),
        (DIVIDER, "#1A1A1A"),
        (STROKE_CONTROL, "#262626"),
        (STROKE_OVERLAY, "#2C2C2C"),
        (HUD_BORDER, "#2E2E34"),
        (CHAMPAGNE, "#D6CFC2"),
        (CHAMPAGNE_TEXT, "#E5DEC9"),
        (PEARL, "#EBE1CD"),
        (GLINT, "#F5EFE4"),
        (TEXT, "#F4F4F5"),
        (TEXT_SECONDARY, "#C8C8D0"),
        (TEXT_DISABLED, "#52525B"),
        (SUCCESS, "#34C77B"),
        (WARNING, "#F5B041"),
        (DANGER, "#FB7185"),
    ];
    for (rgb, want) in expected {
        assert_eq!(hex(rgb), want);
    }
}

#[test]
fn dark_surfaces_are_neutral_obsidian() {
    for rgb in [
        DARK.surface,
        DARK.card,
        DARK.control,
        DARK.stroke,
        DARK.overlay,
        DARK.divider,
    ] {
        assert!(chroma(rgb) <= 6, "{} is tinted", hex(rgb));
        assert!(rgb.iter().all(|&c| c <= 0x2E), "{} is not deep", hex(rgb));
    }
}

#[test]
fn accents_are_warm_and_quiet_not_neon() {
    for rgb in [CHAMPAGNE, CHAMPAGNE_TEXT, PEARL, GLINT] {
        let [r, g, b] = rgb;
        assert!(r >= g && g >= b, "{} is not warm", hex(rgb));
        assert!(chroma(rgb) <= 30, "{} is saturated", hex(rgb));
    }
}

#[test]
fn palette_follows_the_theme() {
    assert!(palette(true).dark);
    assert!(!palette(false).dark);
    assert_eq!(palette(true).accent, CHAMPAGNE);
    assert_eq!(palette(true).text, TEXT);
    assert_eq!(palette(false).text, INK);
}
