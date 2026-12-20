# Changelog

## 0.3.7 — 2026-12-20

### Highlights

- **Smart Hybrid Pause Trigger Reliability:** Drives the ~0.55 s pause timer in Smart Hybrid mode from Apple Speech word updates instead of raw microphone RMS, so ambient room noise on MacBook microphones no longer cancels pause flushes before Whisper Base writes to the focused input.
- **Warm `whisper-server` Startup & Pre-Warm:** Extends cold-start Metal shader compilation budget for `whisper-server` to 25 s (preventing premature termination during first-run shader compile) and pre-warms `whisper-server` quietly on app launch when Smart Hybrid or Local whisper.cpp is enabled with an installed model.

## 0.3.6 — 2026-12-20

### Highlights

- **Fast, Lightweight Local Dictation (Base, 142 MB):** Defaults to the multilingual `Base` model (`ggml-base.bin`, 142 MB, SHA-1 verified) and removes the heavy 547 MB `Large v3 Turbo` download; legacy `whisper_model = "turbo"` configs fall back cleanly to `base`. Background auto-download now targets `Base (142 MB)`.
- **Warm Loopback `whisper-server` + Greedy Metal Decoding:** Bundles a static Metal-embedded `whisper-server` alongside `whisper-cli` (bound strictly to `127.0.0.1` on an ephemeral port, warm in RAM, idle shutdown after 5 minutes, clean `whisper-cli` fallback), applies `-bs 1 -bo 1 -fa` and safe dynamic `-ac` for clips under 25 s, and passes explicit configured languages to avoid the `-l auto` second encoder pass.
- **Clean Live Dictation Workflow:** Smart Hybrid uses ~0.55 s pause-triggered warm Whisper Base refinement (Whisper → Tier 1 → clean phrase at cursor) and keeps raw Apple Speech partials out of the text field while still showing pill feedback; Apple Speech live typing applies Tier 1 before typing; F12 stop no longer detaches live typing and Enter sends immediately while resetting the utterance cleanly. Expands TR/EN phonetic fixes (`PostgreSQL`, `Layer 1`/`2`, `cache katmanı`, `backend sistem`).

## 0.3.5 — 2026-12-20

### Highlights

- **Zero-Touch 3-Tier Smart Dictation (Core, macOS & Windows):** Works out of the box with zero manual setup while keeping spoken text, context hints, and AI prompts strictly out of logs.
- **Tier 1 — Developer Vocabulary, Bilingual Phonetics & N-Best Recovery:** Expands built-in vocabulary to 220+ software, infrastructure, networking, and AI terms (`Nginx`, `cache`, `Layer 1`–`7`, `Tailscale`, `Cloudflare`, `worktree`, etc.), adds Unicode/Turkish-aware case folding, context-gated TR/EN phonetic corrections with Turkish suffix preservation (`"lazer bir tarafında enciniks keşi"` → `"Layer 1 tarafında Nginx cache'i"`, zero false positives on everyday words), Apple Speech N-best alternative recovery, transient RAM-only app context hints, custom `heard → replacement` rules, and inline **Fix & Learn** in macOS Dictation History.
- **Tier 2 — Optional AI Cleanup (`Auto (On-Device)` / `On-Device Only` / `Flash AI` / `Off`):** Uses macOS 26 on-device `FoundationModels` when ready for the active locale, falls back to already-running local AI (Ollama, LM Studio, MLX) or configured Flash AI quick providers, enforces a 2.5s budget with strict output validation, and falls back seamlessly to Tier 1.
- **Tier 3 — Bundled Static Metal `whisper-cli` & Smart Hybrid Mode:** Bundles a pinned, hardened-runtime static `whisper.cpp v1.9.6` helper with embedded Metal shaders (`Flash.app/Contents/Helpers/whisper-cli`, zero Homebrew dependencies), adds `Large v3 Turbo` (`ggml-large-v3-turbo-q5_0.bin`, 547 MB, SHA-1 verified) with progress/cancel and optional background download, and introduces **Smart Hybrid** mode streaming live OS speech preview refined locally by Whisper Turbo with bilingual core prompts.

## 0.3.4 — 2026-12-19

### Highlights

- **Safe Stable / Nightly Database Compatibility:** Opening a newer `flash.db` written by Nightly no longer soft-locks Stable when the schema change is additive (`schema_meta.min_compatible_version <= known()` or known additive Sparks Nightly tables), while unknown future schemas remain refused and untouched.
- **Automatic Backups & Atomic Downgrades:** Saves atomic `VACUUM INTO` snapshots in `db/backups/` before forward migrations and before confirmed downgrades (retaining the 2 newest copies), with verified backup fallback and transactional rollback.
- **macOS & Windows Recovery Mode:** Auto-updater starts even when the core fails to open `flash.db`, Settings opens in Recovery Mode with **Switch to Nightly** and **Reveal Logs**, and the macOS menu bar offers **Switch to Nightly to Recover…** when `flash.db` is too new.

## 0.3.3 — 2026-12-16

### Highlights

- **Flagship AI Overhaul (Core, macOS & Windows):** 4-tab `Settings → AI` redesign with live provider testing, live cloud/local model discovery & caching, Custom OpenAI-compatible provider, separate Chat vs Quick-AI model routing, Inline Quick AI (`? ` / `Tab`) inside the launcher, system-wide Selection AI Palette, incremental streaming AI Chat with Markdown tables/lists/task lists, image paste & file drop, `/` presets, `@window` & timed `@calendar` context, `🔧 Tools (N)` MCP server selector, persisted collapsible tool pills, and Edit/Regenerate/Export actions.
- **Bento Widgets & Visual Settings Studio (Core, macOS & Windows):** 12-column responsive Bento layout engine with 9 built-in widgets (Now Playing, Next Event, Weather with hourly forecast, System Monitor with live sparkline, Focus Timer, World Clock, Pinned Notes, Quick Clipboard, AI Sessions), diff-updating zero-idle strip with `⌥⌘1..9` / `Alt+1..9` shortcut overlays, and visual `Settings → Widgets` Studio with Live Canvas preview & gallery.
- **Unified `Flash.app` Identity & In-App Update Track Switcher:** Switch between **Stable** and **Nightly** directly inside **Settings → General → Update track** without losing macOS permissions, paired with dated SemVer nightly pre-releases (`v*-nightly.YYYYMMDD.<run>`) and unified GitHub Release notes.
- **macOS Polish & Reliability:** Live streaming dictation typing toggle, Space Black Matte DMG installer, CoreServices Applications search (`Keychain Access`, etc.), mid-copy prohibited icon cache-poisoning fix, inline shortcut `×` clear button, smooth Now Playing menu-bar panel, and calendar auto-enable UX.
- **Windows Desktop Shell, Fluent 2 Settings & Pixel Symmetry:** Spatial Glass GPU Dock (`flash-shell`) with spring physics, live DWM window previews, multi-monitor support & Space Black Matte Dynamic Island / Top Bar; macOS-parity dedicated `Appearance` & `Desktop Shell` Settings sidebar pages; lifted dark-mode card depth; app-wide pixel symmetry audit; colorful 12-family icon badges; faster multi-monitor Quick Capture; and native Calendar Settings (Google + iCloud).
- **Calculator, Store Icons & Cleanup:** Calculator shorthand multipliers (`4k usd to try`, `1.5m eur to usd`, `$4k`, `€50`, `₺10k`), crisp official brand/app icons across Store plugins & fixed Store HUD overlap, and streamlined surface by retiring Scroll Capture, Browser Extension bridge, and Outlook Calendar.

## 0.3.2 (2026-12-13)

### Highlights

- **Redesigned Flash AI Chat & Live Syntax Highlighting:** Updated AI Chat on macOS and Windows with a calm obsidian layout, seamless 1px-divided sidebar, compact hug-content user bubbles, jewel-toned starter prompt cards, a `+` context-attachment menu in the prompt composer, and a single-pass O(n) syntax highlighter for fenced code blocks.
- **Dictation Auto-Paste & Store Keyboard Navigation:** Preserves the active non-Flash foreground window when pasting dictated text, falls back to copying to the clipboard with a clear notice if auto-paste permissions are unavailable (plus an Accessibility status row in macOS Settings > Dictation), and wires `Up`/`Down`/`PageUp`/`PageDown`/`Enter`/`Esc` selection and detail synchronization inside the in-launcher Store screen.
- **End-to-End Security Hardening:** Rejects unencrypted remote items and revision rollbacks while E2EE sync is active; authenticates external MCP gateways via keyed BLAKE3 challenge-response before sending bearer tokens; rejects unlisted MCP tool names and shows full local approval arguments; disables HTTP redirects and enforces `https://` for non-loopback MCP upstreams; makes clipboard at-rest encryption fail closed with row+column AAD (`flash:enc:v2:`); caps `.flashbackup` PBKDF2 iterations; validates macOS updates with `Security.framework` (`SecStaticCode`) and re-verifies before swap; and guards Windows `flash://search` links against accidental single-Enter execution.
- **Official Brand Icons & Windows NativeAOT Parity:** Shipped crisp official brand icons across all 15 first-party WASM extensions and brought the Windows WinUI 3 + NativeAOT MSIX build up to full 1:1 parity.

## 0.3.1 (2026-12-13)

### Highlights

- **Local AI Agent CLIs (`claude_cli`, `codex_cli`, `agy_cli`):** Stream Quick AI and AI Chat directly from locally installed **Claude Code (`claude`)**, **Codex (`codex`)**, and **Antigravity (`agy`)** CLI binaries with argv-only execution (zero shell interpolation), stdin prompt passing, NDJSON streaming, immediate cancellation/timeout cleanup, on-demand `--version` detection, and zero API key prompts.
- **Direct Open Browser Tabs in Root Search:** Open non-incognito browser tabs pushed from the Flash Browser Extension now appear directly inside Root Search (`Scope::Root`, capped at top 5 matches alongside Apps & Files) with `domain · Browser` subtitles and instant `Enter` tab focusing via the loopback bridge (strictly RAM-only, privacy-filtered, and cleared on disconnect).
- **Dictation Locale & Engine Improvements:** Added `apple_on_device` alongside `apple_speech` (allowing Apple Speech online fallback when an on-device locale pack is not installed) and `whisper_local`, plus persisted `[dictation_locale].language` (`"auto"` or BCP-47 tags such as `"en-US"`, `"tr-TR"`) without shifting any existing settings descriptor index.
- **Liquid Glass Craft Polish & Focused Simplification:** Updated shared design tokens for Liquid Glass AI Chat, Root Search Widgets, MCP Hub master-detail views, and the Dictation waveform pill; streamlined the launcher and browser extension by removing legacy Focus, Encrypted Snapshot, and BYO-Folder Sync surfaces while preserving Bridge v1 ABI exports, Theme Studio, Root Search Widgets, and Cloud Sync E2EE intact.

## 0.3.0 (2026-12-13)

### Highlights

- **30-Second Full Migrator (`Migrate from Another Launcher`):** Dry-run preview and atomic import for snippets, quicklinks, aliases, global hotkeys, and saved window layouts from external launcher JSON archives, ZIP/gzip containers, optional encrypted envelopes, CSV tables, and Flash exports with per-category toggles, `Skip` / `Overwrite` / `Keep Both` conflict resolution, strict 16 MiB input bounds, and automatic pre-migration safety backups.
- **15 New Flagship First-Party WASM Plugins (22 Total):** Expanded the sandboxed API 1.0 first-party plugin catalog with **GitHub**, **Linear**, **Jira**, **Cloudflare**, **Vercel**, **Supabase**, **MDN & DevDocs**, **npm & Crates**, **Slack**, **Music Controls & Spotify**, **Tailscale**, **Figma**, **YouTube**, **Hacker News**, and **Iconify** — all running inside `flash-box` with strict network allowlists and OS Keychain / Credential Manager secret storage.
- **Developer Portal Expansion:** Added comprehensive API 1.0 guides covering **AI & MCP Integration**, **Root Search Widgets & Themes**, **Browser Extension & Native Messaging**, and the **WASM Security & Store Checklist**, plus updated plugin examples across all 22 first-party plugins.

## 0.2.0 (2026-12-13)

### Highlights

- **Theme Studio & `.flashtheme` v1 Sharing (`[theme_studio]`):** Create, live-preview, import, and export custom `.flashtheme` JSON palettes with deterministic 31-role semantic derivation, smoked-glass opacity/tint controls, built-in WCAG 2.1 AA contrast validation, and instant multi-window recoloring across macOS and Windows.
- **Opt-In Root Search Widgets (`[widgets]`):** Optional compact live widget strip (off by default with zero overhead when disabled) surfacing Next Event with countdown & 1-click Join, Now Playing, active Flash Focus countdown, Pinned Notes, recent Flash AI sessions, and plugin slots with quick `⌥⌘1–9` / `Ctrl+Alt+1–9` actions.
- **Scheduled Encrypted Local Backups (`[backup]`):** Password-protected `.flashbackup` v1 archives encrypted with PBKDF2-HMAC-SHA256 (600,000 iterations) + ChaCha20-Poly1305 AEAD, supporting daily/weekly/monthly schedules, `keep_last_n` rotation, battery deferral (`skip_on_battery`), OS Keychain passphrase storage, in-memory decrypt preview, and atomic restore with pre-restore safety copies.
- **BYO-Folder Sync (`[byo_sync]`):** Zero-cloud sync over any user-selected folder (iCloud Drive, Dropbox, Syncthing, Nextcloud, or Git) using atomic per-item JSON envelopes, deterministic Last-Write-Wins merging, lossless conflict copy preservation, and debounced file watching.
- **Client-Side E2EE Cloud Sync (`[sync_e2ee]`):** Opt-in client-side end-to-end encryption for Flash Cloud Sync using a 256-bit Keychain-resident Master Key, per-item HKDF-SHA256 + ChaCha20-Poly1305 encryption before upload, and checksummed Crockford Base32 Recovery Keys (`FLSH-...`) with zero server changes required.

## 0.1.9 (2026-12-13)

### Highlights

- **Cross-Browser WebExtension & Signed Loopback Native Bridge (`extensions/browser`, `[browser]`):** Ships a zero-telemetry, zero-bundler MV3 WebExtension for Chrome, Arc, Brave, Edge, Chromium, Firefox, Zen, and Safari paired with `flash browser-host` (4-byte LE Native Messaging stdio host) and a pure-Rust loopback TCP NDJSON bridge authenticated via 256-bit constant-time tokens (`0600` ephemeral `bridge.json`, zero idle listener when unused).
- **One-Click Native Host Installer & Browser Extension Settings:** Detects installed desktop browsers on macOS and Windows, registers `app.flashlauncher.browser` manifests and safe OS launchers with zero admin privileges, and surfaces live connection status, privacy toggles, and sensitive-domain exclusions.
- **`{browser-tab}` Placeholders & `@browser` Flash AI Context:** Adds `{browser-tab}`, `{browser-tab:url}`, `{browser-tab:title}`, and `{browser-tab:markdown}` to Snippets and Quicklinks alongside `@browser` in Flash AI (on-demand sanitized DOM-to-Markdown capped at 16 KB, automatically stripping password/credit-card fields, hidden inputs, incognito windows by default, and sensitive auth/banking domains).
- **Quicklinks `Prefer Existing Tab`:** Adds a per-quicklink `Prefer Existing Tab` toggle (stored in SQLite with additive Bridge v1 flags) that asks the connected browser extension to focus an already open matching tab (`exact`, `origin_path`, or `host`) before opening a new one, with seamless fallback.
- **Flash Focus Website Blocking:** Compiles active Flash Focus session URL lists (`Block` and `Allow` modes, capped at 256 domains) and pushes atomic `declarativeNetRequest` dynamic rules to every connected browser, redirecting blocked sites to a local Focus curtain and clearing all rules immediately on pause, snooze, or completion.

## 0.1.8 (2026-12-13)

### Highlights

- **Flash MCP Hub (`core/flash-mcp`, `[mcp]`):** Pure-Rust, zero-telemetry MCP Hub speaking canonical `~/.config/mcpgw/config.toml` (comment-preserving via `toml_edit`) and `~/.local/share/mcpgw/` state (`gateway.token`, `managed.json`, `backups/`, `pins/`, `traffic/YYYY-MM-DD.jsonl`) with hybrid Embedded / Attached coexistence so Flash never conflicts with an existing `mcpgw` daemon on `:8137`.
- **Loopback Streamable HTTP Gateway & Security Hardening:** Pure-Rust `std::net::TcpListener` gateway with constant-time Bearer token verification, non-loopback `Origin` `403` DNS-rebinding guard, argv-only stdio & HTTP upstreams, stacked server + client glob-lite ACLs, per-server rate limiting (`calls_per_minute`), BLAKE3 tool-definition pinning & drift warnings, and redacted daily JSONL traffic capture (`<= 2048B`).
- **One-Click Client Sync, Live Watch & Doctor:** Detects and syncs `claude-code`, `cursor`, `vscode`, `codex`, `windsurf`, `claude-desktop`, `gemini`, `zed`, and `antigravity` with dry-run previews, `0600` backups, foreign-entry preservation, and clean eject, plus an on-demand 500ms Live Watch tailer and MCP Doctor diagnostics.
- **Built-In Flash Local MCP Server (`flash`):** Exposes Flash Notes, Tasks, Calendar, non-concealed Clipboard History, Snippets, File Search (metadata/paths only), and Window Layouts with explicit read/write gating (`mcp.local_server_enabled`, `mcp.local_server_write_enabled`).
- **Flash AI `@mcp` Approval-Gated Tool Calling:** Supports `@mcp` and `@mcp:<server>` across all 4 streaming wire protocols (OpenAI/OpenRouter/LM Studio/MLX, Ollama, Anthropic, Gemini) with mandatory per-call user approval cards (`Allow Once` / `Deny`), redacted previews, ACL enforcement, and 8KB output caps.

## 0.1.7 (2026-12-13)

### Highlights

- **Flash AI Core (`core/flash-ai`, `[ai]`):** Pure-Rust streaming AI engine with zero proxy, zero telemetry, and zero subscription walls. Supports local loopback engines (**Ollama**, **LM Studio**, **Apple MLX** with one-click local model discovery) alongside BYOK cloud providers (**OpenAI**, **Anthropic**, **Google Gemini**, **OpenRouter**), storing API keys exclusively in macOS Keychain / Windows Credential Manager.
- **Quick AI & Opt-In `Tab` Trigger:** Ask questions directly from Flash with live streaming Markdown, code-block one-click copy, `↩` paste, `⌘C` copy, `⌘↩` promote to AI Chat, prompt history, and an opt-in Root Search `Tab` trigger (`ai.quick_ai_tab`).
- **Floating Markdown AI Chat, Profile & Local Memory:** Native floating chat window on macOS and Windows with search, pin/archive, model switcher, per-code-block copy, local AI Profile, opt-in on-device Memories, and `Dictate to AI` voice input.
- **Built-In & Custom AI Commands + `@context` / `@screen`:** Ships 8 built-in commands (*Improve Writing*, *Fix Spelling & Grammar*, *Explain Simply*, *Professional Tone*, *Friendly Tone*, *Find Bugs*, *Summarize*, *Translate*), in-place `AI Quick Fix`, unlimited custom `{selection}`/`{clipboard}`/`{argument}` commands with JSON import/export, and `@clipboard`, `@selection`, `@notes`, `@calendar`, `@files`, and multimodal `@screen` screenshot context.
- **Launcher Home Update Row & Standardized Releases:** Ready updates now surface cleanly as a native `Update Available` row at the top of empty Root Search (replacing the old footer pill) with `Install & Restart ↵`, and automated GitHub Releases now pull directly from `CHANGELOG.md`.

## 0.1.6 (2026-12-12)

### Highlights

- **Flash Focus (`[focus]`):** Native Block and Allow (Whitelist) focus session engine in Rust core with reusable Focus Categories (JSON import/export), configurable Snooze (`1m`, `3m`, `5m`, `10m`, or strict `No Snooze`), gentle app closing with automatic Restore Terminated Apps on session completion, live Root Search status row, Menu Bar / System Tray countdown, optional auto-pairing with Focus Dimmer, Ambient Noise, and Pomodoro, and macOS Focus Filter `AppIntent` support.
- **Offline System-Wide Dictation (`[dictation]`):** Cursor-anywhere `Dictate` and `Dictate to Note` commands with a non-activating floating Liquid Glass / WinUI waveform pill that never steals focus, macOS on-device Apple Speech + downloadable local `whisper.cpp` GGML models (`tiny`/`base`/`small`), configurable `Toggle` / `Hold` / `Double-Tap` trigger rules, automatic system audio ducking/muting with exact restore, 50+ built-in + custom technical vocabulary canonicalizer, app-aware auto-styling (`Formal`, `Casual`, `Code`, `Raw`), and local on-device Dictation History.

## 0.1.5 (2026-12-12)

### Highlights

- **Clipboard At-Rest Encryption (`[clipboard_history]`):** Opt-in ChaCha20-Poly1305 authenticated encryption for clipboard text, images, and rich-content side files using a 256-bit key stored exclusively in OS Keychain / Windows Credential Manager, with atomic in-place migration, FTS wipe and rebuild, `VACUUM` + WAL truncation, and ephemeral decrypted preview buffers wiped on exit.
- **Clipboard Auto-Retention, Per-App Auto-Tags & JSON Formatting:** Free configurable history retention (`1 Day`, `1 Week`, `1 Month`, `3 Months`, `6 Months`, `1 Year`, `Unlimited`) preserving pinned clips, per-app auto-tagging rules with `#tag` filtering in the clipboard scope (`⌘P` / filter menu), automatic `#json` detection, and a one-click `Copy Formatted JSON` action.
- **Script Commands 2.0:** Support for up to 3 positional inline arguments (`argument1`–`argument3` with optional, password, and percent-encoded options), `inline` live auto-refreshing script output rows (`@flash.refreshTime` from `10s` to `7d`) rendered across macOS and Windows, `@flash.packageName` grouping, and automatic import of standard community script metadata headers.
- **Windows Parity Catch-Up:** Wired packaged `helpers\flash-box.exe` into `CoreStart` for WASM plugin sandboxing, registered the `flash://` URI protocol in `Package.appxmanifest` with cold-start and single-instance routing, enabled 7 core feature flags (`PluginOAuth`, `SnippetExpansionModes`, `QrDecode`, `TextInImages`, `BrowserTabs`, `ImageTools`, `2FA & OTP`), and brought all 5 curated themes (`Flash Dark`, `Flash Classic`, `Midnight`, `Sunset`, `Flash Light`) and 9 accent colors with live recoloring to Windows Settings.

## 0.1.4 (2026-12-12)

### Highlights

- **Native Hyper Key (`[hyperkey]`):** Hold Caps Lock as a dedicated Hyper modifier (`⌃⌥⇧⌘` on macOS, `Ctrl+Alt+Shift+Win` on Windows, shown as `✦` in keycaps) with configurable quick-tap behavior (`Escape`, `Caps Lock`, or `Nothing`), optional Shift toggle, live diagnostics card, and automatic cleanup on quit.
- **Auto-Quit for Idle Background Apps (`[auto_quit]`):** Opt-in background idle monitor using sleep-safe monotonic clocks, system/foreground/exclusion guards, per-app idle timeouts, gentle close requests (`terminate` / `WM_CLOSE`), and the `Manage Auto-Quits` command.
- **Window Management Upgrades:** Added outer `Screen Edge Gap` (0–64 pt), macOS `Respect Stage Manager` strip protection, and the `Save Current Window Layout` command across macOS and Windows.
- **Flash Notes & Tasks Polish:** Added `Create Daily Note` (`YYYY-MM-DD`), `Hide While Screen Sharing` (`sharingType = .none` / `SetWindowDisplayAffinity`), `Move Checked Tasks Down`, and pinned notes surfaced directly in Root Search (`notes.show_pinned_in_root`).
- **Quicklinks, Scientific Calculator & Ergonomics:** Added opt-in privacy-first Quicklink favicons (off by default, public DNS only, SHA-256 disk names), non-clipboard selected-text argument prefill, scientific calculator functions/constants/factorial (`sqrt`, trig, `log`, `pi`, `tau`, `e`, `n!`), configurable Escape behavior (`Back` or `Close`), and per-app paste modes including direct Unicode typing.
- **Desktop & Plugin Quality-of-Life:** Modified local plugins now show an actionable `Review Changes` row in Root Search and plugin scopes; macOS Settings, Calendar, and Notes appear in the Dock and `⌘Tab` while open; Accessibility grants refresh live without restarting Flash; manual update checks report status cleanly without redundant buttons.

## 0.1.3 (2026-12-11)

### Highlights

- **macOS 26 Liquid Glass Launcher & Bespoke Icons:** Rebuilt the launcher surface with native `NSGlassEffectView` smoked-obsidian glass, 26pt continuous corners, proportional 44pt rows with 26pt layered command icons, translucent borderless search mark, inline command subtitles, transparent bottom-row fade, and a floating 36pt action capsule.
- **5 Built-In Themes & Live Picker:** Added `Flash Dark` (new default), `Flash Classic`, `Midnight`, `Sunset`, and `Flash Light` in Settings > General > Appearance with instant live recoloring across every open window.
- **Redesigned Settings Window & Bug Fixes:** Replaced the top tab bar with a unified floating dark glass sidebar, back/forward navigation capsule, borderless cards, restored all General and Advanced controls, and fixed Import & Export preview/restore and Account Cloud Sync confirmation dialogs.
- **Spacious Calendar Window & Click-Shift Fix:** Upgraded Calendar to a 1280x780 grid with collapsible sidebar (`[`), `Day` / `5 Days` / `Week` modes, hover-to-create half-hour slots, non-overlapping event cards, full-width stable toolbar above the inspector, and floating bottom status toast.
- **Native macOS Menu Bar Menu:** Replaced the cramped popover with a native macOS `.menu` bar dropdown featuring grouped `Tools` submenus, quick scopes, `Star on GitHub`, `Settings`, `Reveal Logs`, and `Quit`.
- **0 ms QuickCapture Crosshair & GitHub Star Links:** QuickCapture crosshair now opens synchronously at 0 ms while ScreenCaptureKit runs in parallel; added `Star on GitHub` links in What's New, Menu Bar, and Settings > Advanced plus a highlighted post-update What's New row.

## 0.1.2 (2026-12-11)

### Highlights

- **Apple Calendar (macOS EventKit) & Calendar OAuth:** Connect your Mac's Apple Calendar (including Google, iCloud, and Exchange accounts already signed in on macOS) in one click from Settings > Calendar, plus build-time OAuth client ID support for Google Calendar, Outlook, and Notion.
- **Calendar Window Redesign:** Removed the harsh outer focus ring and system borders, aligned the sidebar under the transparent titlebar, and unified hairlines with Flash's Space Black Matte aesthetic.
- **Store Marketplace Theme & Icons:** Replaced heavy opaque boxes and the spotlight banner with sleek translucent native glass surfaces matching the launcher panel, with distinct icons for all official plugins.
- **Homebrew Live Output:** Running `Update All`, `Upgrade`, or `Install` now keeps the launcher open in Homebrew and streams live `brew` stdout/stderr lines in real time instead of disappearing silently.
- **What's New Window Fix:** Clamped content width inside the 520pt window, centered on open, increased backdrop contrast, and formatted long GitHub PR/compare URLs into compact clickable links.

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
