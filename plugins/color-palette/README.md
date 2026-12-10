# Color Palette Studio

Offline 11-step color scale generator, color harmony builder, and WCAG 2.1 contrast studio for Flash.

## Features

- **100% Offline & WASM Box Ready:** Zero network, file, system, or data permissions required. Pure TypeScript color conversion (sRGB, HSL, OKLCH) and WCAG 2.1 contrast engine with zero dynamic regular expressions.
- **11-Step Color Scale (`palette`):** Generates `50` through `950` Tailwind/CSS scales from any `#RGB`, `#RRGGBB`, `rgb()`, `hsl()`, or studio color name (`champagne`, `obsidian`, `coral`, `emerald`, `cobalt`, `amber`), showing `#FFFFFF` and `#000000` WCAG contrast ratings on every step. Exports CSS custom properties, Tailwind config, `.css` token files (`CopyFile`), and `.svg` swatch cards (`CopyFile`).
- **Color Harmonies & Saved Palettes (`harmony`):** Computes `Complementary`, `Analogous`, `Triadic`, `Split-Complementary`, and `Tetradic` palettes, saves named palettes via native form with confirmed delete, and exports clean `.svg` swatch cards.
- **WCAG 2.1 Contrast Checker (`wcag`):** Evaluates `#fg #bg` pairs across Normal Text (`4.5:1` / `7.0:1`), Large Text (`3.0:1` / `4.5:1`), and UI Components (`3.0:1`), swaps foreground/background, and automatically calculates the nearest passing AA and AAA foreground tones.

## Commands

| Command | Keyword | Mode | Description |
| --- | --- | --- | --- |
| Color Scale Studio | `palette` | `view` | Generate 50 to 950 CSS/Tailwind scales with OKLCH values and WCAG contrast badges |
| Color Harmony & Saved Palettes | `harmony` | `view` | Explore 5 harmony schemes, manage saved palettes, and export `.svg` swatch cards |
| WCAG 2.1 Contrast Checker | `wcag` | `view` | Evaluate foreground/background contrast ratios and find nearest passing AA/AAA tones |

## Permissions

None. Color Palette Studio stores saved palettes in local plugin storage and writes exported `.css` and `.svg` files inside Flash's sandboxed plugin data directory.
