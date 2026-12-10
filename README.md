<p align="center">
  <img src="design/icon/svg/flash-kor.svg" alt="Flash icon" width="88" height="88" />
</p>

<h1 align="center">Flash</h1>

<p align="center">
  A fast, local-first launcher for macOS and Windows. Open apps, find files, search your clipboard, expand snippets, and run everyday tools from one keyboard shortcut.
</p>

<p align="center">
  <a href="https://flashlauncher.app">Website</a>
  &nbsp;&middot;&nbsp;
  <a href="https://developers.flashlauncher.app">Docs</a>
  &nbsp;&middot;&nbsp;
  <a href="https://flashlauncher.app/changelog/">Changelog</a>
  &nbsp;&middot;&nbsp;
  <a href="https://github.com/emresimseeek/flash-launcher/issues">Issues</a>
</p>

<p align="center">
  <img src="design/screenshots/launcher-hero.png" alt="Flash launcher in Obsidian Dark" width="760" />
</p>

## What Flash does

| Area | Highlights |
| --- | --- |
| **Apps & Files** | Launch apps, browse folders, find recent and large files, and preview items with Quick Look. |
| **Clipboard History** | Search copied text, links, and images, pin frequent items, and automatically skip passwords. |
| **Snippets & Quicklinks** | Expand text shortcuts anywhere with dynamic placeholders, or jump straight into custom web searches. |
| **Calculator & Converters** | Solve math, convert units and currencies, compare timezones, and revisit past results. |
| **Window Management** | Snap, resize, switch open windows, move across displays, and apply saved window layouts. |
| **Notes, Tasks & Calendar** | Jot down floating Markdown notes, track local tasks, and check your day or week schedule. |
| **Screenshots & OCR** | Capture screens, paste your latest screenshot, and search text inside images locally. |
| **System & Everyday Tools** | Control system actions, audio devices, timers, processes, system monitor, and developer utilities. |
| **Extensions & Store** | Install first-party offline extensions and script commands directly from the built-in Store. |

## Why it feels fast and private

- **Native on each platform:** Flash ships dedicated macOS and Windows apps backed by a single compiled core, keeping launch latency and keystroke filtering snappy under load.
- **Offline-first by default:** Your files, clipboard history, snippets, notes, and settings stay on your machine. Everything works without an account; optional cloud sync is only enabled if you sign in.
- **Calm, focused interface:** Built around a single Obsidian Dark workspace and streamlined five-tab Settings (General, Extensions, Productivity, System, and Account) so everyday controls stay easy to find.

## Build from source

Prerequisites:

- `rustup` (it installs the toolchain pinned in `rust-toolchain.toml`), [just](https://github.com/casey/just), `cargo-nextest` and `cargo-deny`
- Node.js 24.12 or newer; run `just sdk-setup` once after cloning
- macOS: Xcode
- Windows: the .NET 10 SDK, the Visual Studio Build Tools (C++ workload) and Developer Mode (the app is registered as a development package); run `just` from Git Bash

**macOS**

The app is signed with an Apple Development certificate by default. Without one, sign it ad hoc:

```sh
FLASH_SIGN_IDENTITY=- just mac-app
open apps/mac/Flash/.build/app/Flash.app
```

An ad-hoc signature changes on every build, so macOS asks for its privacy permissions again after a rebuild.

**Windows**

Heavy jobs take a `mkdir` lock so that only one runs at a time; point `FLASH_BENCH_LOCK` at a folder path that does not exist yet:

```sh
export FLASH_BENCH_LOCK="$TEMP/flash-bench.lock"
mkdir "$FLASH_BENCH_LOCK" && { just win-app; rmdir "$FLASH_BENCH_LOCK"; }
```

During development, run `just fast` for quick incremental checks and `just check` for the full verification suite. `just hooks` installs a pre-push hook that runs `just check`.

## Architecture & Contributing

- [ARCHITECTURE.md](ARCHITECTURE.md) explains how the shared core, platform bridges, native apps, and extension host fit together.
- [CONTRIBUTING.md](CONTRIBUTING.md) explains how to propose a change.
- [DEVELOPMENT.md](DEVELOPMENT.md) documents the development workflow, test tiers, performance budgets, and engineering rules.
- [Developer Docs](https://developers.flashlauncher.app) covers building extensions and script commands with the Flash SDK.

## License

Flash is released under the [MIT License](LICENSE). Third-party notices are in [NOTICE](NOTICE).
