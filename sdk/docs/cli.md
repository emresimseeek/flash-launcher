# The `flash` CLI

The `flash` binary ships inside the Flash app so the CLI and the app always share one rule set.

## Commands

| Command | Does | Exit code |
|---|---|---|
| `flash new <name> [--template <id>] [--author <a>] [--dir <d>]` | Scaffolds a new plugin folder (`--list-templates` lists templates). | `0` ok, `1` error, `2` usage |
| `flash dev [folder] [--data-dir <dir>] [--no-logs] [--once]` | Registers the folder in `[plugins] dev`, watches edits, bundles npm deps if declared, re-runs `flash check`, and streams plugin logs. | `0` ok, `1` check/bundle error, `2` usage |
| `flash check [--box] [--os macos\|windows] [folder]` | Checks a plugin, box package, or script folder (default `.`). | `0` clean, `1` errors, `2` usage or unreadable folder |
| `flash build [--local] [folder] [--out <dir>]` | Builds a sandboxed WebAssembly box package (default) or a clean local ESM bundle (`--local`). | `0` ok, `1` build/check error, `2` usage |
| `flash test [folder] [--box] [--watch]` | Runs `node --test` over `<folder>/test/` with `FLASH_CLI` wired automatically. | Node's exit code |
| `flash run [folder] [query] [--action <row>:<idx>] [--menu] [--json]` | Runs a plugin query, action, or menu handler directly without opening the GUI. | `0` ok, `1` plugin error, `2` usage |
| `flash logs [id\|folder] [--data-dir <dir>] [-n <n>] [-f]` | Prints or follows the newest developer-mode plugin log file. | `0` ok, `1` no log, `2` usage |
| `flash doctor [--data-dir <dir>] [folder]` | Checks `PATH`, `flash-box`, Node.js (>= 24.12), TypeScript (>= 5.8), `jco`, and `developer_mode`. | `0` ok, `1` required check failed |
| `flash sdk [folder]` | Writes this Flash's SDK files into `<folder>/flash/`. | `0` ok, `2` error |
| `flash install-cli [--dir <dir>] [--force]` | Links `flash` onto `PATH` (macOS/Linux symlink) or reports Windows App Execution Alias status. | `0` ok, `1` error, `2` usage |
| `flash harness <folder>` | Runs the NDJSON test harness behind `#flash/testing`. | `0` at stdin EOF |
| `flash --version` | Prints `flash <version> (harness <n>)`. | `0` |
| `flash --help` | Prints command usage. | `0` |

## Reaching `flash` from a terminal

- **macOS:** Use **Local Plugins > Install flash CLI…** from Flash's menu bar, or run:

  ```sh
  /Applications/Flash.app/Contents/Helpers/flash install-cli
  ```

- **Windows:** Installing the Flash MSIX package registers `flash.exe` via Windows App Execution Alias automatically (`helpers\flash.exe` + `helpers\flash-box.exe` inside the package).

You can also point `#flash/testing` at a specific binary with `FLASH_CLI=/path/to/flash`.
