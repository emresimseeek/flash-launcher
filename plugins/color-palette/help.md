# Color Palette Studio Help

## Building a Color Scale

1. Type `palette` in Flash and enter any color (`#2563EB`, `#0f8`, `rgb(16, 185, 129)`, `hsl(38, 92%, 50%)`, or `champagne`).
2. Press Enter on the overview row to copy CSS custom properties, or use the Actions panel to copy Tailwind config or save a `.css` token file.

## Harmonies & Saved Palettes

- Type `harmony` and pick `Complementary`, `Analogous`, `Triadic`, `Split-Complementary`, or `Tetradic` from the filter picker.
- Press `Cmd+N` / `Ctrl+N` to save a custom palette, or `Cmd+Shift+E` / `Ctrl+Shift+E` to export an `.svg` swatch card.

## Checking WCAG 2.1 Contrast

- Type `wcag #EED6A5 #111318` (or `wcag coral white`) to inspect exact contrast ratios and copy the nearest passing AA (`4.5:1`) or AAA (`7.0:1`) foreground hex.

## Keyboard Shortcuts

- `Cmd+N` / `Ctrl+N`: Save a custom palette.
- `Cmd+Shift+T` / `Ctrl+Shift+T`: Copy Tailwind config.
- `Cmd+Shift+E` / `Ctrl+Shift+E`: Export `.css` tokens or `.svg` swatch card (`CopyFile`).
- `Cmd+Shift+S` / `Ctrl+Shift+S`: Swap foreground and background in WCAG checker.
