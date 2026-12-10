import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = fileURLToPath(new URL("..", import.meta.url));
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(join(PLUGIN_DIR, "plugin.wasm"));

test("uuid generates v4 UUIDs and ULID-style ids offline, filters cleanly, refreshes, and logs nothing", async () => {
  const session = await startPlugin(PLUGIN_DIR, { box: USE_BOX });
  after(() => session.close());

  const all = await session.query("");
  assert.equal(all.state, "ready");
  assert.equal(all.failed, undefined);
  assert.equal(all.rows.length, 2);
  assert.equal(all.rows[0]?.id, "uuid");
  assert.equal(all.rows[1]?.id, "ulid");

  const firstUuid = all.rows[0]?.subtitle ?? "";
  assert.match(firstUuid, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i);

  const firstUlid = all.rows[1]?.subtitle ?? "";
  assert.match(firstUlid, /^[0-9A-HJKMNP-TV-Z]{26}$/);

  const copyRes = await session.run(all.rows[0]!, 0);
  assert.equal(copyRes.refresh, false);
  assert.deepEqual(copyRes.then, { kind: "copyText", text: firstUuid });

  const pasteRes = await session.run(all.rows[1]!, 1);
  assert.deepEqual(pasteRes.then, { kind: "pasteText", text: firstUlid });

  const regenRes = await session.run(all.rows[0]!, 2);
  assert.equal(regenRes.refresh, true);
  assert.equal(regenRes.rows?.length, 2);
  assert.notEqual(regenRes.rows?.[0]?.subtitle, firstUuid);

  const filtered = await session.query("ulid");
  assert.equal(filtered.state, "ready");
  assert.equal(filtered.rows.length, 1);
  assert.equal(filtered.rows[0]?.id, "ulid");

  const empty = await session.query("nonexistent-identifier");
  assert.equal(empty.state, "ready");
  assert.equal(empty.rows.length, 0);

  const logs = await session.log();
  assert.equal(logs.length, 0);
});
