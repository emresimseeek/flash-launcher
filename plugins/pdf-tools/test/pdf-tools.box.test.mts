import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { after, test } from "node:test";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = new URL("..", import.meta.url);
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(fileURLToPath(new URL("plugin.wasm", PLUGIN_DIR)));

test("pdf-tools lists all 7 tools, filters by query, pushes forms, and writes zero logs", async () => {
  const session = await startPlugin(PLUGIN_DIR, { box: USE_BOX });
  after(() => session.close());

  const home = await session.query("");
  assert.equal(home.state, "ready");
  assert.equal(home.failed, undefined);
  assert.deepEqual(
    home.rows.map((r) => r.id),
    ["pdf-inspect", "pdf-merge", "pdf-split", "pdf-rotate", "pdf-text", "pdf-metadata", "pdf-stamp"],
  );

  const mergeQuery = await session.query("merge");
  assert.equal(mergeQuery.rows.length, 1);
  assert.equal(mergeQuery.rows[0]?.id, "pdf-merge");

  const pushMerge = await session.run(mergeQuery.rows[0]!, 0);
  assert.equal(pushMerge.then?.kind, "push");
  if (pushMerge.then?.kind === "push") {
    assert.equal(pushMerge.then.view.kind, "form");
    if (pushMerge.then.view.kind === "form") {
      assert.equal(pushMerge.then.view.id, "form-merge");
      assert.equal(pushMerge.then.view.fields[0]?.kind, "attachments");
    }
  }

  const rotateQuery = await session.query("rotate");
  assert.equal(rotateQuery.rows[0]?.id, "pdf-rotate");
  const pushRotate = await session.run(rotateQuery.rows[0]!, 0);
  assert.equal(pushRotate.then?.kind, "push");

  const logs = await session.log();
  assert.equal(logs.length, 0);
});
