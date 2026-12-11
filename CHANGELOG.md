# Changelog

## 0.1.1 (2026-12-11)

### Highlights

- Fixed the in-app Plugin Store showing offline on macOS by wiring `StorePlugin` search scope answering, `scopeShown(.store)` triggers, and live `StoreChanged` refresh so all verified official plugins load immediately.
- Added a dynamic **Recent** section (last 5 launched apps and commands, newest first) to the top of Launcher Home above Suggested.
- Added one-click **Auto-Scroll Window** full-page capture to the Scrolling Capture Stitcher, automatically scrolling, stitching, and stopping at the bottom of the active window.
- Redesigned the macOS DMG installer with a Retina Space Black Matte background, custom volume icon, and centered drag-to-Applications layout (with a distinct amber Nightly variant).

## 0.1.0 (2026-12-10)

### Highlights

- First signed and Apple-notarized macOS arm64 release of Flash.
- Local-first Rust search core with sub-millisecond fuzzy ranking across apps, files, commands, clipboard history, snippets, quicklinks, calendar, notes, and system utilities.
- Sandboxed WebAssembly plugin runtime (`flash-box`, API 1.0) with strict network, secret, and permission boundaries.
- Built-in Media Controller, QuickCapture annotation & OCR, PDF Studio, Calendar window, Floating Notes & Tasks, System Monitor, and Mini Browser.
- Channel-aware native auto-updater (Stable and side-by-side Nightly channels) with SHA-256, Developer ID code-signature, Team ID, and Gatekeeper verification.
