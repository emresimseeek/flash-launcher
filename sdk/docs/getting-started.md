# Getting started

A first plugin in a few minutes: one folder, two small files, no build step.

## What you need

- Node.js 24.12 or newer (`node --version`). Flash finds it on its own; set `[plugins] node` in
  Flash's `config.toml` to an absolute path to pick one.
- Flash with developer mode on (`core.developer_mode = true`): it adds the Local Plugins menu and
  keeps your plugin's log.
- The `flash` CLI (see [CLI](cli.md)).

## 1. Create the plugin

Scaffold a working plugin folder in one command:

```sh
flash new "Hello" --template list --author you --keyword hi
cd hello
```

Or see every built-in template with `flash new --list-templates`. The scaffolded folder contains:

```
hello/
  plugin.json
  package.json
  tsconfig.json
  main.ts
  test/main.test.mts
  flash/        written by `flash new` (refresh anytime with `flash sdk`)
```

`plugin.json` says who the plugin is and what to run:

```json
{
  "id": "you/hello",
  "name": "Hello",
  "version": "1.0.0",
  "api": "1.0",
  "keyword": "hi",
  "runtime": "node",
  "main": "main.ts"
}
```

`package.json` makes `.ts` files ES modules and maps `#flash` and `#flash/*` to the copied SDK:

```json
{
  "type": "module",
  "imports": {
    "#flash": "./flash/index.d.ts",
    "#flash/*": "./flash/*.mts"
  }
}
```

## 2. Write `main.ts`

```ts
import type { Plugin } from "#flash";

export default {
  query(text) {
    return [
      {
        id: "greeting",
        title: text ? `Hello, ${text}` : "Hello",
        actions: [{ kind: "copyText", title: "Copy", text: `Hello, ${text}` }],
      },
    ];
  },
} satisfies Plugin;
```

Node runs this file as it is: the types are stripped, nothing is compiled. Use only erasable
syntax (no `enum`, no namespaces with code, no parameter properties); action kinds are plain
strings.

## 3. Develop, check, and test

Verify your environment once with `flash doctor`, then iterate live:

```sh
flash check
flash run "world"
flash test
flash dev
```

`flash check` runs every manifest, folder, SDK, and TypeScript (`>= 5.8`) rule Flash checks. See [Check rules](check.md). `flash dev` registers the folder in `[plugins] dev`, re-pins and re-checks on save, and streams your plugin's developer-mode log.

## 4. Install it

In the menu bar: Local Plugins > Install…, then pick the folder. Type `hi`, then Enter, then a
name: the row answers as you type.

Installing again is how a changed plugin is approved: Flash pins the folder's contents, and a
plugin whose folder changed stops until it is installed again.

Next: [Concepts](concepts.md) and [Testing](testing.md).
