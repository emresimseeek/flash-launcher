# Changelog

## 1.0.0

- Initial release of Color Palette Studio for Flash API 1.12.
- Added pure TypeScript color parser supporting `#RGB`, `#RRGGBB`, `rgb()`, `hsl()`, and built-in studio color names, plus sRGB/HSL/OKLCH conversions.
- Added `palette` (`palette-scale`) 11-step `50` to `950` scale generator with per-step `#FFFFFF` and `#000000` contrast grades, CSS variables, Tailwind config, and `.css` `CopyFile` export.
- Added `harmony` (`palette-harmony`) with 5 harmony schemes, saved palette management (native form + confirmed delete), and `.svg` swatch card `CopyFile` export.
- Added `wcag` (`palette-contrast`) WCAG 2.1 contrast evaluator with nearest passing `AA` (`4.5:1`) and `AAA` (`7.0:1`) foreground tone suggestions.
