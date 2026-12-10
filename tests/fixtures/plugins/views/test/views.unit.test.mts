import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import type { Page, QueryAnswer } from "#flash";
import { fakeContext } from "#flash/testing";

import plugin from "../main.ts";

const MANIFEST_PATH = fileURLToPath(new URL("../plugin.json", import.meta.url));

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  assert.ok(!Array.isArray(res), "expected QueryAnswer");
  return res as QueryAnswer;
}

test("views manifest declares api 1.12, 3 view commands, and zero network permissions", () => {
  const manifest = JSON.parse(readFileSync(MANIFEST_PATH, "utf8")) as {
    id: string;
    api: string;
    runtime: string;
    commands: Array<{ id: string; mode: string }>;
    permissions?: { network?: string[] };
  };

  assert.equal(manifest.id, "flash/views");
  assert.equal(manifest.api, "1.0");
  assert.equal(manifest.runtime, "node");
  assert.deepEqual(
    manifest.commands.map((c) => [c.id, c.mode]),
    [
      ["browse", "view"],
      ["grid", "view"],
      ["agenda", "view"],
    ],
  );
  assert.equal(manifest.permissions?.network, undefined);
});

test("views start writes demo assets and commands route browse, grid, agenda, suggest, and submit", async () => {
  const files = new Map<string, Uint8Array | string>();
  const baseCtx = fakeContext();
  const ctx = {
    ...baseCtx,
    files: {
      ...baseCtx.files,
      async write(path: string, data: Uint8Array | string): Promise<void> {
        files.set(path, data);
      },
      async read(path: string, opts?: { offset?: number; length?: number }): Promise<Uint8Array> {
        const raw = files.get(path);
        const bytes =
          raw instanceof Uint8Array
            ? raw
            : new Uint8Array([...String(raw ?? "")].map((c) => c.charCodeAt(0)));
        const start = opts?.offset ?? 0;
        const end = opts?.length !== undefined ? start + opts.length : bytes.length;
        return bytes.slice(start, end);
      },
    },
  };

  await plugin.start?.({}, ctx);
  assert.equal(files.size, 13, "expected 12 PNG tiles + notes.txt");
  assert.equal(files.get("notes.txt"), "Flash reading view");

  const browse = asAnswer(plugin.query("", { ...ctx, command: "browse" }));
  assert.equal(browse.layout?.kind, "list");
  if (browse.layout?.kind === "list") {
    assert.equal(browse.layout.splitView, true);
  }
  const formAction = browse.rows[1]?.actions?.[0];
  assert.equal(formAction?.kind, "push");
  if (formAction?.kind === "push") {
    const formPage = formAction.view as Extract<Page, { kind: "form" }>;
    assert.ok(formPage.fields.some((f) => f.kind === "password"));
    assert.ok(formPage.fields.some((f) => f.kind === "filePicker"));
  }

  const grid = asAnswer(plugin.query("", { ...ctx, command: "grid" }));
  assert.equal(grid.layout?.kind, "grid");
  assert.equal(grid.rows.length, 12);

  const agenda = asAnswer(plugin.query("", { ...ctx, command: "agenda" }));
  assert.equal(agenda.layout?.kind, "agenda");
  assert.equal(agenda.rows.length, 3);

  const suggested = await plugin.suggest?.({ id: "compose" }, { id: "to" }, "hopper");
  assert.equal(suggested?.length, 1);
  assert.equal(suggested?.[0]?.title, "Grace Hopper");

  const saved = await plugin.submit?.({ id: "new-item" }, { title: "Demo" }, ctx);
  assert.deepEqual(saved, { then: { kind: "pop" }, message: "Saved" });

  files.set("att:1", new Uint8Array([0xde, 0xad, 0xbe, 0xef]));
  const sent = await plugin.submit?.(
    { id: "compose" },
    { files: [{ ref: "att:1", name: "sample.bin", sizeBytes: 4 }] },
    ctx,
  );
  assert.equal(sent?.then?.kind, "pop");
  assert.equal(sent?.message, "Sent 4 deadbeef deadbeef");
});
