# Developing Flash

The engineering rules for changing this repo: checks, platform rules, the bridge, tests and budgets.
[CONTRIBUTING.md](CONTRIBUTING.md) covers how to send a change, and [ARCHITECTURE.md](ARCHITECTURE.md) how the
parts fit together.

## Flow

- Work on a topic branch from `main`.
- `just check` must be green before any push; the pre-push hook runs it. Run `just hooks` once per clone.
- See "Checks" below for which command to run when.
- Open a PR, get it reviewed, fix, then squash-merge. One commit per PR on `main`.
- A PR that touches `core/` or `tests/` is merged only after `just check` is green on Windows on its head commit.
  A maintainer on Windows runs it and writes the result and its duration on the PR; a later push needs a new run.

## Checks

Two tiers, nothing in between:

- `just fast` while editing (target under a minute): formats, scans the changed files for pointers to planning notes
  (`cargo xtask docrefs --changed`), checks the design tokens (`cargo xtask tokens --check`, milliseconds) and the Mac
  app's UI values (`cargo xtask ui-values`, milliseconds), then
  clippy on the changed crates and
  nextest on them and every crate that depends on them (`cargo xtask affected` reads the
  uncommitted and untracked paths). Build files (`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
  `core/.cargo/`, `core/xtask/`, `justfile`) or any path it cannot map mean the whole workspace; no
  Rust change means no Rust run. When `apps/mac/Flash` changed (`cargo xtask affected --mac` prints `app`) it
  runs the app's logic tests (`swift test --skip FlashUITests`, about 8 s warm); when `apps/mac/FlashCore` changed
  (`wrapper`) it also runs the whole wrapper suite (about 13 s). It builds the XCFramework first when it is missing
  or flash-ffi or a crate it links (flash-core, flash-search, flash-store, flash-index) changed, inside the mkdir lock named by `FLASH_BENCH_LOCK` only, and fails at once if
  another heavy job holds it. A stale XCFramework from an earlier commit is not detected: `just xcframework` fixes a
  confusing Swift failure in fast. It never runs benches, the real-app tests or tests named `heavy_*`, and runs
  no C# on a Mac.
- On Windows `just fast` also runs the Windows logic tests when `apps/windows/Flash.Kit`, `Flash.App`, the two test
  projects, `Flash.App.slnx`, `design/generated/` or `design/icon/` changed (`cargo xtask affected --windows` prints
  `app`), and the bridge tests too when `Flash.Core`, `Flash.Bridge.Tests` or the shared .NET props changed
  (`wrapper`). It builds the release `flash_ffi.dll` first when it is missing or a core crate changed, only inside
  the mkdir lock named by `FLASH_BENCH_LOCK`, and fails at once naming
  `just win-ffi` when another heavy job holds it. On a Mac it prints the Windows scope and skips it. The logic
  tests take about 4.3 s warm (239 tests).
- `just check` is the full gate: every lint, the planning-note pointer scan of every tracked and new file (`docrefs`), the design-token check (`tokens-check`: valid token files, every
  listed text colour over its contrast minimum, allowed Windows high-contrast pairs, generated files and the Mac app's
  copy current), the Mac app's UI-value scan (`ui-values`), the
  generated-file checks with `header-compile` (the header compiled as C11 and C2x with its sizes pinned),
  `bindings-check` (`cargo xtask gen --check bindings` plus `cargo xtask names`, which compares the exported names in
  Rust, the header and the C# bindings) and `abi-freeze-check` (bridge v1), cargo-deny, the release dependency check, the Windows check, all non-heavy Rust tests
  including `node_*`, `proc_*`, and the scenario players (`[profile.release]` uses thin LTO with 16 codegen units for fast PR iteration; `[profile.dist]` keeps fat LTO and 1 codegen unit for distribution builds), the platform gates, and C#. Heavy 1M-entry tests (`group(=heavy)`, also runnable via `just test-heavy`) and budgeted benches (`just bench` or `FLASH_RUN_BENCH=1`) run in `just release-check` (`FLASH_FORCE_UI=1 FLASH_RELEASE_CHECK=1`). The pre-push hook runs `just check`; a
  push is a milestone.
- `just check`'s order (`_gate`): cheap gates and the known flaky ones first, so a red gate fails in minutes. After one
  xtask build, `_gate` runs `cargo xtask gate-scope` to select a profile on non-`main` PR branches when
  `FLASH_FULL_GATE`, `FLASH_RELEASE_CHECK`, `FLASH_FORCE_UI`, and `FLASH_RUN_BENCH` are all unset and `origin/main` can
  be diffed cleanly (any mixed-surface change, `core/`, `tests/`, `design/`, build file, `main`, detached HEAD, or git
  error falls back to `full`): `plugins-sdk` (only `plugins/` or `sdk/` changed: `fmt-check`, `docrefs`, `guards`,
  `protocol-check`, `sdk-check`, and scoped plugin/SDK Rust clippy + nextest), `mac-only` (only `apps/mac/` changed:
  Mac checks and `mac-app`, reusing an up-to-date XCFramework stamp), `windows-only` (only `apps/windows/` changed:
  Windows and .NET checks and `win-app` on Windows, `dotnet-format-check` and `dotnet-test` elsewhere), or `full`.
  Setting `FLASH_FULL_GATE=1` or running `just release-check` always runs the `full` profile. On `full`, the light
  gates that need no screen (`fmt-check`, `docrefs`, `tokens-check`, `places-check`, `ui-values`, `guards`,
  `header-check`, `bindings-check`, `abi-freeze-check`, `deny`, `windows-check`, `wasm-check`, `protocol-check`,
  `sdk-check`, `dotnet-format-check`, and `swift-format-check` on a Mac)
  run side by side, each into its own log in `<cargo target>/gate-logs/<gate>.log`; a failed one
  prints the end of its log. Then one by one, output on the terminal: `release-deps-check` (it reads cargo's output,
  so nothing runs beside it), `lint`, `test`, the platform's logic tests, `dotnet-test`. Alone and last: the app
  build, the real-app suite, then the benches. In non-release PR `just check` runs (when `FLASH_RELEASE_CHECK`,
  `FLASH_FULL_GATE`, and `FLASH_FORCE_UI` are unset), `mac-app` reuses the debug Swift build (`FLASH_MAC_SWIFT_CONFIG=debug`)
  and caches unchanged compiled `Assets.car` / `AppIcon.icns` outputs while still running every plist, asset, hardened
  runtime, entitlement, and codesign check; direct `just mac-app`, `just mac-ui-os`, `just mac-ui-test`,
  `FLASH_FULL_GATE=1`, and `just release-check` always compile Swift with `-c release` and run full `actool` checks.
  `mac-app` builds `flash-cli` and `flash-box`, and `win-app` also `flash-shell`, in a single Cargo invocation. A table of every gate's wall
  time and result ends the run.
- The platform gates, chosen by the OS `just` runs on: on macOS `swift-format-check`, the
  wrapper tests (`swift-test`), the Mac app's headless logic and real-Core UI flow tests (`mac-test`,
  including `HeadlessUIFlowTests`, zero screen/mouse/keyboard hijack), and the signed app build (`mac-app`);
  the real-OS suite is split into `just mac-ui-os` (27 real-OS / latency / pixel / external-app steps, about
  2-3 minutes, on demand or with `FLASH_FORCE_UI=os`) and the full `just mac-ui-test` (127 steps, about 19
  minutes, run on releases via `just release-check` / `FLASH_FORCE_UI=1`); on Windows `win-format-check` (`dotnet format` of
  `Flash.App.slnx`), `win-test` (the headless logic and UI flow tests), `win-app` (the NativeAOT MSIX, its package checks and the
  development registration), and on demand `win-ui-os` (`FLASH_FORCE_UI=os`, 18 OS-only steps) or `win-ui-test` (`FLASH_FORCE_UI=1` / `just release-check`, full real-app suite); on Linux `linux-lint` (`cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings`), `linux-test` (`cargo test --locked`), and `linux-app` (release build of `flash-linux`, `flash-box`, and `flash`), while macOS `xcodebuild` and Windows `.NET UI` gates are skipped with one clear line. Each machine checks its own platform's app on
  push, and every machine runs all the shared gates. A Windows machine whose `dotnet` on PATH is not the .NET 10 SDK
  sets `FLASH_DOTNET` (and `DOTNET_ROOT`) to the SDK; one where the NativeAOT linker cannot find the build tools by
  itself sets `FLASH_VCVARS` to `vcvars64.bat`. `win-app` refuses to run unless the bench lock is held, so on
  Windows `just check` runs inside it (`mkdir` the lock, run, `rmdir`).
- `win-ui-test` (run via `FLASH_FORCE_UI=1` or `just release-check`; `FLASH_FORCE_UI=os` runs the 18-step `win-ui-os` subset; default `just check` skips it because headless `win-test` covers in-app UI flows) starts the registered Flash package by its app id and takes over the
  keyboard, mouse, clipboard and screen (43 steps): never type, click
  or copy until it ends, because the steps write the clipboard (the user's clipboard is saved first and put back
  after every Flash it started has quit; with Windows clipboard history on, the test copies also enter the local
  Win+V history; the suite's own copies never sync to the cloud clipboard, the copies Flash makes for a step may).
  Its preflights fail, never skip, and name the cause: a locked session, a
  UAC or sign-in prompt in front, an elevated window in front, a remote session, another Flash running in this
  session, a held key, under 2 GB free, or a machine that does not reach 85 % idle within two minutes. The recipe
  reads the "Open Flash at login" task's state before and after the run and fails when the run left it on. It
  then checks that all 43 steps passed, in order, and saves the screenshots of each state to
  `target/win-ui-shots/<run>/`. `FLASH_UI_STEPS_UPTO` and `FLASH_UI_STEPS_ONLY` run part of the suite while working;
  the platform gate fails at once when either is set. `just win-ui-load` (not in `just check`; once before each
  milestone merge, a few minutes) measures shortcut-to-frame under CPU, memory and disk load against the same
  50 ms median and 60 ms p95; `just win-ui-attended` (a person at the PC, before each merge) runs the steps that
  need a person: an elevated window, a tray click, an Explorer restart, a real lock, a user switch, a contrast
  theme, then sign-in launch, keyboard layouts and dead keys, paste after a layout switch, paste into an
  elevated window, password-manager copies, Windows clipboard history, the system commands live, the new
  surfaces in high contrast, Mica with theme and transparency, and keys behind UAC. `just win-ui-system` (not in `just check`; before each merge) switches the light/dark mode while Flash runs, measures the
  panel against each mode's tokens and sets the mode it found back; it also registers, updates and removes a test
  package (no admin rights, developer mode) and checks that each change goes through the per-package update, not
  the full scan, within 100 ms wall and 50 ms CPU (the read and the patch together), that the core took it (the
  app's line is not `result=core-failed`), and that the search for "flash test" then shows the new name and never
  the old one (nothing after the remove), removing the package again when it ends.
- Run `just check` exactly once, at the end of a change, or let the commit and
  push hook run it; never both. A green `just check` stamps the tree id of the files as they are
  (uncommitted edits and new files included, ignored files left out) in
  `$(git rev-parse --git-path flash-check-pass)`, unless a file changed while it ran. Committing
  exactly that content gives the same tree id, so the hook skips it (`already checked: <tree>`).
- On a Mac, default `just check` covers functional UI flows silently via headless `mac-test` (which boots real
  `AppDelegate` + real Rust `Core` in-process with zero window/keyboard/mouse/clipboard hijack) and skips the
  screen-hijacking `mac-ui-test` (`cargo xtask ui-suite` prints `skip default check runs headless mac-test...`).
  Run `just mac-ui-os` (27 steps, about 2-3 minutes, or `FLASH_FORCE_UI=os just check`) to exercise the real
  macOS WindowServer, Carbon hotkeys, `CGEventTap`, Turkish F layout, TextEdit/Finder/Quick Look/AX IPC,
  live codesign/Automation probes, latency budgets and pixel captures on demand. `FLASH_FORCE_UI=1` forces
  the full 127-step `mac-ui-test`; `just release-check` is `just check` with it set, and every release uses
  it. A green real-app run on an unchanged tree stamps that tree in
  `$(git rev-parse --git-path flash-check-ui-pass)` (the Windows suite stamps the same file there when forced).
  The pre-push hook pushes a tag (an annotated one counts as the commit it names) only when the
  real-app suite passed on exactly that tree, otherwise it runs `just release-check`. Path classification and
  justfile item checks for the real-app suite remain in `core/xtask/src/uisuite.rs`.
- A green, stamped `just check` then deletes the build output in `core/target` that it neither used nor wrote: unit
  folders of the workspace crates (`<profile>/build/<crate>/<hash>`) that no gate build names (cargo is asked again
  with JSON messages once everything is built, so nothing compiles; a list without its closing line deletes
  nothing), incremental folders that hold objects or a metadata file no used unit shares (on Unix; one with neither,
  like a clippy test target's, stays, and Windows leaves them all), and older copies of the static library. Registry
  crates, linked folders and anything written since the gate started stay, and nothing outside `core/target` is
  touched (with `CARGO_TARGET_DIR` elsewhere it sweeps nothing). `just sweep` applies the last green check's sweep
  again. Crate variants only `just fast` builds (the scoped clippy) count as unused, so the first `just fast` after a
  check may re-check those crates.
- Reviewers do not build; they read the diff and the gate output.
- Tests that need minutes or a lot of memory (the 1M-entry index tests) are named `heavy_*`;
  `core/.config/nextest.toml` puts them in the `heavy` group, one at a time.
- Tests that start a plugin process are named `node_*` (they run Node; `node_check_*` and `node_harness_*` run the
  CLI and `#flash/testing` harness) or `proc_*` (exec fixtures and script runs); the `node` group runs them one at a
  time, and only `just check` runs them. They and the SDK checks (`sdk-check`: tsc and the runner/helper tests) need
  Node.js 24.12 or newer: the justfile resolves `FLASH_NODE` (default `node`) to an absolute path once, and the gate
  fails when it does not resolve. Run `just sdk-setup` once per clone (one `npm ci`).
- `just mac-ui-os` (27 real-OS steps, about 2-3 minutes) and `just mac-ui-test` (all 127 steps, about 19 minutes;
  run via `just release-check` or manually) launch the built `Flash.app` and take over the keyboard, mouse and screen
  while they run (Quick Look opens briefly): never type or click until they end. They switch between ABC and Turkish F for layout steps (and Flash switches inside one) and write the clipboard; both are restored (the layout also after a crash,
  through a state file, the recipe's exit trap and the next preflight; a killed run may lose the clipboard from before
  it). The terminal that runs them needs the Accessibility-class
  grant (macOS 27.0: System Settings > Privacy & Security > Device Control and Data Access; macOS 27.3 splits this
  setting into "System & App Protection Override" and "Accessibility"; which one covers event taps and posting is not
  documented), and Flash.app needs its own (the `ready` line must read
  `ax=1 post=1`; on 27.0-27.2 switch Flash on in Device Control and Data Access, adding
  `apps/mac/Flash/.build/app/Flash.app` with + if it is missing), the ABC or US keyboard layout, a Turkish F layout
  installed, no secure input (an unlocked screen, no password field, no
  terminal "Secure Keyboard Entry") and no other Flash running (quit it from the menu bar). The preflight fails, it
  never skips, and names the cause; it also needs the terminal allowed to read the clipboard (the suite saves and
  restores it). Each recipe then checks that all expected steps passed, in order, and saves the launcher's look screenshots to
  `target/mac-ui-shots/<run>/`. `FLASH_UI_STEPS_ONLY` (comma-separated step names) runs part of the suite while
  working, straight through `swift test`; both `mac-ui-os` and `mac-ui-test` fail at once when it is set. The paste step needs Flash.app's own
  post-events grant (System Settings > Privacy & Security, the pane the terminal was allowed in: + and pick
  `apps/mac/Flash/.build/app/Flash.app`); the Apple Development signature keeps that grant across rebuilds; the hardened
  runtime does not change it. Both suites
  never run a real system command: Flash runs with `--system-runner record --settings-store memory --secret-store memory --no-login-item`.
- `mac-ui-os` and `mac-ui-test` compile their test bundle first and then wait, as the benches do, for the 1-minute load average
  to fall under 3 (up to two minutes), so its timings never read the earlier gates' load. `just mac-ui-load` (not in
  `just check`; run once before each milestone merge, about 2 minutes, takes over the screen the same way) measures
  shortcut-to-frame under CPU, memory and disk load and fails any phase whose warm median is over 50 ms or whose p95
  is over 60 ms, or that measured nothing.

## Machine limit

- One heavy job at a time (release builds, `just xcframework`, `just mac-app`, `just check`, benches,
  cargo-mutants), each inside the mkdir lock named by `FLASH_BENCH_LOCK` (default `~/Desktop/flash-bench.lock`); parallel heavy
  jobs can exhaust a 16 GB machine.
- Check `df -h /` first (stop below 15 GB free) and `pgrep -fl "cargo|swift-build|xcodebuild|rustc"` for another
  build.
- Kill everything you started when you are done: the app under test, apps a test opened, `swift-build`, `swift-test`.
- Windows: the same one-job rule with the lock in `FLASH_BENCH_LOCK`; heavy jobs there are the release
  `flash_ffi.dll`, `just win-app`, `win-ui-test`, `win-ui-load` and `just check`. Check free space on C: first (stop
  below 20 GB). Run `just` from Git Bash, never PowerShell. After every recipe count the `MSBuild`, `VBCSCompiler`
  and `dotnet` processes left and run `dotnet build-server shutdown`; end only the processes you started (the
  Flash process id the test got, apps the test opened whose id was not there before).

## Mac app

- All UI types are `@MainActor` one by one (no package-wide default isolation). The Carbon handler hops with
  `MainActor.assumeIsolated`; the FSEvents callback copies its paths and hands them to the catalog actor.
- One `Core` per process. A `ResultBlock` is never stored outside `SearchSession`, which holds at most one.
- Never log app names, bundle ids, paths, queries, typed text, combos or icon keys: counts, durations, kinds,
  `OSStatus` numbers and versions only.
- Every Apple API is read in its current docs first (developer.apple.com, the SDK header) and listed in
  the PR; reviewers check the use against those pages.
- The real-app tests never kill or terminate a process they did not start.
- Never run a system command (sleep, lock, restart, shut down, log out, empty trash, eject, volume/media, quit all, show/unhide desktop, toggle hidden files) for real in a test or a
  probe: real-app runs and probes use `--system-runner record --settings-store memory --secret-store memory --no-login-item`, which work
  only with `--timing-file` and record system commands, app actions (`app_action <kind>`), file actions (`file_action <kind>`), settings/shortcuts/obsidian URL opens (`open_url <scheme>`), editor opens (`open_in_app <mode> <count>`), program runs (`program <plugin>`), process ends (`process_end ...`), audio switches (`audio_set ...`), notifications (`notify schedule|remove ...`), and keep-awake assertions (`keep_awake on|off ...`). `--apple-shortcuts-list <file>` (timing mode only) feeds canned list bytes through `flash_test_set_apple_shortcuts_fake` without naming a program or starting `/usr/bin/shortcuts`; `--integration-home <dir>` and `--app-root <dir>` (timing mode only) redirect integration source reads and app discovery to scratch fixtures. Transient status items stay real in the suite, writing `status_item shown|hidden key=<key>` timing lines.
- A row's entry keys are found in its own `flash_row_actions` list, never in an app-side table; the core exposes 244 C exports (225 under the bridge v1 freeze, including `flash_store_schema_version`, `flash_store_prepare_downgrade`, `flash_clip_set_pinned`, `flash_apple_shortcuts_refresh`, `flash_program_run`, `flash_program_cancel`, `flash_processes_set`, `flash_audio_devices_set`, `flash_timer_list`, `flash_timer_edit`, `flash_text_input_set`, `flash_text_input_clear`, the nine `flash_window_*` exports, `flash_item_disable`, `flash_item_enable`, `flash_disabled_list`, `flash_root_sources`, `flash_ranking_forget`, `flash_color_picked`, `flash_open_windows_set`, `flash_query_history`, `flash_snippet_render`, `flash_menu_items_set`, `flash_locale_set`, `flash_link_parse`, `flash_link_item_block`, `flash_link_for`, `flash_lookup_answer`, `flash_lookup_clear`, `flash_calc_history_delete`, `flash_calc_history_clear`, `flash_projects_supply`, `flash_scope_left`, `flash_scope_shown`, `flash_shell_history_clear`, `flash_terminal_open_action`, `flash_secret_fetch`, `flash_passwords_unlock`, `flash_passwords_lock`, `flash_passwords_expire`, `flash_plugin_host_reply`, `flash_plugin_env_set`, `flash_plugin_command_run`, `flash_plugin_row_detail`, `flash_activate_plugin_action`, and the account, sync, calendar, store, rates, notes, and pages exports, plus 19 `flash_test_*` hooks). Row-action kinds 15-41, `FLASH_SHORTCUT_MOD_CONTROL`, `FLASH_ROW_ACTION_FLAG_WHILE_RUNNING`, `FLASH_ROW_ACTION_FLAG_TERTIARY`, media/app/hidden-files commands, Settings panes (`FLASH_CONFIG_FLAG_SETTINGS_PANES`), macOS Apple Shortcuts (`FLASH_CONFIG_FLAG_APPLE_SHORTCUTS`), processes (`FLASH_CONFIG_FLAG_PROCESSES`), audio devices (`FLASH_CONFIG_FLAG_AUDIO_DEVICES`), timers/pomodoro/keep-awake (`FLASH_CONFIG_FLAG_TIMERS`), Selected Text (`FLASH_CONFIG_FLAG_SELECTED_TEXT`), window management commands/layouts (`FLASH_CONFIG_FLAG_WINDOWS`, `FLASH_CONFIG_FLAG_WINDOW_LAYOUTS`), root row controls (`FLASH_CONFIG_FLAG_ROW_CONTROLS`), developer tools (`FLASH_CONFIG_FLAG_DEV_TOOLS`, `FLASH_CONFIG_FLAG_COLOR_PICKER`), Switch Windows (`FLASH_CONFIG_FLAG_OPEN_WINDOWS`), tertiary action marking (`FLASH_CONFIG_FLAG_TERTIARY_KEY`), snippet placeholders (`FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES`), Search Menu Items (`FLASH_CONFIG_FLAG_MENU_ITEMS`), deeplink entries (`FLASH_CONFIG_FLAG_LINK_ENTRIES`), Translate / Define Word (`FLASH_CONFIG_FLAG_LOOKUPS`), Calculator History (`FLASH_CONFIG_FLAG_CALC_HISTORY`), editor projects / Obsidian vaults (`FLASH_CONFIG_FLAG_INTEGRATIONS`), Shell runner (`FLASH_CONFIG_FLAG_SHELL`), Terminals (`FLASH_CONFIG_FLAG_TERMINALS`), Packages (`FLASH_CONFIG_FLAG_PACKAGES`), and Password Managers (`FLASH_CONFIG_FLAG_ONEPASSWORD`, `FLASH_CONFIG_FLAG_BITWARDEN`) sit behind opt-in `FlashConfig.flags` bits (`Core.Features` in Swift, `CoreFeatures` in C#). Under `--system-runner record`, window moves, layout applies, window lists, open-window actions, menu reads, and menu presses touch only windows matching the pid on line 1 and one of the titles on lines 2..N of `--window-test-target-file`; lookups use `RecordedLookups` (canned answers and recorded `lookup show_definition=1`); no test moves or reads a window it did not open, and Flash never sets `AXManualAccessibility` or `AXEnhancedUserInterface` on another app. Process listing uses libproc (`proc_listpids`, `proc_pidinfo`, `proc_pidfdinfo`, `proc_pid_rusage`) behind `ProcessTable`, drops `com.apple.loginwindow`, and is verified on every gate against a real listening socket. `ActionExecutor` is the single place sub-list names and action kinds are routed. The scenario players support `start` flags (`app_actions`, `file_actions`, `clip_actions`, `media_commands`, `app_commands`, `hidden_files_command`, `settings_panes`, `processes`, `audio_devices`, `timers`, `selected_text`, `windows`, `window_layouts`, `row_controls`, `dev_tools`, `color_picker`, `open_windows`, `tertiary_key`, `snippet_templates`, `menu_items`, `link_entries`, `lookups`, `calc_history`, `integrations`) and `integration_home`, `processes_set`, `open_windows_set`, `menu_items_set`, `lookup_answer`, `lookup_clear`, `audio_devices_set`, `timer_list`, `timer_edit`, `clip_set_pinned`, `clip_clear` modes `unpinned`/`unpinned_before`, `search.clip_kinds`, 4-element `sections`, `pick: "plain_text"`, `paste_clip_plain`, `run_program`, `settings_pane`, `apple_shortcut`, `text_input_set`, `text_input_clear`, the `text`, `projects`, and `obsidian` scopes, per-OS `row_actions.actions`, `query_history`, `snippet_render`, `link_parse`, `link_item_block`, `link_for`, `set_clock.at_ms`, `locale_set`, `calc_history_delete`, `calc_history_clear`, and window ops (`window_place`, `window_command_list`, `window_command_add`, `window_command_update`, `window_command_remove`, `window_layout_save`, `window_layout_list`, `window_layout_remove`).
- Never print the signing identity, its hash, the Team ID or the designated requirement (they hold the developer's
  name); `mac-app` checks them without printing.
- Flash.app is signed with the hardened runtime and exactly the entitlements in
  `apps/mac/Flash/Bundle/Flash.entitlements` (today: Apple Events), `true` values only. A new entitlement is added only
  by the milestone that needs it, with its reason at the sign call; `mac-app` fails on any other key, on a missing
  runtime flag and on `get-task-allow`, which notarization rejects.
- Nothing writes into Flash.app after it is signed.
- `lldb` and memory tools that require `get-task-allow` cannot attach to a hardened Flash. To investigate, quit Flash,
  re-sign the built bundle in place (`apps/mac/Flash/.build/app/Flash.app`, same identity) with an added
  `get-task-allow`, inspect it, then run `just mac-app` to restore the normal signature before any gate or daily use.
  The settings memory probe (`FLASH_UI_SETTINGS_PROBE`) needs that re-signed bundle when those tools are refused.
- Posting keys asks for access once per launch at the first paste or lock and then does nothing; there is no copy
  fallback for a paste. With the permission sheet in place (0.11) a missing grant opens the sheet, which prompts for
  the failing check only and opens the pane on a second press.
- `flash_key_typed` is called only on the key thread (`flash.keys`, or main with the fallback monitor), never both.
  Main-thread facts reach it through `KeyLane` atomics; the main thread never calls the core with a key, and the
  key path takes no lock main can hold.
- Never log keys, keywords, snippet text, clip content or source apps; timing lines carry counts and clocks only.
- Never probe Desktop, Documents or Downloads to detect Full Disk Access (that is the prompt); never log
  paths, names, roots, the cursor, event ids or device UUIDs. Every real-app instance runs with
  `--fda-override denied`, which makes no probe call.
- Never stat, list or check an indexed or event path outside `withMaterializationOff`, which turns dataless
  materialization off around each read and restores the thread's policy.
- Every Apple event goes through the Automation channel (`apps/mac/Flash/Sources/FlashKit/Automation/`). Consent reads run on its concurrent queue with a deadline, one call per target and event, and never on the main thread.
- Flash never starts or activates an app to read its consent. It starts an app only to send to it or to ask for it when the user chose a command or pressed Allow…, only an entry the target table marks as starting without a window (today System Events), and always hidden.
- Real-app instances read consent only through `--automation-override`; nothing in a test sends an Apple event or asks for consent.
- Every event Flash posts carries `OwnEventTag.userData`; every pasteboard write of Flash's is marked (a temporary
  paste: transient + own marker, current-host-only) or counted (the restore, with the own marker, current-host-only),
  and the watcher skips both. During a selection copy-route read, the watcher is held from before ⌘C until after the
  immediate marked restore so it never sees the target app's temporary copy.
- Never log tokens, device or user codes, account addresses, origins, proxy hosts or bypass entries, keychain keys, or response bodies.
- The keychain is reached only through `KeychainSecretStore` and never on the main thread; real-app runs use the memory store unless a step names the `.test` service.
- Logic tests never put a window on screen: hosted windows go through `AppServices.orderWindow`.
- Deployment target: set once in `core/.cargo/config.toml` (`MACOSX_DEPLOYMENT_TARGET = 26.0`), equal to the Swift
  packages' `.macOS(.v26)` and `LSMinimumSystemVersion` in `apps/mac/Flash/Bundle/Info.plist`; change all three
  together. `just mac-app` fails if any object of `libflash_ffi.a` or the app binary has a newer `minos` (otool -l).

## Windows app

- UI state lives on the UI thread; every hop to it goes through `DispatcherQueue.TryEnqueue`, whose `false` after
  shutdown is handled. Workers get immutable inputs and return immutable results.
- One `Core` per process. A `ResultBlock` is never stored outside `SearchSession`, which holds at most one.
- Never log app names, AUMIDs, paths, queries, typed text, combos or icon keys: counts, durations, kinds,
  HRESULTs, Win32 error numbers and versions only.
- Every colour, size, radius, font and spacing value is a token from `design/` (`FlashTokens.xaml` from XAML,
  `FlashTokens.cs` from code). A value the tokens lack is added to `design/tokens` and regenerated with
  `just tokens`, never written inline; `DesignLiteralScanTests` fails on a literal, and the real-app step
  `look_matches_tokens` measures the parts on screen against the tokens.
- Every Windows API (Win32, WinUI, Windows App SDK, shell COM, CsWin32, .NET) is read in its current docs first
  (learn.microsoft.com, the microsoft/* sources) and listed in the PR; reviewers check the use against
  those pages.
- Win32 calls come from CsWin32 (`NativeMethods.txt`), never a hand-written `DllImport`: runtime marshalling is
  off. Under NativeAOT a WinRT object out of a template or event argument may not surface as its projected type:
  use `is` patterns, or set the dependency property, never a cast.
- The real-app tests kill only the processes they started, by the id they got.
- No planning item numbers, section signs or planning-note paths in code, XAML, test names, automation ids or
  log and timing lines.
- Every clipboard call runs on the clipboard thread; `KeyTyped` is called on the key thread only.
- Never log clip content, copy source identities, keys, keywords or snippet text: kinds, size buckets, skip
  reasons and counts only.
- A settings page is added in one place, the page registry (`Flash.App/Settings/Pages/SettingsPages.cs`).
- The app holds no list of commands and no per-row list of actions, and no verbs or footer words: those come from
  the core. The app keeps only the kind label per record kind and the row symbols, keyed by the core's icon
  keys for commands and by record kind for the other rows; `NoAppSideCommandOrActionList` fails on anything else.

## Commits

Conventional commits, checked by `.githooks/commit-msg` with this pattern on the first line:

```
^((feat|fix|perf|refactor|docs|test|build|ci|chore|style|revert)(\([a-z0-9._/-]+\))?!?: .+|Merge .+|(fixup|squash)! .+)$
```

`feat` bumps the minor version, `fix` the patch version; `perf` gets its own changelog section.

## Code rules

- UI colours, sizes, radii and type come from `design/tokens` (see `design/README.md`). An app that reads
  `design/generated/` has no hard-coded UI values: edit the token files and run `just tokens`, never the generated
  files or a literal in the app. The Mac app reads them: its copy of the Swift file
  (`apps/mac/Flash/Sources/FlashKit/Design/FlashTokens.swift`) is written by `just tokens` and checked by
  `tokens-check`, and every colour, font size and weight, size, radius and spacing in `apps/mac/Flash/Sources` goes
  through the adapter in that `Design/` folder (`FlashColor`, `FlashStyle`, `FlashFont`, `FlashTextStyle`,
  `SettingsMetrics`, and `PanelMetrics` in `Launcher/PanelFrame.swift`). `cargo xtask ui-values` (in `just fast` and `just check`) fails on a literal
  colour, system colour or style, text style, system font or font size, font weight, geometry number, layout offset
  or floating-point constant anywhere else, also when the number is wrapped in `CGFloat(...)`, `Double(...)` or
  `Float(...)`. Outside `Design/` it also fails on the adapter's own builders (`FlashFont.font`,
  `FlashTextStyle.make`, `FlashFont.nsWeight`, `FlashFont.swiftUIWeight`) and the generated `FlashThemedColor` type,
  whatever their arguments, on colour literals and mixes, weights built from raw values, a font design by name, symbol
  sizes and colours, `withSize` with a number, `controlSize` set as a property, and aliases of the colour and font
  types; the two font builders are also private, so only the named roles compile outside the adapter. Its allow
  list (`core/xtask/src/uivalues/mod.rs`) holds only non-UI numbers, each with its reason. It
  judges a number by where it stands, not by its type, so a number that reaches the UI through a name that is not a
  metric word as an integer (`let side = 12`, `return 38`, `let w = max(bounds.width, 300)`) and a share or scale of
  a size (`width / 3`, `size * 1.2`) still pass (`known_gaps_pass` pins them): name such a value after what it measures, or better, use
  a token. The panel and the settings sidebar
  keep the system material; tokens colour what sits on it. The Windows app links `FlashTokens.xaml` and `FlashTokens.cs` from
  `design/generated/` (see Windows app above).
- Tests and scenarios run on macOS and Windows: build paths with the OS separator (`${sep}` in scenarios), give
  file events OS-absolute paths, and keep Unix-only APIs (mode bits, symlinks) behind `cfg(unix)` with a Windows
  equivalent rather than a skip. Expected values follow the same rule: a path, root or separator the code spells
  per OS is expected per OS too (`cfg!(windows)` or a helper), never as the Mac spells it.
- Rust: errors are `thiserror` enums, no `anyhow` in the core. No `unwrap`/`expect` outside tests (clippy denies them). In `flash-core`, plain poison-tolerant mutex locks go through `crate::sync::lock` (custom poison recovery like the snippets key-state mutex stays explicit).
- `#![forbid(unsafe_code)]` in every crate except `flash-box`, `flash-ffi`, `flash-index`, `flash-plugin-host` and `flash-shell` (enforced by `cargo xtask guards`). `flash-box` denies `unsafe_code` everywhere except `code` (loading core-verified Wasmtime `.cwasm` artifacts), `flash-shell` everywhere but its Windows-only `taskbar` and `watchdog` modules, and `flash-plugin-host` denies it everywhere but its `os` module: the SIGPIPE guard, the process-group kill and the Windows Job Object calls, plus the test-only OS calls behind its `test-hooks` feature. Every `unsafe` block has a `// SAFETY:` comment (clippy enforces it).
- clippy `all` + `pedantic` with `-D warnings`. Exceptions only as `#[expect(lint, reason = "...")]`; `#[allow]` is denied.
- rustfmt for Rust, `swift format` for Swift (Swift 6 strict concurrency), `dotnet format` for C# (nullable on, warnings as errors, NativeAOT analyzers on).
- Comments explain why, never what. They never point to notes outside the repo (no section signs, no decision numbers, no "see the spec"): state the reason itself (`cargo xtask docrefs` checks it). Same for test names and log lines.
- Never log clipboard contents, snippet names, keywords or text, typed keys, time-zone ids, or place names, not even at debug level. For clips that
  means no text, previews, hashes or hex ids, source apps, file paths or FTS queries; kinds, byte
  sizes and counts are fine. The same goes for file paths, file and folder names, `[files]` roots
  and skip entries, and the index cursor.

## Clean code

Linters and formatters run in the gate. No tool checks the rules below, so a separate rules-and-clean-code review reads every change before it merges. A confirmed finding blocks the merge like a failing test. Old code that breaks a rule is fixed in a cleanup milestone, not copied.

1. **One job per function and type.** If the name needs "and", or the function mixes I/O with decisions, split it. Functions stay under 100 lines in every language (Rust: clippy `too_many_lines`). Nesting deeper than three levels becomes early returns or a named helper.
2. **One home per piece of logic.** The same logic in two places becomes one function before merge. Logic both apps need lives in the core, never as parallel Swift and C# copies; only OS glue is per app.
3. **One responsibility per file.** A source file over 1000 lines is split by responsibility, and a change never pushes a file past it. Generated files (`flash.h`, `NativeMethods.g.cs`) and files that only list test cases are exempt; test support code (players, fakes, helpers) is not.
4. **No dead code.** No unused functions, parameters, fields, settings or branches, no commented-out code, no `TODO`/`FIXME` (open work lives in issues).
5. **Names in domain words.** A name says what the thing is or does: no `data`, `info`, `manager`, `helper`, `util`, `tmp2`. Booleans read as questions (`is_`, `has_`, `can_`). Units are part of the name (`timeout_ms`, `size_bytes`).
6. **Named constants.** Every limit, budget, timeout, size and retry count is a named constant defined in one place, with a why comment there.
7. **Abstractions earn their place.** No trait, protocol, interface or generic with one implementation unless a test double needs it. No wrapper that only forwards, no option nobody sets. More than five parameters become a named struct (frozen v1 C exports keep their signatures; new exports take at most five inputs).
8. **Comments.** The comment rule in Code rules applies; a comment that restates the code is deleted.
9. **Tests check what their name says.** Assert exact expected values (not only "is ok" or "not empty" when the value matters). One behaviour per test. Never sleep to wait for something: wait on the condition with a deadline. Shared test helpers live in one place, not copied between test files.
10. **Follow the local pattern.** Solve a problem the way the crate or file already solves it. A new pattern replaces the old one everywhere or not at all.

## The bridge (C ABI)

- Bridge v1 is frozen (0.8). The frozen copy is `core/flash-ffi/abi/v1/` (`flash.h` and the
  normalized C# declarations in `exports.txt`); `just check` fails on any difference until the copy
  is updated on purpose with `just freeze`, which refuses a change that is not additive. A breaking
  change is bridge v2: a maintainer decision, never a flag.
- Numbers are append-only: status codes, enum values, plugin ids. Never renumber or reuse.
- A struct with a leading `struct_size` only gains fields at its end, and the core reads the known
  prefix; a struct without one never changes. A record read at a `record_size` stride grows through
  a prefix-compatible V2 struct whose first member is the old record (`FlashAppRecordV2`,
  `FlashRowActionRecordV2`), read only when the stride covers it.
- New behaviour gets a new function, never a changed signature or meaning. The approved exceptions, each
  through an additive `just freeze`:
  - 2026-11-26: the clipboard plugin's Alternate pick answers the appended `FLASH_ACTION_KIND_COPY_CLIP = 12`
    instead of `PASTE_CLIP`;
  - 2026-11-28: an app row's Alternate pick answers `FLASH_ACTION_KIND_REVEAL_FILE` with the app's `reveal_path`
    when it has one, and `OPEN_APP` as before when it has none;
  - 2026-11-28: a scan or a root's RESCAN_DIR keeps the entries of a root whose volume cannot be reached, hidden
    from search and from `entries`, for up to 30 consecutive days, and a change below it is skipped and counted,
    instead of emptying it. After 30 days the entries are dropped, and the root is read again when it returns. A
    root whose folder is gone on a mounted volume still empties.
  - 2026-12-10: with plugin views and visuals on, `flash_search` reads up to 16 KiB of query text
    (`QUERY_TEXT_MULTILINE_BYTES`) in a plugin scope whose latest reply for that same command, or a dynamic list
    page whose latest reply, asked for multiline input; every other scope keeps the 1024-byte cut, and the
    matcher still sees at most 1024 bytes. Bytes 1024 to 16384 that are not UTF-8 are now refused in such a
    scope.
- `flash_version` writes the ABI version (`FLASH_ABI_VERSION`, 1 while every v1 rule holds); the crate
  version is `flash_build_version`.
- Result blocks are layout version 2 (a 32-byte header with `block_no`); list blocks stay version 1.
  A layout changes only through a new `layout_version`.
- Every export resets its outs first and again on failure, so a failed call never leaves the app's
  old bytes. The Rust scenario player checks every out with a 0xAA sentinel; Swift and C# check
  `*out_err` on every raw call and the raw search's query number.
- The library exports 244 functions (225 under the bridge v1 freeze in `core/flash-ffi/abi/v1/exports.txt` plus 19 `flash_test_*` hooks; 12 from 0.1; `flash_search`, `flash_activate`, `flash_apps_sync`,
  `flash_apps_changed`, `flash_string_free` from 0.2; `flash_core_flush`, `flash_setting_get`,
  `flash_setting_set`, `flash_setting_describe`, `flash_test_set_clock` from 0.3;
  `flash_quicklink_add`, `flash_quicklink_update`, `flash_quicklink_remove`, `flash_quicklink_list`,
  `flash_alias_add`, `flash_alias_remove`, `flash_alias_list`, `flash_hotkey_set`,
  `flash_hotkey_remove`, `flash_hotkey_list`, `flash_hotkey_fired`, `flash_list_free` from 0.4;
  `flash_clipboard_changed`, `flash_clip_get`, `flash_clip_delete`, `flash_clip_clear`,
  `flash_test_set_clip_mirror_cap` from 0.5; `flash_ranking_clear`, `flash_shortcuts_dangling`
  from 0.5.1; `flash_snippet_add`, `flash_snippet_update`, `flash_snippet_remove`,
  `flash_snippet_list`, `flash_key_typed` from 0.6; `flash_index_scan`, `flash_files_changed`,
  `flash_index_status` from 0.7; `flash_build_version` from 0.8, when `flash_version` became the ABI
  version; `flash_home`, `flash_row_item_key`, `flash_pin_set`, `flash_pin_remove`, `flash_pin_list`,
  `flash_suggestion_hide`, `flash_suggestion_unhide_all` from 0.10; `flash_command_list`,
  `flash_row_actions` from 0.11.1; `flash_files_set_blocked`, `flash_index_set_priority` from 0.12;
  `flash_row_action_shortcuts` from 0.12.1; `flash_index_roots` from 0.12.2; `flash_block_sections`,
  `flash_fallback_list`, `flash_fallback_edit` from 0.12.3; `flash_plugin_install`, `flash_plugin_remove`,
  `flash_plugin_set_enabled`, `flash_plugin_list` from plugin-1; `flash_scripts_install` from plugin-1.1; `flash_plugin_install_box` from plugin-2; `flash_clip_set_pinned` from base-1+; `flash_apple_shortcuts_refresh`, `flash_program_run`, `flash_program_cancel` and `flash_test_set_apple_shortcuts_fake` from base-5+). No `flash_test_*` hook or launch flag names a program to execute.
- A core behaviour an older app cannot perform is opt-in through `FlashConfig.flags` (0.12.3: the fallback rows
  and the seeded web searches); an app that has not adopted a bit never gets rows whose action it cannot perform.
  Exception: installed local plugins and script folders (`[plugins] entries` and `[plugins] scripts`) are not opt-in:
  a `[plugins]` edit is a developer act, and the C# wrapper passes unknown record, action and event kinds through.
- List blocks (the quicklink, alias, hotkey, snippet and pin lists, one clip, the command list, a
  row's action list, the row-action shortcut list, the index root list, the fallback list and the plugin list) are freed with `flash_list_free`, result blocks with `flash_results_free`;
  never cross them.
- The app hands the core its host services (`FlashHostServices`): the keychain and the OS proxy settings. The core calls them only on its cloud thread (except `flash_test_host_services_roundtrip`). A callback may block and never calls back into the core. `flash_core_free` waits for a running host call, never for the network. Account calls (`flash_account_get`, `flash_account_sign_in`, `flash_account_sign_out`, `flash_account_refresh`, and `flash_test_host_services_roundtrip`) are part of the 244 exports (225 under the bridge v1 freeze plus 19 `flash_test_*` hooks).
- Event payloads other than result blocks (settings changed, background errors, account changes) are borrowed for
  the callback only: wrappers copy them inside the callback, before any thread hop, and never free them.
- After any change in `core/flash-ffi`, run `just gen`, then `just freeze` for an additive change,
  and commit `flash.h`, `NativeMethods.g.cs` and `abi/v1/`. `just check` fails if they are stale, if
  the exported names differ between Rust, the header and C#, or if the bridge left the frozen copy.
- `flash_test_*` functions are test hooks: unstable and outside any compatibility promise and the
  freeze.

## Scenarios

- `tests/scenarios/*.json` (format in `tests/scenarios/README.md`) are played by three players: Rust
  (`core/flash-ffi/tests/scenarios.rs`, over the `extern "C"` exports), Swift
  (`ScenarioTests.swift`) and C# (`ScenarioTests.cs`), through the wrappers.
- Who plays what is derived, never declared: a scenario with a `fault` step is Rust-only, every other
  runs in all three. A bridge-playable scenario is never Rust-only.
- Fault scenarios tamper only between `free` and `start`, except the two live kinds
  (`snapshot_copy` after a flush, `chmod` under the tree root).
- Scenarios are never edited to make code pass; new ones carry `review: true` until a maintainer has
  reviewed them. `scenario_names_are_the_pinned_list` pins the names and classes.
- Scenarios that need flash-core internals are Rust unit tests in `flash-core/src/e2e_tests.rs`.
- 0.10 ops: `home` (expects `sections`), `row_item_key`, `pin_set`, `pin_remove`, `pin_list`, `suggestion_hide`,
  `suggestion_unhide_all`; the action name `flash_command`.
- Action kinds run to `search_list` (13), the fallback rows' list search (its `arg` is the list name, an LF, the
  text). `actions.json` holds the
  `row_actions`, `command_list` and `row_action_shortcuts` scenarios.
- 0.11.1 ops: `row_actions` (expects `actions`, one `[kind, pick, key, modifiers, flags]` per entry; titles
  and footers are per OS and never compared) and `command_list` (expects `keys`, `count`).
- 0.12.1: the op `row_action_shortcuts` (expects `shortcuts`, `[key, modifiers]` pairs the list must hold; combos
  are per OS and never compared), and the app record field `reveal_path` (absent or empty: no reveal entry).
- 0.12.2: the op `index_roots` (expects `roots`, one `[path, state]` pair per root in config order; states
  `unread`, `read`, `unreachable`, `missing`, `blocked`, `expired`) and the flag name `unreachable` in
  `index_status.flags` and `wait_event` matches.
- 0.12.3: `start` takes `fallbacks` and `seed_web_searches`; `search` expects `sections` (`[results, files,
  fallbacks]`); `home` takes `fill_rows` and its `sections` an optional `commands`; the op `fallback_list` (expects
  `fallback_entries`, `[item_key, hidden]` pairs); the op `fallback_edit` (`item_key`, `edit` = `move`, `remove` or
  `add`, and `position` for a move); the area `fallbacks`.
- plugin-1: the ops `plugin_install` (`fixture`: a folder under `tests/scenarios/plugins/`, joined with the OS
  separator), `plugin_list` (expects `plugins`, `[id, state, flags]` triples), `plugin_set_enabled` (`key`,
  `value`) and `plugin_remove` (`key`); `search` takes `plugin` with the scope `plugin`; the area `plugins`. No
  scenario starts a plugin process, so all three players run them without Node.
- plugin-1.1: the op `scripts_install` (`fixture`: a folder under `tests/scenarios/scripts/`, joined with the OS
  separator); the area `scripts`; the CLI binary `flash` (`flash-cli`, bundled at `Contents/Helpers/flash` in
  `Flash.app`) provides `flash check` (backed by `flash-plugin-check`) and `flash harness` (used by `#flash/testing`).
- Tests use `flash_testkit::Scratch` (or `FlashTestSupport.Scratch` in Swift and `Scratch` in C#) for every folder they create;
  nothing else creates test folders.

## Performance budgets

- Every hot path gets a criterion benchmark and a budget in `tests/budgets/budgets.toml`.
- A new budget is the first measured median x 1.5, rounded up to 100 ns. Budgets never get looser.
- `just bench` also compares against a per-machine baseline (`tests/budgets/baseline.local.toml`, not committed) with 15% tolerance. Rewrite it only on purpose with `just bench-rebaseline`.
- A miss is measured once more before the gate fails, and only the missed ids: `cargo xtask budgets`
  writes them to `budget-misses.txt` in the cargo target dir (`core/target` by default), `cargo xtask budgets --retry` deletes their
  estimates and prints the anchored filter, and the final check reads every id again.
- Cases accepted in 0.5.1, each with its measured cause in `budgets.toml`: the local baselines of
  `core/keystroke_*` (feature cost since 0.2) and of `settings/parse_4k` (reading TOML through
  toml_edit) were rewritten. In 0.7 a new committed `settings/parse_4k` number was set when
  its input gained the real `[files]` section. This records those cases; it is not a standing
  permission.
- If a benchmark is noisy, raise its measurement time in code; never raise the tolerance.
- Heap budgets live in `[[heap]]` tables of `budgets.toml`, checked by the test that measures them
  (`flash-index/tests/heap.rs`): the first measurement x 1.5, rounded up to 64 KiB, never loosened.

## Dependencies

- Use mature crates; pin very young ones to an exact version (`=x.y.z`) and name a fallback.
- `cargo deny check` runs in `just check` (advisories, licences, duplicate versions, sources).
  BSL-1.0 is on the general licence allow list.
- TOML in shipped code is `toml_edit` only; `toml` 0.9 lives only in xtask (cbindgen's own).
- Logging is `tracing` + `tracing-core` with our own writer: never add tracing-subscriber or
  tracing-appender. `just release-deps-check` enforces both rules.

### Pinned dependencies and fallbacks

| crate | pin | fallback |
|---|---|---|
| frizbee | `=0.13.0` | version 0.12.0 (API not verified, not a guaranteed drop-in). The real matcher fallback is nucleo-matcher behind `--features nucleo`. |
| nucleo-matcher | `=0.3.1` | comparison only; never in release builds |
| rusqlite_migration | `=2.9.0` | 2.8.0 together with rusqlite 0.42.0 |
| notify + notify-debouncer-full | `=9.0.0` / `=0.8.0` | 8.2.2 + 0.7.0 together (8.2.2 also drops xxhash-rust) |
| toml_edit | 0.25.20 | 0.24.1, the version before |
| jiff | `=1.1.0` | `tz-rs` over `jiff-tzdb` data (all engine calls live in `zones.rs`) |
| jiff-tzdb | `=1.0.0` | stays under `tz-rs` |

memmap2 (0.9.12) and bytemuck (1.25.2, default features only, no `derive`) are not pinned: they are mature.

The file index's folder walk is our own (`flash-index/src/walk.rs`, `std::fs` and a few threads); no
walker crate.

Swapping the default matcher is a maintainer decision: it is the `DefaultMatcher` alias in `core/flash-search/src/matcher/mod.rs`.

## Features

- `lint` and `test` run with `--all-features`, so the nucleo comparison code is checked and tested.
- Release builds (the XCFramework, the C# test library, the budgeted benches) use no features.
  `just release-deps-check` fails if nucleo-matcher reaches the flash-ffi dependency tree.

## Plugins

- A plugin never calls the OS: it returns an action and the app performs it.
- `search` allocates nothing per item (one buffer per ~2048-key chunk at most) and checks
  `out.cancelled()` at least once per chunk.
- Never log query text or item text.
- A plugin whose items have no stable id (the calculator) returns `learns() == false`.
- A plugin declares its home scope (`scope()`) and may answer in more (`answers_in`, as files does
  in the root list and its own scope); a query never runs a plugin that does not answer in its scope.
- A `FastThenSlow` plugin does no disk work in `search`: disk reads belong in `search_slow`.
- Long texts are matched by plain substring, not fuzzily: frizbee sends a key over 1024 bytes to its
  greedy path, which allocates per matched item. The clipboard's fuzzy fallback sees only each
  key's first 256 bytes.
- FTS5 queries are built only by the clipboard query builder, which quotes every atom; never paste
  query text into an FTS5 `MATCH` yourself.
- Row text that depends on the query goes into the row scratch, never into a per-query `Arc`.
- Never log calculator input, quicklink names, URLs or arguments, aliases or combos.
- A plugin that must not run for a query (too short, no data) says so in `runs_for`; it then costs
  one call per query and adds no block.
- A per-scope row limit (`row_cap`) is the core's sink cap, never a cut inside the plugin, so the
  shared rank order still decides which rows stay.
- Local plugins run as processes behind `flash-plugin-host`. Only a plugin's writer thread writes
  its pipe; nothing on the search thread, an app thread or the key path spawns a plugin, waits for
  one or touches a pipe; the supervisor never blocks (no file read, hash, child wait or Node
  discovery on it); no host lock is held across I/O, and `HostEvents` are never called under one.
  Plugin stderr and `log` lines never enter Flash's log; Flash's log names a plugin only by its
  index, never its id, name, folder, keyword, query, row text or action argument.
- Flash runs a short-lived program only through `flash_plugin_host::run`: an absolute path from a code constant, an argument list, no shell, no PATH lookup, a deadline, tree kill on timeout/stop/cap, and in-memory capture through a socket pair (unix) or pipe (Windows), never a file. Plugin scripts keep the supervisor's own run.

## File index

- A change of the file format bumps `format_version`; an old format is never read, it is deleted
  and rebuilt.
- Every read from the map is bounds-checked. The only unsafe code in flash-index is the map, the
  hand-written `Pod`/`Zeroable` impls of `Record`, the heap test's allocator, the thread-policy
  calls of `qos.rs` (QoS class and the no-download policy for cloud files) and the volume calls of
  `volume.rs` (`GetVolumePathNameW` and `GetVolumeNameForVolumeMountPointW` on Windows).
- The app sends Created and RescanDir only for paths present on disk and Removed for missing ones, with one
  exception: a RescanDir naming a root goes out whether or not the root is there, so the core looks at it again.
  Nothing is ever statted or walked at or below a blocked path (`flash_files_set_blocked`), below a root that is
  unreachable or expired, below a skip name, a hidden folder or a package, or outside the roots.
- A root's state (`flash_index_roots`) lives in `<index>/files.roots`, written through the `roots.rs` codec only;
  the core probes a root only on a full scan and on a RESCAN_DIR that names it, never at load, on a search or
  for the 30-day check.
- Tests never use `~` or a protected folder as a root; real-app roots live under `$TMPDIR` in the
  unresolved `/var` spelling, and a timing-mode Flash scans only with `--files on` and roots there.
- Ids are canonical (roots first, then breadth-first by name, so `parent < id`): never write a
  base by hand, always through `Builder`.
- Tests and benches never scan real folders: they pass temp roots (config.toml, `setSetting` or
  `CoreConfig::home_dir`) under the build output. Exception: the macOS-gated Settings panes test reads `/System/Library/ExtensionKit/Extensions` read-only (OS bundles only, never a user folder).
- Applying a change batch must stay idempotent: the OS replays from older cursors.
- A run of folder rescans shares one kill pass; a repeated walk of a folder already walked in the run is skipped,
  never a root look.
- The app's own path reads go through `withMaterializationOff`, which turns dataless materialization off around each
  read and restores the thread's policy.
- The indexer thread never calls the app; it posts notices like the writer.

## Snippets and keys

- `flash_key_typed` is the hottest path: no allocation, no lock other than the snippets plugin's
  key-state mutex, no I/O, no logging. Never add a lock or a writer send to it; it reads the
  `is_closing` atomic instead of the workers lock.
- The keyword rules, the conflict rule and the paste rule live in `core/flash-search/src/keyword.rs` only.
- The expansion text is borrowed by the app until the next `flash_key_typed` on that core: the
  plugin pins the snippet's own `Arc<str>` until then, so never hand out a copy or drop the pin early.
- A snippet's placeholders are rendered by `flash_snippet_render`, never on the key path; the key path only marks a template expansion.

## Calculator

- The grammar caps (nesting depth 32, 256 tokens) must never be removed: a stack overflow is not
  caught by `catch_unwind` and would take the host app down.
- A calculation requires an operator (including `x`/`X` between numeric operands), a conversion
  word, a percent helper, or a base literal, and a complete parse; a bare quantity (`5 km`, `3d`)
  is not a calculation. The precheck's first test never changes so non-calc queries stay on the
  fast byte-scan path.

## Search

- The whole-word rule and the typo distance live in the flash-search ranking layer and apply to
  every name plugin; never patch the order of one app.

## Search quality set

- Cases change only by maintainer decision (as "word" did in 0.5.1).
- `tests/search/cases-v1.toml` cases are never edited to make code pass. Fix the code, or raise
  the case with the maintainers. `tests/search/commands-v1.toml` (calculator, commands,
  quicklinks and aliases through the core), `tests/search/clipboard-v1.toml` (clipboard
  history through the core) and `tests/search/snippets-v1.toml` (snippet streams and root rows
  through the core) follow the same rule. So does `tests/search/files-v1.toml` (file names
  through the core, over a tree it lays out under the build output).
- New cases are added with `review = true` until a maintainer has reviewed them.

## Storage

- A row that cannot be read (text that is not UTF-8) is skipped, counted and reported once at
  start; it is never fatal and never deleted.

- Migrations are append-only (a golden test fails when an existing step's SQL changes) and each
  step names the plugin that owns its tables. A schema change is a new step at the end.
- All writes go through the writer thread; nothing else opens flash.db for writing.
- The database lives in `db/` inside the data folder. Nothing that writes often may live at the
  data-folder root: the config watcher watches it.
- Clipboard side files (`images/`, `rich/`) are written before their row and deleted after it;
  orphans belong to the start-up sweep, never to ad-hoc cleanup.
- Tests use `flush` (`flash_core_flush` across the bridge), never sleeps, to wait for the disk.
- Time comes from the core clock: `CoreConfig::clock` in Rust tests, `flash_test_set_clock` in
  bridge tests (only at or after the real time, because the next start prunes on the real clock).

## Settings

- A new setting needs a descriptor (kind, default, doc) in its plugin's schema; the core checks
  kinds and rules before the plugin sees a value.
- A typed edit drops the commented default line of the key it writes.
- A plugin that reads its settings gets them through `SettingsChanged` as the core's own `Value`
  type.
- Never log setting values, picks or item keys; key paths, line numbers and counts are fine.

## Ranking replay

- `tests/search/replay-v1.toml` scenarios are never edited to make code pass. New ones get
  `review = true` until a maintainer has reviewed them.

## Shared types (flash-types)

- `core/flash-types` holds the wire types the apps and the flash cloud share: the API version (`API_VERSION`), the
  error codes (`ErrorCode`) and the error body (`ErrorBody`, RFC 9457 problem details sent as
  `application/problem+json` with a `code` member and an optional `field` member), the account and sign-in bodies
  (`account`, `auth`) and the apps' OAuth device sign-in (`oauth`, whose errors are RFC 6749 JSON, not problem
  details). The cloud pins it by tag as a git dependency.
- Error code wire names and codes are append-only: never renamed, removed or reused; a new code goes at the end of
  `ErrorCode::ALL` and of the list `error_codes_are_append_only` pins. Inside API 1.x only additions happen.
- A breaking wire change (a rename, a removal, a reused name, a changed meaning) is API 2.0 and a maintainer decision.
- Every outcome enum (tagged by a `status` member) and every code or kind enum has an `Unknown` variant that names
  newer than the crate decode to (`#[serde(other)]`, never serialized), so an older app survives a newer server.
  Clients handle `Unknown` everywhere; request types ignore members they do not know.
- Response types are `#[non_exhaustive]` and built through constructors.
- A type that carries a password, code, token or seed implements `Debug` by hand and prints that member as `***`;
  `no_secret_reaches_debug` lists every such type, and a new one joins the list.
- Releases are tagged `types-vX.Y.Z`, equal to the crate's own `package.version` (not the app's), on a `main`
  commit. A tag is never moved or deleted. App tags start with `v` and `cliff.toml`'s anchored `tag_pattern`
  reads only those, so the `types-v*` stream never enters the app changelog.
- serde is its only dependency (serde_json for its tests), with one exception: the optional `openapi` feature
  derives utoipa's `ToSchema` (utoipa pinned `=6.0.0`, the cloud's pin) for the cloud's API document. Only the
  cloud enables it; no flash crate does, so the apps never link utoipa. Its tree is still in `core/Cargo.lock` and
  in the deny graph, which checks every feature. It inherits `license = "MIT"` from the workspace.
- The cloud site builds it for the browser, so `just check` runs
  `cargo check --target wasm32-unknown-unknown -p flash-types` (`wasm-check`), and the toolchain lists the wasm32
  target. `flash-core` depends on `flash-types` (`features = ["signed-index"]`); `release-deps-check` keeps `utoipa` out of `flash-ffi`'s tree.

## Cloud origins

- A build from source has no production server. `core/flash-core/src/cloud/origin.rs` reads `FLASH_CLOUD_ORIGIN`
  (the website, and the API and store unless `FLASH_CLOUD_API_ORIGIN` or `FLASH_CLOUD_STORE_ORIGIN` name their own
  hosts) at compile time; only official release builds set it. A value that is not a plain `https` origin leaves
  the build offline, so a release runs `just release-check` with the variables set: `this_build_origins_resolve_when_given`
  fails on such a value. Without it the account, sync and store features stay off unless developer mode's
  `[cloud] origin` names a development server.
- Cargo rebuilds `flash-core` when the variable changes, but the staleness checks of `just fast` look only at
  changed files: after changing it, rebuild the library yourself (`just xcframework` or `just win-ffi`).

## Linux app

- `apps/linux` is its own Cargo workspace (`flash-linux`, GTK4 + `gtk4-layer-shell`) with direct path dependencies on `core/flash-core` and `core/flash-pages`.
- Build release binaries (`flash-linux`, `flash-box`, and `flash`) with `just linux-app`.
- Build the Arch Linux package into `<cargo target>/arch` with `just linux-package` (runs `makepkg -f` against `packaging/arch/PKGBUILD` from the local checkout with `--locked`).
- Run Linux lint and unit tests with `just linux-lint` and `just linux-test`.
- On Linux, `just fast` runs `linux-lint` and `linux-test` whenever `apps/linux/` (`cargo xtask affected --linux`) or the Rust core changes. On macOS and Windows it skips the Linux scope with one line.
- On Linux, `just check` runs the `linux-only` profile (`cargo xtask gate-scope`) when only `apps/linux/` changed, or includes `linux-lint`, `linux-test`, and `linux-app` in `full`. Gates that cannot run on Linux (`xcodebuild` and Windows `.NET UI`) print one clear skip line and are never skipped silently.

### Picture modes

All picture and host modes require `--monitor <connector>` so they never take focus from an unrelated monitor:

- `--screenshot <file.png> --monitor <connector> [--backdrop <image>] [--query <text>] [--appearance <dark|light>] [--work-area <WxH>] [--canvas <WxH>]`: maps the window with `KeyboardMode::None`, renders the launcher, saves the PNG, and exits.
- `--preview <scene> --monitor <connector> [--appearance <dark|light>]`: maps the layer-shell panel with synthetic data in `--data-dir` without taking focus and closes after 3 seconds.
- `--settings-host --monitor <connector> [--settings-page <slug>] [--appearance <dark|light>] [--accent <name>] [--settings-size <WxH>]`
- `--notes-host --monitor <connector> [--notes-tab <notes|tasks>] [--notes-sample] [--appearance <dark|light>]`
- `--calendar-host --monitor <connector> [--calendar-view <day|5days|week>] [--calendar-inspector] [--calendar-sample] [--appearance <dark|light>]`
- `--float-host <checklist|clock|timer> --monitor <connector> [--appearance <dark|light>]`
