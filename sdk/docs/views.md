# Plugin Views

Plugins can present rows as a **grid** or **agenda**, and push **pages** (`list`, `detail`, `reading`, `form`) onto a per-plugin stack.

## Layouts

Return `{ rows, layout }` from `query` (or pass `layout` to `ctx.update(rows, layout)`):

- `list`: standard vertical list (default). Rows may carry `image` to replace the plugin icon.
- `grid`: `{ kind: "grid", columns?: 1..8, aspect?: "1" | "3/2" | "2/3" | "4/3" | "3/4" | "16/9" | "9/16", fit?: "contain" | "fill" }`. Defaults: 5 columns, `"1"`, `"contain"`.
- `agenda`: `{ kind: "agenda", from?: "YYYY-MM-DD", days?: 1..14 }`. Rows carry RFC 3339 `start` (or `"YYYY-MM-DD"`), optional `end`, and optional `allDay: true`.

Check `ctx.views` and `ctx.actions` to see which views and actions the current Flash build supports.

## Pages and the stack

Push pages with a row/page action `{ kind: "push", title, view }` or a follow-up (`push`, `replace`, `pop`, `popToRoot`, `close`). Replies to `action` and `submit` may also include a single-line `message` shown in the status bar after `then` runs.

- **List page** (`kind: "list"`): static `rows`, optional `layout`, optional `filter` (default `true`).
- **Detail page** (`kind: "detail"`): CommonMark `markdown` (tables, strikethrough, task lists; raw HTML is dropped) and optional `metadata` label/value pairs.
- **Reading page** (`kind: "reading"`): mail `html` compiled in the core into safe document runs with no CSS and no remote image fetches. Inline `cid:` images resolve through `images`; `attachments` add "Save …" page actions that save with OS download quarantine marks.
- **Form page** (`kind: "form"`): `fields` (`text`, `textArea`, `number`, `toggle`, `choice`, `tags`, `date`, `recipients`, `attachments`, `description`) and optional `submitTitle`. Pressing `⌘↵` validates in the core and sends `submit(page, values, ctx)`; `recipients` fields with `suggest: true` send `suggest(page, field, text, ctx)`.

## Attachments and `ctx.upload`

Picked attachment files are opened once by Flash and passed to `submit` as `{ ref: "att:1", name, sizeBytes }`. Read chunks with `ctx.files.read(ref, { offset, length })` or stream directly with `ctx.upload(url, { method, headers, parts })`, mixing `{ text }` and `{ file, offset, length, encoding: "raw" | "base64" }` parts.

## `help.md`

Place an optional `help.md` (up to 64 KiB UTF-8) beside `plugin.json` to display setup instructions inside Flash's plugin settings page.
