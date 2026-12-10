# Testing plugins

Test a plugin with Node's built-in test runner (`node --test`) and `#flash/testing`.

`#flash/testing` spawns `flash harness <folder>`, which runs your plugin through the real Rust
host and embedded TypeScript runner: row validation, text cuts, deadlines, and crash rules match
Flash itself. For network-free unit tests, it also provides `stubFetch` and `fakeContext`.

## Worked example (`plugins/uuid`)

```ts
import assert from "node:assert/strict";
import { after, test } from "node:test";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = new URL("..", import.meta.url);

test("uuid plugin returns uuid and ulid rows and regenerates on refresh", async () => {
  const session = await startPlugin(PLUGIN_DIR);
  after(() => session.close());

  const reply = await session.query("");
  assert.equal(reply.state, "ready");
  assert.equal(reply.rows.length, 2);

  const regen = await session.run(reply.rows[0]!, 2);
  assert.equal(regen.refresh, true);
  assert.equal(regen.rows?.length, 2);
});
```

Run tests with `flash test` (which wires `FLASH_CLI` automatically) or directly with Node:

```sh
flash test
# or:
node --test test/*.test.mts
```

## Session and unit test APIs

- `startPlugin(folder, options?)`: starts an isolated `flash harness` session with its own
  temporary data directory. Options include `box` (defaults to `--box` when `FLASH_TEST_BOX=1`
  is set by `flash test --box`; pass `box: false` to stay in Node mode), `settings`, `netFixture`
  (`--net-fixture`), `os` (`--os`), `token` and `tokenOnRefresh`, and `timeoutMs`. Finds the CLI
  via `FLASH_CLI`, or `flash` on `PATH`.
- `token` and `tokenOnRefresh` reach `flash harness` on its command line, the only way it takes
  them, so other local processes can read them: use made-up tokens.
- `timeoutMs` bounds the wait for the handshake and for every reply (default 120000 ms; `0`
  waits forever). A missed reply stops the harness, and that call and every later one reject
  with `flash harness did not answer <op> within <n> ms`.
- `session.query(text)`: sends a query (repeating the same text goes through `refresh` so it
  always reaches the plugin) and returns `{ rows, ms, state, failed? }`.
- `session.run(row, actionIndex)`: runs the indexed action from the last `query` reply. Non-`run`
  actions return immediately as `then` without calling the plugin's `action` handler.
- `session.log()`: returns plugin log lines written since the previous `log()` call.
- `session.requests()`: returns recorded privacy-safe network attempt summaries (`method`,
  `urlWithoutQuery`, `headerNames`, `bodyBytes`, `status`, `denied`). It needs `netFixture`
  and throws without it. It returns `[]` only while no attempt has been recorded yet, and throws
  when the record cannot be read or is not a JSON list, so a "no request made" assertion cannot
  pass on a broken record.
- `session.state()`: returns `{ state, running }`.
- `session.close()`: closes stdin and waits for the harness and plugin to exit.
- `stubFetch(entries)`: replaces `globalThis.fetch` for one unit test, matching method and exact
  URL against fixture entries, recording `{ method, url, headers, body }`, and throwing on any
  unexpected request.
- `fakeContext(options?)`: builds an in-memory `QueryContext` with `abort()`, `logs`, `updates`,
  and an isolated in-memory `storage` map. See below for what it checks.

## What `fakeContext` checks

`fakeContext` is a stub: `files.write` stores nothing, `files.read` returns no bytes, and by
default it enforces none of the host's limits. Pass `limits: true` to refuse what the host would
refuse, with the host's error `code` and message:

- `storage` and `cache`: keys of 1-256 UTF-8 bytes (`INVALID_PARAMS`) and values of at most
  512 KiB (`QUOTA`); `storage` also holds at most 1,000 keys and at most 1 MiB as a JSON file,
  escapes included (`QUOTA`). The cache's 10 MiB eviction is not modelled.
- `files.read`, `write`, `delete`, `list` and `download`: the host's relative path rule (1-8
  `/`-separated parts of `A-Z a-z 0-9 . _ -`, each at most 64 bytes and not starting with `.`,
  no Windows device names, at most 255 bytes in all) (`DENIED`), and at most 512 KiB per
  `files.write` (`QUOTA`).
- `ctx.update`: throws on a `run` action whose id is not 1-128 bytes or whose `data` is over
  4 KiB serialized. The host does not throw here: it drops that action and keeps the row.

`HOST_LIMITS` exports the values it uses. Nothing else is checked: rows a handler returns, text
cuts, reply sizes, deadlines and crash rules only apply through `startPlugin`, which runs the
real host and is the path to full parity.

## Pure functions and Node types

Pure helper functions can also be imported and tested directly with `node --test` without
starting a harness session.

The vendored `flash/node.d.ts` declares the Node APIs used by the SDK and test harness. Do not
install `@types/node` alongside `flash/node.d.ts` (their ambient declarations conflict); if your
plugin uses additional Node APIs, declare them in your own `.d.ts` file.
