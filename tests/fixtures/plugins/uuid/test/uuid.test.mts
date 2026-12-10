import assert from "node:assert/strict";
import { after, test } from "node:test";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = new URL("..", import.meta.url);

test("uuid plugin returns uuid and ulid rows and regenerates on refresh", async () => {
  const session = await startPlugin(PLUGIN_DIR);
  after(() => session.close());

  const reply = await session.query("");
  assert.equal(reply.state, "ready");
  assert.equal(reply.failed, undefined);
  assert.equal(reply.rows.length, 2);
  assert.equal(reply.rows[0]?.id, "uuid");
  assert.equal(reply.rows[1]?.id, "ulid");

  const firstUuid = reply.rows[0]?.subtitle;
  const copy = await session.run(reply.rows[0]!, 0);
  assert.equal(copy.refresh, false);
  assert.deepEqual(copy.then, { kind: "copyText", text: firstUuid });

  const regen = await session.run(reply.rows[0]!, 2);
  assert.equal(regen.refresh, true);
  assert.equal(regen.rows?.length, 2);
  assert.notEqual(regen.rows?.[0]?.subtitle, firstUuid);
});
