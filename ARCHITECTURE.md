# Architecture

flash is three native apps (Swift on macOS, C# on Windows, Rust/GTK4 on Linux) over one Rust core. The macOS and Windows apps do everything that talks to the operating system through a small C bridge (`apps/mac/FlashCore`, `apps/windows/Flash.Core` with tests in `apps/windows/Flash.Bridge.Tests`); the Linux app (`apps/linux`) links `flash-core` and `flash-pages` directly in its own Cargo workspace.

The UI values of both platforms (colours, sizes, radii, type) live in `design/tokens`; `just
tokens` generates `design/generated/` (`FlashTokens.swift`, `FlashTokens.cs`, `FlashTokens.xaml`)
and `design/TOKENS.md` from them, and `just check` fails when a generated file is stale or a text
colour falls under its contrast minimum (`design/README.md`).

## Crates

| crate | job |
|---|---|
| `flash-core` | the core handle, the plugin contract with scopes and two-phase plugins, the built-in plugins (apps, commands, quicklinks, calculator, clipboard history, snippets, files, and the fallback rows that end a root list), the search thread, the indexer thread, the ranking service, the shortcuts service (aliases, hotkeys) and its dangling count, the empty window (pins, hides, suggestions), the row action lists and the command list, the writer thread, settings and the config watcher, error kinds, the result and list block formats, the `migrator` engine (dry-run preview and atomic import across snippets, quicklinks, aliases, hotkeys, and window layouts); installed local plugins and script folders (`plugins/external`: the `[plugins]` section including `entries` and `scripts`, install and remove, the folder hash and its cache, the plugin loader, script commands 2.0 with positional arguments and inline refresh, the root entry rows and the plugin scope) |
| `flash-plugin-protocol` | the plugin wire protocol v1 and harness protocol v1: serde types of every message, harness messages, and plugin.json, the limits, NDJSON line framing, decoding a plugin's line by its in-flight id, and the checks that turn rows and actions into checked types (one bad element drops only itself); no I/O, no threads; `schemars` derives only under its `schema` feature, which only xtask turns on |
| `flash-plugin-check` | static validator shared by `flash-core`, `flash-plugin-host` and `flash-cli`: manifest and script-command header rules, JSON line/column diagnostics, portable folder walk (skip rules, symlinks, size and count caps), and TypeScript/SDK checks; no flash-core dependency |
| `flash-plugin-host` | the plugin process host: the per-plugin threads, the lazy supervisor (every deadline, the crash policy, idle stops, one-shot script runs in `plugins/data/scripts_<slug>`), `run_once` for bounded subprocess execution, `SystemClock`, prep threads (manifest re-read, the folder check flash-core injects, Node discovery, the embedded runner, the spawn), the tree kill and the SIGPIPE guard (its `os` module, the only place with `unsafe`); behind the `ProcessHost` trait flash-core sees; no flash-core and no blake3 dependency |
| `flash-plugin-capabilities` | per-plugin capability server: policy checks, durable storage, LRU cache, sandboxed files, write-rate budget, image magic sniffing, and injected HTTPS fetch; kept free of `ring` so cross-OS builds cover Windows paths on macOS; `#![forbid(unsafe_code)]` |
| `flash-plugin-scaffold` | shared plugin scaffolding, template table, slug validation, and embedded SDK file copy (`SDK_FILES`, `sdk/types/*`) shared by `flash-core` (Create Plugin) and `flash-cli` (`flash sdk`) so they never drift; `#![forbid(unsafe_code)]` |
| `flash-box` | sandboxed WebAssembly plugin helper binary (`flash-box`): compiles and runs Wasmtime `.cwasm` plugin artifacts with memory/fuel limiters, WASI restrictions, a watchdog, and Linux self-confinement (`no_new_privs`, `dumpable=0`, `RLIMIT_CORE=0`, bounded `RLIMIT_NOFILE`, Landlock up to ABI V10, and seccomp-bpf with `clone3 -> ENOSYS` fallback); `unsafe` is denied everywhere except `code`, which loads core-verified `.cwasm` artifacts |
| `flash-shell` | Windows shell helper binary (`helpers\flash-shell.exe`): the versioned stdio NDJSON protocol with Flash.exe, the taskbar recovery journal (the same `taskbar-hidden.json` Flash.exe reads), hide and verified restore of Explorer's taskbar with a hang probe before every `SHAppBarMessage`, the app bar strip, Explorer-restart reconcile and a `--watchdog` mode that gives the taskbar back when the helper dies or hangs; builds on every OS, `unsafe` only in its Windows-only `taskbar` and `watchdog` modules |
| `flash-http` | pure-Rust HTTPS client for plugins and first-party/cloud calls: declared-host membership, HTTPS-only URLs on port 443, globally-reachable IP checks in the resolver before dial, proxy resolution, owned redirect loop, transfer helpers, and strict size caps; `#![forbid(unsafe_code)]` |
| `flash-pages` | pure document compiler (Markdown and HTML), form compiler, and form validator; no I/O, threads, or clock (`flash-core` calls it on a prep thread so large or hostile inputs never touch search or UI); `#![forbid(unsafe_code)]` |
| `flash-cli` | the developer CLI binary `flash` (bundled at `Contents/Helpers/flash` in `Flash.app`): `flash check` (runs `flash-plugin-check` plus strict `tsc --noEmit` via `run_once`), `flash harness` (drives a real `flash-plugin-host` over NDJSON for `#flash/testing`), and `flash browser-host` (Native Messaging 4-byte LE stdio bridge to `flash-core`'s loopback browser bridge); no flash-core and no test-hooks dependency |
| `flash-ffi` | the C bridge: `extern "C"` functions over `flash-core`, no search or storage logic; it also holds the process-wide log (its own `tracing` subscriber and the `flash-log` writer thread) |
| `flash-search` | matching and ranking math: fold, keys with word starts, tiers (with the Alias and Pinned tiers on top), the whole-word rule and the typo edit distance for names, the matcher trait (frizbee by default; nucleo-matcher behind the `nucleo` feature, never in release builds), the bounded Sink, highlights, frecency math and per-plugin boosts, the recency-ordered passes for plugins that order by their own last use (`search_substrings_by_recency`, `search_keys_by_recency`, `Sink::contains`), and the snippet keyword matcher (a window of the last typed chars up to the longest keyword, a reverse trie of every keyword, the keyword rules and the conflict check, the echo of an expansion); every loop runs over a `KeySource`, and `search_source` runs the name loop over one range of one (for workers), with per-plugin row caps and sink forks; no disk, no threads |
| `flash-store` | SQLite only: opening `flash.db` in the `db/` folder it is handed, numbered migrations, the ranking tables, the quicklink table, the clip table with its recency index and its contentless FTS5 index, and the snippet table; no threads, no clock, no config |
| `flash-index` | the file-name index: 12-byte records of name offset and parent id, one name arena and a path table, all in one memory-mapped file; the overlay of changes since it, the journal of those changes, and the portable folder walk (our own: `std::fs::read_dir` on a few threads that share one stack of folders, our own skip rules) |
| `flash-testkit` | dev-only: `Scratch`, the scratch folders every test creates under `core/target/test-tmp`, removed when the guard drops; `just release-deps-check` keeps it out of the shipped tree |
| `flash-types` | the wire types shared with the flash cloud, serde only by default (plus optional `openapi` for the cloud's API document and `signed-index` for the signed store index envelope/verifier): `API_VERSION` (`1.1`; only additions inside 1.x), the error codes (`ErrorCode`, append-only snake_case wire names) and the error body (`ErrorBody`, an RFC 9457 problem details object sent as `application/problem+json`, `type` `about:blank` with the status's reason phrase as `title` or an own type URI for codes with a meaning of their own, plus a `code` and an optional `field` member; unknown codes and members decode), the account and sign-in bodies (`account`, `auth`), OAuth device sign-in (`oauth`), store types, and sync types; its own version and tag stream (`types-vX.Y.Z`); `flash-core` links it with `features = ["signed-index"]`, and the cloud pins it by tag |
| `xtask` | developer tool: generates `flash.h` and the C# bindings (`gen`), checks export names (`names`), checks and updates the frozen bridge copy (`freeze`), runs the budget gate (`budgets`), writes and checks the plugin protocol's JSON Schemas and TypeScript types (`protocol`), maps changed paths to crates for `just fast` (`affected`), fails on code and test text that points at documents outside the repo (`docrefs`), generates and checks the design tokens (`tokens`), scans the Mac app for literal UI values (`ui-values`) and keeps test, comparison and logging crates out of the shipped tree (`release-deps`) |

Release builds use fat LTO, so crate borders cost nothing at run time.

## The bridge

- **Handle.** `flash_core_new` returns an opaque `FlashCore *`; every call takes it first;
  `flash_core_free` releases it. There is no hidden global core, so tests can run cores side by side.
- **Errors.** Every fallible function returns a `FlashStatus` (0 = Ok, then one number per error
  kind). On failure it also writes a `FlashError *` (kind, message, details) to the optional last
  argument `out_err`; the app frees it with `flash_error_free`. The Swift and C# wrappers copy it,
  free it and throw. Panics are caught at the boundary and come back as `Internal`.
- **Strings.** UTF-8 pointer + length in both directions, never NUL-terminated. Bad UTF-8 is `InvalidArgument`.
- **Config.** `FlashConfig` starts with `struct_size` (the Win32 `cbSize` idea): fields are only
  appended, a newer app's larger struct is accepted, and the app always passes its data folder.
  `decimal_separator` (`.` or `,`, from the OS locale) is the calculator's; a 40-byte config from
  an older app still works and means `.`.
- **Events.** One callback + context pointer, given at `flash_core_new`. It fires only from core
  threads, never inline on the caller's thread and never while a core lock is held. It may call back
  into the core, but must not free the core that calls it. Result blocks are owned by the app;
  settings and error payloads are borrowed for the callback only, and the wrappers copy them there.
  No callback runs after `flash_core_free` returns; work a callback tries to start while free waits
  for it is refused with `Cancelled`. The Swift wrapper hops to the main thread once; the C# wrapper
  posts through an optional `SynchronizationContext` and otherwise delivers on the core thread.
  Result blocks are freed by the wrappers when the app's handler throws, and a C# block nobody
  disposes is freed by its finalizer.
- **Threads.** Every function is safe to call from any thread on the same handle, except
  `flash_core_free`, which must not race other calls on that handle. In C#, every native call holds
  a lease on the handle, so a collected or disposed `Core` can never be freed under a running call.
- **Search.** `flash_search(core, &request, &query_no)` takes a size-prefixed `FlashSearchRequest`
  (text, scope, limit, offset), assigns the next query number and returns at once; results come only
  through the callback, from the `flash-search` thread. A newer query makes an older one stop early.
  Text over 1024 bytes is cut at the last whole character and searched (no error); only those
  1024 bytes are read.
- **Activate.** `flash_activate(core, query_no, block_no, row, pick)` resolves against the exact
  block the user saw: a query whose scope has a slow phase delivers two blocks with one query
  number, and each block carries its own `block_no`, so a click on the fast block still opens what
  it showed after the slow block arrived. It returns a `FlashAction` (kind + text); the app frees
  the text with `flash_string_free`. A click on an older list, or with block number 0, is
  `NotFound`. A calculator row's Enter returns `COPY_TEXT` and its Alternate
  `PASTE_CALC_RESULT` (9), both with the copy form (no digit grouping); a file or folder row's
  Enter returns `OPEN_FILE` and its Alternate `REVEAL_FILE` (10). `PASTE_TEXT` is a snippet's only.
- **Apps.** `flash_apps_sync` (the whole list) and `flash_apps_changed` (adds and removals) take
  `FlashAppRecord` arrays with a `record_size` stride, so record fields can be appended.
  Invalid input changes nothing. A repeated stable id keeps its first record (the app sends the
  preferred copy first).
- **Stale results.** When data under the shown list changes, the callback gets
  `FLASH_EVENT_KIND_RESULTS_STALE` with a NULL payload and the app runs its search again.
- **Background events.** `FLASH_EVENT_KIND_SETTINGS_CHANGED` carries a borrowed `const FlashStr *`
  naming the section; `FLASH_EVENT_KIND_ERROR` carries a borrowed `const FlashError *` (a damaged
  database moved aside, a broken config.toml, a write that failed) that the app must not free.
- **Quicklinks.** `flash_quicklink_add` (returns the new id), `flash_quicklink_update` and
  `flash_quicklink_remove` return once the change is on disk; `flash_quicklink_list` lists them.
  Removing a quicklink also removes its aliases and hotkey from config.toml.
- **Snippets.** `flash_snippet_add` (returns the new id), `flash_snippet_update` and
  `flash_snippet_remove` return once the change is on disk; `flash_snippet_list` lists them with a
- **Window management.** The built-in `windows` plugin (`FLASH_PLUGIN_WINDOWS`) owns the eighteen
  built-in placements, user-defined custom commands (`window_command` table), saved multi-app
  layouts (`window_layout` and `window_layout_entry` tables), the `[windows]` settings (`gap`,
  `repeat`), and a bounded 64-window in-memory placement history for Restore and repeat cycling.
  The core decides target screens and frames behind `flash_window_place` (zero allocation once
  warm, in top-left-origin screen coordinates); each native app only reads displays and window
  frames, sets frames, and reports read-back errors. Built-in and custom command rows are gated by
  `FLASH_CONFIG_FLAG_WINDOWS` (`FLASH_ACTION_KIND_WINDOW`), and saved layout rows by
  `FLASH_CONFIG_FLAG_WINDOW_LAYOUTS` (`FLASH_ACTION_KIND_WINDOW_LAYOUT`).
- **Navigation (`open_windows`, `menu_items`).** The built-in `open_windows` (`FLASH_PLUGIN_OPEN_WINDOWS`,
  `FLASH_SCOPE_OPEN_WINDOWS`, `FLASH_CONFIG_FLAG_OPEN_WINDOWS`) and `menu_items`
  (`FLASH_PLUGIN_MENU_ITEMS`, `FLASH_SCOPE_MENU_ITEMS`, `FLASH_CONFIG_FLAG_MENU_ITEMS`) plugins follow
  the feed seam: each native app reads another app's open windows or frontmost menu bar off the main
  thread and feeds snapshots via `flash_open_windows_set` / `flash_menu_items_set`, while the core
  validates, matches, formats paths/subtitles/accessories, and decides row actions. Both plugins are
  RAM-only and never learn; leaving the scope or hiding the panel sends an empty feed and drops the
  session's token table so no other app's titles or menu items stay in memory between uses.
- **Lookups (`translate`, `define`, macOS).** Two instances of `LookupPlugin` (`FLASH_PLUGIN_TRANSLATE`,
  `FLASH_PLUGIN_DEFINE`, `FLASH_SCOPE_TRANSLATE`, `FLASH_SCOPE_DEFINE`, gated by
  `FLASH_CONFIG_FLAG_LOOKUPS` and `[translate] enabled`) read a shared RAM-only `LookupAnswers`
  holder fed via `flash_lookup_answer` and cleared via `flash_lookup_clear`. The Mac app runs
  on-device `TranslationSession` (with `.lowLatency` on macOS 26.4+), `NLLanguageRecognizer`, and
  CoreServices Dictionary Services off the main thread, one in-flight lookup per kind with
  newest-text-wins coalescing, renders `FLASH_RECORD_KIND_LOOKUP` answers in a read-only
  `LookupPane`, and releases all OS objects on leave or hide.
  disabled flag. A keyword that starts, equals or sits inside another snippet's keyword (or the
  reverse) is refused; one that only ends another is allowed, and the longer wins. Removing a
  snippet also removes its aliases and hotkey from config.toml.
- **Keys.** `flash_key_typed(core, kind, ch, &decision)` takes one key of the stream the key
  monitor sees (a Unicode scalar, Backspace, Enter, or Other for anything that ends a word) and
  writes the decision in the same call: NONE, or EXPAND with `erase` (chars to delete), the text and
  a mode (TYPE or PASTE). The text is borrowed until the next `flash_key_typed` on that core or its
  free; `cursor_back` is reserved and always 0. Invalid input changes nothing. The app calls it
  from one thread, for every key, in order, and the core ignores the app's own synthetic keys when
  they come back after an expansion.
- **Aliases.** `flash_alias_add` and `flash_alias_remove` edit `[commands]` in config.toml;
  `flash_alias_list` lists them as written.
- **Hotkeys.** `flash_hotkey_set` and `flash_hotkey_remove` edit `[commands]`; `flash_hotkey_list`
  lists the canonical combos the app registers with the OS; `flash_hotkey_fired(combo)` returns the
  item's `FlashAction` at once. The launcher hotkey is the app's own: it reads it with
  `flash_setting_get("commands.launcher_hotkey")`, and firing it is `NotFound`.
- **Dangling shortcuts.** `flash_shortcuts_dangling` counts the alias names and hotkey entries in
  config.toml whose item does not exist now (no keys returned or logged); the settings screen reads
  it once when it opens. `FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED` (6) pushes the same pair as a
  borrowed 16-byte `FlashShortcutsDangling`: silent until the first successful `flash_apps_sync` of
  a core, which always sends one (zeros included), then only when the pair changes. App syncs and
  changes, applied `[commands]` changes (after their `SETTINGS_CHANGED`), quicklink and snippet
  adds and removals, and file batches or scans (only while a shortcut names a `files:` item)
  recount, never the key or search path. The pending pair waits outside the capped notice queue,
  fires after the queued notices, and is dropped when it equals the last pair sent.
- **Clipboard.** `flash_clipboard_changed` hands the core one copy as a size-prefixed
  `FlashClipItem` (kind, text, HTML, RTF, PNG, paths, source app); the bytes are lent for the call
  only. The app calls it off its UI thread: the core hashes and folds the item before returning,
  and never waits for the disk. `flash_clip_get(id)` returns one clip as a CLIP list block (text,
  times, formats, absolute paths of its image and rich-format files). `flash_clip_delete(id)`,
  `flash_clip_set_pinned(id, pinned)` (up to 50 pinned clips; pins outlive eviction and lead
  clipboard browse and search via `Tier::Pinned`), and `flash_clip_clear(mode, before_ms)` (modes
  `ALL`, `LAST_USED_BEFORE`, `UNPINNED`, `UNPINNED_LAST_USED_BEFORE`) return once the change is on
  disk. `flash_test_set_clip_mirror_cap` caps the RAM mirror for tests. `FLASH_SCOPE_CLIPBOARD`
  searches clipboard history only and honours `FlashSearchRequest.clip_kinds` (`TEXT`, `IMAGE`,
  `FILES`); a picked clip returns `PASTE_CLIP` with the clip's 64-char hex id (`COPY_CLIP` for the
  Alternate pick, `PASTE_CLIP_PLAIN` for `FLASH_PICK_PLAIN_TEXT` on text clips), and the app reads
  the clip with `flash_clip_get` to paste.
- **Files.** `flash_index_scan` starts a walk of the `[files]` roots and returns at once; the app
  decides when (the core never scans on its own: at EMPTY, at STALE, or after the user changes
  `[files]`). `[files] exclude` lists up to 256 excluded paths; excluded entries leave search
  immediately via an indexer overlay op, are skipped on walk and live changes, and join the index
  settings fingerprint. `flash_files_changed` takes one size-prefixed `FlashFileBatch`: 20-byte
  `FlashFileChange` records (kind Created, Removed, Renamed, RescanDir or RescanAll, `is_dir`, path
  and old path as refs into one text area) and the OS cursor after the batch; it returns at once,
  skips and counts paths that are not UTF-8, and refuses a malformed batch whole. `flash_index_status`
  returns state, counts, cursor and flags (STALE, DISCARDED, TRUNCATED). `FLASH_SCOPE_FILES` searches
  files and folders only; a picked file returns `OPEN_FILE` with its absolute path.
- **Index progress.** `FLASH_EVENT_KIND_INDEX_PROGRESS` carries a borrowed `const FlashIndexStatus *`
  (counts only, never a path): after the index is opened, every 250 ms during a scan, at its end
  and when STALE changes. The wrappers copy it in the callback.
- **Lists.** The list functions return one list block (below), freed with `flash_list_free`;
  result blocks keep `flash_results_free`, and the two are never crossed.
- **Settings.** `flash_setting_get` returns a key's effective value as an owned TOML fragment;
  `flash_setting_set` writes a fragment into config.toml; `flash_setting_describe` walks the
  descriptors (key, kind, default, doc) the settings forms are built from.
- **Storage.** `flash_core_flush` waits until every queued file batch and scan is done and every queued write is on disk (so a long scan can make it time out; the barrier tests use
  instead of sleeping). `flash_ranking_clear` deletes every learned pick and frecency row and
  returns once that is on disk, like the quicklink writes. A database written by a newer flash makes `flash_core_new` fail with
  `DatabaseTooNew` (error kind 11) and stays untouched.
- **Events.** Kinds 1-6: `RESULTS` (owned block), `RESULTS_STALE` (no payload),
  `SETTINGS_CHANGED` (section), `ERROR` (error object), `INDEX_PROGRESS` (status),
  `SHORTCUTS_DANGLING_CHANGED` (counts). Every payload but the block is borrowed for the call.
- **Test hooks.** `flash_test_*` functions (forced error, forced panic, a fixed result block, a
  fired event, a fixed clock, the clipboard mirror cap) ship in every build, are unstable, and are not part of any compatibility promise.

- **The empty window (from 0.10).** `flash_home` builds the window for an empty query: Flash's own
  rows (What's New when the app sets `FLASH_HOME_FLAG_WHATS_NEW` in the size-prefixed
  `FlashHomeRequest`, Flash Settings when there is no pin and no suggestion), then the pins, then
  the suggestions, then (with the request's `fill_rows`, read from a 16-byte request) Flash's own
  commands until the block holds that many rows, as one result block plus a `FlashHomeSections`
  (20 bytes, `struct_size` first; a 16-byte caller gets the first 16) with the count of each part,
  Commands included. It is built synchronously on the caller's thread from what is in
  RAM. Suggestions come from apps and commands by frecency (`suggestion_limit` 1-12, 0 for
  `[ui] suggestion_count`); quicklinks are only pinned, and restart, shut down, log out, Empty
  Trash, eject all, quit and What's New are never suggested, only pinned on purpose. It takes a
  query number like a search and supersedes any queued or
  running search; it never fires `RESULTS`. Block numbers come from one counter shared with
  searches, and a block is kept only while its query number is the latest, so an older search can
  never come back after a home. `flash_row_item_key` turns a row of a shown block into its item key
  (`apps:<id>`, `commands:<id>`, `quicklinks:<id>`) without recording a use; `flash_pin_set`,
  `flash_pin_remove`, `flash_pin_list` (list kind `PINS`, 8-byte records), `flash_suggestion_hide`
  and `flash_suggestion_unhide_all` edit `[home]`. Action kind 11 is `FLASH_COMMAND` (Flash's own
  commands: settings, whats_new, quit, reload_apps).
- **Row actions and the command list come from the core (from 0.11.1).** Both apps read what a
  row offers in the action list (⌘K, Ctrl+K) and what the footer says for Enter and the alternate
  pick from `flash_row_actions`, and which built-in commands exist, in order and under which title,
  from `flash_command_list`; neither app keeps a per-kind or per-command table. Each plugin writes
  its own entries (`Plugin::row_actions`), and the core adds what depends on the row's place: Pin or
  Unpin from the pin list at call time, Remove from Suggestions in the suggested section, Move Up
  and Down in the pinned section. A home block remembers its section sizes for this; search
  blocks store nothing new. Entries carry a kind, a pick, a platform-neutral shortcut (a key plus
  `PRIMARY`, `SHIFT`, `ALT`, and on macOS `CONTROL` bits, `PRIMARY` being Command on macOS and Ctrl on Windows), flags (`NAMES_FRONT_APP`, `DESTRUCTIVE`, `WHILE_RUNNING`), a
  title and footer words, and keep their own icons (SF Symbols, Segoe glyphs) by icon key. Both
  calls are synchronous, read RAM only and record nothing; `flash_row_actions` resolves exactly as
  `flash_row_item_key`. The entry kinds are Activate (with its pick), Pin, Unpin, Remove from
  Suggestions, Move Up, Move Down, Add Alias, Set Hotkey, Edit Quicklink, Copy Name, Delete Clip,
  Dismiss (the What's New row), Quick Look (13), Copy Path (14), the extended app actions (15-23:
  Quit, Force Quit, Hide, Restart, Copy App Path, Copy App Id, Show Package Contents, Run as
  Administrator, Uninstall), the extended file actions (24-29: Open With, Move to Trash, Open in
  Terminal, Duplicate, Share, Exclude from Index), and clip pins (30-31: Pin Clip, Unpin Clip); an
  app skips a kind, key or flag bit it does not know and resolves row-entry shortcuts from the row's
  own list rather than an app-side table. The command list's records carry the item key,
  the list title (What's New without the version), the icon key and the accessory.
- **From 0.12.1** a row-action list is written as 52-byte `FlashRowActionRecordV2`s: the 36-byte
  record, then `title_with_app` and `footer_with_app`. A `NAMES_FRONT_APP` entry keeps "Paste" in
  its title and footer for an app that knows no name, and carries "Paste to {app}" templates; the
  app puts the name in for the one `{app}`, once and verbatim. Flag 2 (`DESTRUCTIVE`) marks an
  entry that removes data for good (Delete on a clip, Empty Trash's Run), drawn in
  `color.status.danger`. An app record may be sent as a 104-byte `FlashAppRecordV2` with a
  `reveal_path` (read only at that stride): an app row lists "Show in Finder"/"Show in File Explorer"
  only when the app has one, and its alternate pick answers `REVEAL_FILE` with it, or `OPEN_APP`
  without one; a reveal is a use. `flash_row_action_shortcuts` writes every row-action shortcut of
  this OS that carries a modifier as a `SHORTCUTS` list (16-byte records: key, modifiers, the combo
  in the hotkey grammar, sorted by combo), which the hotkey recorders refuse as "Used by Flash".
- **Browser Extension & Direct Root Search Tabs.** `core/flash-core/src/browser_bridge/` runs an
  on-demand loopback TCP NDJSON server on `127.0.0.1:0` (zero idle listener unless `[browser].enabled`
  and at least one browser native host is installed), publishing an ephemeral `0600` `bridge.json`
  with a 256-bit token verified in constant time and deleted on `Core::shutdown()`. This
  repository no longer ships a WebExtension; the bridge stays for ABI stability. A client talks to
  `flash browser-host` over Native Messaging stdio, feeding a RAM-only active-tab and open-tab cache (`<= 16 KiB` sanitized Markdown, incognito
  and sensitive domains excluded) for direct Root Search tab switching (`core/flash-core/src/plugins/browsers/tabs.rs`,
  `focus_tab` RPC), `{browser-tab}` placeholders, and
  `Prefer Existing Tab` quicklinks. The C bridge exposes redacted state and
  commands via `flash_browser_state_json` and `flash_browser_command_json` and pushes updates via
  `FLASH_EVENT_KIND_BROWSER_BRIDGE_CHANGED` (30).
- **Studio (`themes`, `widgets`, `sync_e2ee`).** The C bridge exposes
  redacted state and commands via `flash_studio_state_json` and `flash_studio_command_json` and
  pushes updates via `FLASH_EVENT_KIND_STUDIO_CHANGED` (31).
- **30-Second Full Migrator (`migrator`).** Dry-run preview and atomic apply across snippets,
  quicklinks, aliases, hotkeys, and saved window layouts via `flash_migrator_command_json` (JSON,
  ZIP/gzip, CSV, optional encrypted envelopes, and Flash export archives with a 16 MiB input cap).
- `flash_files_set_blocked` (a `FlashPathList`, 40 bytes: refs into one text area) sets the folders
  the app cannot read without a system prompt: walks list such a folder but never open anything at
  or below it, changes there are skipped before the disk is touched, entries already indexed below it
  are removed by an indexer op ordered after the load, and the list joins the settings fingerprint
  (an empty list adds nothing). `flash_index_set_priority` (`FlashIndexPriority` NORMAL/LOW) sets the
  QoS class of the indexer and every walk thread (utility, or background with one walking thread),
  taken at the next folder. `flash_index_roots` lists every root `[files] roots` expands to with its
  `FlashIndexRootState` (a `FLASH_LIST_KIND_ROOTS` block of `FlashIndexRootRecord`s), and
  `FLASH_INDEX_FLAG_UNREACHABLE` is set while one cannot be reached. `FlashConfig.flags` turns on
  what an older app cannot perform: `FLASH_CONFIG_FLAG_FALLBACKS` ends every root block with the fallback rows
  (action `FLASH_ACTION_KIND_SEARCH_LIST`, or `OPEN_URL` for a quicklink),
  `FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES` adds the Google and DuckDuckGo quicklinks once per database,
  `FLASH_CONFIG_FLAG_APP_ACTIONS`, `FLASH_CONFIG_FLAG_FILE_ACTIONS`, and `FLASH_CONFIG_FLAG_CLIP_ACTIONS`
  enable the extended app, file, and clip row actions, and `FLASH_CONFIG_FLAG_MEDIA_COMMANDS`,
  `FLASH_CONFIG_FLAG_APP_COMMANDS`, `FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND`,
  `FLASH_CONFIG_FLAG_SETTINGS_PANES`, and `FLASH_CONFIG_FLAG_APPLE_SHORTCUTS` (macOS only) enable the ten additional
  system commands, System Settings panes / Windows Settings pages, and macOS Apple Shortcuts (wrappers expose these
  bits as `Core.Features` in Swift and `CoreFeatures` in C#). `flash_block_sections` gives a delivered block's parts
  (Results, Files, fallback rows, and `pinned` for clipboard blocks), and `flash_fallback_list` every eligible
  fallback entry. Short-lived programs (Apple Shortcuts, discovery probes, CLI checks) run through the unified
  `flash_plugin_host::run` runner with process-group/Job-Object containment, in-memory socket/pipe capture, and
  zero idle threads (one worker thread per active run in `ProgramRuns`). The library has 244 exports:
  225 under the bridge v1 freeze (`core/flash-ffi/abi/v1/exports.txt`) and 19 `flash_test_*` hooks.

### Result block

One allocation per answer, 8-byte aligned, read in place by Swift (`UnsafeRawPointer`) and C#
(`ReadOnlySpan<byte>`), freed with `flash_results_free`.

| part | layout |
|---|---|
| header (32 bytes, layout version 2) | `layout_version u32`, `item_count u32`, `query_no u64`, `text_offset u32`, `total_len u32`, `block_no u64` |
| records (52 bytes each) | `slot u32`, `plugin u16`, `kind u16`, `score f32`, then five `(offset u32, len u32)` text refs: title, subtitle, icon key, matches, accessory |
| text area | UTF-8 texts back to back; `matches` are `(u16 start, u16 len)` pairs in UTF-16 units, 2-byte aligned |

Text offsets are relative to `text_offset`; every reader checks `text_offset + offset + len <= total_len`.

### List block

The same read-in-place idea for the typed list functions: one 8-byte aligned allocation, an empty
list is a bare header and never NULL.

| part | layout |
|---|---|
| header (24 bytes) | `layout_version u32`, `item_count u32`, `record_size u32`, `list_kind u32`, `text_offset u32`, `total_len u32` |
| quicklink records (24 bytes) | `id i64`, then `(offset u32, len u32)` refs: name, URL template |
| alias records (16 bytes) | refs: alias as written, item key |
| hotkey records (16 bytes) | refs: canonical combo, item key |
| snippet records (40 bytes) | `id i64`, `flags u32` (bit 0 = disabled), `reserved u32`, then refs: name, keyword, text |
| clip records (72 bytes) | `copied_at_ms i64`, `last_used_at_ms i64`, `kind u32`, `formats u32` (bit 0 HTML, bit 1 RTF), then refs: id, text, source app, image path, HTML path, RTF path |
| pin records (8 bytes) | ref: item key |
| command records (32 bytes, kind 7) | refs: item key, list title, icon key, accessory |
| row action records (52 bytes from 0.12.1, kind 8; the first 36 as before) | `kind u32`, `pick u32`, `key u32` (1-4 named keys, 65-90 letters, 0 none), `modifiers u32`, `flags u32` (1 names the front app, 2 destructive), then refs: title, footer, title with `{app}`, footer with `{app}` |
| shortcut records (16 bytes, kind 9) | `key u32`, `modifiers u32` (never 0), then ref: the combo in this OS's hotkey grammar |
| text area | UTF-8 texts back to back |

Readers stride by `record_size`, so record fields can be appended, and check every text ref
against `total_len` like the result block.

## Threads that exist today

- the app's own threads calling into the core
- `flash-search`, one per core: parked between queries on a "latest query" slot (a newer query
  replaces one not yet started). It is the only thread that calls the app: it also fires the
  background notices (settings changed, background errors) before its next query, so the writer
  and the watcher never call the app.
- `flash-writer`, one per core: every write to flash.db goes through it
- `flash-index`, one per core: it opens the file index, applies change batches, writes the journal,
  compacts, and posts progress through the search thread; it never calls the app. During a full
  scan it runs the walk's worker threads (`clamp(cores - 2, 1, 4)`; utility QoS, or background with
  one walking thread at low priority, each with downloads of cloud files turned off), and a large file query runs up
  to three scoped search workers next to `flash-search`, merged in rank order.
- the config watcher, one pair per core: notify's FSEvents thread and its debouncer thread. It
  watches the data folder root only, and the database lives in `db/`, so commits never wake it.
- `flash-log`, the log writer (one per process, started by `flash_log_init`, ended by
  `flash_log_shutdown`): its own thread behind a bounded queue of 128 000 lines; when the queue is
  full a line is dropped and counted, and the writer logs the count before its next line
- short-lived event threads (`flash-test-event`), joined when the core is freed
- in the Mac app: `flash.keys` (the listen-only key tap's run loop, only while a snippet can
  expand, expansion is on and both grants are given), the serial `flash.inject` queue (typing an
  expansion) and the serial `flash.clip` queue (a copy's TIFF-to-PNG conversion and the core call);
  the two queues hold no thread while idle. Image-clip thumbnails decode on a `.utility` global
  queue. File search adds the serial `flash.files.events` queue (the FSEvents callback: mapping,
  stats and the core call), which holds no thread while idle.

The key path runs on the app's key-monitor thread. It reads an atomic, loads the snippets
snapshot and takes the snippets plugin's own key-state lock, which nothing else takes, so a key
never waits on search, storage or settings.

- installed local plugins (none while nothing runs): `flash-plugins-load`, a short-lived loader
  that reads every installed plugin.json at start and after a `[plugins]` change (never on the app's
  thread, so a plugin folder on a dead volume never blocks launch); per running plugin
  `flash-plugin-reader` (stdout: framing, the caps, decoding), `flash-plugin-writer` (the only
  thread that writes the plugin's stdin) and `flash-plugin-stderr`; one lazy
  `flash-plugin-supervisor` for every deadline (it sleeps until the earliest one and exits once
  nothing is pending, and never blocks); a short-lived `flash-plugin-prep` per spawn for the
  blocking spawn work. The search thread only updates a plugin's slot and may start the
  supervisor; it never spawns a process, waits for a plugin or touches a pipe.

An idle core has five sleeping threads: `flash-search`, `flash-writer`, `flash-index` and the
watcher pair; installed plugins add none until one runs.
Clipboard history and snippets add none: a capture runs on the app's calling thread, its FTS phase on
`flash-search`, and its writes on `flash-writer`.
Freeing a core stops the watcher, joins `flash-search`, stops `flash-index` (a running walk quits;
queued change batches still apply, so a rename's ranking writes reach the writer), closes the two
clipboard readers (so the writer's connection closes last and removes `flash.db-wal`), then lets
the writer commit what is queued. The indexer and the writer share one 2 s cap counted from the
start of free; work still queued after that is dropped and only its count is logged. Local
plugins stop inside the same cap: the loader's stop flag is set first, the plugins get `shutdown`
right after `flash-search` is joined (so they wind down while the indexer and the writer drain),
and after the writer the host waits for them until 100 ms before the cap, tree-kills what is left
and detaches any thread that is still not done; nothing waits past the cap.

## Ranking

The tiers, strongest first: Pinned > Alias > Exact > Prefix > WordStart > Substring > Fuzzy >
Typo. A calculation is Pinned. An exact alias puts its item in the Alias tier; a query that is the
start of an alias gives at least Prefix.

Inside a tier, results are ordered by the query pick, then frecency, then exactness, then the
match score. For names, exactness says whether the match is a whole word: a whole word met at a
word start counts as Prefix, so "word" puts Microsoft Word above WordPad. Word ends are spaces and
`- _ . /`, not camel case or digit steps, so "word" is not a whole word of WordPad. In the Typo
tier, exactness is the edit distance (optimal string alignment, a swap costs 1) to the best word
prefix of the name, so "chorme" puts Google Chrome first. The clipboard keeps tier, then last use.
Learned history can be cleared (`flash_ranking_clear`), and `[core] learning = false` records
nothing new while what was learned still ranks. A pick
is remembered for the final folded query the user typed ("s", not "sl"), so "Slack for s" wins
even when Safari is used more; picks never lift an item above a better tier. Both values are
time-invariant stamps (`t + ln(score)/λ`, 30-day half-life), so the ranking compares stamps and
reads no clock while typing. Rows older than 300 days are forgotten at start-up. A pick whose row
carried an argument (`gh rust`), a pick from the empty window and a hotkey launch teach frecency
only, so no query pick is stored per argument or for the empty query; the calculator teaches nothing. The record's
`score` is for display and debugging only.

The ranking mirror lives in RAM as one snapshot, partitioned by plugin; a pick builds the next
snapshot and hands two absolute stamps to the writer. The search thread keeps each plugin's
frecency boosts and rebuilds them only when that plugin's data or the ranking changed.

## Storage

One `db/flash.db` in the data folder, in WAL mode with `synchronous = NORMAL`. A single writer thread batches what
arrives within 100 ms (at most 64 writes) into one transaction, so picks reach RAM at once and the
disk within about 100 ms; `flash_core_flush` is the barrier. Migrations are numbered, append-only,
tagged with the plugin that owns their tables, and tracked in SQLite's `user_version`. Quicklinks are
user content: their writes are committed synchronously (the call returns after the commit, or
fails and changes nothing), and their ids are never reused (`AUTOINCREMENT`; a new id is also
above every `quicklinks:<id>` an alias, hotkey, pin or hidden entry in config.toml names, so a moved-aside database
cannot retarget them). Snippets are user content with the same rules (`snippets:<id>`). Clipboard rows are queued like picks (batched, flushed by
`flash_core_flush`); deleting and clearing clips are synchronous. A clip's text is stored once, in
`clip`; the FTS5 table is contentless and holds only the folded index. Images and rich formats are
files named by the clip's content hash, written before their row, removed after it, and swept at
start-up when no row backs them. A copy whose image cannot be written is not stored and leaves the
RAM mirror, so the next copy of it is stored in full. Two read-only connections per core serve the clipboard: one for
the search thread, one for app calls, so an app call never stalls typing. A damaged
file is moved aside to `db/flash.db.corrupt-YYYY-MM-DD` (with its `-wal`) and reported once, and
older damaged copies are then deleted, so only the newest is kept; a file from a newer flash is
refused.

## Settings

User choices live in `config.toml` in the data folder, one `[section]` per plugin that has
settings (calculator, clipboard, snippets, files), plus the core's own `[core]`, `[commands]`, `[ui]` and `[home]`.
The first run writes a commented file that shows every key with its default. Hand edits apply
live, 250 ms after a save; a broken file keeps the last good settings and reports the line. The
API reads and writes `section.key` with TOML value fragments (`true`, `500`, `["a", "b"]`), edits
the file in place so comments and order stay, and the descriptors (kind, default, doc) are what
the settings forms are built from. `core.developer_mode` switches the process-wide log level to
debug while it is on; with two cores in one process, the last change wins.

`[core]` holds `developer_mode` and `learning` (default `true`: opening items teaches ranking).
`[snippets]` holds `expand` (default `true`; while false, snippets stay searchable and no keyword
expands) and `paste_threshold` (default 100, 1-65537), the length from which a snippet is pasted
instead of typed. `[clipboard] ignored_apps` defaults to Passwords and Keychain Access
(`com.apple.Passwords`, `com.apple.keychainaccess`).
`[calculator] decimal_separator` is `"auto"` (the OS locale the app passes), `"."` or `","`. A
typed edit (`flash_setting_set`, an alias or a hotkey) removes its key's commented default line,
so the file never holds the same key twice. TOML is read and written with `toml_edit` only.

`[commands]` holds `launcher_hotkey` (default `alt+Space`), `hotkeys` (item key = combo) and
`aliases` (item key = [names]). Combos are fixed-order modifiers (`ctrl`, `alt`, `shift`, `cmd`)
plus one W3C physical key code (`shift+cmd+KeyK`); each item has at most one, no two items share
one, and none is the launcher's. Aliases have no spaces, are compared folded and name one item
each. A hand edit that breaks a rule is reported with its line and the last good settings stay.
The typed alias and hotkey functions edit the file in place, keeping comments and order; a
missing map is added as an inline table under `[commands]`.

`[ui]` (from 0.10) holds `appearance` (`system`, `light`, `dark`), `window_mode` (`expanded`,
`compact`), `suggestions` and `suggestion_count` (1-12, default 6). `[home]` holds `pins` (item
keys in order, at most 20) and `hidden` (suggestions the user removed, at most 500; at the cap,
keys of missing items are pruned first). Pins and hides accept only `apps`, `commands` and
`quicklinks` keys; a hand-written key of another plugin stays in the file and is skipped. Both are
core sections registered after every plugin, so the describe order is the core's sections, the
plugins, then `[ui]` and `[home]`, and older indexes never move. Removing a quicklink drops its pin
and hide, and a quicklink id still named in `[home]` is never reused.

`[theme_studio]` holds `active_theme` (empty uses the curated `[ui] theme`) and `live_preview`.
`[widgets]` holds `enabled` (default `false`; zero widget work or UI space when off), `compact`,
`show_shortcuts`, `order`, and `plugin_slots` (configured from the dedicated **Widgets** Settings
tab). `[sync_e2ee]` holds `enabled` (default `false`; 256-bit Master Key lives
only in OS Keychain / Credential Manager).

## Search pipeline

A root block is written in parts: Results (every row but the files plugin's below the alias tier), then Files,
each in rank order, then, on a core with the fallbacks flag and at offset 0, the fallback rows of the tail plugin
(`Plugin::tail`), which never enter the ranked sink and count toward no limit. A root file row needs a
contiguous or word-start match (the sink floor `Plugin::min_tier`); fuzzy file matches stay in the files scope.

The text scope (`Scope::Text`, enabled by `FLASH_CONFIG_FLAG_SELECTED_TEXT`) operates on a RAM-only `TextInputHolder`
shared between the core, the `text` plugin (`PluginId::TEXT`) and the `fallbacks` plugin. The `text` plugin builds its
action previews and counts once per input generation on the search worker, never learns, and never writes input bytes to
disk or logs. On macOS, `SelectionReader` (under `FlashKit/Selection/`) reads the front app's selection via Accessibility
first on a serial queue (`flash.selection`) with an optional copy fallback coordinated with `EventPaster` through
`PasteboardGuard`.

1. Keys are folded once when data arrives: Turkish ı/İ, NFD with marks dropped, lowercase, a small
   table (ß, æ, ø), single spaces. Each key keeps a word-start bitmap (separators, camel case,
   letter/digit steps).
2. Queries are folded the same way and split on spaces into atoms that must all match. There is no
   operator syntax.
3. The matcher runs over chunks of about 2048 keys. Every chunk boundary is a cancel checkpoint,
   and the only allocation is one buffer per chunk, never one per item.
4. Tiers: pinned > alias > exact > prefix > word start / acronym > substring > fuzzy > typo. Only atoms of 4+ chars
   may have one typo, and the typo pass is skipped once no typo hit could enter the list. For
   names, a whole word at a word start counts as prefix and sets exactness; a typo hit's
   exactness is 255 minus its edit distance, computed only for typo-tier candidates, on the stack.
   Clipboard keys are up to 4 KB of text, which frizbee would send to its slow, allocating greedy
   path past 1024 bytes, so clips match by plain substring (every word must occur); only when no
   clip matches does the fuzzy matcher run, over each key's first 256 bytes.
   Clipboard FTS queries quote every word, put `*` on the last, and run only when the last token
   of that word (unicode61 splits at symbols, so `e-m` ends in `m`) has two or more letters or
   digits; FTS hits rank as Substring and lift a clip the fuzzy fallback held to Substring.
5. A bounded Sink keeps the best `offset + limit` rows (limit at most 50, the default; `offset + limit`
   at most 500) in one total order: tier, query pick, frecency, exactness,
   matcher score, shorter title, key, plugin, slot (see Ranking).
6. Highlight ranges are computed for the visible rows only, in UTF-16 units of the original title.
7. File names keep their case in the index; matching ignores ASCII case through a lowercased
   copy per chunk, and only names the fold changes (non-ASCII, whitespace runs) carry a folded copy.
   A query with `/` narrows by folders: the part after the last `/` is the name, the parts before
   it must occur in that order in the folder names above it. Files join the root list from 3
   characters, as at most 5 rows of the second block; in the files scope they fill the list. Ties
   between files break by depth, then name length. Below 65 536 entries a file search runs on the
   search thread alone; above, workers claim chunks and their sinks merge in the one total order,
   so the rows never depend on the thread count.

## Plugins

Everything is a plugin: each feature is written against one plugin contract, and every plugin
today is built in.

- `Plugin` names itself (id, key prefix), names its home scope (`scope()`, the root list unless it
  says otherwise) and the scopes it answers in (`answers_in`, by default only its home scope), may
  sit out one query (`runs_for`: the files plugin below 3 characters in the root list, or with an
  empty index) and may cap its rows per scope (`row_cap`), gives its speed
  (`Fast`, `Slow`, or `FastThenSlow` for a RAM half then a disk half), hands out a pinned
  `PluginView` snapshot per query, turns a picked item into an `Action`, hears app events, and
  may declare its `[section]` of config.toml (it then hears its own settings changes). A plugin
  whose `hears_keys()` is true also gets every typed key as `KeyTyped` through the same `on_event`,
  and answers `Reply::Expand` when a key completes one of its triggers; the first expansion decides
  that key.
- `PluginView::search` pushes matches into the core's `Sink`, and a `FastThenSlow` view's
  `search_slow` runs the second half on the same view and sink; `row` builds a visible row from the
  hit and the query, writing query-dependent text into a reusable scratch the search thread owns
  (never a per-query allocation); `slot_of` maps a stable id to a slot, so ranking data and
  aliases reach the plugin's hits.
- `activate` gets the picked row's argument back. `learns()` says whether picks teach ranking and
  whether aliases and hotkeys may name the plugin's items.
- Plugins never touch the OS (the app performs every action), allocate nothing per item, check
  `cancelled()` every chunk, and never log query or item text.
- Plugins run one after another in two phases: `Fast` plugins and the first half of `FastThenSlow`
  ones, then `Slow` plugins and the `search_slow` halves, with cooperative budgets of 30 ms (fast)
  and 100 ms (slow) per plugin. A non-empty query in a scope where both phases run gets two blocks with
  the same query number and their own block numbers: the fast rows first, then the full list once
  the slow phase is done. A scope where only slow plugins run answers in one block. A panicking plugin loses only its own rows and the second block still
  goes out; only a panic in a `search_slow` half withholds the second block, so the first stands.

The built-ins, in registry order:

- **Apps**: the app sends its installed apps; the plugin searches their names and alternative
  names and opens them by their launch value (`OPEN_APP`); the Alternate pick returns
  `REVEAL_FILE` with the app's `reveal_path` when the app sent one, else `OPEN_APP`, and either
  pick is a use. Its snapshot is swapped whole on every change
  (`arc-swap`), so typing never waits on an update.
- **Commands**: the system commands return `System` actions the app performs; Clipboard History
  returns `ShowList("clipboard")`, which the app opens as the clipboard scope, and Search Files
  `ShowList("files")`, the files scope; Flash's own commands return `FlashCommand` (below).
- **Quicklinks**: named URL templates that open a URL; `gh rust` fills `{query}` with the rest of
  the text, percent-encoded (`%20` for spaces), and a name alone opens the URL with it empty.
- **Calculator**: answers only when the whole query parses completely and holds an operator
  (`+ - * / ^ %`, `×` and `÷`, `x`/`X` between numeric operands, parentheses, true division),
  a unit conversion, a percent helper, a base literal (`0x`, `0b`, `0o`), or a date/time form
  (with the decimal separator its setting names, the locale's by default). Time-zone rules come
  from the bundled IANA tzdb (`jiff` + `jiff-tzdb`, isolated behind `zones.rs`, never reading OS
  tz files on the search thread); the app sends its local IANA zone and hour cycle through
  `flash_locale_set`, and calendar math lives in `clock.rs`. Shows its result first, copies it on
  Enter, pastes it on Alternate (`PASTE_CALC_RESULT` for bare numbers, `PASTE_TEXT` otherwise),
  and teaches ranking nothing.
- **Calculator history**: answers only in the calculator scope (`FLASH_SCOPE_CALCULATOR`, behind
  `FLASH_CONFIG_FLAG_CALC_HISTORY`); the root list shows the command "Calculator History"
  (`ShowList("calculator")`) and root calculator rows offer Show History in the action list.
  Only activated results (copied or pasted) are saved, keyed by blake3 hash of the trimmed
  expression and pruned to the newest 1000 entries. Its RAM mirror loads lazily on the first
  scope entry via the slow phase, merging any activations buffered before the load. Entries
  never log expressions, answers, hashes, or item keys, and teach ranking nothing.
- **Clipboard history**: answers only in the clipboard scope; the root list shows the command
  "Clipboard History", which opens that scope. A copy is identified by a blake3 hash of its kind
  and primary content (text, PNG bytes, or the sorted file paths), so a repeat copy is one item
  that moves to the top. The newest 2000 clips live in a RAM mirror (one 4 KB folded key each);
  older ones and words past 4 KB come from FTS5 in the second block. The empty query browses
  newest first; with a query, rows order by tier, then last use. Picking a clip pastes it (the Alternate pick copies it)
  and moves it up; clips teach ranking nothing.
- **Snippets**: root rows by name or keyword (the text is the subtitle, the keyword the hint);
  Enter pastes the text, Alternate copies it. While typing anywhere, a keyword expands the moment
  its last char is typed, exact and case-sensitive. A text of `paste_threshold` (default 100) or
  more characters, or with a line break or tab, is pasted; shorter ones are typed. A keyword loaded
  from disk that conflicts with an older one is disabled (listed, searchable, never expands) and
  only the count is logged. Typing a keyword teaches ranking nothing.
- **Files**: names of the files and folders under `[files] roots` (home and Applications by
  default on macOS, home on Windows), minus folders named in `skip` and hidden folders. Enter opens
  the file or folder, the Alternate pick shows it in Finder or File Explorer (`REVEAL_FILE`),
  picks teach ranking by path, and a renamed file or folder keeps its
  rank: its frecency and pick rows move to the new path. Packages such as `Deck.key` are one row of
  kind file and are never entered; links are never followed.

**Commands (from 0.10).** The commands plugin lists 15 rows with stable ids, only ever appended:
`system.lock`, `system.sleep`, `system.empty_trash`, `clipboard.history`, `system.restart`,
`system.shut_down`, `system.log_out`, `system.screen_saver`, `system.sleep_displays`,
`system.eject_all`, Flash's own `flash.settings`, `flash.whats_new` (titled with the version),
`flash.quit`, `flash.reload_apps`, and `files.search` (from 0.12). System rows answer `SYSTEM <name>`, Flash rows
`FLASH_COMMAND <name>`. Each OS has its own table over the same ids and actions: macOS says Lock
Screen, Empty Trash, Log Out and Sleep Displays, Windows Lock, Empty Recycle Bin, Sign Out and Turn
Off Display (with Empty Trash, Log Out and Sleep Displays as extra names). Apps, commands and quicklinks also build a row for
an item key without a query (`item_row`), which is how pins appear in the empty window.

**Row actions (from 0.11.1).** `Plugin::row_actions` writes a row's action list; a plugin that
writes none offers Open. Apps offer Open, Show in Finder (Show in File Explorer on Windows,
Primary+Enter; only for an app with a `reveal_path`), Pin or Unpin, Remove from Suggestions in the suggested section, Add Alias, Set
Hotkey and Copy Name; commands Run (the footer names the command's verb), Pin or Unpin, Remove
from Suggestions, Add Alias and Set Hotkey, and the What's New row at the top of the empty window
only Show Release Notes and Dismiss; quicklinks Open, Pin or Unpin and Edit Quicklink; the
calculator Copy and Paste; clips Paste (flagged `NAMES_FRONT_APP`), Copy and Delete
(Primary+Backspace, flagged `DESTRUCTIVE`); files Open, Show in Finder, Quick Look (Preview on
Windows, Primary+Y) and Copy Path; snippets Paste. Empty Trash's Run is flagged `DESTRUCTIVE`.
Shortcuts: Pin and Unpin Primary+Shift+P, Remove from Suggestions Primary+Shift+H, Copy Name and
Copy Path Primary+Shift+C, Move Up and Down Primary+Alt+arrow. A list holds at most 12 entries; a pinned app has the longest, eight.

### Local plugins

A folder installed from this machine holds a plugin.json and either a TypeScript main file (run by
Node.js 24.12 or newer through the runner Flash embeds) or a program per OS; it speaks protocol v1,
one JSON object per line on stdin and stdout. `flash_plugin_install` reads and checks plugin.json,
hashes the folder (blake3 over a canonical stream, links never followed and kept inside, `.git`
skipped, at most 20 000 files and 256 MiB) and pins the hash in `[plugins] local`; every spawn
checks the folder against the pin first (a RAM cache of each folder's listing skips the re-read
when nothing changed), so a changed folder stops until it is installed again.

- Two fixed registry entries: `ExternalEntries` (plugin id 9, prefix `plugins`) gives the root list
  one entry row per plugin (its name, its keyword in the Alias tier, `kw text` hands `text` to the
  scope, the keyword prewarms the process); `ExternalRows` (id 10, prefix `pluginrows`) answers only
  in `FLASH_SCOPE_PLUGIN`, where every keystroke asks the plugin and the newest reply snapshot is
  shown at once, in the plugin's order, without highlights, learning nothing. A fresh reply marks
  the results stale; a STALE re-run of the same text within 30 s sends nothing.
- A row's item key is `pluginrows:<plugin id>#<row id>`, the same in every reply, and its argument
  names the reply (a ring of the last 4), so activation and the action list resolve exactly what
  the block showed. Up to 8 actions per row: picks 0-7 address them; `run` returns PENDING at once
  and a follow-up arrives as `FLASH_EVENT_KIND_PLUGIN_ACTION`.
- The host keeps one query in flight per plugin (newest text wins, a replaced one is cancelled),
  answers within 1 s or a `loading` (cap 10 s), crash policy 3 in 5 minutes, idle stop after 60 s.
  Plugin stderr and `log` lines go to `logs/plugins/` only in developer mode, never into Flash's log.
- Nothing installed costs one `runs_for` call per root query and no block; no plugin rows ever
  reach the root list.

### First-party local plugins (`plugins/`) and SDK (`sdk/`)

- **`plugins/`** holds 7 flagship first-party local plugins (`color-palette`, `google-translate`,
  `notion`, `pdf-tools`, `speed-test`, `symbols`, `web-search`).
  Test fixture plugins (`uuid`, `views`) live under `tests/fixtures/plugins/`. Each is a
  self-contained plugin folder checked by `flash-plugin-check` and runnable through
  `flash-plugin-host`.
- **`sdk/`** holds the TypeScript plugin SDK: vendored declaration and helper files (`types/`),
  generated protocol v1 JSON Schemas (`schema/v1/`), the embedded Node runner (`runner/runner.mts`),
  the Wasm box adapter and WIT interface (`box/box.mts`, `box/plugin.wit`), starter templates
  (`templates/`: `detail`, `form`, `grid`, `list`, `menu-bar`, `search`, `selected-text`),
  SDK documentation (`docs/`), and runner/harness tests (`test/`, `test-harness/`). `cargo xtask
  protocol` regenerates the schemas and type definitions from `flash-plugin-protocol`, and
  `flash-plugin-scaffold` embeds `sdk/types/` for Create Plugin and `flash sdk`.

## Core subsystems (`cloud`, `sync_engine`, `calendar`, `rates`, `notes`, `dictation`)

- **Cloud account (`core/flash-core/src/cloud`).** `CloudService` runs a lazy `flash.cloud`
  background worker thread (exiting when signed out and idle) and publishes account snapshots
  lock-free via `ArcSwap`. OS keychain and proxy reads go through `HostServices`
  (`FlashHostServices`) only on the cloud worker, never on search, keystroke, or UI threads;
  `origin`, `session`, `schedule`, and `api` handle OAuth device-code sign-in, token refresh,
  account profile reads, and 2FA/recovery notices.
- **Account sync (`core/flash-core/src/sync_engine`).** Encrypted at rest on Flash's servers by
  default, with opt-in client-side end-to-end encryption (`[sync_e2ee]`, `e2ee.rs`) that encrypts
  record payloads with per-item HKDF-SHA256 + ChaCha20-Poly1305 subkeys derived from a 256-bit
  Keychain-resident Master Key and user-exportable Crockford Base32 Recovery Key (`FLSH-...`)
  before upload. Runs on the `flash.cloud` worker thread (`cycle`, `apply`, `api`, `ids`, `values`,
  `notes`, `list_block`, `worker_glue`). Local edits coalesce into batched pushes (splitting on HTTP 413)
  and pull via cursor pagination (falling back to full resync on HTTP 409), with conflict fetch
  and resolution. Covers settings, snippets, quicklinks, plugins, and notes/tasks without logging
  item keys, record content, or conflict previews.
- **Studio (`themes`, `widgets`).** Pure-Rust `.flashtheme` v1
  palette resolution and WCAG 2.1 AA contrast validation (`core/flash-core/src/themes`) and opt-in
  Root Search live widget aggregation (`core/flash-core/src/widgets`, disabled by default, configured
  from the dedicated `Widgets` Settings tab).
- **Calendar (`core/flash-core/src/calendar`).** `CalendarService` coordinates Google Calendar v3
  (`google`, `google_write`), Microsoft Graph (`graph`, `graph_write`), iCloud CalDAV
  (`caldav`, `caldav_write`, `ics`, `ics_write`, `rrule`), and macOS Apple Calendar (EventKit feed)
  on a lazy `flash.calendar` worker that starts only on explicit triggers and exits 30 s after its
  queue empties (no background polling timers). Maintains a 14-day SQLite cache for Up Next, My
  Schedule, event create/edit/RSVP forms, and video meeting join-link extraction (`join_link`).
- **Rates and public IP (`core/flash-core/src/rates`).** `RatesService` runs a lazy `flash.rates`
  worker that fetches fiat/crypto exchange rates from ECB (`ecb`), Frankfurter (`frankfurter`),
  and CoinGecko (`coingecko`) plus public IP answers (`public_ip`: icanhazip, ipify) on demand,
  persisting a disk cache (`cache_file`) and publishing lock-free snapshots (`ArcSwap`) for the
  calculator and developer tools.
- **Notes and tasks (`core/flash-core/src/notes`).** `NotesService`, `FlashNotesPlugin`, and
  `FlashTasksPlugin` implement first-party floating Markdown notes (including Daily Note `YYYY-MM-DD`,
  pinned Root Search rows, and screen-sharing privacy toggles) and local Flash tasks/todos.
  Zero SQLite reads or RAM allocations happen at startup: the in-RAM mirror loads lazily on first
  access, backed by SQLite FTS5 (`parser::build_notes_fts_query`), quick-add task parsing
  (`parse_quick_task`), Markdown export (`export_note_markdown`), and list-block serializers
  (`notes_block`, `tasks_block`).
- **Encrypted clipboard & auto-tags (`core/flash-core/src/plugins/clipboard/crypto.rs`, `[clipboard_history]`).**
  Opt-in ChaCha20-Poly1305 authenticated encryption for clipboard text, images, and rich-content side
  files using a 256-bit key stored exclusively in OS Keychain / Windows Credential Manager, with
  atomic in-place migration, FTS wipe/rebuild, `VACUUM` + WAL truncation, configurable retention
  (`1d`..`365d` or unlimited while preserving pinned clips), per-app auto-tags (`#tag` filter),
  and automatic `#json` detection with `Copy Formatted JSON`.
- **Offline Dictation (`core/flash-core/src/dictation`, `[dictation]`).** Pure-Rust technical
  vocabulary canonicalizer (50+ built-in + custom terms), app-aware styling (`Formal`, `Casual`,
  `Code`, `Raw`), local SQLite dictation history, and `FLASH_EVENT_KIND_DICTATION_CHANGED`
  notifications, paired with native Apple Speech (smart on-device + automatic fallback), Apple
  Offline Only, local `whisper.cpp` engines, and the non-activating Liquid Glass waveform pill.
- **Native Hyper Key & Auto-Quit (`[hyperkey]`, `[auto_quit]`).** Core settings and validation for
  Caps Lock Hyper modifier mapping (quick-tap Escape / Caps Lock / Nothing, optional Shift) and
  opt-in idle background app closing with per-app timeouts and exclusion lists, executed natively
  by the macOS and Windows shells.

## Data

Installed apps live in RAM only; the app sends them again at every start. Quicklinks and
snippets live in flash.db, aliases and hotkeys in config.toml. Learned data (picks,
frecency) lives only in flash.db, user choices only in config.toml.

The app passes flash's data folder in `FlashConfig` (macOS `~/Library/Application Support/flash/`,
Windows the package's own `LocalFolder`, `%LOCALAPPDATA%\Packages\FlashLauncher.Flash_<publisher id>\LocalState\`, kept
across updates and removed with the app). It holds:

- `config.toml`: the commented default file on first run; the user's edits are kept
- `db/`: `flash.db`, `flash.db-wal`, `flash.db-shm` (SQLite in WAL mode), and
  `flash.db.corrupt-YYYY-MM-DD[-N]` (with its `-wal`/`-shm`), the newest damaged copy only
- `images/<hex>.png` and `rich/<hex>.html|.rtf`: clipboard side files, named by the clip's hash
  (`*.tmp` only while one is written)
- `logs/`
- `index/`: `files.idx` (the base, format version 1), `files.journal` (the changes since it),
  `files.idx.tmp` only while a new base is written, and `files.rescan` only while a scan for lost
  events is owed (the index then starts STALE). A damaged index, or one in another format, is
  deleted at start and reported as EMPTY with DISCARDED; it is rebuilt when the app scans.
  `files.roots` holds each root's state (READ, UNREACHABLE, MISSING, EXPIRED), the top of its volume
  after its last walk and when a look first found it unreachable (`files.roots.tmp` only while it
  is written); it is deleted with a damaged index, and a damaged roots file alone is ignored.
  A full scan and a RESCAN_DIR that names a root look at the root first: a root whose volume is
  absent (no folder, and its volume's top no longer a mounted top) is not read and keeps its
  entries, hidden from search and from `entries`, and a change below it is skipped unread; a
  folder gone from a mounted volume empties as before. After 30 consecutive days unreachable the
  kept entries are dropped (EXPIRED) and the root is read again when it returns; frecency is never
  touched. `flash_index_roots` lists every root `[files] roots` expands to, in the core's spelling,
  with its state: the effective root list both apps read instead of expanding the roots themselves.
- `plugins/runner/<16 hex>.mts`: the embedded TypeScript runner, written at the first Node spawn;
  `plugins/data/<id with / as _>/`: each plugin's own working folder (`ctx.dataDir`), deleted once a
  removed plugin's process is gone or at the next orphan sweep; `logs/plugins/<id with / as _>.<UTC
  date>.log`: plugin output in developer mode only, 4 MiB per plugin per day, 7 days kept
- `themes/<slug>.flashtheme`: user-authored custom theme documents (`*.tmp` while written atomically)
- `config.toml.tmp`: only for the instant of a settings write

The Mac app keeps its icon cache outside the data folder, in `~/Library/Caches/flash/icons/` (re-creatable). The
Windows app keeps it in the package's `LocalCacheFolder` (`...\Packages\FlashLauncher.Flash_<publisher id>\LocalCache\icons\`),
with `ui-state.json` (notes already shown) beside it.

Item keys are `plugin:stable-id`: `apps:<bundle id or AUMID>`, `commands:<id>` (the 15 ids above),
`quicklinks:<id>`, `snippets:<id>`, `clipboard:<64 hex>`, `files:<absolute path>`, `plugins:<plugin id>`
(an installed plugin's entry row) and `pluginrows:<plugin id>#<row id>` (a row in its scope, never
learned). A calculator row has no stored key. `[plugins]` holds `local` (folder = pinned hash),
`disabled` (plugin ids) and `node` (an absolute Node.js; empty finds it). `[files]` holds `roots`, `skip` and `skip_hidden`; a change marks the index STALE and
the app rescans. `[clipboard] ignored_apps` lists the apps (bundle id or AUMID) whose copies are
never kept; `[snippets] paste_threshold` decides when a snippet is pasted.

Logs go to `logs/` as daily plain-text files
`flash.YYYY-MM-DD.log` named by the UTC date, the last 7 kept, one line per event (a newline in a
message is written as `\n`). When the queue is full, lines are dropped and a count-only line
says how many. Both apps log through the bridge (`Log.cs` in `Flash.Core` on Windows), so
Rust and the app share one timeline. Lines are written by a
background thread, so the app calls `flash_log_shutdown` once on quit to write out the last ones.
Clipboard, snippet and typed text are never logged, and neither are typed keys, keywords, snippet
names, queries, picks, item keys,
setting values, calculator input, time-zone ids or place names, quicklink names, URLs or arguments, aliases, combos or file
contents, nor file paths, names, roots or skip entries. For clips that includes previews, hashes and ids, source apps, file paths and FTS
queries; kinds, byte sizes and counts are logged. Secret-marked copies never reach the core (the
app drops them), and the core drops copies from ignored apps.

## Bridge v1 (frozen in 0.8)

- The frozen copy lives in `core/flash-ffi/abi/v1/`: `flash.h` as generated at freeze time and
  `exports.txt`, the C# bindings' declarations normalized to `name(types) -> return`.
- `abi-freeze-check` compares the comment-free, whitespace-normalized header and the C#
  declarations (both without `flash_test_*`) with the frozen copy, and the frozen copy with the
  one committed on `main` (additive only), so doc wording may change but no declaration may.
- Rules: numbers are append-only (statuses, every enum, plugin ids); a struct with a leading
  `struct_size` only grows at its end and the core reads the known prefix; a struct without one
  never changes, and a record read at a `record_size` stride grows through a prefix-compatible V2
  struct whose first member is the old one (`FlashAppRecordV2`, `FlashRowActionRecordV2`), read
  only when the stride covers it; block layouts change only through a new `layout_version`; new behaviour gets a
  new function, never a changed signature or meaning; `flash_test_*` hooks are outside the freeze;
  `FLASH_ABI_VERSION` (what `flash_version` writes) stays 1 while every v1 rule holds.
- `header-compile` builds `abi/check.c` as C11 and C2x with every struct size and the in-place
  offsets as `_Static_assert`s; Rust, Swift and C# assert the same numbers.
- Procedure for a change: `just gen`, then `just freeze` (it refuses anything not additive),
  then commit both.
- The approved changes of an existing meaning, each through an additive freeze: the
  clipboard plugin's alternate pick answers the appended `FLASH_ACTION_KIND_COPY_CLIP = 12` ("copy
  this clip with every format, do not paste") instead of `PASTE_CLIP`, both picks a use of the clip
  (2026-11-26); an app row's alternate pick answers `REVEAL_FILE` with the app's `reveal_path` when
  it has one, and `OPEN_APP` as before when it has none (2026-11-28); a scan or a root's RESCAN_DIR
  keeps the entries of a root whose volume cannot be reached, hidden from search and from
  `entries`, for up to 30 consecutive days, and a change below it is skipped and counted, instead
  of emptying it; after 30 days the entries are dropped and the root is read again when it returns,
  and a root whose folder is gone on a mounted volume still empties (2026-11-28). `[snippets] expand` is a setting, not ABI: while it is false every key answers
  `FLASH_DECISION_KIND_NONE`.

## The macOS app

`apps/mac/Flash` is a SwiftPM package with no Xcode project; `just mac-app` turns its release
binary into `Flash.app` (Info.plist from `Bundle/Info.plist` with the workspace version, the
icon's `Assets.car` from `Bundle/AppIcon.icon` through `actool` and `AppIcon.icns` from
`Bundle/AppIcon.iconset`, the matching `CHANGELOG.md` section as `WhatsNew.md`, the Apple
Development signature below).

- `Flash`: the `@main` SwiftUI `App` and nothing else.
- `FlashKit`: everything else, so the logic tests can import it. It reaches the core only through
  the `FlashCore` package (`apps/mac/FlashCore`), which wraps the XCFramework `just xcframework`
  builds from `flash-ffi` and has its own wrapper tests and scenario player.
- `FlashKitTests`: logic tests with Swift Testing; no window is shown. They run in `just fast` when
  `apps/mac/Flash` changes (and the wrapper tests too when `apps/mac/FlashCore` changes).
- `FlashUITests`: the real-app scenarios. They drive the built `Flash.app` with CGEvent keys and read it through the
  Accessibility API. They run only in `just check`.

**Shell.** A SwiftUI `MenuBarExtra` (`.menuBarExtraStyle(.menu)`) is the menu-bar scene. `LSUIElement` keeps Flash out of the Dock while only the launcher runs, switching activation policy to `.regular` while Settings, Calendar, or Notes windows are open so they appear in the Dock and `⌘Tab`.
`MenuBarExtra(isInserted:)` keeps Flash running when the item is removed, and opening Flash.app again shows the
launcher. Transient menu-bar status items (active timers, pomodoro, and keep awake) are AppKit `NSStatusItem`s
managed on demand by `StatusItemHost`, created only while an item runs and removed when idle. Persisted timers and
the pomodoro are stored in SQLite (`timer` table); keep awake lives in RAM only so a crash or reboot never leaves
the machine awake. The launcher is an AppKit `NSPanel` (borderless, non-activating, floating, on every
space and over full-screen apps), created once at launch and kept hidden. Its list is a view-based `NSTableView`
inside a macOS 26 Liquid Glass (`NSGlassEffectView`) surface supporting 5 built-in themes and 9 accents. Staged updates surface as an `Update Available` row at the top of the empty Home list (never interrupting with modal prompts) and as `Install Update & Restart` in the native macOS menu bar menu.

**Design values.** Every colour, font size and weight, size, radius and spacing comes from
`Design/FlashTokens.swift`, the generated copy of `design/generated/FlashTokens.swift`, through
the adapter in `Design/` (`FlashColor` and `FlashStyle`: dynamic colours that follow light and
dark; `FlashFont`, `FlashTextStyle`, `SettingsMetrics`) and `PanelMetrics`
(`Launcher/PanelFrame.swift`). `cargo xtask ui-values` fails on a literal UI value anywhere else.
The panel and the settings sidebar keep the system material; the tokens colour what sits on it.

**Activation.** Mode A (non-activating) is the default. Flash never becomes the active app: the panel takes the keyboard
while the previous app stays frontmost, and `orderOut` gives the focus back. The real-app
steps for focus and hiding check this. While the panel is up, AX's focused application is Flash (it follows the keyboard), while
LaunchServices' front app (the menu bar owner) stays the previous app.
Mode B (activate, then yield to the target before hiding) is the named fallback behind `PanelPresenter`.

**Launcher hotkey.** It is registered through Carbon `RegisterEventHotKey` with `kEventHotKeyExclusive`, behind a
small `HotKeyRegistrar` seam. When another app registered the combo exclusively, the registration fails and the menu
says so ("Option+Space is used by another app. Choose another shortcut."). Against an app that registered it without
the exclusive option, Carbon returns `noErr` and Flash takes the combo silently: no error, and the other app no
longer gets the key (measured). No Carbon API lists other processes' hotkeys, so Flash keeps a small table of
apps that use a combo by default (`KnownHotkeyHolders` in `KnownHolders.swift`: Gemini, Alfred). When the registered combo is one of them and
the app catalog holds that app, the menu shows a note below the status line ("Alfred also uses Option+Space. Choose
another shortcut in one of them.") and the panel shows it once at the next show, once per app and
combo. There is no fallback combo, and the menu names
the combo that is registered, not a wanted one that failed. The core's W3C codes map to `kVK_*` codes
(`KeyCodes.swift`; F21-F24 and Insert have no Mac key). A change of `[commands] launcher_hotkey` registers the new
combo at once and keeps the old one if that fails. Wake and session switches register it again.

**Installed apps.**
- Roots, in order: `/Applications`, `/System/Applications`, `~/Applications`, with bundles at depth 1 or 2. The walk
  never enters a `.app`. Info.plist is read directly, not through `Bundle(url:)`, which caches.
- The catalog (an actor) keeps one state per stable id with every copy. The chosen copy (earliest root, then shorter
  path) is what the core knows. Every change is a diff of the chosen records, so a rename or an update is one
  `added`, and `removed` holds only ids with no copy left; removing the chosen copy promotes the next.
- One Spotlight query runs at start (stopped after 30 s at most). Hits are dropped by path before anything is
  read: inside bundles, `/System/Library` (Finder.app excepted) and `/Library`, the Trash, `~/Library/Developer`,
  build folders (`.build`, `build`, `DerivedData`, `target`, `node_modules`), `~/Desktop`, `~/Documents`,
  `~/Downloads`, iCloud Drive and `/Volumes`. Agents and helpers (`LSUIElement`, `LSBackgroundOnly`) are dropped after the read. A
  Spotlight copy never replaces a root copy.
- FSEvents watches the roots. A reported directory is listed again and diffed: a root or a depth-1 folder, or the
  bundle an event lies inside.
- The wake rescan (5 s after wake or a session switch) lists the roots and stats the remembered Spotlight paths. Only
  changed bundles are read; it costs about 5 ms of CPU on this Mac (budget 50 ms). A `~/Applications` created after
  launch is found there, at the next wake or restart.
- A sync error marks the catalog dirty, and its next change sends one full sync.

**Icons.** The icon key is the stable id. Icons never cross the bridge. Each app is drawn twice (aqua, darkAqua) at
64 px into `~/Library/Caches/flash/icons/<escaped id>@<modifiedMs>@<appearance>@v2.png` (`v2` is the file
format). Older versions are deleted by
exact name from an index listed once at start. Rows look up the file name in a main-actor index and load visible rows
only.

**Keyboard in the field.** Flash has no Edit menu, so the panel handles Cmd+X/C/V/A/Z and Shift+Cmd+Z itself. Cmd+W
and Cmd+H hide; Cmd+Q does nothing (quit is "Quit Flash" in the menu). While an input method composes, nothing is
searched and Enter, Esc and arrows go to it.

**Per keystroke.**
- One `flash_search` per text change, with no debounce. Only the latest query's blocks are shown; older ones are
  freed at once.
- Rows are copied out of the block lazily, visible rows only, and `SearchSession` holds at most one block.
- An Enter before the latest block waits up to 500 ms for it. A `NotFound` re-runs the query instead of dropping the
  key.
- Every hide clears the query and frees the block.

**Threads.** The main thread runs the UI, the Carbon handler, the Spotlight query and the clipboard watcher's reads.
The serial `flash.fsevents` queue receives FSEvents and hands each batch to the catalog actor, which runs on the Swift
concurrency pool. Icons are drawn on `flash.icons`; Apple events, `pmset`, IOKit sleep and ejects run on
`flash.system`; `flash.timing` writes the `--timing-file` in test runs. The key thread and the snippet, clipboard and file-event
queues are listed under "Threads that exist today". All of these sit next to the core's five threads.

**Quit.** In order: abandon the shortcut recorder and close the settings, What's New, permission and welcome windows;
stop the file event stream (`FilesHub`; its queue drains first) and its power watch; stop the watchers (`WatcherHub`: the key thread ends, the injection queue drains, a pending clipboard restore runs,
the clipboard timer stops); stop the command hotkeys and the launcher hotkey; stop FSEvents, Spotlight and the wake
rescan; cancel the catalog tasks; drop the block and every holder of the core, then the core itself
(`flash_core_free` joins its threads); `flash_log_shutdown` last.

**Single instance.** Another Flash is any process of the same user whose executable ends in `/Contents/MacOS/Flash`
or whose name is `Flash` (libproc). With the default data folder, a second launch quits; `--data-dir` skips the
check. The test switches are `--data-dir`, `--cache-dir`, `--timing-file`, `--hotkey-options`, `--system-runner
record`, `--settings-store memory`, `--no-login-item`, `--watchers off`, `--last-seen-version`, `--release-notes`,
`--access-override denied`, `--welcome show`, `--files on`, `--fda-override denied`, `--power-override low` and the
probes (`--probe-pasteboard`, `--probe-pasteboard-read`, `--probe-tap`, `--probe-fsevents`, `--probe-fda`,
`--probe-quicklook`); every one but `--data-dir` and `--cache-dir` counts only together with `--timing-file`, so a normal
launch always registers exclusively and runs real system commands.

**Actions (from 0.10).** `ActionExecutor` is the one place every action kind runs, after the
panel hid, for the panel, the ⌘K list and the command hotkeys alike: apps, files and links through
NSWorkspace; Show in Finder (`REVEAL_FILE`, ⌘Enter on an app or a file); copy; paste (snippets and the
calculator's ⌘Enter); system commands; the clipboard scope; Flash's own commands. A failure from
the panel shows the panel again with its line; a hotkey's failure waits in the menu for the next
show. System commands run without asking: sleep through IOKit, Empty Trash as a Finder Apple event,
restart, shut down and log out as loginwindow Apple events (both need the Apple Events entitlement
under the hardened runtime and the Automation permission, asked by macOS the first time;
`NSAppleEventsUsageDescription` says why), sleep displays through
`pmset displaysleepnow`, the screen saver by opening ScreenSaverEngine, eject all over the
ejectable, browsable, non-root volumes, and Lock Screen as a posted ⌃⌘Q. Apple events, `pmset`,
ejects and the permission reads run on a utility queue.

**Paste.** Posting keys needs the post-events access; the first paste or lock without it asks once
per launch and does not run (no copy fallback); a paste pick without it opens the permission sheet
(below). A paste saves the clipboard only when `NSPasteboard.general.accessBehavior` is
`.alwaysAllow`, or Default once this launch proved reads silent (read every time, so no read can
raise the "Paste from Other Apps" alert), writes the text with the `org.nspasteboard.TransientType` and
`app.flashlauncher.flash.own` markers, waits up to 250 ms for held modifiers to come up, posts ⌘V
(the layout's V key under Command, explicit `.maskCommand` flags, a fixed user-data tag) at the
session tap, and restores the saved items after 300 ms if the clipboard is still Flash's. A panel
paste without a save still pastes and restores nothing; an expansion keeps its keyword (below). A
snapshot over 50 MiB is not taken.

**The empty window.** With `window_mode = "expanded"` (the default) an empty query shows the
`flash_home` block: Flash's rows without a header, then "Pinned", "Suggested" and "Commands"
sections whose headers are table lines the arrows skip. It is built when the panel hides and when its inputs
change (`RESULTS_STALE`, `[home]`, `[ui]`, release notes), coalesced to one build per main-loop
turn, so a show makes no core call and loads no row view it already has. The window keeps one
height (750 x 475) in every state. Compact mode opens at the search row's height, grows once to
the full height on the first key, Tab, ⌘K or a scope, and stays there until it hides; at that
height it shows only the search row: the Flash app icon, the field ("Search for apps and commands…") and, in the root
scope only, the "Clipboard ⇥" hint. Tab there, or "Clipboard History", puts the panel in the
clipboard scope (its own placeholder and header; Tab carries the typed text over as the query;
Esc or Backspace on an empty field goes back). Rows draw `fill.hover` under the pointer (an
`.activeAlways` tracking area, since Flash is never the active app), which never moves the
keyboard's selection. The footer has the Flash mark (the design glyph as a template image), the
Enter action and Actions as 26-point buttons (hover and pressed fills), and between them the
alternate pick's words. What's New compares `lastSeenVersion` with
the bundle version and shows its row after an update, unless the bundled `WhatsNew.md` is the
placeholder line (no `CHANGELOG.md` section for the build); a fresh install only stores the
version. The row opens the What's New window, which renders the bundled notes and marks them seen.

**⌘K and the footer (from 0.11.1).** The list is the selected row's `flash_row_actions` list under
the row's title, filtered by name in the app; the app keeps no per-kind table. It is a child window
of the launcher (made with it, attached while open), 8 points in from its right edge and above its
footer, free to reach past the launcher's top; it takes the key, so the launcher's resign is
expected while it is open, and its shortcuts run the launcher's commands. It shows the core's
titles and shortcuts (⌘ ⇧ ⌥, then ↵ ⌫ ↑ ↓ or the letter), puts the app the panel showed over into a
`NAMES_FRONT_APP` entry's `{app}` template, draws a `DESTRUCTIVE` entry in the danger colour, and
runs Activate entries through `flash_activate` with their pick and the rest itself: pin and unpin,
remove from suggestions, move a pin (past pins of missing items), add an alias, set a hotkey or
edit a quicklink (opens settings on the item), copy the name or the path, Quick Look, delete a
clip, dismiss What's New. The footer names the first Activate entry with footer words for Enter
and for the alternate pick, asked once per row and kept. The panel's own keys (⌘⇧P, ⌘⇧H, ⌘⌥↑/↓,
⌘⇧C, ⌘Y) run the matching entry of the row's list, so they work only where the core offers it
(⌘⇧C is Copy Path on a file row, Copy Name elsewhere); ⌘⌫ deletes a clip. Esc closes only the list
and gives the key back; every shortcut also works without opening it. Command icons are SF Symbols
the app keys by the core's icon key (`CommandSymbols.swift`).

**Command hotkeys.** Every `[commands] hotkeys` entry is registered with Carbon exclusively, each
with its own `EventHotKeyID` dispatched by id through the one handler the launcher uses. Only
another exclusive holder makes a registration fail ("Used by another app"); a non-exclusive holder
is starved without an error, which no API can detect. Changes register as a diff; wake and session
switches register everything again; the recorder pauses all of them. The known-apps note names an
installed app whose documented default is the launcher's combo, once per app and combo.

**Settings window.** Its own `NSWindow` with an `NSHostingController` (no sizing options; the
minimum size comes from the tokens and is kept by `windowWillResize`), a sidebar of General,
Commands, Quicklinks, Fallbacks, Clipboard, Snippets, Files and Advanced, every value read through the core on open
and written at once; a hand edit of config.toml updates the open window. The Commands page lists
the commands from `flash_command_list`. Opening activates Flash; if the window is not key within
500 ms, `activate(ignoringOtherApps:)`, then after another 500 ms the `.regular` policy (a Dock
icon until the last Flash window closes). The What's New, permission and welcome windows use the
same host. The window answers ⌘W and the edit keys itself.
Closing drops the window, the hosting controller and the model; the model lets go of the core at
once, since SwiftUI frees a closed window's views a main-loop turn later. The shortcut recorder
consumes keys through a local monitor, refuses combos Flash or macOS needs and the core's
row-action shortcuts ("Used by Flash", read once per opening of the window), tries an exclusive
registration before the core write and warns when `CopySymbolicHotKeys` lists the combo. Launch at
login is `SMAppService.mainApp`, off by default; `[ui] appearance` sets `NSApp.appearance`.

**Signing.** `mac-app` delegates signing to `_mac-sign`, which signs nested helpers inside-out
(`Contents/Helpers/flash-box` with `--options runtime` and `FlashBox.entitlements`, and
`Contents/Helpers/flash` with its own identifier, never `--deep`) and then signs `Flash.app` with
the single Apple Development identity (or `FLASH_SIGN_IDENTITY`), `--timestamp=none`, `--options
runtime` and `apps/mac/Flash/Bundle/Flash.entitlements` (today only
`com.apple.security.automation.apple-events = true`). `_mac-sign` checks that the source
entitlements file is ASCII XML without a BOM, runs `codesign --verify --deep --strict`, verifies
the `(runtime)` flag and that the embedded entitlements match `Flash.entitlements` exactly (`true`
values only, no `get-task-allow`), checks the designated requirement and team identifier without
printing them, and proves the runtime and entitlement checks bite on bare scratch copies of the
binary. Privacy grants survive rebuilds because macOS matches them against the designated
requirement, which does not change with the runtime flag or entitlements; a certificate with
another common name, or switching to Developer ID at the Mac release, changes the designated
requirement and causes macOS to ask for every grant again. Nested helpers live in `Contents/MacOS/`
or `Contents/Helpers/`, carry their own code-signing identifier and entitlements file, are signed
before the outer bundle and never add their JIT or sandbox entitlements to `Flash.app`. Developer
ID, a secure timestamp and notarization come with the Mac release.

**Clipboard history.** macOS has no copy notification, so `PasteboardWatcher` polls `changeCount`
on the main run loop every 500 ms (tolerance 100 ms, common modes; 1 s in Low Power Mode) and reads
nothing while it stays the same. It stops on sleep, display sleep and a session switch and checks
once on wake. On a moved count it reads, in order: Flash's own write and restore counts, the types
of every item (concealed, transient, auto-generated, the legacy markers and Flash's own marker
skip the copy), the source (the `org.nspasteboard.source` marker, else the front app and every app
activated since the last tick), the ignored apps (`clipboard.ignored_apps`, default Passwords and
Keychain Access, the core's default), and only then content: file URLs (at most 4096), else text
with HTML and RTF (a text over 10 MiB skips the copy), else PNG or TIFF (a PNG over 50 MiB skips
it). Reads stay on main; `ClipCapture` converts TIFF and calls the core
on `flash.clip`, one running and one waiting. `accessBehavior` is read at run time on every moved
count: Allow records; Ask (or Default after an alert) watches counts only; Deny stops; a change
while running needs a relaunch. Under Default the launch's first content read is the experiment:
still Default right after means reads are silent here (`silentReadProven`, this launch only).

**Snippet expansion.** `EventTapObserver` (listen-only, session tap, head insert, key down and the
three mouse downs, built with shifts) runs on `flash.keys`, the one thread that calls
`flash_key_typed`; the AppKit global monitor is the named fallback on main. The tap's mask is read
back from `CGGetEventTapList`, since a tap without key access exists with mouse bits only. The main
thread never calls the core with a key: app activations, secure input ending, an input method,
any Flash window being key and an injection's end go through `KeyLane` atomics, and the key thread
sends one OTHER before its next key when the generation moved. Flash's own events (the tag
`OwnEventTag.userData` or its pid) are dropped before the core. A key that reaches the tap without
a string (keys another program posts) is translated on the key thread from the layout data main
copied (dead keys kept). An expansion is pending until its first post (any foreign key or click
cancels it); TYPE posts one scalar per key down/up on `flash.inject` with the user's keys held back
for the measured run plus 20 ms, and stops at a foreign click or app switch; PASTE (line breaks,
the threshold, or over 2000 scalars) runs as one main block: save the clipboard (the watcher checks
first), erase, the marked temporary paste, the restore 300 ms later only while the clipboard is
still Flash's. A paste that could not be restored keeps the keyword. The observer exists only
while `[snippets] expand` is on, a snippet can expand, both checks pass (`AXIsProcessTrusted` for
the tap, `CGPreflightPostEventAccess` for posting), System Settings is not in front, and the
session is active.

**Permissions.** The first launch shows a welcome window that asks for all three up front (typing and
pasting: the prompt for the failing check, the pane on a second press; clipboard: one deliberate
read on the user's press; when the state stays Default it proves reads silent for the launch,
`silentReadProven`; Full Disk Access: below); "Done" and "Skip all" store `welcomeDone`, and the menu's "Welcome to Flash…"
item opens it again. A skipped permission is asked
at first use: a paste pick or Lock Screen without the post grant, or the first expandable snippet
save, opens the permission sheet (on the settings window for a save, else its own window); it
polls both checks once a second only while visible. Pane names come from one table keyed by OS
version (27.0-27.2 named, everything else generic).

**Clipboard scope and settings.** Enter on a clip pastes it with every format and leaves it on the
clipboard; ⌘Enter copies it (`COPY_CLIP`); ⌘⌫ deletes it through its row key, never an
activation. The footer and ⌘K name the app the panel showed over. Image clips show ImageIO
thumbnails for visible rows (44 px, `NSCache` of 200). The Clipboard settings page holds the history
state, Clear… and the ignored apps; the Snippets page holds the expand switch and its state, the paste
threshold, a searchable table and an edit form that mirrors the core's rules (the core's refusal wins).

**Files.** One FSEvents stream over the roots that are not blocked (file-level events, extended
data for the file id, WatchRoot, FullHistory, latency 2 s) on `flash.files.events`; up to eight
exclusion paths (blocked folders, skip-name and hidden children of the roots); a prefilter with the
core's own skip, hidden and package rules before any stat. Special flags are classified first
(HistoryDone, wrapped ids and dropped events are RescanAll; a folder event at or above a root is
RescanAll; RootChanged at a root, and a mount at a root, owe that root one look after the mount
read, sent in the core's spelling, while any other RootChanged stays RescanAll), then paths are rewritten to the configured spelling (FSEvents reports
`/private/var` for a root spelled `/var`), then `lstat` decides: present is Created or RescanDir,
missing is Removed. Two adjacent renamed events of one callback with one file id become one Renamed.
The feed counts user and kernel drops separately (once per callback, kernel winning over user) in its
minute log line. Every path read the app makes on indexed or event paths runs through
`withMaterializationOff`, which disables thread-scope dataless materialization around each read and
restores the thread's previous policy so pool threads do not leak the setting. In the core, a run of
non-nested folder rescans inside a batch shares one kill pass over the index and skips repeated walks
of folders already walked in the run (never a root look).
The stream starts before the first scan; it resumes from the core's cursor, or the scan-start id,
when the stored device history ids (`<data>/app/files-resume.json`) still match, else from now
with one RescanAll; devices of roots the core lists UNREACHABLE or EXPIRED are left out of that
match, and once per launch (when no RescanAll goes out) those roots and any watched root that fails
to stat get one look. A workspace mount or unmount of a volume a root lives on owes those roots one
look instead of a RescanAll: every trigger restarts a 3 s window, then one mount read refreshes the
blocked list and one batch of RESCAN_DIR goes out, each root matched by `folderKey` to the core's
`flash_index_roots` spelling (no match is a RescanAll with a warning); a volume inside a root still
costs a RescanAll. No timer runs while idle.

**Full Disk Access.** There is no API: the probe opens `~/Library/Safari`, `~/Library/Mail` and the
Time Machine preferences (granted only if every existing one opens), never a protected folder.
Without access the protected folders (Desktop, Documents, Downloads, the cloud and container
folders under `~/Library`), roots linked into them, roots on volumes that are not internal and such
mounts inside a root are blocked. The welcome window asks for it as its third row (the pane, then
"Quit & Reopen"); the first scan waits for that row.

**Files scope and Quick Look.** "Search Files" (SHOW_LIST "files") opens the scope (up to 50 rows,
the index state for an empty query); file rows show type icons and the folder with `~`. ⌘Y opens
Quick Look over the launcher without activating Flash: the launcher takes the key back after the
preview orders in, Esc closes the preview first, a click in another app closes both. The Files
settings page shows access, the index (Rebuild Index), the roots, skip names and hidden folders.

## The Windows app

`apps/windows` holds two solutions. `flash.slnx` (`Flash.Core`, the C# wrapper over the bridge, and
`Flash.Bridge.Tests`) builds everywhere and runs in the shared gates on the Mac too. `Flash.App.slnx` adds the
Windows app, which only builds on Windows, so only `_platform-gate` on Windows runs it:

- `Flash.Kit`: every decision the app makes (hotkey, placement, search session, catalog, icons, tray menu, error
  states, quit order), no XAML, so the logic tests use it without a window.
- `Flash.App`: the WinUI 3 shell, published NativeAOT as an MSIX; thin, it calls `Flash.Kit` and the OS.
- `Flash.Kit.Tests`: logic tests (xUnit v3, no window; the real core in a scratch folder where they need it). They
  run in `just fast` when the app changed, and in `just check`.
- `Flash.UiTests`: the real-app suite. It starts the registered package by its app id, sends keys with `SendInput`,
  reads the app through UI Automation and the screen through GDI. `just check` only.

**Package.** Full MSIX in development and in release: `just win-app` publishes one `.msix` (NativeAOT, warnings as
errors, no bundle), checks it (identity, display name, trust form, `runFullTrust`, version, Windows 11 minimum,
every logo, `resources.pri`, the native `Flash.exe` and `flash_ffi.dll`) and registers its unpacked layout with
`Add-AppxPackage -Register` in Developer Mode, no certificate needed. The app id is
`FlashLauncher.Flash_<publisher id>!Flash`. The Windows App SDK is inside the package (self-contained): the
framework-dependent build needs the separate `Microsoft.WindowsAppSDK.Runtime` package, which the split WinUI and
Base packages refuse to build without. The package is about 28 MiB; start to `ready` measured 229-297 ms.

**Window.** One WinUI window, created at start and never destroyed: `OverlappedPresenter` with no border and no
title bar, always on top, not resizable, not in Alt+Tab or the taskbar. Hidden means DWM-cloaked while still shown
(`SW_SHOWNA`), so XAML keeps it laid out and painted and a show is place, uncloak, take the focus. Without border
and title bar the presenter still keeps `WS_DLGFRAME` (and puts it back when it moves the window), a 3 px frame DWM
draws light grey; a window subclass answers `WM_NCCALCSIZE` with the whole window as the client, so no frame is
drawn and the client is exactly the tokens' rectangle. Corners: `DWMWCP_ROUND` (the 8 px `radius.window` is what Windows draws)
with `DWMWA_BORDER_COLOR` = `DWMWA_COLOR_NONE`, so no border is drawn. The focus comes from `SetForegroundWindow`
inside the hotkey's own message (the "direct" strategy); on hide Windows picks the next window, and step 3 shows
the previous window and its focused element get the focus back. The panel hides on Esc, the hotkey again, losing
activation, an action, a session lock, suspend and a display change; every hide clears the query and the block.

**Hotkey.** `RegisterHotKey` on a hidden top-level owner window on the UI thread (it also gets the tray callback,
`TaskbarCreated`, setting, session and power messages), always with `MOD_NOREPEAT`. Error 1409 means another app
holds the combo: the tray menu and the panel say "Alt+Space is used by another app. Choose another shortcut." (or
"Another Flash is already running with this shortcut." when another Flash in this session holds it). A failed
change (a taken combo, any other error or a setting that is not a combo) keeps the combo that worked and shows the
line; at start there is none to keep and nothing is registered. Measured: when Flash holds the combo first, a second app's registration gets 1409 and
Flash keeps firing; a low-level keyboard hook that swallows the keys starves Flash silently, which no API reports.
`KnownHolders` names an installed app that uses the same default (PowerToys Run for Alt+Space) once in the tray menu.

**Tray.** `Shell_NotifyIconW` version 4 with a GUID, one glyph per taskbar theme. On `TaskbarCreated` the icon is
deleted, added and set to version 4 again. The menu is a system popup menu (Open Flash, Welcome to Flash..., Settings..., the
status line, the known-holder note, Open Settings Folder, Open Log Folder, Quit Flash);
it is dark in dark mode through two undocumented uxtheme ordinals used only when both resolve.

**Apps.** The Start menu's own list, `FOLDERID_AppsFolder` enumerated with `IShellItem2` on a below-normal STA
worker: packaged apps are told apart by package family (`PackageManager.FindPackagesForUser`, read again only after
a package event), help, uninstall and documentation entries are dropped, the rest go to the core as one sync and
then as diffs. Two folder watchers on the Start menu roots and `PackageCatalog` events start work after a 5 s
quiet window. When every signal in the window was a package install, update, uninstall or status change that names
its family, only those families are read again on the same worker (the package list, then each main package's
`AppxManifest.xml` with its names resolved by `SHLoadIndirectString`) and the list is patched with the result. The
manifest is parsed with the system's XmlLite, DTDs refused, because System.Xml would add about 3 MB to the
NativeAOT executable; the manifest rules sit in `Flash.Kit` (`PackageManifest`) over a small element interface, and
the logic tests run them on the app's XmlLite reader. A
Start-menu change, a lost folder event, a package event without a family, a launch failure, or a family the reader
cannot answer exactly (no single main package, a status that is not OK, a name that does not resolve, a manifest
that cannot be opened or parsed) runs the full AppsFolder scan. Resume and unlock rescan only when a root's stamp changed. A warm enumeration takes about 190 ms
of wall time on this PC, almost all inside the shell, and 0-31 ms of the worker's CPU.

**Icons.** `IShellItemImageFactory::GetImage` at `icon.rasterSize` (48 px) on a lowest-priority STA worker, written
as PNG through WIC into the cache folder, named by the app's stable id (escaped; a long id is hashed) and its
version: the package version, or for a desktop app (the shell gives its shortcut no write time) the write time of
its program file. An app with neither is drawn again on every rescan and the file replaced only when the picture
differs. Rows decode them at the row icon size.

**Look.** `design/generated/FlashTokens.xaml` is linked into the app and merged after WinUI's resources; colours are
only `{ThemeResource Flash...Brush}`, sizes, radii, weights and fonts only `{StaticResource Flash...}`, offsets that
need arithmetic are named expressions in `LauncherLayout`. WinUI's own templates for the field, the rows and the
footer button are replaced by templates that use only Flash keys. `DesignLiteralScanTests` fails on any literal
colour, size, radius, font or spacing in the app; `look_matches_tokens` measures every part's bounds against the
tokens times the monitor's scale (1 px), one screen pixel per colour role (exact for fills, within 4 per channel
for anti-aliased glyphs, within 1 for DWM's composition), that nothing but the system shadow (within 2) is drawn
around the panel, and that the field keeps the focus.

**Home.** With an empty query the panel shows the core's home: a Pinned and a Suggested section with their
headers (never selectable; the arrows skip them), and on a cold start the Flash Settings row and a hint line. The
home is fetched after every hide, at start, after the first scan and on the core's home, ui and stale events while
hidden (several in one turn make one call), so a show draws the block it already holds and calls the core only
when no prefetch ran. Compact mode (`[ui] window_mode`) shows the search row only and never asks for the home.

**Actions panel.** Ctrl+K opens a windowed popup of the launcher, built at start, that may extend past the
launcher's edges. It belongs to the launcher's own content, so the launcher stays active, keeps the focus and
routes keys and typed characters to the panel's filter, and a click on an item runs it without hiding the
launcher first (a separate no-activate window lost the activation on every click); Esc closes only
the panel, and the panel hides with the launcher. The app keeps no list of commands or of a row's actions: the
panel lists the selected row's entries as the core gives them (title, shortcut, what runs), the footer names what
the core's list says Enter and Ctrl+Enter do, and an entry's shortcut also works in the launcher without the panel.
The commands page lists the core's commands under its titles. The app keeps only the kind label per record kind
and the system symbols it draws, keyed by the icon keys the core sends for commands and by record kind for the
other rows.

**Executor.** Every action the core returns goes to one performer by its kind: open an app or a file, show a
file in File Explorer, open a URL, copy or paste text, paste a calculator result or a clip, run a Flash command
by the name the core returns, run a system command, show a list in the panel. Ctrl+Enter asks the core for the
alternate pick, except on two rows the app handles itself: an app row shows the app's
file in File Explorer with it selected (`SHOpenFolderAndSelectItems` on the shell thread; a packaged app has no
file and nothing happens) and records no use, and a quicklink row does nothing.
System commands (Lock, Sleep, Empty Recycle Bin, Restart, Shut Down, Sign Out, Start Screen Saver, Turn Off
Display, Eject All Disks) go to a runner chosen once at start: with a timing file it is the recording runner, which
only writes `system <name>`, and the live runner is never built. The live routes: `LockWorkStation`,
`SetSuspendState` (the display off instead on a Modern Standby PC), `SHEmptyRecycleBinW` with Windows' own
confirmation, `ExitWindowsEx` with the shut-down privilege (hybrid shut down), `WM_SYSCOMMAND` for the screen saver
and the display; Eject All Disks says it is not available on this PC.

**Paste.** One clipboard thread owns a hidden top-level window and does every clipboard call. A temporary paste
(text, a calculator result, a snippet) saves the clipboard's byte formats (none at all when one cannot be saved,
and never a copy a password manager marked private), writes the text with Flash's own format and the markers that
keep it out of clipboard history and cloud sync, hides the panel, waits until Flash is no longer in front (and
never pastes onto the desktop or the taskbar), waits for held modifiers, sends one tagged Ctrl+V and restores the
saved clipboard 300 ms later, only if the clipboard is still Flash's write. An app running as administrator is
refused before any key ("Flash can't paste into apps running as administrator"); the text stays on the clipboard.

**Settings.** Tray, Settings... and Ctrl+, in the launcher open one settings window: Mica behind the sidebar, the
content opaque `bg.window`, the extended title bar. It is built on the first open and kept until Flash quits:
Ctrl+W, the close button and Alt+F4 hide it (`AppWindow.Closing` cancelled), dropping its page and every page
model, and the next open shows the same window at the last page, because WinUI keeps memory of every destroyed
window; quitting destroys it. Its pages come from one registry (General, Commands,
Quicklinks, Clipboard, Snippets, Advanced), each built in code from its model, and every change is written at once
through the core, which also reloads a page when `config.toml` is edited by hand. The shortcut recorder unregisters
every Flash hotkey while it listens and checks a combo (reserved, taken by another app) before the core writes it.
Command hotkeys are registered per item from the core's table, as a diff on each change, keeping the previous combo
when a change fails. "Open Flash at login" is the package's `StartupTask` (off by default; Windows' own Startup
page can turn it off too). What's New shows the release notes packaged with the build once after an update; the
welcome window shows once on the first start (the launcher combo, the login switch, a privacy line).

**Clipboard history.** `AddClipboardFormatListener` on the clipboard thread's window; each update waits 100 ms
for the copy to settle, then skips, before reading any content, Flash's own writes (by sequence number and its own
format), copies marked with `ExcludeClipboardContentFromMonitorProcessing` or `Clipboard Viewer Ignore`, copies
with `CanIncludeInClipboardHistory` = 0, and copies from an ignored app (`[clipboard] ignored_apps`: the AUMID of a
packaged app, else the lowercase exe name). Text, files and images (PNG, or a DIB turned into PNG) go to the core
off the UI thread. When the content moves while the clipboard is still being opened, nothing is read under the
earlier checks: a newer copy's waiting update captures it, otherwise the capture starts over on what is there now,
so the checks and the source always belong to the content read. Tab on an empty root query, or the
Clipboard History command, opens the clipboard scope. A text clip is pasted or copied back with the HTML and RTF
the capture stored.

**Snippets.** While an enabled snippet exists and `[snippets] expand` is on (the Snippets page's switch and the
tray's checkable Expand Snippets), a key thread watches the keyboard through Raw Input
(`RIDEV_INPUTSINK` on its own window; a low-level hook on its own thread when another window of the process holds
the keyboard class) and the mouse for clicks, maps keys to text with `ToUnicodeEx` on the front window's layout and
hands them to the core in order. Flash's own injected keys carry a fixed tag and are dropped before the core sees
them. An expansion always pastes: the keyword is erased with Backspace, the text pasted as above, the clipboard
restored. It never expands in a password field (UI Automation on its own thread, 100 ms timeouts; no answer counts
as a password field) or in an app running as administrator.

**Threads.** The UI thread (XAML, the windows, the owner window, the dispatcher), the catalog worker (STA, below
normal), the icon worker (STA, lowest), one STA thread per shell launch, the clipboard thread (its own window and
message loop), the capture worker, the key thread (Raw Input) or the hook thread, the UI Automation thread
(windowless, MTA), the system-command worker (STA), and the core's own threads; core events are posted to the UI
thread. `KeyTyped` is called on the key thread only.

**Quit.** The windows close (the kept settings window is destroyed here), the key watcher stops, the clipboard thread drains (a pending restore is written
first), the command hotkeys go and the actions panel's popup closes, then `UnregisterHotKey`, `NIM_DELETE`, the watchers, the workers (bounded waits), the result block, the
backdrop, session notifications off and the owner window destroyed, the core (it joins its threads), the log, then
`Application.Exit`. Ending the Windows session runs the same order, best effort.

## Test layers

- Layer 1-3: unit tests per crate, the quality sets (`tests/search`), the ranking replay.
- Layer 4: the wrapper tests (Swift `swift test`, C# `dotnet test`) over the real library.
- Layer 4b: scenarios. `tests/scenarios/*.json` are played by three players: Rust over the
  `extern "C"` exports (every out prefilled with 0xAA, every allocation it is handed freed once),
  Swift and C# through their wrappers, raw bindings only for misuse and bytes that are not UTF-8.
  A scenario with a fault step (on-disk tampering) is Rust-only; every other runs in all three.
- Layer 4c: `flash-core/src/e2e_tests.rs`, the scenarios that need core internals (a stalled
  writer, an app thread racing shutdown, a locked database).
- Plugin processes: the host's unit tests run on an in-memory spawner and an injected clock
  (`just fast`); the tests that start a real plugin are named `node_*` (TypeScript fixtures on the
  real runner) or `proc_*` (the exec fixture), run one at a time in the nextest `node` group and only
  in `just check`, with every wait scaled to a tenth. Both wrappers have a `NodePluginTests` suite
  (the `plugins/uuid` example end to end, an eight-action plugin), also left out of `just fast`.
  Scenarios never start a plugin process. `node_keystroke_p99` and `proc_twenty_stalled_want_p99`
  measure the keystroke while plugins misbehave and fail only above 1 ms.
- Layer 5: the Mac app. `FlashKitTests` are logic tests (fakes or a real core in a scratch folder, no window;
  `just fast` and `just check`). `FlashUITests` are the real-app scenarios (one driver, 57 steps in a fixed order)
  that launch the built `Flash.app`, post keys with CGEvent and read it through AX (`just check` only). The terminal
  that runs them needs the Accessibility-class grant and Flash.app its own; they also need the ABC or US layout, no
  secure input (an unlocked screen) and no other Flash running. Steps type into scratch TextEdit documents,
  seed snippets through the editor, start helper Flashes on their own rare combos, switch the layout to Turkish F for
  one step (a state file and the recipe's exit trap put it back after a crash), and write the clipboard (saved and
  restored around the run; a killed run may lose it). Real-app runs pass `--system-runner record --settings-store
  memory --no-login-item`, so no system command runs for real. `just mac-ui-load` (not in `just check`, about 2
  minutes, same takeover) measures shortcut-to-frame in four phases (idle, CPU, memory and disk load, one first and
  20 warm shows each) and fails a phase whose warm median is over 50 ms, whose p95 is over 60 ms, or that measured
  nothing.
- Layer 5 on Windows: `Flash.Kit.Tests` are logic tests (`just fast` and `just check`); `Flash.UiTests` are 43
  real-app steps (`win-ui-test`, `just check` only) that start the registered package, send keys with `SendInput`,
  read it through UI Automation and the screen, and fail, never skip, when a preflight does not hold. The 16
  steps that need a person at the PC (`win-ui-attended`), the busy-machine run (`win-ui-load`) and the system-state steps
  (`win-ui-system`: a live light/dark switch, and a test package registered, updated and removed) run before each
  merge.

## Hot paths and budgets

Budgets live in `tests/budgets/budgets.toml` and break `just check` when missed.

| benchmark | what it measures | budget (median) |
|---|---|---|
| `result_block/build_50` | writing a 50-row result block | 1700 ns (measured ~1.09 µs) |
| `fold/corpus_names` | folding every corpus name and alt name | 7500 ns (measured ~4.94 µs) |
| `search/apps_corpus` | five queries over the app corpus, with highlights | 25200 ns (measured ~17.9 µs; +0.9 µs is the restored Digital Color Meter, +0.3 µs the 0.5.1 ranking rules, cause in `budgets.toml`) |
| `search/apps_typo` | the four typo queries of the quality set over the app corpus, with highlights | 27500 ns (measured ~18.2 µs) |
| `search/paths_1m` | "bdgt" over a million generated paths, one thread | 64.3 ms (measured ~42.9 ms) |
| `search/paths_1m_multi` | "bdgt xls" over the same paths | 52.0 ms (measured ~34.7 ms) |
| `core/keystroke_apps` | `Core::search` to the block at the event sink, 1000 apps, every built-in registered | 25200 ns (measured ~19.3 µs; local baseline rewritten in 0.5.1 with the measured cause in `budgets.toml`) |
| `core/keystroke_apps_ranked` | the same with 300 apps given frecency and 3 picks for the query | 27500 ns (measured ~19.7 µs; local baseline rewritten in 0.5.1, cause in `budgets.toml`) |
| `core/activate_ranked` | `Core::activate` on a shown block, 2000 pick queries in the mirror | 27500 ns (measured ~18.1 µs) |
| `core/keystroke_all` | `Core::search` with every built-in holding data: 1000 apps, 50 quicklinks, 20 aliases, 10 hotkeys | 27600 ns (measured ~19.6 µs; local baseline rewritten in 0.5.1, cause in `budgets.toml`) |
| `core/keystroke_calc` | `Core::search` of a calculation over 1000 apps | 26200 ns (measured ~17.3 µs; local baseline rewritten in 0.5.1, cause in `budgets.toml`) |
| `calc/eval_mix` | ten calculations through parse and both formats | 3000 ns (measured ~2.0 µs) |
| `calc/reject_words` | the calculator refusing ten ordinary queries | 200 ns (measured ~90-94 ns) |
| `store/open_load_10k` | opening db/flash.db, the start-up prune and loading 20 000 ranking rows | 4.75 ms (measured ~3.2-3.4 ms) |
| `settings/parse_4k` | parsing and checking a 4 KB config.toml, with the `[core]`, `[commands]`, `[calculator]`, `[clipboard]`, `[snippets]` and real `[files]` sections | 28300 ns (measured ~18.8 µs before `[snippets]` joined; new committed number in 0.7 by owner decision for the real `[files]` section, cause in `budgets.toml`) |
| `clipboard/keystroke_ram` | "inv mar" in the clipboard scope until the RAM block, 2000 clips | 150.1 µs (measured ~100 µs) |
| `clipboard/keystroke_fallback` | a query no clip contains, so the fuzzy fallback runs over 2000 heads | 3.15 ms (measured ~2.1 ms) |
| `clipboard/keystroke_fts_100k` | "invoice mar" until the FTS block, 2000 + 100 000 clips | 1.62 ms (measured ~1.08 ms) |
| `clipboard/keystroke_fts_2char` | "in" until the FTS block, same corpus | 429.3 µs (measured ~286 µs) |
| `clipboard/browse` | the empty clipboard query until its block | 12800 ns (measured ~8.5 µs) |
| `clipboard/capture_new` | one new 1 KiB copy with a full mirror | 374.3 µs (measured ~249 µs) |
| `clipboard/capture_repeat` | a repeat copy of a mirror clip | 71.9 µs (measured ~48 µs) |
| `clipboard/mirror_build_2000` | building the mirror from 2000 stored clips at start-up | 15.1 ms (measured ~10.1 ms) |
| `clipboard/hash_1mib` | the content hash over 1 MiB | 818.5 µs (measured ~546 µs) |
| `typing/stream_1k` | 1000 keys of prose, corrections and expansions with their echo through the keyword matcher, 1000 keywords | 8100 ns (measured ~5.4 µs) |
| `typing/worst_1k` | 1000 keys that each walk 63 trie levels and miss, 1000 keywords of 64 chars | 187.7 µs (measured ~125 µs) |
| `snippets/key_typed_1k` | the same 1000 keys through `Core::key_typed`, 1000 snippets | 29100 ns (measured ~19.3 µs) |
| `snippets/keystroke_root` | `Core::search` of "mail sig" over 1000 apps, 200 snippets, quicklinks, aliases and hotkeys | 70900 ns (measured ~47.2 µs; the query alone over the apps is ~35 µs) |
| `index/build_1m` | building a 1 M-entry base in memory: canonical ids, folded copies, path table | 300.8 ms (measured ~200 ms) |
| `index/open_1m` | opening the written 1 M file: header, sections, one UTF-8 pass | 1.85 ms (measured ~1.23 ms) |
| `index/search_1m` | "bdgt" over the 1 M index, one thread | 32.3 ms (measured ~21.5 ms) |
| `index/search_1m_hidden_root` | the same with a second root of about 3 % of the entries hidden | 32.3 ms, `index/search_1m`'s number (measured ~24.3 ms against ~24.2 ms plain in one run) |
| `index/resolve_depth8` | a depth-8 path to its entry | 500 ns (measured ~285 ns) |
| `index/apply_100` | a 100-change batch on a 1 M base with a 10 000-entry overlay, journal append included | 233.5 µs (measured ~156 µs) |
| `index/walk_10k` | walking a real 10 000-entry folder tree, 4 threads (warm cache) | 14.4 ms (measured ~6.2 ms) |
| `files/keystroke_scope_1m` | `Core::search` in the files scope until its block, 1 M index | 11.9 ms (measured ~7.9 ms) |
| `files/keystroke_scope_1m_hidden_root` | the same with a second root marked unreachable | 11.9 ms, the plain number (measured ~8.0 ms) |
| `files/keystroke_root_1m` | a root query with 1000 apps and the 1 M index until its second block | 16.0 ms (measured ~10.7 ms) |
| `files/keystroke_root_1m_hidden_root` | the same with a second root marked unreachable | 16.0 ms, the plain number (measured ~10.6 ms) |
| `files/keystroke_root_short` | a 2-character root query with the same data: the index sits it out | 60.5 µs (measured ~40.3 µs, the same as with no index) |
| `home/build` | one `Core::home` with its block: 300 apps, the built-in commands, 20 quicklinks, 200 frecency stamps, 10 pins, 20 hidden, limit 6, What's New on | 28200 ns (measured ~18.6-19.1 µs) |
| `home/row_actions` | one `Core::row_actions` for a pinned app (the longest list) in a home block of 20 pins and 12 suggestions | 600 ns (measured ~367-380 ns) |
| `home/command_list` | one `Core::command_list` block | 1300 ns (measured ~840-868 ns) |
| `home/row_action_shortcuts` | one `Core::row_action_shortcuts` list block | 3700 ns (measured ~2.42 µs) |
| `plugins/keystroke_scope` | `Core::search` in a plugin scope to the block at the sink, a 500-row reply on a fake host | 24200 ns (measured ~16.1 µs) |
| `plugins/keystroke_scope_bad` | the same in a three-row scope while seven misbehaving plugins run on real Node | 8800 ns (measured ~5.9 µs) |
| `plugins/keystroke_root_10` | a root query over 1000 apps with ten installed plugins' entry rows | 72400 ns (measured ~48.2 µs) |
| `protocol/parse_reply_500` | parsing and checking one 500-row plugin reply line | 1.83 ms (measured ~1.22 ms) |

An entry may also carry a `max_median_ns_windows` limit that applies on Windows instead
(`core/keystroke_apps`, `core/activate_ranked`, `store/open_load_10k`,
`clipboard/keystroke_fts_100k`, `clipboard/browse`, `clipboard/capture_new`, `index/build_1m`,
`index/open_1m`).

The Mac app's budgets are gated by the real-app scenarios (`mac-ui-test`, constants in
`FlashUITests/ShowMeasurement.swift`, the watcher ones in `WatcherCostSteps.swift`, the file-search ones in `FileCostSteps.swift`) and the logic tests, measured on a 16 GB Apple silicon Mac over three runs:

| budget | what it measures | limit | measured (3 runs) |
|---|---|---|---|
| shortcut to window, warm median | posted Option+Space to the display link's `targetTimestamp` of the first frame with the panel, 10 warm shows | 50 ms | 43.4, 46.4, 34.6 ms |
| shortcut to window, warm max | the same, slowest of 10 | 100 ms | 54.6, 47.6, 37.5 ms |
| first show | the first show after `settled` | 150 ms | 91.5, 85.1, 88.4 ms |
| idle CPU | user + system CPU in 10 s with the panel hidden | 50 ms | 4.7, 4.2, 4.6 ms (0 package idle wakeups) |
| footprint | `ri_phys_footprint` after idle | 53 MB | 34.6, 34.6, 34.8 MB |
| 50-cycle growth | footprint after 50 more show, type, hide cycles | 2 MB | 0.7, 0.7, 0.5 MB |
| wake rescan | an unchanged rescan of this Mac's app folders (81 apps), CPU | 50 ms | 9.4, 4.9, 4.8 ms |
| synthetic rescan | 300 bundles, unchanged, median of 5, thread CPU (`FlashKitTests`) | 30 ms | checked in every logic run |
| empty window, warm median | step 1's measure with eight pins and the Suggested rows | 50 ms | 46.8, 49.9, 52.0 ms (0.10 gate runs, 2026-11-26) |
| settings memory | footprint after 5 open/close cycles above the first close | 2 MB | 0.0, 1.1 MB; the first open of a process keeps ~28 MB (reported) |
| idle, watchers on vs off | two helpers that differ only by `--watchers`, same 30 s window, CPU per 10 s (on − off) | 4 ms | 2.3, 2.8, 2.3 ms (on 8.2-8.5, off 5.7-6.0; 60 poll ticks per 30 s; 32.3 MB each) |
| idle wakeups, on vs off | package idle wakeups per second (on − off) | 1 per s | 0.0, -0.1, 0.0 |
| typing cost | Flash CPU per key, 1000 letters 5 ms apart into TextEdit | 100 µs | 67.3, 67.9, 67.9 µs (tap latency, ceiling 1000 µs: the tap list reports 0 µs min, average and max for the listen-only tap, so the step records `tap_latency=unmeasured` instead of a pass) |
| copy, main-thread read | `t_read − t_seen`, 1 MiB text / 5 MB PNG, median of 5 | 4 ms / 5 ms | 2.6, 2.1, 1.6 / 2.8, 2.0, 2.8 ms (those PNG runs used a 4.1 MiB image; with the checked 5.5 MiB one: 2.2, 3.1 ms) |
| copy, PNG total | `t_done − t_seen`, 5 MB PNG | 19 ms | 12.1, 11.8, 13.2 ms on 4.1 MiB; 15.7, 14.8 ms on 5.5 MiB (a 20 MB TIFF: read 9-17 ms, total 437-450 ms, reported) |
| expansion latency | TYPE: last keyword key to the last posted scalar (19 scalars); PASTE: last key to ⌘V, median of 10 | 4 ms / 6 ms | 2.4, 2.0, 2.3 / 3.9, 3.6, 4.0 ms |
| expansion memory | footprint after 100 recorded copies and 100 unrefused expansions, after a warm-up round of 100 copies | 2 MB | 0.1 MB (from 70.9 MB; the old 0.0, 0.0, 0.0 recorded about 6 copies; one run without the warm-up gave -81.9 MB, so a drop over 2 MB is reported as unmeasured) |

Typing to rows is reported only: 49.7, 50.5, 35.4 ms from the first posted key to the first frame with rows.

The Windows app's budgets are gated by the real-app suite (`win-ui-test`, constants in
`Flash.UiTests/RealAppScenarios.cs` and `RealAppScenarios.Budgets.cs`), the system-state steps (`win-ui-system`,
for the package update) and the logic tests, measured on the Windows
PC (Ryzen 5 7500F, 180 Hz) over three full runs of the 0.14 build:

| budget | what it measures | limit | measured (3 runs) |
|---|---|---|---|
| shortcut to window, warm median | QPC before `SendInput(Alt+Space)` to the first `CompositionTarget.Rendered` after the uncloak, 10 warm shows | 6 ms (50 ms ceiling, tightened to ceil(median x 1.5)) | 3.6, 3.3, 3.6 ms |
| shortcut to window, warm max | the same, slowest of 10 | 100 ms | 4.6, 3.6, 10.0 ms |
| first show | the first show after `settled` | 150 ms | 16.4, 12.0, 12.4 ms |
| idle CPU | user + kernel CPU in 10 s with the panel hidden (moves in 15.625 ms steps) | 50 ms | 15.6, 0.0, 0.0 ms |
| footprint | private bytes after idle | 146 MiB (ceil(96.8 x 1.5) from the first baseline) | 102.9, 102.8, 102.6 MiB |
| 50-cycle growth | private bytes after 50 show, type, hide cycles | 2 MiB | 1.31, 1.15, 1.21 MiB |
| rescan | an unchanged rescan of the Start menu's app list (123 apps), the catalog thread's CPU | 50 ms | 0.0, 31.2, 15.6 ms (wall 190-201 ms, reported) |
| synthetic rescan | 300 entries, unchanged, median of 5, thread CPU (`Flash.Kit.Tests`) | 282 us | checked in every logic run |
| package update (`win-ui-system`) | a test package registered, updated and removed: one family read on the catalog thread and patched on the UI thread, core call included; the CPU is both threads' parts (moves in 15.625 ms steps) | 100 ms wall, 50 ms CPU | not yet run in the suite; outside it (console probe, JIT) 1.1-5.2 ms wall |
| synthetic patch | one family patched among 300 entries, 1000 alternating patches, median of 5, thread CPU (`Flash.Kit.Tests`) | 352 us | checked in every logic run |
| busy machine (`win-ui-load`) | warm median and p95 per phase: idle, 12 CPU spinners, memory at the low-memory edge, a 1 GiB copy loop | 50 ms / 60 ms | idle 3.5 / 3.6, cpu 3.1 / 3.6, memory 4.1 / 9.5, disk 4.1 / 9.1 ms |

Typing to rows is reported only: 23.2, 21.4, 22.9 ms from the text change to the first frame with the rows.

The clipboard, snippet, actions panel and settings budgets are constants in
`Flash.UiTests/RealAppScenarios.Watchers.cs`, `RealAppScenarios.Flows.cs` and `RealAppScenarios.Settings.cs`. Each is to be tightened to ceil(median x 1.5) of three full runs, never above its
ceiling; no full run has passed yet, so every limit is still its ceiling:

| budget | what it measures | ceiling | measured (3 runs) |
|---|---|---|---|
| idle, watchers on vs off | two helper instances with one snippet each, CPU summed over six 10 s windows, on minus off | 90 ms | not run yet |
| typing cost | Flash CPU over 3000 typed letters | 100 us per key | not run yet |
| key latency | QPC before `SendInput` to the key thread's `WM_INPUT`, median | 1000 us | not run yet |
| typing delay | QPC before `SendInput` to the test edit's `WM_KEYDOWN`, median of 1000: on minus off, and a 50 ms stalled key thread minus on | 100 us each | not run yet |
| mouse moves | the key thread's CPU over 10 s of mouse moves | 50 ms | not run yet |
| copy read | the clipboard thread's read after the quiet window: 1 MiB text / a 5 MB PNG | 16 / 50 ms | not run yet |
| copy total | the 5 MB PNG from the quiet window's end to the core | 500 ms | not run yet |
| expansion | QPC before the keyword's last key to Flash's Ctrl+V, median of 10 | 20 ms | not run yet |
| copies and expansions | private bytes after 100 copies and 100 expansions | 2 MiB | not run yet |
| settings window | private bytes after five open and close cycles of the settings window | 2 MiB | not run yet |
| actions panel | QPC before `SendInput(Ctrl+K)` to the panel's first `LayoutUpdated`, then the next `CompositionTarget.Rendered` | 50 ms | not run yet |

The index's RAM is a failing budget too: the live heap after opening the 1 M index, building its
view and one search is 27 584 bytes (budget 64 KiB, `[[heap]]` in `budgets.toml`). The names and
ids are not on the heap: the base is a 30.7 MiB file-backed mapping (32 bytes per entry: 12 for the
record, 8 for the path table, 12 for names), paged by the OS, so about 31 MB per million entries;
RSS is reported only.

A counting-allocator test checks that a search allocates per chunk, never per item, also with
ranking data, quicklinks and aliases present; that a file search allocates per chunk and per worker, never per entry; that a calculation costs the same at any number of
apps; that the calculator refuses ordinary words without allocating; that a clipboard search
allocates nothing per clip, in RAM or while FTS rows stream in; that a root keystroke costs the
same with 2000 clips stored; that a root search over snippets allocates per chunk; that a
typed key allocates nothing, expansions and echoes included; that the typo distance allocates
nothing per item; that a short root query costs the same with a large index; that a file change
batch allocates the same whatever its path lengths; and that an activation and its string free
leave no live bytes. The search quality set
(`tests/search`) runs in `just test`, also through the real core with every built-in plugin; any
case that loses its expected first result fails the build, and so do any step of the ranking
replay (`tests/search/replay-v1.toml`), any case of the commands set
(`tests/search/commands-v1.toml`) and any case of the clipboard set
(`tests/search/clipboard-v1.toml`), of the snippet set (`tests/search/snippets-v1.toml`) or of the file set (`tests/search/files-v1.toml`). The root sets run with 2000 clips stored, which proves the
clipboard never leaks into the root list.

## Unsafe code

Only `flash-box`, `flash-ffi`, `flash-index`, `flash-plugin-host` and `flash-shell` may contain `unsafe`; every other crate has
`#![forbid(unsafe_code)]`, enforced by `cargo xtask guards`. `flash-box` denies `unsafe_code` everywhere except
`code` (loading core-verified Wasmtime `.cwasm` artifacts). `flash-shell` denies it everywhere but its Windows-only
`taskbar` and `watchdog` modules (the Win32 shell calls, the heartbeat event and the process wait). `flash-plugin-host` holds it only in its `os` module (the SIGPIPE guard, the
process-group kill and the Windows Job Object calls, plus the test-only OS calls behind its `test-hooks`
feature); the rest of the crate denies it. Every `unsafe` block carries a `// SAFETY:` comment, enforced by clippy's
`undocumented_unsafe_blocks` lint.

## Linux shell (`apps/linux`)

`apps/linux` is a `#![forbid(unsafe_code)]` Rust crate (`flash-linux`) built with GTK4 and `gtk4-layer-shell`, linking `flash-core` and `flash-pages` directly without going through `flash-ffi`.

### Modules

- **Entry, IPC, and panel:** `main.rs`, `cli.rs`, `ipc.rs`, `panel.rs`, `panel_build.rs`, `panel_results.rs`, `panel_outcomes.rs`, `panel_overlays.rs`, `input.rs`, `layout.rs`, `rows.rs`, `block.rs`, `actions.rs`, `actions_panel.rs`, `row_actions_exec.rs`.
- **Hyprland and desktop glue:** `hyprland.rs`, `hypr_events.rs`, `hypr_windows.rs`, `window_ops.rs`, `paste.rs`, `monitor.rs`, `desktop.rs`, `terminal_runner.rs`, `system_cmds.rs`, `hotkeys.rs`, `recorder/`, `capture/`.
- **Data watchers and services:** `clipboard_watch.rs`, `clipboard_preview.rs`, `files_hub.rs`, `file_preview.rs`, `secrets.rs`, `notifications.rs`, `tray.rs`, `audio/`, `devices/`, `media/`, `network_info.rs`, `system/`, `timers_reconciler.rs`.
- **Views, overlays, and features:** `launcher_views.rs`, `page_view.rs`, `form_view.rs`, `grid_view.rs`, `qr_view.rs`, `shell_output_view.rs`, `calc_hero.rs`, `argument_strip.rs`, `confirm_dialog.rs`, `info_overlay.rs`, `clip_overlays.rs`, `overlays/`, `floating/`, `notes/`, `calendar/`, `tools/`, `settings/`, `plugins_ui/`, `integrations/`, `whats_new.rs`, `preview.rs`.
- **Styling and icons:** `tokens.rs`, `theme.rs`, `theme_overlays.rs`, `feature_css.rs`, `fade_mask.rs`, `icons.rs`, `icons_machined.rs`, `qr_media.rs`, `clean_keyboard.rs`, `image_tools.rs`.

### Threads

- **GTK main thread:** owns `PanelApp` in a thread-local `RefCell` (`APP_STATE`). Core and IPC callbacks hop to it via `glib::MainContext::default().invoke`. Re-entrant calls defer with `glib::idle_add_local_once`.
- **`flash-ipc`:** accepts line commands on the Unix control socket and waits up to 2 s for a reply.
- **`flash-ipc-dispatch`:** reads queued IPC commands and posts them to the GTK main thread.
- **`flash-apps-watch`:** debounces XDG `.desktop` directory changes via `notify` and triggers `reload_apps`.
- **Background services:** `clipboard_watch` (Wayland event loop thread), `hypr_events` (socket2 watcher), `hypr_windows` (sync worker), `hotkeys` (sync/portal thread), `files_hub` (indexer/watcher), `monitor` ticker, MPRIS, and short-lived workers via `spawn_worker`.

### Outcome dispatch

`actions::execute` maps each `flash_core::Action` to an `ActionOutcome`. `PanelApp::apply_action_outcome` routes it in order through `handle_system_outcome`, `handle_tool_outcome`, `handle_capture_outcome`, `handle_plugin_outcome`, `handle_integration_outcome`, core panel handlers, and finally `handle_feature_outcome`. `whats_new` renders the release notes from `WhatsNew.md` (or `CHANGELOG.md`) inside `PageView`.

### Layer-shell window

`panel_build.rs` configures the main `gtk4::Window` with `init_layer_shell()`, `Layer::Overlay`, namespace `"flash"`, all four edges anchored, `exclusive_zone(-1)`, and `KeyboardMode::Exclusive` (or `KeyboardMode::None` in `--screenshot` mode). Clicking the backdrop outside the panel hides it.

### IPC socket

`ipc.rs` hashes `data_dir` with FNV-1a 64-bit into `$XDG_RUNTIME_DIR/flash-linux-<hash>.sock` (falling back to `env::temp_dir()`). It enforces single-instance per `data_dir` and handles `toggle`, `show`, `hotkey`, `settings`, `notes`, `calendar`, and `quit`.

### Run-time hotkeys

`hyprland.rs` detects Lua (`eval return type(hl)` on Hyprland 0.57+) versus classic `hyprland.conf` syntax. `hotkeys.rs` reads `j/binds` before binding so user-defined shortcuts are never overwritten, registers instance-prefixed binds at run time (`eval hl.bind(...)` or `keyword bind`), and never writes `~/.config`. Outside Hyprland it attempts `org.freedesktop.portal.GlobalShortcuts` over D-Bus and otherwise instructs the user to bind `flash-linux toggle`.

### Secrets

`secrets.rs` (`SecretServiceHost`) implements `flash_core::cloud::HostServices` over `org.freedesktop.secrets` using `gtk4::gio::DBusConnection` (5 s call timeout). No secret values appear on command lines, in files, or in logs. Proxy configuration is read from `HTTPS_PROXY`, `HTTP_PROXY`, and `NO_PROXY`.

### Capture, OCR, and recording

- `capture/mod.rs` runs `grim` with a 10 s timeout and a 64 MiB output cap.
- `capture/ocr.rs` runs `tesseract` on a worker thread (preferring `tur+eng`), capped at 1 MiB output and 20 s (`fast`) or 30 s (`accurate`).
- `recorder/` uses `org.freedesktop.portal.ScreenCast` over D-Bus, feeding `gst-launch-1.0 pipewiresrc` into `ffmpeg` (MP4 or GIF).

### Helpers and limits

- `plugins_ui::find_box_helper` locates `flash-box` via `FLASH_BOX_HELPER`, beside the binary, or in `lib/` / `../lib/` / `../lib/flash/`.
- `integrations::browsers::find_flash_cli` and `core/flash-core/src/browser_bridge/installer.rs::resolve_flash_cli_binary` also check `../lib/flash/` so packaged `/usr/lib/flash/flash` works for browser Native Messaging.
- `settings_panes` is disabled in `settings/core_config.rs`.
- `clipboard_watch.rs` skips `x-kde-passwordManagerHint` and Flash's own `app.flashlauncher.flash.own` marker; clipboard text and paths are never logged.
- `packaging/arch/flash.service` is disabled by default, bound to `graphical-session.target`, and skips start when `$XDG_CONFIG_HOME/autostart/app.flashlauncher.flash.desktop` exists.
- `dictation/` records 16 kHz mono PCM with `pw-record`, keeps a `whisper-server` on `127.0.0.1` that ends after 300 idle seconds, and falls back to `whisper-cli`. `dictation/models.rs` downloads a model only when the user asks and checks its SHA-1. Hold-to-talk uses a second run-time bind that fires on key release.
- `core/flash-box/src/sandbox.rs` confines the helper before it reads a plugin; `SECURITY.md` lists the rules.
