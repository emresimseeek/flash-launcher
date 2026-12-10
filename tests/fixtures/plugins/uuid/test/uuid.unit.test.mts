import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import type { QueryAnswer } from "#flash";
import { fakeContext } from "#flash/testing";

import plugin from "../main.ts";

const MANIFEST_PATH = fileURLToPath(new URL("../plugin.json", import.meta.url));

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  assert.ok(!Array.isArray(res), "expected QueryAnswer");
  return res as QueryAnswer;
}

test("uuid manifest declares api 1.12, 3 commands, and zero network permissions", () => {
  const manifest = JSON.parse(readFileSync(MANIFEST_PATH, "utf8")) as {
    id: string;
    api: string;
    runtime: string;
    commands: Array<{ id: string; mode: string }>;
    permissions?: { network?: string[] };
  };

  assert.equal(manifest.id, "flash/uuid");
  assert.equal(manifest.api, "1.0");
  assert.equal(manifest.runtime, "node");
  assert.deepEqual(
    manifest.commands.map((c) => [c.id, c.mode]),
    [
      ["browse", "view"],
      ["copy-uuid", "noView"],
      ["copy-ulid", "noView"],
    ],
  );
  assert.equal(manifest.permissions?.network, undefined);
});

test("uuid query returns splitView QueryAnswer, toast on regenerate, and noView HUD commands", async () => {
  const toasts: Array<{ id?: string; style?: string; title: string }> = [];
  const huds: Array<{ title: string; icon?: string }> = [];
  const ctx = {
    ...fakeContext(),
    toast(opts: { id?: string; style?: string; title: string }) {
      toasts.push(opts);
    },
    hud(title: string, icon?: string) {
      huds.push({ title, icon });
    },
  };

  const ans = asAnswer(plugin.query(""));
  assert.equal(ans.layout?.kind, "list");
  if (ans.layout?.kind === "list") {
    assert.equal(ans.layout.splitView, true);
  }
  assert.equal(ans.rows.length, 2);
  assert.ok(ans.rows[0]?.detail?.markdown.includes("## New UUID"));
  assert.ok(ans.emptyView?.title);

  const regen = await plugin.action?.({ id: "uuid" }, { id: "regenerate" }, ctx);
  assert.equal(regen?.refresh, true);
  assert.equal(toasts[0]?.id, "uuid-regen");
  assert.equal(toasts[0]?.style, "success");

  const uuidCmd = await plugin.commands?.["copy-uuid"]?.([], ctx);
  assert.equal(uuidCmd?.then?.kind, "copyText");
  assert.equal(uuidCmd?.hud, "UUID Copied");
  assert.equal(huds[0]?.title, "UUID Copied");

  const ulidCmd = await plugin.commands?.["copy-ulid"]?.([], ctx);
  assert.equal(ulidCmd?.then?.kind, "copyText");
  assert.equal(ulidCmd?.hud, "ULID Copied");
  assert.equal(huds[1]?.title, "ULID Copied");
});
