# Flash plugin SDK

Write a Flash plugin in TypeScript: it lists rows for what the user types, and each row carries
up to eight actions. Flash runs it as a separate Node.js process, so a slow or broken plugin can
never slow typing or take Flash down.

- [Getting started](docs/getting-started.md): a first plugin, checked and installed, in minutes.
- [Concepts](docs/concepts.md): the lifecycle, `plugin.json`, actions, limits, logs.
- [CLI](docs/cli.md): `flash check`, `flash sdk`, `flash harness`, and reaching `flash` from a terminal.
- [Check rules](docs/check.md): every rule `flash check` and install run.
- [Testing](docs/testing.md): testing a plugin with `#flash/testing` and `node --test`.
- [Helpers](docs/helpers.md): `fetchJson`, `errorRow`, `isRetry`, and `memo` in `#flash/helpers`.
- [Script commands](docs/script-commands.md): plain shell, batch, or PowerShell scripts as root commands.
- [Debugging](docs/debug.md): plugin logs, developer mode, running the runner by hand, harness logs.
- [Security](docs/security.md): what local plugins and scripts can do, hash pinning, and approval.
- [Versions](docs/versions.md): the plugin API major.minor rule and `api` in `plugin.json`.
- [FAQ](docs/faq.md): common questions.
- [API reference](docs/api.md): every type, generated from the protocol.
- [The example, walked through](docs/example-uuid.md): `plugins/uuid`.

Write only into `ctx.dataDir`, never into the plugin's folder: Flash pins the folder's contents at
install, and a change there stops the plugin until it is installed again.

Any language works when it speaks the protocol itself (one JSON object per line on stdin and
stdout); the [reference](docs/api.md) lists every message.

## In this folder

- `types/`: the seven vendored files (`index.d.ts`, `protocol.d.ts`, `harness.d.ts`, `node.d.ts`,
  `env.d.ts`, `helpers.mts`, `testing.mts`); each plugin gets an `env.d.ts` typed from its own
  `plugin.json` instead of this generic one.
- `schema/v1/`: the JSON Schemas (generated) and one example line per message.
- `runner/runner.mts`: the runner Flash embeds; it loads the plugin's main file and speaks the
  protocol for it.
- `test/`: the runner, helper and `#flash/testing` tests (`node --test`).
- `test-harness/`: the test harness integration tests.

The generated files and tables come from the Rust crates: `cargo xtask protocol` writes them, and
`just check` fails when they differ.
