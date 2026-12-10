import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = fileURLToPath(new URL("..", import.meta.url));
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(join(PLUGIN_DIR, "plugin.wasm"));

test("views demo serves split-view pages, grid layout, agenda layout, and logs nothing", async () => {
  const session = await startPlugin(PLUGIN_DIR, { box: USE_BOX });
  after(() => session.close());

  const browse = await session.query("");
  assert.equal(browse.state, "ready");
  assert.equal(browse.failed, undefined);
  assert.deepEqual(
    browse.rows.map((r) => r.id),
    ["open-detail", "open-form", "open-compose", "open-reading"],
  );

  // Pushing each page kind returns the expected Page view
  const detailPush = await session.run(browse.rows[0]!, 0);
  assert.equal(detailPush.then?.kind, "push");
  if (detailPush.then?.kind === "push") {
    assert.equal(detailPush.then.view.kind, "detail");
  }

  const formPush = await session.run(browse.rows[1]!, 0);
  assert.equal(formPush.then?.kind, "push");
  if (formPush.then?.kind === "push") {
    assert.equal(formPush.then.view.kind, "form");
  }

  const readingPush = await session.run(browse.rows[3]!, 0);
  assert.equal(readingPush.then?.kind, "push");
  if (readingPush.then?.kind === "push") {
    assert.equal(readingPush.then.view.kind, "reading");
  }

  const grid = await session.query("grid");
  assert.equal(grid.state, "ready");
  assert.equal(grid.rows.length, 12);
  assert.equal(grid.rows[0]?.id, "tile-1");
  assert.equal(grid.rows[11]?.id, "tile-12");

  const agenda = await session.query("agenda");
  assert.equal(agenda.state, "ready");
  assert.deepEqual(
    agenda.rows.map((r) => r.id),
    ["ev-all-day", "ev-standup", "ev-review"],
  );

  const logs = await session.log();
  assert.equal(logs.length, 0);
});
