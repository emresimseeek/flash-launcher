# Launcher

The panel the hotkey opens. Layout and sizes follow Raycast for Windows, measured at 100 % scale; colours are Flash's. Every number and colour below is a token: change the token, not this page, and both apps follow. Both apps must match this page: the same marks, texts, hints, header and colours; a row says so when a value differs per OS (for example corner radii). A text or glyph colour may only sit on a background it is paired with in `design/tokens/checks.json`; the build checks the contrast and the Windows high-contrast pairing of every pair listed there.

```
y    x: 0        16   50                                     692  734 750
 0      ┌──────────────────────────────────────────────────────────────────┐
        │ [icon]  xc                                      Clipboard [Tab] │  search row 66
66      ├──────────────────────────────────────────────────────────────────┤  divider 1
71      │ Results                                                          │  header (4 below the divider)
91      │ ┌──────────────────────────────────────────────────────────────┐ │  row, inset 8 each side
        │ │ [icon] Xcode                           Application       [1] │ │  44 tall, fill.selected
129     │ └──────────────────────────────────────────────────────────────┘ │
        │                                                                  │  section gap 12
        │ Use “xc” with…                                                   │
        │   [icon] Search Files                      Command           [2] │
        │   [icon] Clipboard History                 Command           [3] │
        │   [icon] Google Search                     Quicklink         [4] │
        │   …                                                              │
433     ├──────────────────────────────────────────────────────────────────┤  divider 1
        │ [mark]                    Open Application [↵] │ Actions [Ctrl][K]│  footer 42
475     └──────────────────────────────────────────────────────────────────┘
```
## Window

| Part | Value | Token |
|---|---|---|
| width | 750 | `launcher.width` |
| height | fixed `launcher.height` in every state; it never resizes while shown; the list, its messages and the ⌘K list stay inside it; compact mode: the search row alone (66) only while it shows the root with an empty query, no status line and a started core, then `launcher.height` until hidden, grown once on the first key, Tab, a scope command or a status line; the top edge at `topFraction`, moved up only when the work area is too short | `launcher.height` (475), `launcher.topFraction` (0.25 of the work area), `launcher.maxVisibleRows` (7) |
| corners | Mac 12, Windows 8 (drawn by Windows 11) | `radius.window` |
| background | translucent material tinted with the window colour; solid when the material is off | `color.bg.window` |
| material tint | `color.bg.window` over the material at `launcher.tintOpacity` | `launcher.tintOpacity` |

## Search row

| Part | Value | Token |
|---|---|---|
| height | 66 | `launcher.searchHeight` |
| leading mark | the Flash app icon for the current appearance (light: cream plate, ember rows; dark: ember plate, cream rows), full colour, not tinted, not a symbol and not a magnifying glass, 26 (centred on the row icons below), at x 16 | `launcher.searchIconSize`, `launcher.contentInset` |
| text field | from x 54, 32 tall, 19.5 regular | `launcher.titleInset`, `launcher.searchFieldHeight`, `font.size.search` |
| typed text | `color.text.primary` | |
| placeholder | "Search for apps and commands…", `color.text.tertiary` | |
| caret | `color.accent.fill` (a glyph pair) | |
| trailing hint | a shortcut the user may want next ("Clipboard" + its keys), 13 regular `color.text.tertiary`, keycaps as below, right edge 16 from the window; in the clipboard scope replaced by the kind filter pop-up (All Types, Text, Images, Files; opened by ⌘P / Ctrl+P, resets to All Types when leaving the scope) | `font.size.footer`, `launcher.contentInset`, `launcher.filterWidth` |
| divider below | 1, `color.stroke.divider`; the list starts under it | `launcher.dividerWidth` |

## Section header

| Part | Value | Token |
|---|---|---|
| text | 12 medium, `color.text.secondary`, at x 16 | `font.size.sectionHeader`, `font.weight.medium` |
| names | the empty window: Pinned, Suggested, Commands; a search: Results, Files, `Use “<query>” with…` (the query cut after 40 characters with "…" inside the quotes); the clipboard scope: Pinned (when pinned clips lead) and Clipboard History; the calculator scope: Calculator History (empty state: "No calculations yet. Copy a result to keep it here."); the text scope: Selected Text (or Text from Clipboard History), followed by `Use “<text>” with…` (cut after 40 characters) or `Use Clipboard Text with…` when the input fits 1024 bytes; other scopes: their name | |
| height | 20 from the header's top to the first row | `launcher.sectionHeaderHeight` |
| space above | 4 above the first header (from the divider), 12 above later headers | `launcher.listTopPadding`, `launcher.sectionGap` |
| behaviour | not selectable; arrow keys skip it; a section with no rows draws no header | |

## Row

| Part | Value | Token |
|---|---|---|
| frame | inset 8 from both window edges, 44 tall (58 with a second line) | `launcher.rowInset`, `launcher.rowHeight`, `launcher.rowHeightTwoLine` |
| corners | Mac 8, Windows 6 | `radius.row` |
| icon | 26, at x 16 | `launcher.rowIconSize` |
| title | at x 54, 14 regular (400); matched letters 600 in the same colour; on a row with a subtitle at most `titleMaxFraction` of the text width; file names cut in the middle | `font.size.body`, `font.weight.regular`, `font.weight.match`, `launcher.titleMaxFraction` |
| subtitle (app folder, command source) | 11 after the title, 14 regular; an app's folder only when another app row in the same list has the same title | `launcher.subtitleGap` |
| kind label ("Application", "Command", "Settings", "Shortcut", "Color", "Generator") | right-aligned `space.s` left of the number column, 14 regular; none on clip rows in the clipboard scope | `space.s` |
| number column | rows 1-9 of a list show a keycap with the digit at the right edge (16 in); later rows leave the column empty; reserved on every row, so labels never move | `launcher.contentInset`, `launcher.keycapMinWidth` |

| State | Fill | Title | Subtitle, kind label |
|---|---|---|---|
| rest | none (`color.bg.window` shows) | `color.text.primary` | `color.text.secondary` (`color.text.tertiary` only if the owner calls the row subtitle a hint) |
| hover (pointer) | `color.fill.hover` | `color.text.onSelection` | `color.text.onSelectionSecondary` |
| selected (keyboard or click) | `color.fill.selected` | `color.text.onSelection` | `color.text.onSelectionSecondary` |
| pressed | `color.fill.selected` | `color.text.onSelection` | `color.text.onSelectionSecondary` |

Selection is never ember. One row is selected at a time; a new query selects row 0. On screen, the selected fill reaches 1.32 against the unselected surface in Dark and keeps at least 1.15 in Light; the `fill` pair in `checks.json` holds the token floor.

### Lists a link opens

- A search link (`flash://search?...`) opens the launcher in its scope (`root` or `files`) with the decoded text in the search field and **no row selected** (no highlight). Enter, ⌘K / Ctrl+K, ⌘1-9 and every row key do nothing until the first ↓ or ↑ (which selects row 0), a click (its row) or a typed key (a normal search selecting row 0 as usual).
- The unselected state holds across later blocks of the same query and across home refreshes, so a slow block never brings a selection back on its own.
- An Enter or ⌘K / Ctrl+K pressed while unselected, even before the first block arrives, is dropped rather than held for the block.
- An item link (`flash://item/<item key>`) shows one row under the header "Opened from a link", with that row selected and the footer naming its primary action. Enter runs it; Esc closes; typing starts a normal root search and drops the link block. A home refresh never replaces a link block.

The list's scroller is the overlay style and never takes width, so the kind column does not move.

### Swatch

A `COLOR` row's icon is a rounded square of `launcher.rowIconSize` with `radius.keycap` corners, filled with the row's sRGB colour (`color:rrggbbaa`), framed by a `launcher.dividerWidth` border in `color.stroke.control` so a colour matching the surface stays visible, and backed by a checkerboard of `space.xs` squares when alpha is below `0xff`.

## Empty view

A message ("No results", an error, the Full Disk Access line) sits centred in the list area, wraps to at most 4 lines and is never cut. In a scope its header sits above it, and the footer stays. The onSelection roles equal the plain text roles in light and dark; they exist because Windows high contrast inverts these rows to Highlight with HighlightText, as the system list does. In high contrast hover and selection look the same, also like the system list; the keyboard selection is the one that moves with the arrow keys.

## Lookup pane (Translate and Define Word scopes)

In the Translate ("Text to translate", header "Translate") and Define Word ("Word to define", header "Define Word") scopes, a `LOOKUP` answer row draws a read-only scrollable text pane in the list area inside the fixed frame, with no kind label:

- caption at the section-header line in `font.size.sectionHeader` and `color.text.secondary`;
- body below it in `font.size.body` and `color.text.primary`, wrapping and scrolling with an overlay scroller and row side insets (`launcher.rowInset`);
- while a newer lookup runs, the previous body stays drawn in `color.text.tertiary` under a working caption ("Translating…" or "Looking up…");
- non-OK status rows (`COMMAND`) draw as standard list rows.
- Esc clears typed text first, then returns to root; Backspace on an empty field returns to root.

## Inline argument strip and QR code overlay

- Rows with `{argument}` fields build their inline argument controls lazily on first use: each control is `launcher.argumentFieldWidth` wide separated by `launcher.argumentFieldGap`, with `NSTextField` for free text and `NSPopUpButton` for option lists.
- The QR code overlay is built lazily on first use and draws crisp nearest-neighbor modules (`color.qr.module`) over a 4-module quiet zone (`color.qr.background`).

## Footer

| Part | Value | Token |
|---|---|---|
| height | 42, 1 px `color.stroke.divider` above; shown in every state at full height; with no selected row, the mark alone | `launcher.footerHeight`, `launcher.dividerWidth` |
| left | the Flash mark, `color.accent.fill` (a glyph pair) | `launcher.footerMarkSize` |
| primary action | the Enter action by name ("Open Application") + ↵ keycap, 13 medium, `color.text.primary` | `font.size.footer` |
| alternate | when the row's list has an alternate pick (Ctrl ↵, ⌘↵ on the Mac): its footer words and its keys ("Show in Finder ⌘↵"), 13 regular, `color.text.secondary`, between the primary action and the separator; words only, not a button; id `flash.footer.alternate` | `font.size.footer` |
| separator | a 1 px vertical line, 16 tall, `color.stroke.divider` | `launcher.dividerWidth`, `space.l` |
| actions | "Actions" + Ctrl K keycaps (⌘K on the Mac), 13 regular, `color.text.secondary` | |
| buttons | 26 tall, `radius.control`; no fill at rest; hover and pressed follow the row states (`color.fill.hover` / `color.fill.selected` with the onSelection text roles) | `launcher.footerButtonHeight` |

## Keycap

| Part | Value | Token |
|---|---|---|
| size | 20 tall, at least 20 wide, 4 horizontal padding | `launcher.keycapHeight`, `launcher.keycapMinWidth`, `space.xs` |
| fill and glyph | `color.fill.keycap`, 11 medium `color.text.onControlSecondary` | `font.size.keycap` |
| border | 1 px `color.stroke.control` | `launcher.dividerWidth` |
| corners | 4 | `radius.keycap` |
| labels | Windows: Ctrl, Shift, Alt, Win, ↵, Tab; Mac: ⌘ ⇧ ⌥ ⌃ ↵ ⇥ | |

`color.fill.keycap` is lighter (dark theme) or darker (light theme) than every surface a keycap sits on, selected rows included, so the key keeps its shape.

## Actions panel (Ctrl K / ⌘K)

A separate window that stays inside the launcher: never higher than 8 below the search row's divider, its bottom 8 above the footer. At most `actions.maxVisibleItems` items show; more scroll under an overlay scroller. The first item uses the footer's Enter words.

| Part | Value | Token |
|---|---|---|
| frame | 350 wide, 8 from the launcher's right edge and 8 above its footer, at most 8 below the search row's divider | `actions.width`, `actions.offset`, `actions.maxVisibleItems` |
| background, border, corners | `color.bg.elevated`, 1 px `color.stroke.overlay`; Mac 10, Windows 8 | `radius.popover`, `launcher.dividerWidth` |
| header | the selected row's title, 12 medium `color.text.secondary` | `font.size.sectionHeader` |
| item | 32 tall, inset 8 like launcher rows, title 14 `color.text.primary`, shortcut keycaps right | `actions.itemHeight`, `launcher.rowInset` |
| selected item | `color.fill.selectedElevated`, title `color.text.onSelection` | |
| destructive item | title `color.status.danger`; when selected, `color.text.onSelection` like any item | |
| filter field | 40 tall at the bottom, 1 px `color.stroke.divider` above, placeholder "Search for actions…" in `color.text.tertiary` | `actions.filterHeight` |
| keys | Esc closes the panel only (or returns from the Open With sub-list to the actions list); typing filters | |
| Open With sub-list | selecting Open With… (or ⌘⌥O on macOS) replaces the action items in place with every application that can open the file, default first with a "Default" label; Enter opens with the chosen app and hides; Esc returns to the row's actions | |

## Keys

| Key | Does |
|---|---|
| ↑ ↓ | move the selection; ↑ on the first row of the root list with an empty field recalls the last search, more ↑ go further back, and ↓ on the last row goes forward again |
| ⌃N ⌃P | move the selection like ↓ and ↑; ⌃J and ⌃K too when `[launcher] navigation_keys = "vim"` |
| ⌥↓ / PageDown, ⌥↑ / PageUp | move one page (`launcher.maxVisibleRows`) down or up, clamped to the list ends; a no-op move never starts a recall |
| ⌘↓, ⌘↑ (Windows: its own modifier) | jump to the next section (or the last row in the last section) / the start of this section (or the start of the previous section) |
| ↵ | runs the Enter action |
| ⌘↵ (Ctrl ↵ on Windows) | runs the alternate |
| ⌥↵ (Windows: its own modifier) | runs the row's third action where its list marks one, and nothing elsewhere |
| ⌘K (Ctrl K) | opens the actions |
| Tab | goes to the clipboard from root |
| ⌘1-9 (Windows: its own modifier) | opens row N of the list when that row's keycap is on screen and no status line covers the rows; nothing while the actions are open |
| Esc | closes Quick Look, else the actions, else clears the typed text, else leaves the scope, else hides |

### Jump rules

Shared test vectors live in `design/components/launcher-keys.json`.

- **Parts of a list:** a root search block's Results, Files and `Use … with` sections; the empty window's Flash rows, Pinned, Suggested and Commands sections; a scope list has one part. Empty parts are skipped; section headers are lines, never rows.
- **Page down / page up:** move by `launcher.maxVisibleRows` rows, clamped to `[0, count - 1]`. A move that does not change the selection does nothing.
- **Section down:** to the first row of the next non-empty part; in the last part, to its last row.
- **Section up:** to the first row of the current part when below it; at a part's first row, to the first row of the previous non-empty part; at row 0, nothing.
- **Guards:** jumps do nothing while the actions panel is open, while a status line covers the rows, or while an input method composes. The selected row is always scrolled into view.

## Controls (settings and dialogs)

Every control draws a 1 px `color.stroke.control` border (`launcher.dividerWidth`), so it keeps its shape where its fill matches the background behind it; in Windows high contrast this is the ButtonText border the system controls draw.

| Control | Rest | Hover | Pressed |
|---|---|---|---|
| switch on | track `color.accent.fill`, knob `color.accent.onFill` | same | track `color.accent.fillPressed` |
| switch off | track `color.fill.control`, knob `color.text.onControlSecondary` | track `color.fill.controlPressed` | same as hover |
| primary button | `color.accent.fill`, label `color.accent.onFill` 13 medium | same | `color.accent.fillPressed` |
| secondary button | `color.fill.control`, label `color.text.onControl` | `color.fill.controlPressed` | `color.fill.controlPressed` |
| text field | `color.fill.field`, text `color.text.primary`, placeholder `color.text.tertiary` | same | n/a |
| link | `color.accent.text` | underline | underline |

Disabled, any control: no fill, the border and the label or glyph in `color.text.disabled`.

Keyboard focus on any control: a ring of `launcher.focusRingWidth` (2) in `color.stroke.focus`, outside the control's corners.

## Rules

- Ember marks the user's next action or a state (on, progress, focus). Never decoration, never selection.
- A new text or glyph colour on a background goes into `design/tokens/checks.json` before it is used; the build then checks its contrast in both themes and its Windows high-contrast pairing.
- Windows high contrast replaces every colour with the user's system colours (`checks.json` → `windowsHighContrast`); never hard-code a colour outside the tokens.
- System fonts only (`font.family.ui`), sentence case everywhere.

## Web panel

- Draws inside the launcher's list area edge to edge between the search row's divider and the footer; the launcher window never resizes.
- Search row: the page title in the search field's style, uneditable and without a caret, truncated at the end; at its trailing end the host in `color.text.secondary`, truncated in the middle past `web.hostMaxWidth`; before the host, for a plain `http` local page, `"Not Secure"` in `color.status.warning`.
- Loading: a `web.progressHeight` bar in `color.accent.fill` along the search row's bottom divider driven by engine progress.
- Refusals and load failures use the launcher's status line style.
- Footer shows `"Open in Browser ⌘↵"` (Windows: `Ctrl+Enter`) and `"Actions ⌘K"` (`Ctrl+K`).
- `Esc` returns to the previous list (freeing the page immediately); hiding Flash suspends media and keeps the page for the shared keep interval before freeing it.
