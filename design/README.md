# Design

One design language for the Mac and Windows apps. The token files hold every colour, size, radius and type value of the UI. Code for each platform is generated from them, and `just check` fails when the generated code or the reference page is stale, when a text colour falls below its contrast minimum, or when a high-contrast mapping pairs system colours that do not belong together.

| Path | What |
|---|---|
| `tokens/*.tokens.json` | the values (DTCG 2025.10 subset, see below) |
| `tokens/checks.json` | contrast pairs and the Windows high-contrast mapping |
| `TOKENS.md` | generated reference: every value, its rule, every contrast ratio |
| `generated/FlashTokens.swift` | generated: Mac constants |
| `../apps/mac/Flash/Sources/FlashKit/Design/FlashTokens.swift` | generated: the Mac app's byte-for-byte copy (SwiftPM compiles only files inside the package) |
| `generated/FlashTokens.xaml` | generated: WinUI resource dictionary (Light, Dark, HighContrast) |
| `generated/FlashTokens.cs` | generated: Windows constants (sizes, weights, colours with their high-contrast resource) |
| `components/` | how each surface is built from the tokens: anatomy, sizes, states |
| `icon/` | the app icon: one geometry, every platform's files rendered from it |

The Mac app reads the generated files and has no UI value of its own (`cargo xtask ui-values` holds it to that). The Windows app links `generated/FlashTokens.xaml` and `generated/FlashTokens.cs` and has none either (`DesignLiteralScanTests` holds it to that).

## Change a value

1. Edit the token file. Colour roles go in `theme.light` and `theme.dark` (always both; describe a role in `theme.dark` only), shared sizes in `size`, platform-specific values in `platform.mac` and `platform.windows` (always both, same types). Colours live only in `brand` and the themes.
2. `just tokens` regenerates `generated/` and `TOKENS.md`.
3. A new text or glyph colour on a background goes into `checks.json` with its minimum: 4.5 for text, 3.0 for placeholders, hints and glyphs, 1.0 for disabled text (exempt from contrast minimums, listed so its high-contrast pairing is checked). A glyph pair carries a fourth element `"glyph"`. A pair of two surfaces (a selected row on the window) carries `"fill"`: its minimum is a floor that stops either theme getting weaker, and the high-contrast pairing skips it (there the row is Highlight with HighlightText, which the text pairs check). A new colour role also needs a `windowsHighContrast` entry.

## Token files

- A token is `{ "$value": ..., "$type": ..., "$description": ... }`; `$type` may sit on a group and is inherited. Nothing else is allowed inside a token, and a group allows only `$type` and `$description` besides its children.
- Types used: `color` (`"#RRGGBB"`), `dimension` (`"8px"`: points on the Mac, epx on Windows), `number`, `fontWeight` (100-900, a value both platforms name), `fontFamily` (plain names; the Mac's `system` means the system font, never looked up by name).
- `"{brand.ember}"` is an alias. Themes alias the brand palette; apps never read `brand.*` directly.
- Names are lowerCamelCase and may not be Swift or C# keywords. `$description` is one line of plain text: it is the token's rule, copied into the generated code as a doc comment and into `TOKENS.md`.

## Use in the apps

- **Windows:** merge `FlashTokens.xaml` into the app's resources; colours as `{ThemeResource FlashBgWindowBrush}` (Light, Dark and HighContrast follow the system), sizes as `{StaticResource FlashLauncherRowHeight}`, corners as `{StaticResource FlashRadiusRow}`, weights as `{StaticResource FlashFontWeightMatch}`. Code reads `Flash.Design.FlashTokens`; a colour painted from code must use the role's `HighContrastResource` when high contrast is on.
- **Mac:** `FlashTokens.Color.Bg.window` is a `FlashThemedColor` (light and dark as 0xRRGGBB); the adapter in `apps/mac/Flash/Sources/FlashKit/Design/Theme.swift` turns each role into one dynamic `NSColor` (and a SwiftUI `Color` from it) that follows light and dark; Increase Contrast keeps its light or dark base, since the tokens define no high-contrast values for the Mac. Sizes are `Double` points; weights are on the 100-900 scale and map to the system weights in the adapter. The launcher panel and the settings sidebar keep the system material; the tokens colour text, fills, strokes and keycaps on it.

## Icon

`icon/gen-svg.js` holds the geometry and the icon's own colours (the ember gradient and the Windows tones, which are artwork, not UI tokens) and writes `icon/svg/`; `icon/build.js` renders the Mac `.iconset` and the Windows `.ico` into `icon/out/` (not committed; copy the results into the apps). Needs Node 22+ and `resvg` on PATH (or `RESVG=<path>`).

- Light appearance (default, classic `.icns`): cream plate, ember rows.
- Dark appearance: ember plate, cream rows. Icon Composer layers: `svg/layer-*`.
- Windows: unplated ember rows (`svg/flash-windows.svg`); the same mark with room around it for the medium tile (`svg/flash-windows-tile.svg`). `build.js` writes the MSIX logos and the tray icons into `out/windows/`, and `gen-svg.js` writes the mark as XAML path data (`out/FlashMark.xaml`); `just win-assets` copies both into the Windows app.
- Menu bar / tray: one-colour glyph (`svg/flash-glyph.svg`); Windows does not tint tray icons, so it gets one glyph per taskbar theme (`svg/flash-glyph-light-taskbar.svg` black, `svg/flash-glyph-dark-taskbar.svg` white).
