# Concepts

## Where rows appear

The root list shows one entry row per installed plugin: its name, its keyword and its icon.
Typing the keyword ranks it first; Enter (or the keyword, a space and some text) opens the
plugin's own scope, where every keystroke goes to the plugin. A plugin's rows never appear in the
root list.

## Lifecycle

1. The process starts when its keyword is typed or its scope gets a query, never at Flash's start.
2. `start(settings, ctx)` runs once. A throw there stops the plugin.
3. `query(text, ctx)` runs for each text; the newest text wins. When the user types on, the
   older call's `ctx.signal` is aborted; give up early when it is.
4. `action(row, act, ctx)` runs a row's `run` action.
5. After 60 seconds without a query or an action, `shutdown()` runs and the process exits. The
   next query starts it again.

A plugin that crashes three times in five minutes stays stopped until it is turned on again or
Flash restarts. Crashing means exiting by itself, missing a deadline, or breaking the protocol.

## `plugin.json`

<!-- flash:table fields PluginManifest -->
| Field | Type | Required | Meaning |
|---|---|---|---|
| `api` | `string` | yes | The lowest plugin API it needs, `"1.0"`. |
| `author` | `string` | no | At most 64 bytes. |
| `commands` | `CommandSpec[]` | no | Multi-command declarations (at most 32). |
| `description` | `string` | no | At most 256 bytes. |
| `exec` | `ExecPaths \| null` | no | The program per OS, inside the folder; a missing key means no build for that OS. |
| `icon` | `string \| null` | no | A PNG inside the folder. |
| `id` | `string` | yes | `author/name`, each part `[a-z0-9][a-z0-9-]{0,31}`. |
| `instant` | `boolean` | no | When true, typing `<keyword><space>` in the root launcher enters the plugin scope immediately
without pressing Enter (opt-in for read-only instant commands only). |
| `keyword` | `string \| null` | no | 1-16 letters, digits or `-`; typed in the root list it ranks the plugin first. |
| `main` | `string \| null` | no | A `.ts`, `.mts` or `.mjs` file inside the folder, run by Node. |
| `menuBar` | `MenuBar \| null` | no | Optional menu-bar (macOS) or tray (Windows) item declaration. |
| `name` | `string` | yes | 1-64 bytes. |
| `oauth` | `ManifestOAuth \| null` | no | Optional OAuth sign-in declaration. |
| `permissions` | `Permissions \| null` | no | What it reaches; informational for local plugins. |
| `platforms` | `array \| null` | no | Optional OS restriction (`"macos"`, `"windows"`); absent means both. |
| `runtime` | `Runtime \| null` | no | `"node"`, together with `main`; or leave it out and give `exec`. |
| `settings` | `Setting[]` | no | Its settings; their defaults are sent in `start`. |
| `version` | `string` | yes | 1-32 bytes. |
| `window` | `WindowPreset \| null` | no | Optional responsive launcher window size preset (`default`, `studio`, or `browser`). |
<!-- /flash:table -->

Every path is relative, inside the folder, and may not leave it through a link.

## Settings

Each entry is `{key, type, title, default?, choices?}` with `type` one of `text`, `secret`,
`number`, `toggle` or `choice` (`choice` needs `choices`). The defaults reach `start` as
`settings`.

## Rows and actions

A row has an `id` (stable for the same item, unique in the reply), a `title`, and optionally a
`subtitle`, an `accessory` and `actions`. Enter runs the first action, the primary modifier with
Enter the second, and the action list shows all of them. A bad row or action is dropped on its own,
never the whole reply.

<!-- flash:table variants Action -->
| Kind | Fields | Meaning |
|---|---|---|
| `openUrl` | `confirm`, `destructive`, `icon`, `section`, `shortcut`, `target`, `title`, `url` | Opens an http, https or mailto URL of at most 8 KiB. |
| `openFile` | `confirm`, `destructive`, `icon`, `path`, `section`, `shortcut`, `title` | Opens an absolute path of at most 4096 bytes. |
| `revealFile` | `confirm`, `destructive`, `icon`, `path`, `section`, `shortcut`, `title` | Shows a path in Finder or File Explorer (absolute for local plugins, relative files path
for box plugins). |
| `copyImage` | `confirm`, `destructive`, `icon`, `path`, `section`, `shortcut`, `title` | Copies an image file (PNG, GIF or JPEG) to the clipboard. |
| `copyFile` | `confirm`, `destructive`, `icon`, `path`, `section`, `shortcut`, `title` | Copies a file reference to the clipboard. |
| `copyText` | `confirm`, `destructive`, `icon`, `section`, `shortcut`, `text`, `title` | Copies at most 256 KiB of text. |
| `pasteText` | `confirm`, `destructive`, `icon`, `section`, `shortcut`, `text`, `title` | Pastes at most 256 KiB of text into the front app. |
| `setQuery` | `confirm`, `destructive`, `icon`, `section`, `shortcut`, `text`, `title` | Replaces the search text in the plugin's scope (at most 1024 bytes) and searches it. |
| `run` | `confirm`, `data`, `destructive`, `icon`, `id`, `section`, `shortcut`, `title` | Asks the plugin to perform it (`action`); the panel stays. |
| `openSettings` | `confirm`, `destructive`, `icon`, `section`, `shortcut`, `title` | Opens Flash's Settings window at this plugin's own page. |
| `push` | `confirm`, `destructive`, `icon`, `section`, `shortcut`, `title`, `view` | Pushes a page onto the plugin's page stack; the panel stays open. |
| `saveFile` | `confirm`, `destructive`, `icon`, `name`, `path`, `section`, `shortcut`, `title` | Opens the system save dialog for a file and marks the saved copy as downloaded. |
<!-- /flash:table -->

### Opening pages in Flash

Set `"target": "panel"` on an `openUrl` action (both in query rows and in `then` follow-ups) to open
the page inside Flash's embedded web panel instead of the system browser. This action accepts
`https://` URLs without userinfo (local plugins may also use plain `http://` for local addresses
such as `localhost`, unqualified names, `.local`, and loopback or private IP addresses). Once a page is
open in the panel, `⌘↵` (macOS) or `Ctrl+Enter` (Windows) opens it in the system browser; to offer
a browser fallback directly on a list row, include a second `openUrl` action with `"target":
"browser"`. On platforms without the embedded web panel enabled, Flash falls back to opening the
URL in the system browser.

## Deadlines and limits

A query must answer within 1 second. The runner tells Flash `loading` by itself after 50 ms, so a
live plugin gets up to 10 seconds; a plugin stuck in a CPU loop cannot send it and is stopped at
1 second. Past its wait a request is cancelled, then the process is stopped if it stays silent.
A failed query is asked once more, quietly, then shows no rows.

<!-- flash:table limits author -->
| Limit | Value | Meaning |
|---|---|---|
| Startup timeout | 3 s | Spawn to `start` reply |
| Soft query deadline | 1 s | Query to rows or `loading` |
| Loading query cap | 10 s | Query after `loading` before `cancel` |
| Cancel grace | 1 s | Wait after `cancel` before kill |
| Action timeout | 30 s | `run` action before `cancel` |
| Script run timeout | 60 s | One-shot script command before kill |
| Idle timeout | 60 s | Idle plugin process shutdown |
| Max plugin.json size | 64 KiB | Largest manifest read |
| Max rows per reply | 500 | Rows kept per query reply |
| Max actions per row | 20 | Actions kept per row |
| Max text field | 4 KiB | Title, subtitle, accessory, action title |
| Max row id | 512 B | Rows with longer ids are dropped |
| Max query text | 1024 B | Query and `setQuery` text cap |
| Max multiline query text | 16 KiB | Query text cap in a scope whose latest reply set `multiline` |
| Max URL | 8 KiB | `openUrl` URL cap |
| Max path | 4096 B | `openFile` / `revealFile` path cap |
| Max clipboard text | 256 KiB | `copyText` / `pasteText` cap |
| Max run id / data | 128 B / 4 KiB | `run` action id and JSON payload |
<!-- /flash:table -->

## Logs

While developer mode is on, the plugin's stderr (every `console.*` call) and its `ctx.log` lines
go to `logs/plugins/<id with / as _>.<YYYY-MM-DD>.log` in Flash's data folder: 4 MiB per day,
seven days kept. Lines over 4 KiB, or past 64 KiB per second, are dropped. None of it enters
Flash's own log.

## Data

`ctx.dataDir` is the plugin's own folder and its working directory. It is deleted when the plugin
is removed.
