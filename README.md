<p align="center">
  <img src="design/icon/svg/flash-kor.svg" alt="Flash icon" width="88" height="88" />
</p>

<h1 align="center">Flash</h1>

<p align="center">
  A fast, local-first launcher for macOS and Windows. Search apps, files, and open browser tabs, manage encrypted clipboard history, run local agent CLIs or BYOK AI, dictate offline, expand snippets, and automate your workflow from one shortcut.
</p>

<p align="center">
  <a href="https://github.com/emresimseeek/flash-launcher/releases/latest">
    <img src="https://img.shields.io/github/v/release/emresimseeek/flash-launcher?label=release&style=flat-square" alt="Latest release" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/emresimseeek/flash-launcher?style=flat-square" alt="MIT License" />
  </a>
  <img src="https://img.shields.io/badge/platform-macOS%2026%2B%20%7C%20Windows%2011-222222?style=flat-square" alt="Platforms" />
</p>

<p align="center">
  <a href="https://flashlauncher.app">Website</a>
  &nbsp;&middot;&nbsp;
  <a href="https://github.com/emresimseeek/flash-launcher/releases/latest">Download</a>
  &nbsp;&middot;&nbsp;
  <a href="https://developers.flashlauncher.app">Developer Docs</a>
  &nbsp;&middot;&nbsp;
  <a href="https://flashlauncher.app/changelog/">Changelog</a>
  &nbsp;&middot;&nbsp;
  <a href="https://github.com/emresimseeek/flash-launcher/issues">Issues</a>
</p>

<p align="center">
  <img src="design/screenshots/launcher-hero.png" alt="Flash launcher in Flash Dark" width="820" />
</p>

<p align="center">
  <img src="design/screenshots/settings-general.png" alt="Flash Settings with Themes and Accents" width="405" />
  &nbsp;
  <img src="design/screenshots/calendar-week.png" alt="Flash Calendar week view" width="405" />
</p>

## Download

- **macOS (Apple Silicon, macOS 26+):** Download the latest Developer ID-signed and Apple-notarized DMG from [GitHub Releases](https://github.com/emresimseeek/flash-launcher/releases/latest), or try the [Nightly pre-release channel](https://github.com/emresimseeek/flash-launcher/releases) (you can also switch between Stable and Nightly anytime in **Settings → General → Update track** without losing permissions or settings).
- **Windows 11:** Native WinUI 3 MSIX builds are in development; you can build from source today using the steps below.

Verify any release download against `SHA256SUMS.txt`:

```sh
shasum -a 256 -c SHA256SUMS.txt
```

## What Flash does

| Area | Highlights |
| --- | --- |
| **Apps, Files & Navigation** | Sub-millisecond fuzzy search across apps, files, folders, open browser tabs, recent/large files, Quick Look previews, Switch Windows, and Search Menu Items. |
| **Flash AI (Local CLIs, Local & BYOK)** | Zero-proxy, zero-subscription AI built in Rust. Run installed local agent CLIs (**Claude Code** `claude`, **Codex** `codex`, **AGY** `agy`) with zero API keys (argv-only, stdin prompts), connect local **Ollama**, **LM Studio**, or **Apple MLX** servers, or bring your own **OpenAI**, **Anthropic**, **Google Gemini**, or **OpenRouter** API keys stored in OS Keychain. Includes **Quick AI** (with opt-in `Tab` trigger), floating Liquid Glass **AI Chat** with Markdown code cards, built-in & custom **AI Commands**, in-place **AI Quick Fix**, local **AI Profile & Memories**, `@clipboard`, `@selection`, `@browser`, `@notes`, `@calendar`, `@files`, `@screen` context, and `@mcp` tool calling with mandatory per-call tool approval. |
| **Flash Browser Extension & Direct Tabs** | Local-only MV3 WebExtension (`extensions/browser/`) for Chromium browsers, Firefox, Zen, and Safari over an authenticated loopback native-messaging bridge (`flash browser-host`) with zero external servers, direct Root Search open-tab switching (`focus_tab`, RAM-only tab index), on-demand sanitized active-tab Markdown, and sensitive-domain/incognito exclusions. |
| **Flash MCP Hub** | Embedded `mcpgw`-compatible loopback MCP gateway with hybrid daemon coexistence, compact status bar, 5-tab segmented switcher, master-detail server inspector, one-click Client Sync for Claude Code, Cursor, VS Code, Codex, Windsurf, Claude Desktop, Gemini, Zed, and Antigravity, per-client/per-tool ACLs, BLAKE3 tool pinning, Live Watch, Doctor diagnostics, and a built-in Flash Local MCP Server. |
| **Offline Dictation** | Cursor-anywhere `Dictate` and `Dictate to Note` with a non-activating Liquid Glass waveform pill, Apple Speech (on-device with automatic fallback), Apple Offline Only, and local `whisper.cpp` GGML models, Toggle/Hold/Double-Tap triggers, automatic audio ducking, technical vocabulary canonicalization, app-aware styling, and local history. |
| **Encrypted Clipboard History** | Search copied text, links, and images with opt-in **ChaCha20-Poly1305** at-rest encryption (OS Keychain key), configurable auto-retention (`1 Day` to `Unlimited`), per-app auto-tags with `#tag` filtering, automatic `#json` detection with `Copy Formatted JSON`, and automatic password exclusion. |
| **Snippets & Quicklinks** | Expand text shortcuts system-wide with dynamic placeholders (including `{browser-tab}`), or jump into custom web searches with `Prefer Existing Tab`, opt-in privacy-first favicons, and selected-text argument prefill. |
| **Native Hyper Key & Auto-Quit** | Turn Caps Lock into a native Hyper modifier (`✦`) with configurable quick-tap (`Escape`, `Caps Lock`, or `Nothing`), and automatically close idle background apps gently with per-app timeouts and exclusions. |
| **Window Management** | Snap, resize, cycle, and move windows across displays with configurable outer screen edge gaps, macOS Stage Manager awareness, and saved multi-app layouts. |
| **Notes, Tasks & Calendar** | Floating Markdown notes (with Daily Note, pinned Root Search rows, and hide-while-screen-sharing), local tasks, and a spacious Day / 5-Day / Week Calendar supporting Apple Calendar (EventKit), Google Calendar, Microsoft Outlook, and iCloud CalDAV. |
| **Calculator, Capture & Tools** | Scientific calculator, unit/currency/timezone converters, 0 ms QuickCapture annotation & OCR, PDF Studio, Focus Dim screen dimmer, Media Controller, System Monitor, and developer utilities. |
| **Extensions & Script Commands 2.0** | Install verified TypeScript or sandboxed WebAssembly (`flash-box`, API 1.0) plugins from the built-in Store — including 22 first-party plugins (GitHub, Linear, Jira, Cloudflare, Vercel, Supabase, MDN/DevDocs, npm & crates.io, Slack, Music, Tailscale, Figma, YouTube, Hacker News, Iconify, plus 7 core plugins) — or run local Script Commands with positional arguments, `@flash.packageName` grouping, and live auto-refreshing inline output rows. |
| **30-Second Full Migrator** | Import snippets, quicklinks, aliases, hotkeys, and saved window layouts from JSON, ZIP/gzip, CSV, or optional encrypted archives with dry-run preview, per-item conflict resolution (`Skip`, `Overwrite`, `Keep Both`), and an automatic pre-migration safety backup. |
| **Theme Studio & `.flashtheme`** | Author, live-preview across every open window, and export/import portable `.flashtheme` palettes with a built-in WCAG 2.1 AA contrast checker and glass/blur tuning. |
| **Opt-In Root Search Widgets** | Configured from the dedicated **Widgets** Settings tab and disabled by default (`0 px` overhead when off). Optionally display live cards for Next Event, Now Playing, Pinned Notes, AI Sessions, and plugin slots above Root Search with `⌥⌘1–9` (macOS) / `Ctrl+Alt+1–9` (Windows) activation. |
| **Cloud Sync E2EE & Import/Export** | Standard local **Import & Export** of settings, snippets, quicklinks, and shortcuts, plus opt-in **Cloud Sync E2EE** with a 256-bit Keychain Master Key and Crockford Base32 Recovery Key (`FLSH-...`). |

## Why it feels fast and private

- **Native on each platform:** Dedicated Swift/AppKit (`macOS 26+`, Liquid Glass) and C#/WinUI 3 (`Windows 11`, NativeAOT) shells over one shared Rust core and frozen C ABI bridge (`flash-ffi`).
- **Local-first by default:** Your files, clipboard history, snippets, notes, dictation history, and AI memories stay on your machine. No account is required, local builds stay offline by default, and optional cloud sync only runs if you sign in.
- **Curated themes, custom `.flashtheme` palettes & live accents:** Ships 5 built-in themes (`Flash Dark`, `Flash Classic`, `Midnight`, `Sunset`, `Flash Light`), 9 accent colors, and **Theme Studio** for custom `.flashtheme` palettes with live multi-window recoloring and WCAG 2.1 AA contrast validation, backed by generated design tokens (`design/tokens/`).

## Build from source

Prerequisites:

- `rustup` (installs the toolchain pinned in `rust-toolchain.toml`), [just](https://github.com/casey/just), `cargo-nextest`, and `cargo-deny`
- Node.js 24.12 or newer; run `just sdk-setup` once after cloning
- **macOS:** Xcode (macOS 26 SDK)
- **Windows:** .NET 10 SDK, Visual Studio Build Tools (C++ workload), and Developer Mode (run `just` from Git Bash)

**macOS**

The app signs with an Apple Development certificate by default. Without one, sign it ad hoc:

```sh
FLASH_SIGN_IDENTITY=- just mac-app
open apps/mac/Flash/.build/app/Flash.app
```

An ad-hoc signature changes on every build, so macOS asks for privacy permissions again after a rebuild.

**Windows**

Heavy jobs take a `mkdir` lock so only one runs at a time; point `FLASH_BENCH_LOCK` at a path that does not exist yet:

```sh
export FLASH_BENCH_LOCK="$TEMP/flash-bench.lock"
mkdir "$FLASH_BENCH_LOCK" && { just win-app; rmdir "$FLASH_BENCH_LOCK"; }
```

During development, run `just fast` for fast incremental checks and `just check` for the full verification suite. `just hooks` installs the pre-push hook that verifies `just check`.

## Architecture & Docs

- [ARCHITECTURE.md](ARCHITECTURE.md) — shared Rust core crates, C ABI bridge, native macOS/Windows shells, and sandboxed plugin runtime.
- [DEVELOPMENT.md](DEVELOPMENT.md) — build commands, verification gates, performance budgets, and engineering invariants.
- [CONTRIBUTING.md](CONTRIBUTING.md) — pull request workflow, commit style, and testing expectations.
- [CHANGELOG.md](CHANGELOG.md) — release history.
- [Developer Docs](https://developers.flashlauncher.app) — building TypeScript and WebAssembly extensions and Script Commands with the Flash SDK.
- [SECURITY.md](SECURITY.md) — private vulnerability reporting policy.

## License

Flash is released under the [MIT License](LICENSE). Third-party notices are in [NOTICE](NOTICE).
