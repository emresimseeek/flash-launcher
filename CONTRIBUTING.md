# Contributing to Flash

Thanks for your interest in contributing to Flash.

## Repository layout

- `core/` - shared Rust workspace (search, index, storage, plugins, C ABI bridge, CLI)
- `apps/mac/` - native macOS app (Swift / AppKit)
- `apps/windows/` - native Windows app (C# / WinUI 3 / NativeAOT)
- `apps/linux/` - native Linux app (Rust / GTK4 / gtk4-layer-shell, targeting Hyprland on Arch Linux)
- `packaging/arch/` - Arch Linux `PKGBUILD`, `.SRCINFO`, `.desktop` entry, and systemd user unit
- `plugins/` - first-party plugins
- `sdk/` - TypeScript SDK for Flash plugins
- `design/` - design tokens and generated platform constants

See [ARCHITECTURE.md](ARCHITECTURE.md) for how these layers fit together and
[DEVELOPMENT.md](DEVELOPMENT.md) for the engineering rules, the checks and the performance budgets.

## Prerequisites

- Rust toolchain matching `rust-toolchain.toml`, plus `just`, `cargo-nextest`, and `cargo-deny`
- Node.js 24.12 or newer (for plugin SDK checks and plugin host tests)
- macOS with Xcode for `apps/mac/`, Windows 11 with .NET 10 SDK, Visual Studio 2022 C++ build tools and
  Developer Mode for `apps/windows/`, or Linux with `gtk4`, `gtk4-layer-shell`, `wayland`, `pkgconf`, and `librsvg` for
  `apps/linux/`

Run `just sdk-setup` once after cloning to install the plugin SDK dev dependencies. The
[README](README.md#build-from-source) shows how to build the apps without a signing certificate.

## Workflow

1. Open an issue first for anything larger than a small fix, so the approach can be agreed before you write it.
2. Create a topic branch from `main`.
3. Make focused changes with tests covering new behavior or bug fixes.
4. Use `just fast` while iterating on changed crates or apps.
5. Run `just check` before opening a pull request. It checks formatting, lints, unit and integration tests, platform
   builds, and performance budgets for the platform you are on.
6. Write commit messages using Conventional Commits (for example `feat(core): ...`, `fix(windows): ...`, `docs: ...`).

## Pull requests

- Keep pull requests small and focused on one change.
- Describe what changed and how you verified it, and on which platform you ran `just check`.
- Changes to `core/` or `tests/` must pass `just check` on both macOS and Windows before merge. If you can only run
  one of them, say so in the pull request; a maintainer runs the other platform.

## License

By contributing to Flash, you agree that your contributions will be licensed under the [MIT License](LICENSE).
