# The example: `plugins/uuid`

`plugins/uuid` makes UUIDs and ULID-style ids offline, without dependencies. It shows a query,
row actions, a `run` action and a refresh.

## The files

- `plugin.json`: id `flash/uuid`, keyword `uuid`, `runtime: "node"`, `main: "main.ts"`.
- `package.json`: `"type": "module"` and `"imports": { "#flash": "./flash/index.d.ts" }`.
- `flash/`: the SDK types, copied in by `cargo xtask protocol` (an import map cannot point outside
  the package).
- `main.ts`: the plugin.

## The query

```ts
query(text) {
  const rows = [row("uuid", "New UUID", current.uuid), row("ulid", "New ULID-style id", current.ulid)];
  const wanted = text.trim().toLowerCase();
  return wanted === "" ? rows : rows.filter((r) => r.title.toLowerCase().includes(wanted));
}
```

The empty text lists both rows; any other text filters them by title. The values live in
`current` until the user asks for new ones, so a row's actions copy exactly what the row shows.
Row ids (`uuid`, `ulid`) stay the same in every reply, which keeps the selection on the same row
when fresh rows arrive.

## The actions

```ts
actions: [
  { kind: "copyText", title: "Copy", text: value },
  { kind: "pasteText", title: "Paste", text: value },
  { kind: "run", title: "Generate another", id: "regenerate" },
],
```

Enter copies, the primary modifier with Enter pastes, and the action list adds "Generate
another", which calls the plugin:

```ts
action(_row, act) {
  if (act.id === "regenerate") {
    current = { uuid: crypto.randomUUID(), ulid: ulidLike() };
    return { refresh: true };
  }
}
```

`refresh: true` makes Flash query the current text again, so the new ids appear at once.
