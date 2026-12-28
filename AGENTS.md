# AGENTS.md

Instructions for AI coding agents and automated contributors working in this repository.

## Start here

Read these files before making non-trivial changes:

- [ARCHITECTURE.md](ARCHITECTURE.md) — Rust core, C ABI boundary, macOS SwiftUI/AppKit app, Windows WinUI 3 app, Linux GTK4 app, and WASM plugin sandbox.
- [DEVELOPMENT.md](DEVELOPMENT.md) — complete build commands, verification gates, Bridge v1 rules, and platform invariants.
- [CONTRIBUTING.md](CONTRIBUTING.md) — pull request workflow, commit style, and coding standards.

## Architecture invariants

- **Local-first & privacy-preserving:** never log clipboard text, secrets, passwords, file paths, or user queries. Official cloud origins (`FLASH_CLOUD_ORIGIN`) and store keys (`FLASH_STORE_ROOT_KEY`) are injected only at release build time; local builds stay offline by default.
- **Rust core + thin native shells:** keep search, ranking, storage, plugin protocol, and business logic in `core/` (Rust) and expose it over the C ABI (`core/flash-ffi`). Do not duplicate core logic in Swift or C#.
- **Linux shell (`apps/linux`):** separate Cargo workspace built on GTK4 + `gtk4-layer-shell` over `flash-core`, with `#![forbid(unsafe_code)]` and the same 1,000-line file cap.
- **Bridge v1 freeze:** C ABI changes must be strictly additive. Never remove, rename, or reorder existing fields or enum variants. Re-run `just bindings` / `cargo xtask gen` when touching FFI types.
- **Plugin API 1.0:** `flash_plugin_protocol::message::API_VERSION` is `"1.0"`. Any change to plugin protocol types must regenerate schemas, TypeScript types, and vendored SDK copies with `cd core && cargo xtask protocol`.
- **Design tokens:** never hardcode colors, spacing, corner radii, or typography values in macOS or Windows UI code; use `design/tokens/` and verify with `cargo xtask tokens --check` and `cargo xtask ui-values`.
- **File size cap:** keep non-test source files under 1,000 lines (`cargo xtask guards`).
- **Node.js 24+:** plugin SDK and TypeScript tooling require Node.js 24 or newer. All GitHub Actions must run on `node24` (never `node20` or `node22`).

## Release channels

- **Unified macOS identity:** both Stable and Nightly ship as `Flash.app` (`CFBundleIdentifier = app.flashlauncher.flash`) while stamping `FlashReleaseChannel` (`stable` or `nightly`) in `Info.plist`, so users can switch between Stable and Nightly in **Settings → General → Update track** without losing macOS permissions or Keychain items.
- **Stable (`v*` without `-`, e.g. `v0.1.0`):** production builds with `FlashReleaseChannel = stable`. Fresh installs default to the `Stable` track and only receive newer stable releases unless the user switches tracks.
- **Nightly (`v*-pre`, `v*-nightly.*`, or `nightly` dispatch):** pre-release builds with `FlashReleaseChannel = nightly`. Fresh installs default to the `Nightly` track and can switch back to `Stable` at any time.

## Build & verification

- While iterating, run `just fast` (targets under 1 minute for affected crates/apps).
- Before opening or updating a PR, run `just check` (the full gate suite).
- On macOS without an Apple Developer certificate, pass `FLASH_SIGN_IDENTITY=-` for local ad-hoc signing (`FLASH_SIGN_IDENTITY=- just mac-app`).
- On Windows, keep automated checks headless unless explicitly testing interactive GUI flows.
- Never bypass `just check` or weaken existing tests, lints, or security guards to make a change pass.

## Git & pull requests

- Use topic branches off `main` and conventional commit titles (`feat(scope): ...`, `fix(scope): ...`, `chore(scope): ...`).
- Keep commits and PR descriptions concise, factual, and free of AI attribution trailers.
