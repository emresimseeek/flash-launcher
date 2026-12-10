import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { after, test } from "node:test";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = new URL("..", import.meta.url);
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(fileURLToPath(new URL("plugin.wasm", PLUGIN_DIR)));

test("symbols browses offline, searches shortcuts/codepoints, flips on read-only input, and writes zero logs", async () => {
  const session = await startPlugin(PLUGIN_DIR, { box: USE_BOX });
  after(() => session.close());

  const home = await session.query("");
  assert.equal(home.state, "ready");
  assert.equal(home.failed, undefined);
  assert.ok(home.rows.length >= 20);

  const arrow = await session.query("->");
  assert.equal(arrow.rows[0]?.id, "arr-right");
  assert.equal(arrow.rows[0]?.accessory, "U+2192");

  const paste = await session.run(arrow.rows[0]!, 0);
  assert.deepEqual(paste.then, { kind: "pasteText", text: "\u2192" });

  const copyHtml = await session.run(arrow.rows[0]!, 3);
  assert.deepEqual(copyHtml.then, { kind: "copyText", text: "&rarr;" });

  await session.input("selection text", "selection", false);
  const readOnly = await session.query("cmd");
  assert.equal(readOnly.rows[0]?.id, "key-cmd");
  const copyCmd = await session.run(readOnly.rows[0]!, 0);
  assert.deepEqual(copyCmd.then, { kind: "copyText", text: "\u2318" });

  await session.input(null);
  const logs = await session.log();
  assert.equal(logs.length, 0);
});
