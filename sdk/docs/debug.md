# Debugging

## Plugin logs

Turn on developer mode (`core.developer_mode = true`). While it is on, a plugin's stderr
(`console.*` calls) and `ctx.log(level, message)` calls write to:

```
<Flash data folder>/logs/plugins/<id with / as _>.<YYYY-MM-DD>.log
```

Script command stderr writes to the same location under `scripts_<slug>.<YYYY-MM-DD>.log`.
Plugin output never enters Flash's own log.

## Running the runner by hand

You can speak the JSON-RPC protocol directly to the embedded runner:

```sh
node sdk/runner/runner.mts /abs/path/to/plugin/main.ts
```

Paste NDJSON lines on stdin:

```json
{"jsonrpc":"2.0","id":"start","method":"start","params":{"api":"1.0","flash":"dev","os":"macos","dataDir":"/tmp","settings":{},"loadingMs":50}}
{"jsonrpc":"2.0","id":1,"method":"query","params":{"text":"hello"}}
```

## Harness logs

Inside `#flash/testing` tests, call `await session.log()` to read every stderr and `ctx.log` line
written since the previous call.
