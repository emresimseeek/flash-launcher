# Script commands

A folder of plain scripts (without a `plugin.json`) can be installed in developer mode as root
commands in Flash.

## Header format

Flash scans the first 8 KiB of each regular file directly inside the folder for lines of the form
`<comment> @flash.<key> <value>`, where `<comment>` is `#`, `//`, `--`, `REM`, or `::`. Files
without `@flash.schemaVersion` are ignored.

<!-- flash:table script-keys header -->
| Key | Required | Value |
|---|---|---|
| `schemaVersion` | yes | `1` |
| `title` | yes | 1-64 bytes, no control characters |
| `mode` | yes | `compact`, `silent`, `fullOutput`, or `inline` |
| `keyword` | no | 1-16 letters, digits or `-` |
| `description` | no | at most 256 bytes, no control characters |
| `argument` | no | 1-64 bytes placeholder or JSON object; alias for `argument1` |
| `argument1` | no | first positional argument placeholder or JSON object (`$1`) |
| `argument2` | no | second positional argument placeholder or JSON object (`$2`) |
| `argument3` | no | third positional argument placeholder or JSON object (`$3`) |
| `refreshTime` | no | inline refresh interval (`10s`..`7d`, e.g. `1m`, `5m`, `1h`) |
| `packageName` | no | optional package group name (at most 64 bytes) |
<!-- /flash:table -->

Example (`backup.sh`):

```sh
#!/bin/sh
# @flash.schemaVersion 1
# @flash.title Back Up Notes
# @flash.mode compact
# @flash.keyword backup
# @flash.description Sync notes archive

echo "Backed up 12 files"
```

## Output modes

- `compact`: the panel stays open and the script's last non-empty stdout line (up to 200
  characters, ANSI escapes and control characters stripped) appears in the status line.
- `silent`: the panel hides immediately and stdout is discarded.

## Execution rules

- **Working directory:** the folder's own data directory (`plugins/data/scripts_<slug>/`), never
  the script folder itself (writing beside the script would change the pinned hash).
- **Environment:** inherits the app's environment. Set `PATH` inside your script if it calls
  tools installed outside the GUI `PATH`.
- **Limits:** 60-second timeout, one concurrent run per command, at most 8 concurrent script runs
  across Flash, and at most 64 script commands per folder.
- **macOS / Linux:** must start with `#!` and have an execute bit (`chmod +x`).
- **Windows:** `.cmd` and `.bat` run directly as the program (so Rust escapes arguments safely);
  `.ps1` runs via `powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File`.

## Installing and approval

With developer mode on, choose **Local Plugins > Install Script Folder…**. Choosing the folder
pins its contents with a Blake3 hash. If any file in the folder changes, runs stop until you
install the folder again.
