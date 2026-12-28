<p align="center">
  <img src="design/icon/svg/flash-kor.svg" alt="Flash icon" width="88" height="88" />
</p>

<h1 align="center">Flash</h1>

<p align="center">
  A fast, local-first launcher for macOS and Windows. Search apps and files, pin live Bento widgets, manage encrypted clipboard history, dictate offline in real time, expand snippets, and automate your workflow from one shortcut.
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
  <img src="design/screenshots/launcher-hero.png" alt="Flash launcher in Space Black Matte" width="820" />
</p>

<p align="center">
  <img src="design/screenshots/settings-general.png" alt="Flash Settings with Themes and Accents" width="405" />
  &nbsp;
  <img src="design/screenshots/calendar-week.png" alt="Flash Calendar week view" width="405" />
</p>

## Download

- **macOS (Apple Silicon, macOS 26+):** Ships as one unified Developer ID-signed and Apple-notarized `Flash.app` DMG from [GitHub Releases](https://github.com/emresimseeek/flash-launcher/releases/latest), alongside dated SemVer **Nightly** pre-releases (`v*-nightly.YYYYMMDD.<run>`) on the [Releases page](https://github.com/emresimseeek/flash-launcher/releases). Switch channels anytime in **Settings → General → Update track (`Stable` / `Nightly`)** without losing macOS permissions or settings.
- **Windows 11:** Native WinUI 3 + NativeAOT app featuring the Spatial Glass Dock, Dynamic Island / Top Bar, Fluent 2 Settings, and Space Black Matte / Warm Cream / live System & Accent themes — The package carries its Microsoft Store identity since `v0.4.0`; GitHub Releases contain no Windows build, so build it from source using the steps below.
- **Arch Linux (x86_64):** Native GTK4 app built for Wayland and tested on Hyprland. Install it from the signed [pacman repository](#arch-linux-repository), or download the `flash-launcher-*-x86_64.pkg.tar.zst` package from [the v0.5.0 release](https://github.com/emresimseeek/flash-launcher/releases/tag/v0.5.0) and run `sudo pacman -U <file>`. Other distributions and desktops are not supported.

Verify any release download against `SHA256SUMS.txt` (macOS) or `SHA256SUMS-linux.txt` (Arch Linux):

```sh
shasum -a 256 -c SHA256SUMS.txt
sha256sum -c SHA256SUMS-linux.txt
```

### Arch Linux repository

Trust the package key once:

```sh
curl -fsSLO https://raw.githubusercontent.com/emresimseeek/flash-launcher/main/packaging/arch/flash-launcher.asc
sudo pacman-key --add flash-launcher.asc
sudo pacman-key --lsign-key 5D6E78AF18188B4685756B0CF5435B0A7BFC859D
```

Add the repository to `/etc/pacman.conf`:

```ini
[flash]
SigLevel = Required
Server = https://github.com/emresimseeek/flash-launcher/releases/download/arch
```

Then install Flash; later updates arrive with every system update:

```sh
sudo pacman -Syu flash-launcher
```

## What Flash does

| Area | Highlights |
| --- | --- |
| **Apps, Files & Navigation** | Sub-millisecond fuzzy search across apps, files, folders, recent/large files, Quick Look previews, Switch Windows, and Search Menu Items. |
| **Opt-In Root Search Bento Widgets** | Disabled by default (`0 px` overhead and `0` background CPU when off) and configured from the **Widgets** Settings tab with a Visual Widget Gallery and Live Launcher Canvas Preview. Choose a responsive 12-column **Compact Strip** or **Bento Grid** with `S`/`M`/`W` sizing, `Hold ⌥⌘` (macOS) / `Alt` (Windows) shortcut overlays, **9 built-in live widgets** (Now Playing, Up Next + 1-click Join, opt-in Weather, zero-idle System Monitor, Focus Timer, World Clock, Quick Notes & checkable Tasks, Recent Clipboard), and wired Plugin slots. |
| **Offline Live-Streaming Dictation** | Cursor-anywhere live real-time grapheme-streaming typing into the active cursor alongside `Dictate to Note`, with a non-activating Liquid Glass waveform pill, Apple Speech (on-device with automatic fallback), Apple Offline Only, and local `whisper.cpp` GGML models, Toggle/Hold/Double-Tap triggers, automatic audio ducking, technical vocabulary canonicalization, app-aware styling, and local history. |
| **Encrypted Clipboard History** | Search copied text, links, and images with opt-in **ChaCha20-Poly1305** at-rest encryption (OS Keychain key), configurable auto-retention (`1 Day` to `Unlimited`), per-app auto-tags with `#tag` filtering, automatic `#json` detection with `Copy Formatted JSON`, and automatic password exclusion. |
| **Snippets & Quicklinks** | Expand text shortcuts system-wide with dynamic placeholders, or jump into custom web searches with opt-in privacy-first favicons and selected-text argument prefill. |
| **Native Hyper Key & Auto-Quit** | Turn Caps Lock into a native Hyper modifier (`✦`) with configurable quick-tap (`Escape`, `Caps Lock`, or `Nothing`), and automatically close idle background apps gently with per-app timeouts and exclusions. |
| **Window Management** | Snap, resize, cycle, and move windows across displays with configurable outer screen edge gaps, macOS Stage Manager awareness, and saved multi-app layouts. |
| **Notes, Tasks & Calendar** | Floating Markdown notes (with Daily Note, pinned Root Search rows, and hide-while-screen-sharing), local tasks, and a spacious Day / 5-Day / Week Calendar supporting Apple Calendar (EventKit), Google Calendar, and iCloud CalDAV. |
| **Calculator, Quick Capture & Tools** | Scientific calculator with shorthand multipliers and leading currency symbols (`4k usd to try`, `1.5m`, `$4k`, `€50`, `₺10k`), unit/currency/timezone converters, fast multi-monitor Quick Capture with annotation, blur/redact, pin-to-screen, and OCR, PDF Studio, Focus Dim screen dimmer, Media Controller, System Monitor, and developer utilities. |
| **Store, Extensions & Script Commands 2.0** | Browse the in-launcher Store with authentic brand and app icons to install verified TypeScript or sandboxed WebAssembly (`flash-box`, API 1.0) plugins — including 22 first-party plugins (GitHub, Linear, Jira, Cloudflare, Vercel, Supabase, MDN/DevDocs, npm & crates.io, Slack, Music, Tailscale, Figma, YouTube, Hacker News, Iconify, plus 7 core plugins) — or run local Script Commands with positional arguments, `@flash.packageName` grouping, and live auto-refreshing inline output rows. |
| **30-Second Full Migrator** | Import snippets, quicklinks, aliases, hotkeys, and saved window layouts from JSON, ZIP/gzip, CSV, or optional encrypted archives with dry-run preview, per-item conflict resolution (`Skip`, `Overwrite`, `Keep Both`), and an automatic pre-migration safety backup. |
| **Themes & Theme Studio (`.flashtheme`)** | **Space Black Matte** and **Warm Cream** defaults, curated palettes, and live OS System Dark/Light & Windows Accent sync, plus **Theme Studio** to author, live-preview across every open window, and export/import portable `.flashtheme` palettes with a built-in WCAG 2.1 AA contrast checker and glass/blur tuning. |
| **Cloud Sync E2EE & Import/Export** | Standard local **Import & Export** of settings, snippets, quicklinks, and shortcuts, plus opt-in **Cloud Sync E2EE** with a 256-bit Keychain Master Key and Crockford Base32 Recovery Key (`FLSH-...`). |

## Why it feels fast and private

- **Native on each platform:** Dedicated Swift/AppKit (`macOS 26+`, Liquid Glass) and C#/WinUI 3 (`Windows 11`, NativeAOT, Spatial Glass Dock, Dynamic Island / Top Bar, Fluent 2 Settings) shells over one shared Rust core and frozen C ABI bridge (`flash-ffi`).
- **Local-first by default:** Your files, clipboard history, snippets, notes, and dictation history stay on your machine. No account is required, local builds stay offline by default, and optional cloud sync only runs if you sign in.
- **Space Black Matte, Warm Cream & live OS themes:** Ships **Space Black Matte** and **Warm Cream** defaults alongside curated palettes (`Midnight`, `Nord`, `Warm Paper`, `High Contrast`, `Sunset`, `Flash Classic`), live OS System Dark/Light & Windows Accent sync, and **Theme Studio** for custom `.flashtheme` palettes with live multi-window recoloring and WCAG 2.1 AA contrast validation, backed by generated design tokens (`design/tokens/`).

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

## Linux (Hyprland on Arch Linux)

`apps/linux` is a GTK4 + `gtk4-layer-shell` shell over `flash-core` built for Hyprland on Arch Linux.

### What works

- Layer-shell launcher panel with root search, apps, files, clipboard history (Wayland data-control), snippets, quicklinks, calculator, emoji grid, and fallbacks.
- Hyprland window management, saved layouts, Switch Windows, and paste chords (`Ctrl+V`, or `Ctrl+Shift+V` in terminals).
- Floating Notes, Tasks, Calendar, Timers, System Monitor, MPRIS Media Controller, BlueZ Bluetooth, NetworkManager Wi-Fi, and `pactl` audio switching.
- Quick Capture (`grim`), screen OCR (`tesseract`), ScreenCast recording (`gst-launch-1.0` + `ffmpeg`), and desktop tools.
- Extensions, Store, Script Commands, pushed plugin pages, What's New release notes, browser Native Messaging host, migrator, password manager CLIs (`op`/`bw`), and the `pacman` Packages scope (optional `paru`/`yay`).
- Local dictation and voice notes with `whisper.cpp`; the model is downloaded in Settings. A dictation hotkey can toggle or work while it is held.
- Plugins run in `flash-box`, which confines itself with Landlock and seccomp.

### Install & build

Build the binary and helpers directly:

```sh
just linux-app
```

Build the Arch package into the target folder from the local checkout:

```sh
just linux-package
sudo pacman -U core/target/arch/flash-launcher-*.pkg.tar.zst
```

The package installs `/usr/bin/flash-linux`, `/usr/lib/flash/flash-box`, `/usr/lib/flash/flash`, the `app.flashlauncher.flash` desktop entry, hicolor icons, `/usr/share/flash/WhatsNew.md`, license files, and a disabled-by-default user unit at `/usr/lib/systemd/user/flash.service`.

To start Flash with your graphical session, either enable **Launch at Login** in **Settings → General** (writes `$XDG_CONFIG_HOME/autostart/app.flashlauncher.flash.desktop`) or run `systemctl --user enable --now flash.service`. The unit skips itself when the XDG autostart file exists so two copies do not start.

### Binding the launcher key

Flash registers hotkeys at run time over the Hyprland control socket (`eval hl.bind(...)` on Hyprland 0.57+ Lua configs, `keyword bind` on classic configs). It inspects `j/binds` first so it never overrides a user bind, and it **never writes `~/.config/hypr/`**.

Outside Hyprland, Flash tries `org.freedesktop.portal.GlobalShortcuts` over D-Bus. If your desktop has no portal shortcut support, bind `flash-linux toggle` in your desktop settings.

### Optional programs

| Package | Used for |
| --- | --- |
| `hyprland` | Runtime hotkeys, window management, paste chords, and DPMS |
| `hyprlock` (or `swaylock` / `waylock` / `gtklock`) | Screen lock command |
| `grim` | Wayland screenshots and Quick Capture |
| `tesseract`, `tesseract-data-eng`, `tesseract-data-tur` | Screen and image OCR |
| `gstreamer`, `gst-plugin-pipewire`, `gst-plugins-bad-libs`, `ffmpeg` | ScreenCast recording, camera mirror, image and video tools |
| `xdg-desktop-portal-hyprland` | ScreenCast portal for screen recording |
| `libpulse` (`pactl`) | Audio device switching and volume control |
| `pipewire-audio` (`pw-cat`) | Ambient Noise generator |
| `bluez` | Bluetooth device list, connect, and battery HUD |
| `networkmanager` | Wi-Fi scanning and switching |
| `upower` | Battery health and charging stats |
| `brightnessctl` / `ddcutil` | Hardware brightness for built-in and external displays |
| `speech-dispatcher` / `espeak-ng` | Read Aloud speech synthesis |
| `gnome-keyring` or `keepassxc` | Secret Service (`org.freedesktop.secrets`) keyring |
| `gsettings-desktop-schemas` | Dark/light color-scheme toggle via `gsettings` |
| `gtk3` (`gtk-launch`) | Launching `.desktop` targets with arguments |
| `iproute2` (`ip`) | IP Addresses scope |
| `util-linux` (`setsid`) | Detaching launched apps from Flash |
| `bitwarden-cli` (`bw`) | Bitwarden password manager integration |
| `1password-cli` (AUR, `op`) | 1Password password manager integration |
| `paru` / `yay` (AUR) | Optional AUR helpers in the Packages scope |
| `nodejs` (24.12+) | TypeScript plugins |

### Known differences to macOS

- No Apple Speech, Apple Shortcuts, macOS Dictionary, EventKit, Stage Manager, or menu-bar item search.
- Clipboard watching uses Wayland `ext-data-control-v1` (or `zwlr-data-control-unstable-v1`), not `NSPasteboard`.
- Pasting uses Hyprland `send_shortcut` chords instead of `CGEventPost`.
- Secrets use `org.freedesktop.secrets` over D-Bus instead of Keychain.
- `settings_panes` is disabled on Linux.
- Dictated text appears when the recording ends, not while you speak, and Escape does not cancel while another window has the focus; the pill has a button for that.
- Synced lyrics are off until you switch them on, because they send title and artist to `lrclib.net`.

## Architecture & Docs

- [ARCHITECTURE.md](ARCHITECTURE.md) — shared Rust core crates, C ABI bridge, native macOS/Windows shells, and sandboxed plugin runtime.
- [DEVELOPMENT.md](DEVELOPMENT.md) — build commands, verification gates, performance budgets, and engineering invariants.
- [CONTRIBUTING.md](CONTRIBUTING.md) — pull request workflow, commit style, and testing expectations.
- [CHANGELOG.md](CHANGELOG.md) — release history.
- [Developer Docs](https://developers.flashlauncher.app) — building TypeScript and WebAssembly extensions and Script Commands with the Flash SDK.
- [SECURITY.md](SECURITY.md) — private vulnerability reporting policy.

## License

Flash is released under the [MIT License](LICENSE). Third-party notices are in [NOTICE](NOTICE).
